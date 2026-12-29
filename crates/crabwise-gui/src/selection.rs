use crate::{Diff, Projection, ViewMode};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Debug)]
pub struct Position {
    pub row: usize,
    pub byte: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Selection {
    pub side: usize,
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    /// Select a displayed line. Clicking an alignment gap targets the
    /// corresponding line in the other document, including a real blank line.
    pub fn line(model: &Diff, row: usize, side: usize) -> Option<Self> {
        Self::line_in(model.view(ViewMode::SideBySide), row, side)
    }

    pub fn line_in(view: Projection<'_>, row: usize, side: usize) -> Option<Self> {
        let at = view.row(row)?;
        let model = view.model;
        let visual = model.row(at.aligned);
        let side = at.source.unwrap_or(side);
        let (side, line) = [side, 1 - side]
            .into_iter()
            .find_map(|s| visual.line(s).map(|line| (s, line)))?;
        Some(Self {
            side,
            anchor: Position { row, byte: 0 },
            head: Position {
                row,
                byte: model.text(side, line).len(),
            },
        })
    }

    pub fn all(model: &Diff, side: usize) -> Option<Self> {
        Self::all_in(model.view(ViewMode::SideBySide), side)
    }

    pub fn all_in(view: Projection<'_>, side: usize) -> Option<Self> {
        let last = view.len.checked_sub(1)?;
        Some(Self {
            side,
            anchor: Position { row: 0, byte: 0 },
            head: Position {
                row: last,
                byte: usize::MAX,
            },
        })
    }

    /// Keep a selection across layout changes only if it still denotes a
    /// contiguous run of the same source. Never expand it across another file.
    pub fn remap(self, from: Projection<'_>, to: Projection<'_>) -> Option<Self> {
        if from.mode != ViewMode::Unified && to.mode != ViewMode::Unified {
            return Some(self);
        }
        let mut mapped = self;
        for pos in [&mut mapped.anchor, &mut mapped.head] {
            let at = from.row(pos.row)?;
            if at.source.is_some_and(|s| s != self.side)
                || from.model.row(at.aligned).line(self.side).is_none()
            {
                return None;
            }
            pos.row = to.index(at.aligned, self.side);
        }
        // A mixed selection can start and end on common context. Check
        // intervening groups too, including separately aligned insertions.
        let (view, selection) = if from.mode == ViewMode::Unified {
            (from, self)
        } else {
            (to, mapped)
        };
        let first = selection.anchor.row.min(selection.head.row);
        let last = selection.anchor.row.max(selection.head.row);
        if first != last {
            let begin = view
                .starts
                .partition_point(|&i| i <= first)
                .saturating_sub(1);
            let end = view.starts.partition_point(|&i| i <= last);
            for group in begin..end {
                let [left, right] = view.model.group_lines(group);
                let start = view.starts[group];
                let mid = start + left.len();
                let other = if self.side == 0 {
                    mid..mid + right.len()
                } else {
                    start..mid
                };
                if !other.is_empty() && other.start <= last && other.end > first {
                    return None;
                }
            }
        }
        Some(mapped)
    }

    pub fn range(self, row: usize, len: usize) -> Option<Range<usize>> {
        let start = self.anchor.min(self.head);
        let end = self.anchor.max(self.head);
        if !(start.row..=end.row).contains(&row) {
            return None;
        }
        let a = if row == start.row {
            start.byte.min(len)
        } else {
            0
        };
        let b = if row == end.row {
            end.byte.min(len)
        } else {
            len
        };
        Some(a..b)
    }

    /// The original line ending is part of an inter-line selection. Folded lines
    /// and alignment gaps contribute no bytes, even for a backwards drag.
    pub fn copy(self, model: &Diff) -> String {
        self.copy_in(model.view(ViewMode::SideBySide))
    }

    /// The unified clipboard follows the displayed order without signs or labels.
    pub fn copy_in(self, view: Projection<'_>) -> String {
        let start = self.anchor.min(self.head).row;
        let end = self.anchor.max(self.head).row;
        let mut text = String::new();
        for row in start..=end {
            let Some(at) = view.row(row) else { break };
            let side = at.source.unwrap_or(self.side);
            if let Some(line) = view.model.row(at.aligned).line(side) {
                let doc = &view.model.docs[side];
                let raw = doc.slice(line..line + 1);
                if let Some(range) = self.range(row, raw.len())
                    && let Some(s) = raw.get(range)
                {
                    text.push_str(s);
                    // Two adjacent end-of-file lines can both lack terminators.
                    if row < end
                        && view.mode == ViewMode::Unified
                        && doc.ending(line).as_str().is_empty()
                    {
                        text.push('\n');
                    }
                }
            }
        }
        text
    }
}

fn width(g: &str, column: usize) -> usize {
    if g == "\t" { 4 - column % 4 } else { g.width() }
}

pub fn display_width(text: &str) -> usize {
    if text.is_ascii() && !text.contains('\t') {
        return text.len();
    }
    text.graphemes(true).fold(0, |col, g| col + width(g, col))
}

pub(crate) fn columns(
    s: &str,
    op: &crabwise_core::Operation,
) -> Result<usize, crabwise_core::Stop> {
    if s.is_ascii() && !s.contains('\t') {
        return Ok(s.len());
    }
    let mut col = 0;
    for (i, g) in s.graphemes(true).enumerate() {
        if i.is_multiple_of(4096) {
            op.check()?;
        }
        col += width(g, col);
    }
    Ok(col)
}

/// Continuation offsets in the original UTF-8 line. Prefer whitespace and
/// split unbroken tokens at grapheme boundaries. Tabs use the visual row's
/// own tab stops, just as in TextWindow::fragment.
pub fn wrap_breaks(text: &str, first: usize, columns: usize) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut start = 0;
    let mut available = first.max(1);
    // A grapheme is never wider than its UTF-8 length except for tabs.
    while text.len() - start > available || text[start..].contains('\t') {
        let mut col = 0;
        let mut boundary = 0;
        let mut split = None;
        for (byte, g) in text[start..].grapheme_indices(true) {
            let advance = width(g, col);
            if byte > 0 && col + advance > available {
                split = Some(if boundary != 0 { boundary } else { byte });
                break;
            }
            col += advance;
            if g.chars().next().is_some_and(char::is_whitespace) {
                boundary = byte + g.len();
            }
        }
        let Some(next) = split else { break };
        start += next;
        breaks.push(start);
        available = columns.max(1);
    }
    breaks
}

