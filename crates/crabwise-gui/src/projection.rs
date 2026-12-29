//! All layouts address the same filtered alignment. Only group starts and
//! overview ticks are cached, never another copy of the lines or their spans.
use crate::Diff;
use crabwise_core::{EditKind, Operation, Stop};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ViewMode {
    #[default]
    SideBySide,
    Unified,
    /// Paired logical rows with separate visual positions for the two files.
    Connected,
}

impl ViewMode {
    pub fn other(self) -> Self {
        match self {
            Self::SideBySide => Self::Unified,
            Self::Unified => Self::Connected,
            Self::Connected => Self::SideBySide,
        }
    }
}

#[derive(Default)]
pub(crate) struct Unified {
    starts: Vec<usize>,
    overview: Vec<(usize, EditKind, Range<usize>)>,
    len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRow {
    /// Index into Diff::shown used by details, transfers and history.
    pub aligned: usize,
    /// Only changed rows in the unified list have a fixed source.
    pub source: Option<usize>,
}

/// Only the virtual list includes separators. Text selection, transfers and
/// clipboard ranges still use consecutive text indices in each projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRow {
    Text(usize),
    Separator {
        next_group: usize,
        hidden: [usize; 2],
    },
}

#[derive(Clone, Copy)]
pub struct Projection<'a> {
    pub(crate) model: &'a Diff,
    pub mode: ViewMode,
    pub starts: &'a [usize],
    pub overview: &'a [(usize, EditKind, Range<usize>)],
    pub len: usize,
}

impl Diff {
    pub(crate) fn group_lines(&self, group: usize) -> [Range<usize>; 2] {
        let range = &self.groups[group];
        let first = &self.edits[self.rows[range.start].edit].edit;
        let last = &self.edits[self.rows[range.end - 1].edit].edit;
        [
            first.left.start..last.left.end,
            first.right.start..last.right.end,
        ]
    }

    pub(crate) fn index_views(&mut self, op: &Operation) -> Result<(), Stop> {
        op.reserve(self.groups.len().saturating_mul(size_of::<usize>()))?;
        let mut unified = Unified {
            starts: Vec::with_capacity(self.groups.len()),
            len: self.shown.len(),
            ..Default::default()
        };
        // A replacement occupies two rows, an insertion or deletion only one.
        for (i, &start) in self.starts.iter().enumerate() {
            if i.is_multiple_of(1024) {
                op.check()?;
            }
            unified
                .starts
                .push(start + (unified.len - self.shown.len()));
            let [left, right] = self.group_lines(i);
            unified.len += left.len() + right.len() - self.groups[i].len();
        }
        let separators = self.separator_count();
        // At most one tick per bin even when the file contains millions of changes.
        for (i, &start) in self.starts.iter().enumerate() {
            if i.is_multiple_of(1024) {
                op.check()?;
            }
            let kind = self.edit(start).edit.kind;
            let tick = |ticks: &mut Vec<(usize, EditKind, Range<usize>)>,
                        at: usize,
                        len: usize,
                        total: usize| {
                let bin = at * 1024 / total;
                if let Some((prev, _, rows)) = ticks.last_mut()
                    && *prev == bin
                {
                    rows.end = at + len;
                } else {
                    ticks.push((bin, kind, at..at + len));
                }
            };
            let before = if self.changes_only { i } else { 0 };
            tick(
                &mut self.overview,
                start + before,
                self.groups[i].len(),
                self.shown.len() + separators,
            );
            tick(
                &mut unified.overview,
                unified.starts[i] + before,
                self.group_lines(i).iter().map(Range::len).sum(),
                unified.len + separators,
            );
        }
        self.unified = unified;
        Ok(())
    }

    fn separator_count(&self) -> usize {
        if self.changes_only {
            self.groups.len().saturating_sub(1)
        } else {
            0
        }
    }

