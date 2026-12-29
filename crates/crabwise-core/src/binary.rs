//! Exact raw-byte comparisons. Store only changed runs. Long equal regions
//! take no per-byte space in the alignment or in the virtualized viewer.
use crate::{Operation, Stage, Stop, myers};
use serde::Serialize;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    #[default]
    Auto,
    Position,
}

impl std::str::FromStr for Alignment {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "auto" => Ok(Self::Auto),
            "position" => Ok(Self::Position),
            _ => Err("expected auto or position".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Insert,
    Delete,
    Replace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: Kind,
    pub left: Range<usize>,
    pub right: Range<usize>,
    /// First cell in the aligned display, counting gaps.
    pub column: usize,
}

impl Change {
    pub fn width(&self) -> usize {
        self.left.len().max(self.right.len())
    }

    pub fn range(&self, side: usize) -> &Range<usize> {
        if side == 0 { &self.left } else { &self.right }
    }
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub alignment: Alignment,
    pub sizes: [usize; 2],
    pub columns: usize,
    pub changes: Vec<Change>,
    /// Large unmatched regions compared by position in automatic mode.
    pub positional_fallbacks: usize,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Cell {
    pub offsets: [Option<usize>; 2],
    pub change: Option<usize>,
}

impl Comparison {
    /// Resolve a visual column to physical addresses. A gap has no address.
    pub fn cell(&self, column: usize) -> Option<Cell> {
        if column >= self.columns {
            return None;
        }
        let count = self.changes.partition_point(|c| c.column <= column);
        let Some(i) = count.checked_sub(1) else {
            return Some(Cell {
                offsets: [Some(column); 2],
                change: None,
            });
        };
        let c = &self.changes[i];
        let k = column - c.column;
        let width = c.width();
        let offsets = [&c.left, &c.right].map(|r| {
            if k >= width {
                Some(r.end + (k - width))
            } else {
                (k < r.len()).then_some(r.start + k)
            }
        });
        Some(Cell {
            offsets,
            change: (k < width).then_some(i),
        })
    }

    /// The inverse of cell() for real bytes, including bytes after a gap.
    pub fn column_for(&self, side: usize, offset: usize) -> Option<usize> {
        if offset >= *self.sizes.get(side)? {
            return None;
        }
        let count = self
            .changes
            .partition_point(|c| c.range(side).start <= offset);
        let Some(i) = count.checked_sub(1) else {
            return Some(offset);
        };
        let c = &self.changes[i];
        let r = c.range(side);
        Some(if offset < r.end {
            c.column + (offset - r.start)
        } else {
            c.column + c.width() + (offset - r.end)
        })
    }

    fn push(
        &mut self,
        left: Range<usize>,
        right: Range<usize>,
        op: &Operation,
    ) -> Result<(), Stop> {
        if left.is_empty() && right.is_empty() {
            return Ok(());
        }
        let column = match self.changes.last() {
            None => left.start,
            Some(prev) => {
                let equal = left.start - prev.left.end;
                debug_assert_eq!(equal, right.start - prev.right.end);
                prev.column + prev.width() + equal
            }
        };
        let kind = if left.is_empty() {
            Kind::Insert
        } else if right.is_empty() {
            Kind::Delete
        } else {
            Kind::Replace
        };
        if self.changes.len() == self.changes.capacity() {
            let extra = self.changes.capacity().max(1);
            op.reserve(extra.saturating_mul(size_of::<Change>()))?;
            self.changes
                .try_reserve_exact(extra)
                .map_err(|_| Stop::Memory)?;
        }
        self.changes.push(Change {
            kind,
            left,
            right,
            column,
        });
        Ok(())
    }

    fn by_position(
        &mut self,
        [a, b]: [&[u8]; 2],
        [l, r]: [Range<usize>; 2],
        op: &Operation,
    ) -> Result<(), Stop> {
        let n = l.len().min(r.len());
        let mut start = None;
        for i in 0..n {
            op.checkpoint(i)?;
            if a[l.start + i] != b[r.start + i] {
                start.get_or_insert(i);
            } else if let Some(first) = start.take() {
                self.push(
                    l.start + first..l.start + i,
                    r.start + first..r.start + i,
                    op,
                )?;
            }
        }
        let first = start.unwrap_or(n);
        self.push(l.start + first..l.end, r.start + first..r.end, op)
    }

