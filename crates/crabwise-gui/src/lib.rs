//! Owned comparison and presentation state. No window is required for parity tests.
mod changes;
mod request;
pub use request::Request;
pub mod hex;
pub mod review;
pub mod table;
pub mod tree;
pub use changes::Changes;
mod projection;
pub use projection::{ListRow, Projection, ScreenRow, ViewMode};
mod selection;
use crabwise_core::{
    Cancellation, Class, Document, EditKind, Operation, Outcome, Row, Span, Stage,
};
pub use selection::{Position, Selection, TextWindow, display_width, wrap_breaks};
use std::ops::Range;

/// A gap belongs to the alignment only. It never acquires a document offset.
#[derive(Debug)]
pub struct VisualRow {
    pub edit: usize,
    lines: [Option<usize>; 2],
}

impl VisualRow {
    pub fn line(&self, side: usize) -> Option<usize> {
        self.lines[side]
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
    pub replaced: usize,
    pub minor: usize,
}

pub struct Diff {
    pub docs: [Document; 2],
    pub profile: String,
    pub profiles: Vec<String>,
    pub encoding_changed: bool,
    pub outcome: Outcome,
    pub spans: [Vec<Vec<Span>>; 2],
    pub edits: Vec<Row>,
    pub rows: Vec<VisualRow>,
    /// Maximal visible runs in the original alignment, before folding equal lines.
    pub groups: Vec<Range<usize>>,
    /// Display index into rows. Keeps line numbers and navigation stable across gaps.
    pub shown: Vec<usize>,
    pub starts: Vec<usize>,
    pub counts: Counts,
    pub max_columns: usize,
    pub visible_widths: [usize; 2],
    pub overview: Vec<(usize, EditKind, Range<usize>)>,
    changes_only: bool,
    unified: projection::Unified,
}

impl Diff {
    pub fn compute(req: &Request, op: &Operation) -> Result<Self, String> {
        op.stage(Stage::Reading)?;
        let left = req.read(0, op)?;
        let right = req.read(1, op)?;
        Self::compute_documents(req, [left, right], op)
    }

    pub fn compute_bytes(
        req: &Request,
        bytes: &[std::sync::Arc<[u8]>; 2],
        op: &Operation,
    ) -> Result<Self, String> {
        op.stage(Stage::Reading)?;
        let decode = |side: usize| {
            Document::decode_as_in(bytes[side].to_vec(), req.encodings[side], op)
                .map_err(|e| e.to_string())
        };
        Self::compute_documents(req, [decode(0)?, decode(1)?], op)
    }

