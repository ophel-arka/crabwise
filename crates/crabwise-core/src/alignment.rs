use crate::{Document, Operation, Stage, Stop, myers};
use serde::Serialize;
use std::{collections::HashMap, hash::Hash, ops::Range};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pairing {
    /// Pair lines by position within each unmatched run, then emit the excess.
    ByPosition,
    /// Keep removals and additions separate even when their lengths agree.
    Separate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EditKind {
    Equal,
    Delete,
    Insert,
    Replace,
}

/// Half-open ranges covering both documents in order, including unchanged text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Edit {
    pub kind: EditKind,
    pub left: Range<usize>,
    pub right: Range<usize>,
}

/// Exact decoded lines. File encoding and BOM are separate metadata.
pub fn diff(left: &Document, right: &Document, pairing: Pairing) -> Vec<Edit> {
    diff_in(left, right, pairing, &Operation::default()).expect("unlimited diff")
}

pub fn diff_in(
    left: &Document,
    right: &Document,
    pairing: Pairing,
    op: &Operation,
) -> Result<Vec<Edit>, Stop> {
    align(left.lines(), right.lines(), pairing, op)
}

fn common<T: Eq>(pairs: impl Iterator<Item = (T, T)>, op: &Operation) -> Result<usize, Stop> {
    let mut count = 0;
    for (a, b) in pairs {
        op.checkpoint(count)?;
        if a != b {
            break;
        }
        count += 1;
    }
    Ok(count)
}

pub(crate) fn align<T: Eq + Hash>(
    left: impl DoubleEndedIterator<Item = T> + ExactSizeIterator + Clone,
    right: impl DoubleEndedIterator<Item = T> + ExactSizeIterator + Clone,
    pairing: Pairing,
    op: &Operation,
) -> Result<Vec<Edit>, Stop> {
    op.stage(Stage::Myers)?;
    let prefix = common(left.clone().zip(right.clone()), op)?;
    let suffix = common(
        left.clone()
            .skip(prefix)
            .rev()
            .zip(right.clone().skip(prefix).rev()),
        op,
    )?;
    let end_left = left.len() - suffix;
    let end_right = right.len() - suffix;

    let mut script = Script {
        edits: Vec::new(),
        pairing,
    };
    script.equal(0, 0, prefix);
    if prefix < end_left && prefix < end_right {
        // Interning table, IDs, two frontiers and the explicit task stack.
        op.scratch(
            (end_left - prefix)
                .saturating_add(end_right - prefix)
                .saturating_mul(128),
        )?;
        let (a, b, shared) = line_ids(
            left.skip(prefix).take(end_left - prefix),
            right.skip(prefix).take(end_right - prefix),
            op,
        )?;
        if shared {
            myers::matches(&a, &b, op, |x, y, len| {
                script.equal(prefix + x, prefix + y, len)
            })?;
        }
    }
    // A zero-length suffix still flushes the last unmatched run.
    script.equal(end_left, end_right, suffix);
    op.check()?;
    Ok(script.edits)
}

fn line_ids<T: Eq + Hash>(
    left: impl Iterator<Item = T>,
    right: impl Iterator<Item = T>,
    op: &Operation,
) -> Result<(Vec<usize>, Vec<usize>, bool), Stop> {
    // HashMap checks the full slice on collision. The numeric IDs never depend
    // on hash order, and the map can be dropped before allocating frontiers.
    fn intern<T: Eq + Hash>(table: &mut HashMap<T, usize>, line: T) -> usize {
        let next = table.len();
        *table.entry(line).or_insert(next)
    }
    let mut table = HashMap::new();
    let mut a = Vec::with_capacity(left.size_hint().0);
    for line in left {
        op.checkpoint(a.len())?;
        a.push(intern(&mut table, line));
    }
    let left_ids = table.len();
    let mut b = Vec::with_capacity(right.size_hint().0);
    let mut shared = false;
    for line in right {
        op.checkpoint(b.len())?;
        let id = intern(&mut table, line);
        shared |= id < left_ids;
        b.push(id);
    }
    Ok((a, b, shared))
}

struct Script {
    edits: Vec<Edit>,
    pairing: Pairing,
}

impl Script {
    fn equal(&mut self, x: usize, y: usize, len: usize) {
        let (mut i, mut j) = self
            .edits
            .last()
            .map_or((0, 0), |e| (e.left.end, e.right.end));
        if i < x && j < y && self.pairing == Pairing::ByPosition {
            let pairs = (x - i).min(y - j);
            self.edits.push(Edit {
                kind: EditKind::Replace,
                left: i..i + pairs,
                right: j..j + pairs,
            });
            i += pairs;
            j += pairs;
        }
        if i < x {
            self.edits.push(Edit {
                kind: EditKind::Delete,
                left: i..x,
                right: j..j,
            });
        }
        if j < y {
            self.edits.push(Edit {
                kind: EditKind::Insert,
                left: x..x,
                right: j..y,
            });
        }
        if len == 0 {
            return;
        }
        if let Some(last) = self.edits.last_mut()
            && last.kind == EditKind::Equal
        {
            last.left.end += len;
            last.right.end += len;
        } else {
            self.edits.push(Edit {
                kind: EditKind::Equal,
                left: x..x + len,
                right: y..y + len,
            });
        }
    }
}