    // On repeated bytes a pure gap can slide without changing any matches.
    // Preserve the longest possible prefix, keeping separate edits distinct.
    fn prefer_prefix(&mut self, a: &[u8], b: &[u8], op: &Operation) -> Result<(), Stop> {
        for i in 0..self.changes.len() {
            op.checkpoint(i)?;
            let limit = self
                .changes
                .get(i + 1)
                .map_or(a.len(), |next| next.left.start.saturating_sub(1));
            let c = &mut self.changes[i];
            if c.kind == Kind::Replace {
                continue;
            }
            let room = limit.saturating_sub(c.left.end);
            let mut k = 0;
            while k < room && a[c.left.start + k] == b[c.right.start + k] {
                op.checkpoint(k)?;
                k += 1;
            }
            c.left = c.left.start + k..c.left.end + k;
            c.right = c.right.start + k..c.right.end + k;
            c.column += k;
        }
        Ok(())
    }

    fn gap(
        &mut self,
        data: [&[u8]; 2],
        [l, r]: [Range<usize>; 2],
        op: &Operation,
    ) -> Result<(), Stop> {
        if l.is_empty() || r.is_empty() {
            return self.push(l, r, op);
        }
        if !exact_region(l.len(), r.len()) {
            self.positional_fallbacks += 1;
            return self.by_position(data, [l, r], op);
        }
        let a = &data[0][l.clone()];
        let b = &data[1][r.clone()];
        let mut matches: Vec<(usize, usize, usize)> = Vec::new();
        let emit = |x: usize, y: usize, n: usize| {
            let (x, y) = (l.start + x, r.start + y);
            if let Some((a, b, k)) = matches.last_mut()
                && *a + *k == x
                && *b + *k == y
            {
                *k += n;
            } else {
                matches.push((x, y, n));
            }
        };
        if a.len().max(b.len()) <= 2048 {
            op.scratch((l.len() + r.len()) * 128)?;
            myers::matches(a, b, op, emit)?;
        } else {
            dense_matches(a, b, op, emit)?;
        }
        let (mut i, mut j) = (l.start, r.start);
        // A repeated byte inside a replacement can split it in two even
        // though the same number of matches fits against an adjacent run.
        // Prefer that contiguous match, without hiding any equal bytes.
        for k in 0..matches.len() {
            let (x, y, n) = matches[k];
            if data[0][i..i + n] == data[1][j..j + n] {
                i += n;
                j += n;
                continue;
            }
            if let Some((nx, ny, len)) = matches.get_mut(k + 1)
                && data[0][*nx - n..*nx] == data[1][*ny - n..*ny]
            {
                *nx -= n;
                *ny -= n;
                *len += n;
                continue;
            }
            self.push(i..x, j..y, op)?;
            (i, j) = (x + n, y + n);
        }
        self.push(i..l.end, j..r.end, op)
    }
}

// Keep the full exact trace under 8 MiB plus row padding and the symbol table.
fn exact_region(n: usize, m: usize) -> bool {
    n.max(m) <= 32768 && n * m <= 64 * 1024 * 1024
}

/// One bit per cell stores whether the LCS length increases from the previous
/// column. Each match can move the next increase to its left. A subtraction
/// propagates that choice to the next set bit, 64 columns at a time.
fn dense_matches(
    a: &[u8],
    b: &[u8],
    op: &Operation,
    mut emit: impl FnMut(usize, usize, usize),
) -> Result<(), Stop> {
    debug_assert!(!a.is_empty() && !b.is_empty() && exact_region(a.len(), b.len()));
    let stride = b.len().div_ceil(64);
    let cells = (a.len() + 1) * stride;
    op.scratch((cells + 256 * stride) * size_of::<u64>() + a.len().min(b.len()) * 96)?;
    let mut trace = vec![0u64; cells];
    let mut symbols = vec![0u64; 256 * stride];
    for (j, &byte) in b.iter().enumerate() {
        symbols[byte as usize * stride + j / 64] |= 1u64 << (j % 64);
    }
    for (i, &byte) in a.iter().enumerate() {
        op.check()?;
        let mut shift = 1u64;
        let mut borrow = false;
        for w in 0..stride {
            let prev = trace[i * stride + w];
            let candidates = prev | symbols[byte as usize * stride + w];
            let starts = (prev << 1) | shift;
            shift = prev >> 63;
            let (diff, b1) = candidates.overflowing_sub(starts);
            let (diff, b2) = diff.overflowing_sub(u64::from(borrow));
            borrow = b1 || b2;
            trace[(i + 1) * stride + w] = candidates & !diff;
        }
    }
    let (mut i, mut j) = (a.len(), b.len());
    let mut runs = Vec::new();
    while i != 0 && j != 0 {
        op.checkpoint(i + j)?;
        if a[i - 1] == b[j - 1] {
            let end = i;
            while i != 0 && j != 0 && a[i - 1] == b[j - 1] {
                i -= 1;
                j -= 1;
            }
            runs.push((i, j, end - i));
        } else if trace[i * stride + (j - 1) / 64] & (1u64 << ((j - 1) % 64)) == 0 {
            j -= 1;
        } else {
            i -= 1;
        }
    }
    for (x, y, n) in runs.into_iter().rev() {
        emit(x, y, n);
    }
    Ok(())
}

const SEED: usize = 16;
const SLOTS: usize = 4096;

// Sample one 16-byte word per 16 bytes on both sides, probe at every byte.
// Verify the whole word before using it. A collision can only lose an anchor.
// Reuse the two small tables across successive file ranges.
#[derive(Default)]
struct Anchors([Vec<usize>; 2]);

impl Anchors {
    fn find(
        &mut self,
        data: [&[u8]; 2],
        from: [usize; 2],
        end: [usize; 2],
        op: &Operation,
    ) -> Result<Option<[usize; 2]>, Stop> {
        let [la, lb] = [0, 1].map(|s| end[s] - from[s]);
        if la.min(lb) < SEED {
            return Ok(None);
        }
        if self.0[0].is_empty() {
            op.reserve(2 * SLOTS * size_of::<usize>())?;
            self.0 = std::array::from_fn(|_| vec![usize::MAX; SLOTS]);
        }
        for d in 0..=la.max(lb) - SEED {
            op.checkpoint(d)?;
            let pos = from.map(|p| p + d);
            for s in 0..2 {
                let t = 1 - s;
                let here = pos[s];
                if here + SEED > end[s] {
                    continue;
                }
                let word = &data[s][here..here + SEED];
                let key = u64::from_le_bytes(word[..8].try_into().unwrap());
                let slot =
                    (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - SLOTS.ilog2())) as usize;
                if d.is_multiple_of(SEED) {
                    self.0[s][slot] = here;
                }
                let other = self.0[t][slot];
                if other >= from[t]
                    && other <= pos[t]
                    && other <= end[t] - SEED
                    && word == &data[t][other..other + SEED]
                {
                    let mut at = pos;
                    at[t] = other;
                    while at[0] > from[0]
                        && at[1] > from[1]
                        && data[0][at[0] - 1] == data[1][at[1] - 1]
                    {
                        op.checkpoint(at[0])?;
                        at[0] -= 1;
                        at[1] -= 1;
                    }
                    return Ok(Some(at));
                }
            }
        }
        Ok(None)
    }
}

fn common(a: &[u8], b: &[u8], reverse: bool, op: &Operation) -> Result<usize, Stop> {
    let n = a.len().min(b.len());
    let mut matched = 0;
    while matched < n {
        op.check()?;
        let size = (n - matched).min(65536);
        let block = |len: usize| {
            let i = if reverse {
                len - matched - size
            } else {
                matched
            };
            i..i + size
        };
        let (x, y) = (&a[block(a.len())], &b[block(b.len())]);
        if x != y {
            let pairs = x.iter().zip(y);
            matched += if reverse {
                pairs.rev().take_while(|(a, b)| a == b).count()
            } else {
                pairs.take_while(|(a, b)| a == b).count()
            };
            break;
        }
        matched += size;
    }
    Ok(matched)
}

pub fn compare(
    a: &[u8],
    b: &[u8],
    alignment: Alignment,
    op: &Operation,
) -> Result<Comparison, Stop> {
    op.stage(Stage::Binary)?;
    let sizes = [a.len(), b.len()];
    let data = [a, b];
    let mut result = Comparison {
        alignment,
        sizes,
        columns: 0,
        changes: Vec::new(),
        positional_fallbacks: 0,
    };
    if alignment == Alignment::Position {
        result.by_position(data, [0..a.len(), 0..b.len()], op)?;
    } else {
        let prefix = common(a, b, false, op)?;
        let suffix = common(&a[prefix..], &b[prefix..], true, op)?;
        let end = sizes.map(|n| n - suffix);
        let mut from = [prefix; 2];
        let mut anchors = Anchors::default();
        loop {
            let gap = [0, 1].map(|s| from[s]..end[s]);
            if gap[0].is_empty() || gap[1].is_empty() || exact_region(gap[0].len(), gap[1].len()) {
                result.gap(data, gap, op)?;
                break;
            }
            let Some(at) = anchors.find(data, from, end, op)? else {
                result.gap(data, gap, op)?;
                break;
            };
            result.gap(data, [from[0]..at[0], from[1]..at[1]], op)?;
            let equal = common(&a[at[0]..end[0]], &b[at[1]..end[1]], false, op)?;
            from = at.map(|p| p + equal);
        }
        result.prefer_prefix(a, b, op)?;
    }
    result.columns = result
        .changes
        .last()
        .map_or(a.len(), |c| c.column + c.width() + (a.len() - c.left.end));
    op.check()?;
    Ok(result)
}
