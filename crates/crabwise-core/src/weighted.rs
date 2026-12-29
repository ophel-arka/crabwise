//! Weighted text alignment. All block coordinates are absolute and half open.
mod dp;
mod patience;
mod standard;

use crate::{ComparisonError, Edit, EditKind, Operation, Pairing, PreparedLine, Stage};
use serde::Serialize;
use std::ops::Range;

pub use dp::line_score;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    #[default]
    Standard,
    Myers,
    Patience,
    Position,
}

impl Algorithm {
    /// Stable names shared by the terminal, desktop launcher and parity tools.
    pub const NAMED: [(&'static str, Self); 4] = [
        ("standard", Self::Standard),
        ("myers", Self::Myers),
        ("patience", Self::Patience),
        ("position", Self::Position),
    ];
}

impl std::str::FromStr for Algorithm {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Self::NAMED
            .into_iter()
            .find_map(|(key, value)| (name == key).then_some(value))
            .ok_or_else(|| format!("unknown algorithm {name}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlignmentOptions {
    pub algorithm: Algorithm,
    /// None selects the algorithm default. Separate pairing disables similarity.
    pub similarity: Option<bool>,
    pub skew_tolerance: usize,
    pub max_work: u64,
    pub diagnostics: bool,
}

impl Default for AlignmentOptions {
    fn default() -> Self {
        Self {
            algorithm: Algorithm::Standard,
            similarity: None,
            skew_tolerance: 2000,
            max_work: 100_000_000,
            diagnostics: false,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Settings {
    pub similarity: bool,
    pub skew_tolerance: Option<usize>,
    pub max_work: Option<u64>,
}

impl AlignmentOptions {
    pub(crate) fn resolve(self, pairing: Pairing) -> Result<Settings, String> {
        let weighted = matches!(self.algorithm, Algorithm::Standard | Algorithm::Patience);
        if !weighted && self.similarity.is_some() {
            return Err("similarity requires standard or patience".into());
        }
        if self.similarity == Some(true) && pairing == Pairing::Separate {
            return Err("similarity is incompatible with --never-align-diffs".into());
        }
        if self.skew_tolerance == 0 || self.max_work == 0 {
            return Err("skew tolerance and work limit must be positive".into());
        }
        Ok(Settings {
            similarity: weighted && pairing != Pairing::Separate && self.similarity.unwrap_or(true),
            skew_tolerance: weighted.then_some(self.skew_tolerance),
            max_work: weighted.then_some(self.max_work),
        })
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Diagnostics {
    pub work: u64,
    pub dp_cells: u64,
    pub windows: usize,
    pub candidates: usize,
    pub trimmed: usize,
    pub early_stops: usize,
    pub patience_anchors: usize,
    pub standard_fallbacks: usize,
    pub steps: Vec<Decision>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub kind: &'static str,
    pub left: Range<usize>,
    pub right: Range<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<u64>,
}

type ResultOf<T> = Result<T, ComparisonError>;

#[derive(Debug, Clone, Copy)]
struct Block {
    x: usize,
    y: usize,
    end_x: usize,
    end_y: usize,
}

impl Block {
    fn width(self) -> usize {
        self.end_x - self.x
    }
    fn height(self) -> usize {
        self.end_y - self.y
    }
    fn empty_side(self) -> bool {
        self.x == self.end_x || self.y == self.end_y
    }
    fn until(self, end_x: usize, end_y: usize) -> Self {
        Self {
            end_x,
            end_y,
            ..self
        }
    }
    fn advance(&mut self, n: usize) {
        self.x += n;
        self.y += n;
    }
}

struct Engine<'a> {
    op: &'a Operation,
    left: &'a [PreparedLine<'a>],
    right: &'a [PreparedLine<'a>],
    pairing: Pairing,
    options: AlignmentOptions,
    similarity: bool,
    trace: Diagnostics,
    edits: Vec<Edit>,
}

pub(crate) fn run(
    left: &[PreparedLine],
    right: &[PreparedLine],
    pairing: Pairing,
    options: AlignmentOptions,
    similarity: bool,
    ignore_orphans: bool,
    op: &Operation,
) -> ResultOf<(Vec<Edit>, Diagnostics)> {
    op.check()?;
    op.scratch((left.len() + right.len()).saturating_mul(size_of::<Edit>()))?;
    let mut engine = Engine {
        op,
        left,
        right,
        pairing,
        options,
        similarity,
        trace: Diagnostics::default(),
        edits: Vec::new(),
    };
    let mut block = Block {
        x: 0,
        y: 0,
        end_x: left.len(),
        end_y: right.len(),
    };
    if options.algorithm == Algorithm::Position {
        engine.position(block)?;
    } else {
        // Emit the shared prefix. An ignored run can be aligned separately
        // before the next pair of matching significant lines.
        let (mut x, mut y) = (0, 0);
        while x < left.len() && y < right.len() {
            let (a, b) = (&left[x], &right[y]);
            engine.charge(1)?;
            match (a.significant, b.significant) {
                (true, true) if same(a, b) => {
                    if x != block.x || y != block.y {
                        engine.solve(block.until(x, y))?;
                    }
                    engine.emit(1, 1);
                    x += 1;
                    y += 1;
                    block.x = x;
                    block.y = y;
                }
                (false, false) => {
                    if x == block.x && y == block.y && same(a, b) {
                        engine.emit(1, 1);
                        block.advance(1);
                    }
                    x += 1;
                    y += 1;
                }
                (false, true) if ignore_orphans => x += 1,
                (true, false) if ignore_orphans => y += 1,
                _ => break,
            }
        }
        engine.solve(block)?;
    }
    debug_assert_eq!(engine.cursor(), (left.len(), right.len()));
    op.check()?;
    Ok((engine.edits, engine.trace))
}

fn same(a: &PreparedLine, b: &PreparedLine) -> bool {
    a.crc == b.crc && a.key == b.key
}

impl Engine<'_> {
    fn solve(&mut self, b: Block) -> ResultOf<()> {
        match self.options.algorithm {
            Algorithm::Standard => self.standard(b),
            Algorithm::Patience => self.patience(b),
            _ => unreachable!(),
        }
    }

    fn charge(&mut self, n: usize) -> ResultOf<()> {
        self.op.check()?;
        self.trace.work = self.trace.work.saturating_add(n as u64);
        if self.trace.work > self.options.max_work {
            return Err(ComparisonError::AlignmentWorkLimit(self.options.max_work));
        }
        Ok(())
    }

    fn record(&mut self, kind: &'static str, b: Block, weight: Option<u64>) {
        if !self.options.diagnostics {
            return;
        }
        if self.trace.steps.len() >= 4096 {
            self.trace.truncated = true;
            return;
        }
        self.trace.steps.push(Decision {
            kind,
            left: b.x..b.end_x,
            right: b.y..b.end_y,
            weight,
        });
    }

    fn cursor(&self) -> (usize, usize) {
        self.edits
            .last()
            .map_or((0, 0), |e| (e.left.end, e.right.end))
    }

    // The classification pass distinguishes exact, equivalent and changed
    // pairs. Here a diagonal only means that the rows are paired.
    fn emit(&mut self, dx: usize, dy: usize) {
        let kind = match (dx, dy) {
            (0, 0) => return,
            (0, _) => EditKind::Insert,
            (_, 0) => EditKind::Delete,
            _ => {
                debug_assert_eq!(dx, dy);
                EditKind::Replace
            }
        };
        let (x, y) = self.cursor();
        if let Some(last) = self.edits.last_mut()
            && last.kind == kind
        {
            last.left.end += dx;
            last.right.end += dy;
        } else {
            self.edits.push(Edit {
                kind,
                left: x..x + dx,
                right: y..y + dy,
            });
        }
    }

    fn remainder(&mut self, b: Block) {
        debug_assert_eq!(self.cursor(), (b.x, b.y));
        self.emit(b.width(), 0);
        self.emit(0, b.height());
    }

    fn position(&mut self, mut b: Block) -> ResultOf<()> {
        self.record("position", b, None);
        let pairs = b.width().min(b.height());
        if self.pairing == Pairing::ByPosition {
            self.emit(pairs, pairs);
        } else {
            for k in 0..pairs {
                self.op.checkpoint(k)?;
                if same(&self.left[b.x + k], &self.right[b.y + k]) {
                    self.emit(1, 1);
                } else {
                    self.emit(1, 0);
                    self.emit(0, 1);
                }
            }
        }
        b.advance(pairs);
        self.remainder(b);
        Ok(())
    }
}
