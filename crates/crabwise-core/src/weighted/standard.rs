use super::{Block, Engine, ResultOf, same};
use std::cmp::Reverse;

const MIN_WEIGHT: u64 = 500;
const GOOD_ENOUGH: u64 = 5000;
const MAX_CANDIDATES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sequence {
    x: usize,
    y: usize,
    len: usize,
    weight: u64,
}

impl Sequence {
    fn block(self) -> Block {
        Block {
            x: self.x,
            y: self.y,
            end_x: self.x + self.len,
            end_y: self.y + self.len,
        }
    }
    fn priority(&self) -> (Reverse<u64>, usize, usize) {
        (Reverse(self.weight), self.y, self.x)
    }
    /// Clip a lower priority diagonal to the part compatible on both axes.
    fn trim(&mut self, chosen: Self) {
        let a = chosen.block();
        let b = self.block();
        if (b.end_x <= a.x && b.end_y <= a.y) || (b.x >= a.end_x && b.y >= a.end_y) {
            return;
        }
        if b.x < a.x && b.y < a.y && b.end_x < a.end_x && b.end_y < a.end_y {
            self.len = (a.x - b.x).min(a.y - b.y);
        } else if b.x > a.x && b.y > a.y && b.end_x > a.end_x && b.end_y > a.end_y {
            let skip = a.end_x.saturating_sub(b.x).max(a.end_y.saturating_sub(b.y));
            self.x += skip;
            self.y += skip;
            self.len -= skip;
        } else {
            self.len = 0;
        }
    }
}

