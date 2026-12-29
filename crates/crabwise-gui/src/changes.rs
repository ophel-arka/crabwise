use super::Diff;
use crabwise_core::{Document, Encoding, Ending};
use std::{ops::Range, sync::Arc};

type Pair = [Arc<[u8]>; 2];

/// The saved versions and working versions are independent of comparison settings.
pub struct Changes {
    current: Pair,
    encodings: [Encoding; 2],
    saved: Pair,
    undo: Vec<Patch>,
    redo: Vec<Patch>,
}

/// The undo stack keeps only the bytes removed or added by each transfer.
struct Patch {
    side: usize,
    delta: Delta,
    before: Encoding,
    after: Encoding,
}

/// The same reversible byte splice serves two-file transfers and repeated
/// keystrokes in a large result block. Only the changed bytes are retained.
pub(crate) struct Delta {
    start: usize,
    before: Box<[u8]>,
    after: Box<[u8]>,
}

impl Delta {
    pub(crate) fn new(before: &[u8], after: &[u8]) -> Self {
        let start = before.iter().zip(after).take_while(|(a, b)| a == b).count();
        let end = before[start..]
            .iter()
            .rev()
            .zip(after[start..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        Self {
            start,
            before: before[start..before.len() - end].into(),
            after: after[start..after.len() - end].into(),
        }
    }

    pub(crate) fn apply(&self, bytes: &[u8], undo: bool) -> Vec<u8> {
        let (remove, insert) = if undo {
            (&self.after, &self.before)
        } else {
            (&self.before, &self.after)
        };
        let tail = self.start + remove.len();
        debug_assert_eq!(&bytes[self.start..tail], remove.as_ref());
        let mut next = Vec::with_capacity(bytes.len() - remove.len() + insert.len());
        next.extend_from_slice(&bytes[..self.start]);
        next.extend_from_slice(insert);
        next.extend_from_slice(&bytes[tail..]);
        next
    }
}

impl Patch {
    fn apply(&self, pair: &mut Pair, undo: bool) {
        pair[self.side] = self.delta.apply(&pair[self.side], undo).into();
    }
}

impl Changes {
    pub fn new(diff: &Diff) -> Self {
        let current = diff.docs.each_ref().map(|doc| {
            if doc.encoding() == Encoding::Utf8 {
                Arc::from(doc.as_str().as_bytes())
            } else {
                Arc::from(doc.to_bytes())
            }
        });
        Self {
            saved: current.clone(),
            encodings: diff.docs.each_ref().map(Document::encoding),
            current,
            undo: vec![],
            redo: vec![],
        }
    }

    pub fn bytes(&self) -> Pair {
        self.current.clone()
    }
    pub fn saved(&self, side: usize) -> Arc<[u8]> {
        self.saved[side].clone()
    }
    pub fn dirty(&self, side: usize) -> bool {
        !Arc::ptr_eq(&self.current[side], &self.saved[side])
            && self.current[side] != self.saved[side]
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn mark_saved(&mut self, side: usize) {
        self.saved[side] = self.current[side].clone();
    }

    pub fn transfer(&mut self, diff: &Diff, group: usize, source: usize) -> Result<bool, String> {
        if group >= diff.groups.len() {
            return Ok(false);
        }
        self.transfer_ranges(diff, diff.group_lines(group), source)
    }

    /// The display row can contain a gap on either side. An empty range at
    /// the end of that edit is its insertion point, even when rows are folded.
    pub fn transfer_line(
        &mut self,
        diff: &Diff,
        row: usize,
        source: usize,
    ) -> Result<bool, String> {
        if diff.group(row).is_none() {
            return Ok(false);
        }
        let edit = &diff.edit(row).edit;
        let ranges = [0, 1].map(|side| {
            if let Some(line) = diff.row(row).line(side) {
                line..line + 1
            } else {
                let at = if side == 0 {
                    edit.left.end
                } else {
                    edit.right.end
                };
                at..at
            }
        });
        self.transfer_ranges(diff, ranges, source)
    }

    fn transfer_ranges(
        &mut self,
        diff: &Diff,
        ranges: [Range<usize>; 2],
        source: usize,
    ) -> Result<bool, String> {
        if source >= 2 {
            return Ok(false);
        }
        let dest = 1 - source;
        let bytes = replace(
            &diff.docs[dest],
            ranges[dest].clone(),
            &diff.docs[source],
            ranges[source].clone(),
        )?;
        Ok(self.record(dest, bytes, self.encodings[dest]))
    }

    pub fn encodings(&self) -> [Encoding; 2] {
        self.encodings
    }

    pub fn convert(
        &mut self,
        diff: &Diff,
        side: usize,
        encoding: Encoding,
    ) -> Result<bool, String> {
        let bytes = encoding.encode(diff.docs[side].as_str())?;
        Ok(self.record(side, bytes, encoding))
    }

    fn record(&mut self, side: usize, bytes: Vec<u8>, after: Encoding) -> bool {
        let before = self.encodings[side];
        if before == after && self.current[side].as_ref() == bytes.as_slice() {
            return false;
        }
        self.undo.push(Patch {
            side,
            before,
            after,
            delta: Delta::new(&self.current[side], &bytes),
        });
        self.encodings[side] = after;
        self.redo.clear();
        self.current[side] = Arc::from(bytes);
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        previous.apply(&mut self.current, true);
        self.encodings[previous.side] = previous.before;
        self.redo.push(previous);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        next.apply(&mut self.current, false);
        self.encodings[next.side] = next.after;
        self.undo.push(next);
        true
    }

    pub fn swap(&mut self) {
        self.current.swap(0, 1);
        self.saved.swap(0, 1);
        self.encodings.swap(0, 1);
        for patch in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            patch.side = 1 - patch.side;
        }
    }
}

/// Splice complete decoded lines and retain the destination encoding and BOM.
/// If an unterminated EOF line becomes an interior line, supply a separator.
fn replace(
    dest: &Document,
    range: Range<usize>,
    source: &Document,
    from: Range<usize>,
) -> Result<Vec<u8>, String> {
    let before = dest.slice(0..range.start);
    let inserted = source.slice(from.clone());
    let after = dest.slice(range.end..dest.line_count());
    let separator = if from.start > 0 {
        source.ending(from.start - 1)
    } else if range.start > 0 {
        dest.ending(range.start - 1)
    } else if source.line_count() > 0 {
        source.ending(0)
    } else {
        Ending::Lf
    };
    let separator = match separator {
        Ending::Missing => Ending::Lf,
        ending => ending,
    }
    .as_str();
    let mut text = String::new();
    for part in [before, inserted, after] {
        if part.is_empty() {
            continue;
        }
        if !text.is_empty() && !text.ends_with(['\r', '\n']) {
            text.push_str(separator);
        }
        text.push_str(part);
    }
    dest.encoding().encode(&text)
}