    fn compute_documents(
        req: &Request,
        [left, right]: [Document; 2],
        op: &Operation,
    ) -> Result<Self, String> {
        let request::Compiled {
            rules, profiles, ..
        } = req.compile(None)?;
        let profile = rules.options().profile.name().to_owned();
        let report = rules.compare_in(&left, &right, req.view(true), req.alignment, op)?;
        op.stage(Stage::Rendering)?;
        let spans = [report.left.into_spans(op)?, report.right.into_spans(op)?];
        let edits = report.edits;
        let encoding_changed = report.encoding_changed;
        let outcome = report.outcome;
        let count: usize = edits
            .iter()
            .map(|e| e.edit.left.len().max(e.edit.right.len()))
            .sum();
        op.reserve(count.saturating_mul(
            size_of::<VisualRow>() + size_of::<usize>() + size_of::<Range<usize>>(),
        ))?;
        let mut model = Self {
            docs: [left, right],
            profile,
            profiles,
            encoding_changed,
            outcome,
            spans,
            edits,
            rows: Vec::with_capacity(count),
            groups: vec![],
            shown: Vec::with_capacity(count),
            starts: vec![],
            counts: Counts::default(),
            max_columns: 0,
            visible_widths: [0; 2],
            overview: vec![],
            changes_only: req.changes_only,
            unified: Default::default(),
        };
        for (index, e) in model.edits.iter().enumerate() {
            let len = e.edit.left.len().max(e.edit.right.len());
            let changed = e.visible && e.class != Class::Equal;
            if matches!(e.class, Class::Unimportant | Class::Substitution) {
                model.counts.minor += len;
            }
            if changed {
                match e.edit.kind {
                    EditKind::Insert => model.counts.added += len,
                    EditKind::Delete => model.counts.removed += len,
                    EditKind::Replace => model.counts.replaced += len,
                    EditKind::Equal => {}
                }
                let start = model.rows.len();
                if let Some(last) = model.groups.last_mut()
                    && last.end == start
                {
                    last.end += len;
                } else {
                    model.groups.push(start..start + len);
                    model.starts.push(model.shown.len());
                }
            }
            for n in 0..len {
                if model.rows.len().is_multiple_of(1024) {
                    op.check()?;
                }
                if e.visible && (!req.changes_only || changed) {
                    model.shown.push(model.rows.len());
                    for (side, range) in [&e.edit.left, &e.edit.right].into_iter().enumerate() {
                        if n < range.len() {
                            let cols = selection::columns(model.text(side, range.start + n), op)?;
                            model.visible_widths[side] = model.visible_widths[side].max(cols);
                            model.max_columns = model.max_columns.max(cols);
                        }
                    }
                }
                let at = |range: &Range<usize>| (n < range.len()).then_some(range.start + n);
                model.rows.push(VisualRow {
                    edit: index,
                    lines: [at(&e.edit.left), at(&e.edit.right)],
                });
            }
        }
        model.index_views(op)?;
        op.check()?;
        Ok(model)
    }

    pub fn row(&self, display: usize) -> &VisualRow {
        &self.rows[self.shown[display]]
    }
    pub fn edit(&self, display: usize) -> &Row {
        &self.edits[self.row(display).edit]
    }
    pub fn text(&self, side: usize, line: usize) -> &str {
        self.docs[side].line_text(line)
    }

    pub fn group(&self, display: usize) -> Option<usize> {
        let row = *self.shown.get(display)?;
        let idx = self
            .groups
            .partition_point(|g| g.start <= row)
            .checked_sub(1)?;
        self.groups[idx].contains(&row).then_some(idx)
    }

    /// Find a source line after a realignment, skipping gaps before it and
    /// returning None if a display filter removed the requested row.
    pub fn display_row_for_line(&self, side: usize, line: usize) -> Option<usize> {
        let display = self.shown.partition_point(|&idx| {
            let row = &self.rows[idx];
            if let Some(at) = row.line(side) {
                at < line
            } else {
                let edit = &self.edits[row.edit].edit;
                let end = if side == 0 {
                    edit.left.end
                } else {
                    edit.right.end
                };
                end <= line
            }
        });
        let index = *self.shown.get(display)?;
        (self.rows[index].line(side) == Some(line)).then_some(display)
    }

    pub fn navigate(&self, display: usize, forward: bool) -> Option<usize> {
        let n = self.starts.len();
        if n == 0 {
            return None;
        }
        let idx = if forward {
            self.starts.partition_point(|&s| s <= display) % n
        } else {
            let before = self
                .group(display)
                .unwrap_or_else(|| self.starts.partition_point(|&s| s < display));
            (before + n - 1) % n
        };
        Some(self.starts[idx])
    }
}

/// Only the active generation can clear the busy state or publish a result.
#[derive(Default)]
pub struct Jobs {
    next: u64,
    running: Option<(u64, Cancellation)>,
}

impl Jobs {
    pub fn begin(&mut self, op: &Operation) -> u64 {
        self.cancel();
        self.next += 1;
        self.running = Some((self.next, op.cancellation()));
        self.next
    }
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub fn cancel(&mut self) {
        if let Some((_, token)) = self.running.take() {
            token.cancel();
        }
    }
    pub fn accept(&mut self, id: u64) -> bool {
        if !matches!(self.running,Some((active,_)) if active==id) {
            return false;
        }
        self.running = None;
        true
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.cancel();
    }
}
