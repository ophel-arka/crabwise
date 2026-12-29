//! Three-way text merge. Inputs stay immutable throughout alignment, review and rendering.
mod map;
mod render;

use crate::{
    Algorithm, AlignmentOptions, Class, ComparisonError, Document, Encoding, Ending, Operation,
    Options, Pairing, Rules, Settings, Span,
};
pub use render::{Fragment, RenderOptions};
use serde::Serialize;
use std::{borrow::Cow, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    Direct,
    /// Maximum number of intervening aligned rows.
    Nearby(usize),
}

impl Default for ConflictPolicy {
    fn default() -> Self {
        Self::Nearby(1)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MergeOptions {
    pub alignment: AlignmentOptions,
    pub pairing: Pairing,
    pub conflicts: ConflictPolicy,
    /// None selects the encoding by three-way agreement.
    pub encoding: Option<Encoding>,
}

impl Default for MergeOptions {
    fn default() -> Self {
        Self {
            alignment: AlignmentOptions::default(),
            pairing: Pairing::ByPosition,
            conflicts: ConflictPolicy::default(),
            encoding: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Ranges {
    pub base: Range<usize>,
    pub left: Range<usize>,
    pub right: Range<usize>,
}

impl Ranges {
    fn through(&self, last: &Self) -> Self {
        Self {
            base: self.base.start..last.base.end,
            left: self.left.start..last.left.end,
            right: self.right.start..last.right.end,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Base,
    Left,
    Right,
    /// Both sides changed to the exact same bytes (possibly both deleted).
    Both,
    Conflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    ConcurrentInsertion,
    DeleteModify,
    DifferentChanges,
    EquivalentChanges,
    LineEnding,
    LexicalContext,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Differences {
    pub base_left: Class,
    pub base_right: Class,
    pub left_right: Class,
}

#[derive(Debug, Serialize)]
pub struct Section {
    pub rows: Range<usize>,
    #[serde(flatten)]
    pub ranges: Ranges,
    pub origin: Origin,
    pub differences: Differences,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    Direct,
    Nearby,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Left,
    Right,
    Base,
    /// Explicit concatenation, left followed by right.
    Both,
    /// Accept the independent edits in a proximity-only conflict.
    Combine,
}

#[derive(Debug, Serialize)]
pub struct Conflict {
    /// Stable one-based identifier for this alignment.
    pub id: usize,
    pub kind: ConflictKind,
    #[serde(flatten)]
    pub ranges: Ranges,
    pub sections: Range<usize>,
    pub resolution: Option<Resolution>,
}

#[derive(Debug, Default, Serialize)]
pub struct MergeStats {
    pub rows: usize,
    pub insertion_alignments: usize,
    pub standard_fallbacks: usize,
    pub work: u64,
    pub dp_cells: u64,
}

#[derive(Debug)]
struct Decision {
    index: usize,
    previous: Option<Resolution>,
    next: Option<Resolution>,
}

#[derive(Debug)]
enum Inputs<'a> {
    Borrowed([&'a Document; 3]),
    Owned(Box<[Document; 3]>),
}

impl Inputs<'_> {
    fn docs(&self) -> [&Document; 3] {
        match self {
            Self::Borrowed(inputs) => *inputs,
            Self::Owned(inputs) => inputs.each_ref(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Merge<'a> {
    #[serde(skip)]
    inputs: Inputs<'a>,
    #[serde(skip)]
    input_spans: Option<[Vec<Vec<Span>>; 3]>,
    rules: Cow<'a, Options>,
    algorithm: Algorithm,
    settings: Settings,
    pairing: Pairing,
    policy: ConflictPolicy,
    encodings: [Encoding; 3],
    encoding: Encoding,
    marker_ending: Ending,
    stats: MergeStats,
    sections: Vec<Section>,
    conflicts: Vec<Conflict>,
    unresolved: usize,
    #[serde(skip)]
    undo: Vec<Decision>,
    #[serde(skip)]
    redo: Vec<Decision>,
}

fn consensus<T: Eq + Copy>([base, left, right]: [T; 3]) -> Option<T> {
    if left == right || right == base {
        Some(left)
    } else if left == base {
        Some(right)
    } else {
        None
    }
}

impl Rules {
    pub fn merge<'a>(
        &'a self,
        base: &'a Document,
        left: &'a Document,
        right: &'a Document,
        options: MergeOptions,
    ) -> Result<Merge<'a>, String> {
        self.merge_in(base, left, right, options, &Operation::default())
    }

    pub fn merge_in<'a>(
        &'a self,
        base: &'a Document,
        left: &'a Document,
        right: &'a Document,
        options: MergeOptions,
        op: &Operation,
    ) -> Result<Merge<'a>, String> {
        self.build_merge(
            Inputs::Borrowed([base, left, right]),
            Cow::Borrowed(self.options()),
            options,
            op,
        )
        .map_err(String::from)
    }

    /// Keep a review alive after the worker that read its inputs has exited.
    pub fn merge_owned(
        &self,
        inputs: [Document; 3],
        options: MergeOptions,
        op: &Operation,
    ) -> Result<Merge<'static>, ComparisonError> {
        self.build_merge(
            Inputs::Owned(Box::new(inputs)),
            Cow::Owned(self.options().clone()),
            options,
            op,
        )
    }

    fn build_merge<'a>(
        &self,
        source: Inputs<'a>,
        rules: Cow<'a, Options>,
        options: MergeOptions,
        op: &Operation,
    ) -> Result<Merge<'a>, ComparisonError> {
        op.check()?;
        let inputs = source.docs();
        let encodings = inputs.map(Document::encoding);
        let encoding = options
            .encoding
            .or_else(|| consensus(encodings))
            .ok_or(ComparisonError::OutputEncodingRequired)?;
        let endings = inputs.map(|doc| {
            if doc.line_count() == 0 {
                Ending::Missing
            } else {
                doc.ending(0)
            }
        });
        let marker_ending = match consensus(endings).unwrap_or(endings[0]) {
            Ending::Missing => Ending::CrLf,
            other => other,
        };
        let settings = options.alignment.resolve(options.pairing)?;
        let [base, left, right] = inputs;
        let prepared = [
            self.prepare_in(base, op)?,
            self.prepare_in(left, op)?,
            self.prepare_in(right, op)?,
        ];
        let (mut sections, stats) =
            map::compose(self, &prepared, options, settings.similarity, op)?;
        // Owned reviews keep the tokens already scanned during alignment. The CLI
        // uses borrowed inputs and releases all preparation data before rendering.
        let input_spans = if matches!(source, Inputs::Owned(_)) {
            let [base, left, right] = prepared;
            Some([
                base.into_spans(op)?,
                left.into_spans(op)?,
                right.into_spans(op)?,
            ])
        } else {
            drop(prepared);
            None
        };
        let conflicts = map::conflicts(&mut sections, options.conflicts, op)?;
        op.check()?;
        Ok(Merge {
            inputs: source,
            input_spans,
            rules,
            algorithm: options.alignment.algorithm,
            settings,
            pairing: options.pairing,
            policy: options.conflicts,
            encodings,
            encoding,
            marker_ending,
            stats,
            sections,
            unresolved: conflicts.len(),
            conflicts,
            undo: vec![],
            redo: vec![],
        })
    }
}

impl Merge<'_> {
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }
    pub fn unresolved(&self) -> usize {
        self.unresolved
    }
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
    pub fn separator(&self) -> Ending {
        self.marker_ending
    }
    pub fn stats(&self) -> &MergeStats {
        &self.stats
    }
    /// Original syntax runs in base, left, right order, retained by merge_owned.
    pub fn input_spans(&self) -> Option<&[Vec<Vec<Span>>; 3]> {
        self.input_spans.as_ref()
    }
    pub fn inputs(&self) -> [&Document; 3] {
        self.inputs.docs()
    }

    /// Apply or clear a choice. Undo/redo never mutates the input documents.
    pub fn resolve(&mut self, id: usize, choice: Option<Resolution>) -> Result<(), String> {
        if id == 0 || id > self.conflicts.len() {
            return Err(format!("unknown conflict {id}"));
        }
        let index = id - 1;
        let c = &self.conflicts[index];
        if choice == Some(Resolution::Combine) && c.kind != ConflictKind::Nearby {
            return Err(format!("cannot combine overlapping edits in conflict {id}"));
        }
        let previous = c.resolution;
        if previous != choice {
            self.set(index, choice);
            self.undo.push(Decision {
                index,
                previous,
                next: choice,
            });
            self.redo.clear();
        }
        Ok(())
    }

    fn set(&mut self, index: usize, choice: Option<Resolution>) {
        let item = &mut self.conflicts[index];
        self.unresolved -= usize::from(item.resolution.is_none());
        item.resolution = choice;
        self.unresolved += usize::from(choice.is_none());
    }

    pub fn undo(&mut self) -> bool {
        let Some(change) = self.undo.pop() else {
            return false;
        };
        self.set(change.index, change.previous);
        self.redo.push(change);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(change) = self.redo.pop() else {
            return false;
        };
        self.set(change.index, change.next);
        self.undo.push(change);
        true
    }
}