    pub fn view(&self, mode: ViewMode) -> Projection<'_> {
        match mode {
            ViewMode::SideBySide | ViewMode::Connected => Projection {
                model: self,
                mode,
                starts: &self.starts,
                overview: &self.overview,
                len: self.shown.len(),
            },
            ViewMode::Unified => Projection {
                model: self,
                mode,
                starts: &self.unified.starts,
                overview: &self.unified.overview,
                len: self.unified.len,
            },
        }
    }
}

impl Projection<'_> {
    pub fn list_len(self) -> usize {
        self.len + self.model.separator_count()
    }

    /// Convert a text index to its location in the scrolling list.
    pub fn list_index(self, item: usize) -> usize {
        if !self.model.changes_only {
            return item;
        }
        item + self
            .starts
            .partition_point(|&start| start <= item)
            .saturating_sub(1)
    }

    pub fn list_row(self, slot: usize) -> Option<ListRow> {
        if slot >= self.list_len() {
            return None;
        }
        if self.model.separator_count() == 0 {
            return Some(ListRow::Text(slot));
        }

        // Group g starts at starts[g] + g, with exactly one divider before
        // each group after the first. Search without allocating another index.
        let (mut group, mut end) = (0, self.starts.len());
        while group + 1 < end {
            let mid = (group + end) / 2;
            if self.starts[mid] + mid <= slot {
                group = mid;
            } else {
                end = mid;
            }
        }
        let item = slot - group;
        if self.starts.get(end) == Some(&item) {
            let previous = self.model.group_lines(group);
            let next = self.model.group_lines(end);
            let hidden = [0, 1].map(|s| next[s].start - previous[s].end);
            Some(ListRow::Separator {
                next_group: end,
                hidden,
            })
        } else {
            Some(ListRow::Text(item))
        }
    }

    /// Scrollbar and page navigation land on text even over a divider.
    pub fn item_at(self, slot: usize) -> Option<usize> {
        match self.list_row(slot)? {
            ListRow::Text(item) => Some(item),
            ListRow::Separator { next_group, .. } => Some(self.starts[next_group]),
        }
    }

    pub fn row(self, index: usize) -> Option<ScreenRow> {
        if index >= self.len {
            return None;
        }
        let shared = |aligned| {
            Some(ScreenRow {
                aligned,
                source: None,
            })
        };
        if self.mode != ViewMode::Unified {
            return shared(index);
        }
        let next = self.starts.partition_point(|&start| start <= index);
        if next == 0 {
            return shared(index);
        }
        let group = next - 1;
        let offset = index - self.starts[group];
        let [left, right] = self.model.group_lines(group);
        let (source, line) = if offset < left.len() {
            (0, left.start + offset)
        } else if offset < left.len() + right.len() {
            (1, right.start + (offset - left.len()))
        } else {
            // Context between groups is shared, including after the last group.
            let after = self.model.starts[group] + self.model.groups[group].len();
            return shared(after + (offset - left.len() - right.len()));
        };
        let aligned = self.model.display_row_for_line(source, line)?;
        Some(ScreenRow {
            aligned,
            source: Some(source),
        })
    }

    pub fn index(self, aligned: usize, side: usize) -> usize {
        if self.mode != ViewMode::Unified {
            return aligned;
        }
        let next = self.model.starts.partition_point(|&start| start <= aligned);
        if next == 0 {
            return aligned;
        }
        let group = next - 1;
        let offset = aligned - self.model.starts[group];
        let [left, right] = self.model.group_lines(group);
        let start = self.starts[group];
        if offset >= self.model.groups[group].len() {
            return start + left.len() + right.len() + (offset - self.model.groups[group].len());
        }
        let row = self.model.row(aligned);
        // A gap in split mode maps to the one real line of the unified list.
        let side = if row.line(side).is_some() {
            side
        } else {
            1 - side
        };
        let line = row
            .line(side)
            .expect("an alignment row has at least one source");
        if side == 0 {
            start + (line - left.start)
        } else {
            start + left.len() + (line - right.start)
        }
    }
}
