use super::{Block, Engine, Pairing, PreparedLine, ResultOf, same};

const GAP: i64 = -20;
const MAX_CELLS: usize = 5001 * 5001;

/// Byte histograms are local to the current matrix. Keep one dense row and
/// only the nonzero counts on the other axis.
struct Histogram {
    counts: [usize; 256],
    len: usize,
}

impl Histogram {
    fn new(line: &PreparedLine) -> Self {
        let mut hist = Self {
            counts: [0; 256],
            len: 0,
        };
        for span in &line.spans {
            if span.significant || !line.significant {
                let bytes = &line.text.as_bytes()[span.range.clone()];
                hist.len += bytes.len();
                for &byte in bytes {
                    hist.counts[byte as usize] += 1;
                }
            }
        }
        hist
    }

    fn score(&self, other: &Sparse) -> i64 {
        let a = self.len as i64;
        let b = other.len as i64;
        if a == 0 || b == 0 {
            return (-4 * (a + b) - 1).clamp(-40, -11);
        }
        let common: i64 = other
            .items
            .iter()
            .map(|&(i, n)| self.counts[i as usize].min(n) as i64)
            .sum();
        let x = 3 * common - a - b;
        if x > 0 {
            25 * x / a.min(b)
        } else {
            (4 * x - 1).max(-40)
        }
    }
}

struct Sparse {
    items: Vec<(u8, usize)>,
    len: usize,
}

impl Sparse {
    fn new(line: &PreparedLine) -> Self {
        let hist = Histogram::new(line);
        Self {
            len: hist.len,
            items: hist
                .counts
                .into_iter()
                .enumerate()
                .filter_map(|(i, n)| (n != 0).then_some((i as u8, n)))
                .collect(),
        }
    }
}

fn score(
    a: &PreparedLine,
    b: &PreparedLine,
    pairing: Pairing,
    similarity: Option<(&Histogram, &Sparse)>,
) -> i64 {
    if same(a, b) {
        if a.text.is_empty() || b.text.is_empty() {
            return -10;
        }
        return 2 * (i64::from(a.weight) + i64::from(b.weight))
            - i64::from(a.text.len() != b.text.len());
    }
    if pairing == Pairing::Separate {
        return -5000;
    }
    similarity.map_or(-18, |(x, y)| x.score(y))
}

/// Evaluate a single pair using the same rule as the exact dynamic program.
pub fn line_score(a: &PreparedLine, b: &PreparedLine, similarity: bool, pairing: Pairing) -> i64 {
    if similarity && pairing != Pairing::Separate && !same(a, b) {
        score(a, b, pairing, Some((&Histogram::new(a), &Sparse::new(b))))
    } else {
        score(a, b, pairing, None)
    }
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum Direction {
    Pair,
    Left,
    Right,
}

impl Engine<'_> {
    /// Backward DP. In partial mode the unused border belongs to the next window.
    pub(super) fn dp(&mut self, mut b: Block, partial: bool) -> ResultOf<()> {
        debug_assert_eq!(self.cursor(), (b.x, b.y));
        if b.empty_side() {
            self.remainder(b);
            return Ok(());
        }
        let (n, m) = (b.width(), b.height());
        let cells = n
            .checked_mul(m)
            .filter(|&v| v <= MAX_CELLS)
            .ok_or_else(|| format!("DP matrix exceeds {MAX_CELLS} cells ({n} x {m})"))?;
        self.charge(cells)?;
        self.op.stage(super::Stage::Matrix)?;
        let mut bytes = cells + (m + 1) * size_of::<i64>();
        if self.similarity {
            for (index, line) in self.right[b.y..b.end_y].iter().enumerate() {
                self.op.checkpoint(index)?;
                bytes = bytes.saturating_add(
                    size_of::<Sparse>() + line.text.len().min(256) * size_of::<(u8, usize)>(),
                );
            }
        }
        self.op.scratch(bytes)?;
        self.trace.dp_cells += cells as u64;
        self.record(if partial { "partial_dp" } else { "dp" }, b, None);
        let mut dirs = Vec::new();
        dirs.try_reserve_exact(cells)
            .map_err(|_| "cannot allocate DP directions")?;
        dirs.resize(cells, Direction::Pair);
        let mut row: Vec<_> = (0..=m).rev().map(|k| GAP * k as i64).collect();
        let right = if self.similarity {
            let mut rows = Vec::with_capacity(m);
            for line in &self.right[b.y..b.end_y] {
                self.op.checkpoint(rows.len())?;
                rows.push(Sparse::new(line));
            }
            Some(rows)
        } else {
            None
        };
        for i in (0..n).rev() {
            self.op.check()?;
            let a = &self.left[b.x + i];
            let hist = self.similarity.then(|| Histogram::new(a));
            let mut diagonal = row[m];
            row[m] += GAP;
            for j in (0..m).rev() {
                if j.is_multiple_of(4096) {
                    self.op.check()?;
                }
                let histograms = hist.as_ref().zip(right.as_ref().map(|all| &all[j]));
                let mut best = diagonal + score(a, &self.right[b.y + j], self.pairing, histograms);
                let mut dir = Direction::Pair;
                // Strict improvements preserve pair, left, right tie order.
                if best < row[j] + GAP {
                    best = row[j] + GAP;
                    dir = Direction::Left;
                }
                if best < row[j + 1] + GAP {
                    best = row[j + 1] + GAP;
                    dir = Direction::Right;
                }
                diagonal = row[j];
                row[j] = best;
                dirs[i * m + j] = dir;
            }
        }
        let (x, y) = (b.x, b.y);
        while !b.empty_side() {
            let (dx, dy) = match dirs[(b.x - x) * m + b.y - y] {
                Direction::Pair => (1, 1),
                Direction::Left => (1, 0),
                Direction::Right => (0, 1),
            };
            self.emit(dx, dy);
            b.x += dx;
            b.y += dy;
        }
        if !partial {
            self.remainder(b);
        }
        Ok(())
    }
}