impl Engine<'_> {
    pub(super) fn standard(&mut self, mut b: Block) -> ResultOf<()> {
        let skew = self.options.skew_tolerance;
        while !b.empty_side() {
            let w = b.until(
                b.end_x.min(b.x.saturating_add(skew)),
                b.end_y.min(b.y.saturating_add(skew)),
            );
            self.trace.windows += 1;
            self.record("window", w, None);
            let mut candidates = self.search(w)?;
            let early = if candidates.last().is_some_and(|s| s.weight >= GOOD_ENOUGH) {
                let mut run = candidates.pop().unwrap();
                self.before_long_run(&mut candidates, run)?;
                // Once selected, the diagonal can extend past the search window.
                while run.x + run.len < b.end_x
                    && run.y + run.len < b.end_y
                    && same(&self.left[run.x + run.len], &self.right[run.y + run.len])
                {
                    self.charge(1)?;
                    run.weight += u64::from(self.left[run.x + run.len].weight);
                    run.len += 1;
                }
                Some(run)
            } else {
                None
            };
            let mut anchors = self.select(candidates)?;
            anchors.extend(early);
            if anchors.is_empty() {
                self.dp(w, true)?;
            } else {
                for s in anchors {
                    let (x, y) = self.cursor();
                    self.dp(
                        Block {
                            x,
                            y,
                            end_x: s.x,
                            end_y: s.y,
                        },
                        false,
                    )?;
                    self.record("sequence", s.block(), Some(s.weight));
                    self.emit(s.len, s.len);
                }
            }
            let (x, y) = self.cursor();
            if x == b.x && y == b.y {
                return Err("standard alignment stalled".into());
            }
            b.x = x;
            b.y = y;
        }
        self.remainder(b);
        Ok(())
    }

    fn search(&mut self, w: Block) -> ResultOf<Vec<Sequence>> {
        self.op.stage(super::Stage::Anchors)?;
        let mut candidates = Vec::new();
        // Grow a square from its upper-left corner. Visit the new column
        // bottom to top, then the new row right to left, without revisiting
        // the tip. Only a diagonal's first equal pair may start a run.
        for d in 0..w.width().max(w.height()) {
            let column = if d < w.height() {
                w.width().min(d + 1)
            } else {
                0
            };
            let row = if d < w.width() { w.height().min(d) } else { 0 };
            self.charge(column + row)?;
            let cells = (0..column)
                .rev()
                .map(|i| (w.x + i, w.y + d))
                .chain((0..row).rev().map(|j| (w.x + d, w.y + j)));
            for (index, (x, y)) in cells.enumerate() {
                self.op.checkpoint(index)?;
                if !same(&self.left[x], &self.right[y])
                    || (x > w.x && y > w.y && same(&self.left[x - 1], &self.right[y - 1]))
                {
                    continue;
                }
                let mut s = Sequence {
                    x,
                    y,
                    len: 0,
                    weight: 0,
                };
                let max_len = (w.end_x - x).min(w.end_y - y);
                while s.len < max_len && same(&self.left[x + s.len], &self.right[y + s.len]) {
                    s.weight += u64::from(self.left[x + s.len].weight);
                    s.len += 1;
                    if s.weight >= GOOD_ENOUGH {
                        break;
                    }
                }
                self.charge(s.len)?;
                if s.weight > MIN_WEIGHT {
                    if candidates.len() >= MAX_CANDIDATES {
                        return Err("standard candidate limit exceeded".into());
                    }
                    self.op
                        .scratch((candidates.len() + 1) * size_of::<Sequence>())?;
                    candidates.push(s);
                    self.trace.candidates += 1;
                }
                if s.weight >= GOOD_ENOUGH {
                    self.trace.early_stops += 1;
                    return Ok(candidates);
                }
            }
        }
        Ok(candidates)
    }

    // The early-stop handler solves a closed prefix ending at (x-1,y-1).
    // Its last row stays available to DP even for a run touching the boundary.
    fn before_long_run(&mut self, candidates: &mut Vec<Sequence>, run: Sequence) -> ResultOf<()> {
        for (index, s) in candidates.iter_mut().enumerate() {
            self.op.checkpoint(index)?;
            let available = run
                .x
                .saturating_sub(s.x)
                .min(run.y.saturating_sub(s.y))
                .saturating_sub(1);
            if s.len > available {
                self.trace.trimmed += 1;
                s.len = available;
                self.charge(s.len)?;
                s.weight = self.left[s.x..s.x + s.len]
                    .iter()
                    .map(|l| u64::from(l.weight))
                    .sum();
            }
        }
        candidates.retain(|s| s.weight >= MIN_WEIGHT);
        Ok(())
    }

    fn select(&mut self, mut candidates: Vec<Sequence>) -> ResultOf<Vec<Sequence>> {
        // A clipped sequence may move behind a competitor. Reorder only
        // the live suffix, with destination then source breaking weight ties.
        candidates.sort_unstable_by_key(Sequence::priority);
        let mut i = 0;
        while i < candidates.len() {
            let winner = candidates[i];
            i += 1;
            self.charge(candidates.len() - i)?;
            let mut changed = false;
            let mut keep = i;
            for k in i..candidates.len() {
                self.op.checkpoint(k)?;
                let mut other = candidates[k];
                other.trim(winner);
                if other.len == 0 {
                    continue;
                }
                if other.len != candidates[k].len {
                    self.trace.trimmed += 1;
                    self.charge(other.len)?;
                    other.weight = self.left[other.x..other.x + other.len]
                        .iter()
                        .map(|l| u64::from(l.weight))
                        .sum();
                    if other.weight < MIN_WEIGHT {
                        continue;
                    }
                    changed = true;
                }
                candidates[keep] = other;
                keep += 1;
            }
            candidates.truncate(keep);
            if changed {
                candidates[i..].sort_unstable_by_key(Sequence::priority);
            }
        }
        candidates.sort_unstable_by_key(|s| (s.y, s.x));
        Ok(candidates)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AlignmentOptions, Diagnostics, Document, Options, Pairing, Rules};

    #[test]
    fn a09_creation_trim_and_early_stop_have_distinct_thresholds() {
        let doc = Document::decode("a\n".repeat(12).into_bytes()).unwrap();
        let rules = Rules::new(Options::default()).unwrap();
        let mut lines = rules.prepare(&doc).lines;
        let block = Block {
            x: 0,
            y: 0,
            end_x: 1,
            end_y: 1,
        };
        for weight in [499, 500, 501, 5000] {
            lines[0].weight = weight;
            let mut engine = Engine {
                op: &crate::Operation::default(),
                left: &lines,
                right: &lines,
                options: AlignmentOptions::default(),
                pairing: Pairing::ByPosition,
                similarity: true,
                trace: Diagnostics::default(),
                edits: vec![],
            };
            let candidates = engine.search(block).unwrap();
            assert_eq!(candidates.len(), usize::from(weight > 500));
            assert_eq!(engine.trace.early_stops, usize::from(weight >= 5000));
            let winner = Sequence {
                x: 1,
                y: 2,
                len: 8,
                weight: 10000,
            };
            let overlap = Sequence {
                x: 0,
                y: 0,
                len: 5,
                weight: weight as u64 + 280,
            };
            let selected = engine.select(vec![overlap, winner]).unwrap();
            assert_eq!(selected.len(), 1 + usize::from(weight >= 500));
            if weight >= 500 {
                assert_eq!(selected[0].len, 1);
                assert_eq!(selected[0].weight, u64::from(weight));
            }
        }
    }
}
