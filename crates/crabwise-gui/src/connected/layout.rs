//! Shared geometry for two or three compact sources. Coordinates count visual
//! rows. Equal runs use no index entries, regardless of document length.
use Axis::*;
use std::ops::Range;

#[derive(Default)]
struct Gaps {
    // (first real row after the gap, its aligned position).
    ends: Vec<(usize, usize)>,
}

impl Gaps {
    fn omit(&mut self, real: usize, end: usize) {
        if let Some(last) = self.ends.last_mut()
            && last.0 == real
        {
            last.1 = end;
        } else {
            self.ends.push((real, end));
        }
    }

    fn aligned(&self, real: usize) -> usize {
        let i = self.ends.partition_point(|&(p, _)| p <= real);
        if i == 0 {
            real
        } else {
            let (at, after) = self.ends[i - 1];
            after + (real - at)
        }
    }

    fn compact(&self, aligned: usize) -> usize {
        let i = self.ends.partition_point(|&(_, end)| end <= aligned);
        let at = if i == 0 {
            aligned
        } else {
            let (p, end) = self.ends[i - 1];
            p + (aligned - end)
        };
        self.ends.get(i).map_or(at, |&(p, _)| p.min(at))
    }
}

#[derive(Clone, Copy)]
enum Axis {
    Pane(usize),
    Track,
}

#[derive(Clone, Copy)]
struct Position<const N: usize> {
    rows: [usize; N],
    track: usize,
}

impl<const N: usize> std::ops::Index<Axis> for Position<N> {
    type Output = usize;

    fn index(&self, axis: Axis) -> &usize {
        match axis {
            Pane(side) => &self.rows[side],
            Track => &self.track,
        }
    }
}

struct Stretch<const N: usize> {
    start: Position<N>,
    end: Position<N>,
}

pub(crate) struct Layout<const N: usize> {
    gaps: [Gaps; N],
    stretches: Vec<Stretch<N>>,
    end: Position<N>,
    aligned_rows: usize,
}

impl<const N: usize> Default for Layout<N> {
    fn default() -> Self {
        Self {
            gaps: std::array::from_fn(|_| Gaps::default()),
            stretches: Vec::new(),
            end: Position {
                rows: [0; N],
                track: 0,
            },
            aligned_rows: 0,
        }
    }
}

impl<const N: usize> Layout<N> {
    /// Interpolate between matching boundaries. A segment is one unchanged
    /// line or a complete change, even if its rows wrap on different sides.
    pub fn segment(&mut self, rows: impl IntoIterator<Item = [usize; N]>) {
        let start = self.end;
        for heights in rows {
            let max = heights.iter().copied().max().unwrap_or(0);
            self.aligned_rows += max;
            for (s, n) in heights.into_iter().enumerate() {
                self.end.rows[s] += n;
                if n < max {
                    self.gaps[s].omit(self.end.rows[s], self.aligned_rows);
                }
            }
        }
        let length = |s: usize| self.end.rows[s] - start.rows[s];
        let longest = (0..N).map(length).max().unwrap_or(0);
        self.end.track += longest;
        if (0..N).any(|s| length(s) < longest) {
            self.stretches.push(Stretch {
                start,
                end: self.end,
            });
        }
    }

    pub fn aligned_count(&self) -> usize {
        self.aligned_rows
    }

    pub fn count(&self) -> usize {
        self.end.track
    }
    pub fn height(&self, side: usize) -> usize {
        self.end.rows[side]
    }

    fn next_stretch(&self, axis: Axis, pos: f64) -> Option<&Stretch<N>> {
        let i = self
            .stretches
            .partition_point(|r| r.end[axis] as f64 <= pos);
        self.stretches.get(i)
    }

    fn map(&self, from: Axis, to: Axis, pos: f64) -> f64 {
        let pos = pos.clamp(0., self.end[from] as f64);
        if let Some(r) = self.next_stretch(from, pos) {
            let delta = pos - r.start[from] as f64;
            if delta < 0. {
                return r.start[to] as f64 + delta;
            }
            return r.start[to] as f64
                + delta * (r.end[to] - r.start[to]) as f64 / (r.end[from] - r.start[from]) as f64;
        }
        self.end[to] as f64 - (self.end[from] as f64 - pos)
    }

    /// The correspondence point is the viewport center. A missing side
    /// stays still while the other scrolls through an insertion/deletion.
    pub fn tops(&self, top: f64, visible: f64) -> [f64; N] {
        let half = visible / 2.;
        std::array::from_fn(|s| {
            (self.map(Track, Pane(s), top + half) - half)
                .clamp(0., (self.end.rows[s] as f64 - visible).max(0.))
        })
    }

    pub fn compact(&self, side: usize, aligned: usize) -> usize {
        self.gaps[side].compact(aligned)
    }

    pub fn aligned(&self, side: usize, real: usize) -> usize {
        self.gaps[side].aligned(real)
    }

    pub fn target(&self, side: usize, aligned: usize) -> usize {
        let y = self.compact(side, aligned) as f64 + 0.5;
        (self.map(Pane(side), Track, y).floor() as usize).min(self.count().saturating_sub(1))
    }

    pub fn top_for(&self, side: usize, y: f64, visible: f64) -> f64 {
        let half = visible / 2.;
        (self.map(Pane(side), Track, y + half) - half)
            .clamp(0., (self.count() as f64 - visible).max(0.))
    }

    /// Resolve a virtual row using a fastest pane. Even a very long
    /// one-sided insertion can be traversed a page at a time this way.
    pub fn at(&self, track: usize) -> (usize, usize) {
        let pos = track.min(self.count().saturating_sub(1));
        let s = self
            .next_stretch(Track, pos as f64)
            .filter(|r| pos >= r.start.track)
            .and_then(|r| {
                (0..N).find(|&s| r.end.rows[s] - r.start.rows[s] == r.end.track - r.start.track)
            })
            .unwrap_or(0);
        let real = self.map(Track, Pane(s), pos as f64 + 0.5) as usize;
        (s, self.aligned(s, real))
    }

    /// At a group boundary the missing side maps to the end of its gap.
    /// A side containing text gives us the exact boundary, even for an insertion.
    pub fn boundary(&self, at: usize) -> usize {
        (0..N)
            .map(|s| self.map(Pane(s), Track, self.compact(s, at) as f64) as usize)
            .min()
            .unwrap_or(0)
    }

    pub fn mark(&self, aligned: Range<usize>) -> Range<usize> {
        // A single overview bin may span multiple changes of different sizes.
        self.boundary(aligned.start)..self.boundary(aligned.end)
    }
}