/// A bounded shaping window with an explicit correspondence between bytes of
/// displayed text (expanded tabs) and original grapheme boundaries.
pub struct TextWindow {
    pub text: String,
    boundaries: Vec<(usize, usize)>,
    pub end: bool,
}

impl TextWindow {
    pub fn new(source: &str, offset: usize, limit: usize) -> Self {
        let mut text = String::new();
        let mut boundaries = vec![];
        let start = if offset > 0 && source.is_ascii() && !source.contains('\t') {
            offset.min(source.len())
        } else {
            0
        };
        let mut col = start;
        let mut end_byte = source.len();
        for (local, g) in source[start..].grapheme_indices(true) {
            let byte = start + local;
            let advance = width(g, col);
            if col + advance > offset {
                if col >= offset.saturating_add(limit) {
                    end_byte = byte;
                    break;
                }
                boundaries.push((byte, text.len()));
                if g == "\t" {
                    text.push_str(&"    "[..advance - offset.saturating_sub(col)]);
                } else {
                    text.push_str(g);
                }
            }
            col += advance;
        }
        boundaries.push((end_byte, text.len()));
        Self {
            text,
            boundaries,
            end: end_byte == source.len(),
        }
    }

    /// Keep hit testing, highlighting and copying in original line coordinates.
    pub fn fragment(source: &str, range: Range<usize>) -> Self {
        let mut map = Self::new(&source[range.clone()], 0, usize::MAX);
        for (byte, _) in &mut map.boundaries {
            *byte += range.start;
        }
        map.end = range.end == source.len();
        map
    }

    pub fn original(&self, index: usize) -> usize {
        let i = self.boundaries.partition_point(|&(_, d)| d < index);
        let j = i.min(self.boundaries.len() - 1);
        let prev = j.saturating_sub(1);
        if index.abs_diff(self.boundaries[prev].1) < index.abs_diff(self.boundaries[j].1) {
            self.boundaries[prev].0
        } else {
            self.boundaries[j].0
        }
    }

    pub fn display(&self, range: Range<usize>) -> Range<usize> {
        let map = |byte| {
            let i = self.boundaries.partition_point(|&(s, _)| s < byte);
            self.boundaries[i.min(self.boundaries.len() - 1)].1
        };
        map(range.start)..map(range.end)
    }
}
