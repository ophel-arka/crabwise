//! Editable review over an immutable three-way alignment. The renderer owns all
//! separator, marker and encoding decisions, including EOF joins between blocks.
use crate::{Request, changes::Delta};
use crabwise_core::{
    Document, Encoding, Ending, Operation, Rules, Stage,
    merge::{
        Conflict, ConflictPolicy, Fragment, Merge, MergeOptions, Origin, RenderOptions, Resolution,
        Section,
    },
};
use crabwise_io::{Destination, label, read_text_as};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub struct MergeRequest {
    pub diff: Request,
    pub base: PathBuf,
    pub base_encoding: Option<Encoding>,
    pub policy: ConflictPolicy,
    pub encoding: Option<Encoding>,
    pub output: Option<PathBuf>,
}

impl MergeRequest {
    pub fn files(base: PathBuf, left: PathBuf, right: PathBuf) -> Self {
        Self {
            diff: Request::files(left, right),
            base,
            policy: ConflictPolicy::default(),
            base_encoding: None,
            encoding: None,
            output: None,
        }
    }

    pub fn from_diff(diff: &Request) -> Self {
        Self {
            diff: diff.clone(),
            base: PathBuf::new(),
            policy: ConflictPolicy::default(),
            base_encoding: None,
            encoding: None,
            output: None,
        }
    }

    pub fn paths(&self) -> [&Path; 3] {
        [&self.base, &self.diff.paths[0], &self.diff.paths[1]]
    }

    pub fn ready(&self) -> bool {
        self.diff.ready() && !self.base.as_os_str().is_empty()
    }

    pub fn open(&mut self, side: usize, path: PathBuf) {
        if side == 0 {
            self.diff.library = self.diff.library.fresh();
            self.base = path;
            self.base_encoding = None;
        } else {
            self.diff.open(side - 1, path);
        }
        self.output = None;
    }

    fn read(&self, op: &Operation) -> Result<[Document; 3], String> {
        let [base, left, right] = self.paths();
        Ok([
            read_text_as(base, self.base_encoding, op)?,
            read_text_as(left, self.diff.encodings[0], op)?,
            read_text_as(right, self.diff.encodings[1], op)?,
        ])
    }
}

/// The core's resolution vocabulary plus explicit reverse order and local edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Automatic,
    Pending,
    Pick(Resolution),
    RightThenLeft,
    Manual,
}

/// A contiguous run of result rows from one source of a compound decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePart {
    pub rows: Range<usize>,
    pub choice: Choice,
    pub input_start: usize,
}

#[derive(Clone, Debug)]
struct Value {
    choice: Choice,
    text: Arc<str>,
    // Every non-empty line, including an unterminated last one, has one start.
    starts: Arc<[usize]>,
    // Relative rows stay valid when earlier edits shift the whole block.
    sources: Option<Arc<[SourcePart]>>,
    columns: usize,
    absorbed: bool,
}
impl Value {
    fn new(choice: Choice, text: String) -> Self {
        let mut starts = Vec::new();
        if !text.is_empty() {
            starts.push(0);
        }
        for (i, c) in text.bytes().enumerate() {
            if i + 1 < text.len() && (c == b'\n' || (c == b'\r' && text.as_bytes()[i + 1] != b'\n'))
            {
                starts.push(i + 1);
            }
        }
        let columns = text
            .split(['\r', '\n'])
            .map(crate::selection::display_width)
            .max()
            .unwrap_or(0);
        Self {
            choice,
            text: text.into(),
            starts: starts.into(),
            sources: None,
            columns,
            absorbed: false,
        }
    }
    fn with_sources(mut self, offsets: Vec<(Resolution, usize, usize)>) -> Self {
        if offsets.is_empty() {
            return self;
        }
        let mut start = 0;
        let mut previous_end = 0;
        let mut parts = Vec::with_capacity(offsets.len());
        for (side, input_start, end) in offsets {
            // Use the rendered starts, not the number of input rows. A deletion
            // has no output and a CR followed by an LF can span two sources.
            let stop = start + self.starts[start..].partition_point(|&at| at < end);
            let joined = previous_end > 0
                && end > previous_end
                && self.text.as_bytes()[previous_end - 1] == b'\r'
                && self.text.as_bytes()[previous_end] == b'\n';
            parts.push(SourcePart {
                rows: start..stop,
                choice: Choice::Pick(side),
                input_start: input_start + usize::from(joined),
            });
            start = stop;
            previous_end = end;
        }
        self.sources = Some(parts.into());
        self
    }

    fn same(&self, other: &Self) -> bool {
        self.choice == other.choice && self.absorbed == other.absorbed && self.text == other.text
    }
    fn line(&self, n: usize) -> Option<&str> {
        let start = *self.starts.get(n)?;
        let end = self.starts.get(n + 1).copied().unwrap_or(self.text.len());
        Some(self.text[start..end].trim_end_matches(['\r', '\n']))
    }
}

pub struct Block {
    pub sections: Range<usize>,
    pub rows: Range<usize>,
    pub conflict: Option<usize>,
    value: Value,
    output_start: usize,
    line_start: usize,
    joined_lf: bool,
}

impl Block {
    pub fn choice(&self) -> Choice {
        self.value.choice
    }
    pub fn text(&self) -> &str {
        &self.value.text
    }
    pub fn output_start(&self) -> usize {
        self.output_start
    }
    pub fn columns(&self) -> usize {
        self.value.columns
    }
    pub fn output_rows(&self) -> usize {
        if self.value.absorbed {
            0
        } else {
            self.text_rows().max(1)
        }
    }
    pub fn joined_lf(&self) -> bool {
        self.joined_lf
    }
    fn display_part(&self, part: &SourcePart) -> SourcePart {
        let skip = usize::from(self.joined_lf);
        let absolute = |row: usize| self.output_start + row.saturating_sub(skip);
        SourcePart {
            rows: absolute(part.rows.start)..absolute(part.rows.end),
            choice: part.choice,
            input_start: part.input_start + skip.saturating_sub(part.rows.start),
        }
    }

    pub fn source_parts(&self) -> impl Iterator<Item = SourcePart> + '_ {
        self.value
            .sources
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|p| self.display_part(p))
    }

    pub fn source_at(&self, row: usize) -> Option<SourcePart> {
        let parts = self.value.sources.as_deref()?;
        let relative = row.checked_sub(self.output_start)? + usize::from(self.joined_lf);
        let i = parts.partition_point(|part| part.rows.end <= relative);
        parts.get(i).map(|p| self.display_part(p))
    }

    fn text_rows(&self) -> usize {
        self.value.starts.len() - usize::from(self.joined_lf)
    }
}

enum Modification {
    Blocks {
        previous: Vec<Value>,
        next: Vec<Value>,
    },
    Typing(Delta),
}

struct Change {
    block: usize,
    action: Modification,
    caret: Option<(usize, usize)>,
}

pub struct Review {
    merge: Arc<Merge<'static>>,
    profiles: Vec<String>,
    matches_auto: bool,
    rules: Arc<Rules>,
    paths: [PathBuf; 3],
    labels: [String; 2],
    blocks: Vec<Block>,
    conflict_blocks: Vec<usize>,
    unresolved: usize,
    undo: Vec<Change>,
    redo: Vec<Change>,
    saved: Vec<Value>,
    saved_encoding: Encoding,
    changed_blocks: usize,
    encoding: Encoding,
    source_columns: [usize; 3],
    action_columns: [usize; 3],
}

impl Review {
    pub fn compute(
        req: &MergeRequest,
        op: &Operation,
    ) -> Result<Self, crabwise_core::ComparisonError> {
        op.stage(Stage::Reading)?;
        if !req.ready() {
            return Err("Choose base, left and right files".into());
        }
        let [base, left, right] = req.paths();
        let crate::request::Compiled {
            rules,
            profiles,
            matches_auto,
        } = req.diff.compile(Some(base))?;
        let merge = rules.merge_owned(
            req.read(op)?,
            MergeOptions {
                alignment: req.diff.alignment,
                pairing: req.diff.pairing(),
                conflicts: req.policy,
                encoding: req.encoding,
            },
            op,
        )?;
        op.stage(Stage::Rendering)?;
        let mut blocks = Vec::new();
        let mut conflict_blocks = Vec::new();
        let mut start = 0;
        // An entirely empty merge still has an insertion point for a manual edit.
        if merge.sections().is_empty() {
            blocks.push(Block {
                sections: 0..0,
                rows: 0..0,
                conflict: None,
                value: Value::new(Choice::Automatic, String::new()),
                output_start: 0,
                line_start: 0,
                joined_lf: false,
            });
        }
        while start < merge.sections().len() {
            op.check()?;
            let first = &merge.sections()[start];
            let (end, value) = if let Some(id) = first.conflict {
                conflict_blocks.push(blocks.len());
                (
                    merge.conflicts()[id - 1].sections.end,
                    Value::new(Choice::Pending, String::new()),
                )
            } else {
                let text =
                    merge.fragment(start, Fragment::Automatic, RenderOptions::default(), op)?;
                (start + 1, Value::new(Choice::Automatic, text))
            };
            op.reserve(size_of::<Block>() + value.starts.len().saturating_mul(size_of::<usize>()))?;
            blocks.push(Block {
                sections: start..end,
                rows: first.rows.start..merge.sections()[end - 1].rows.end,
                conflict: first.conflict,
                value,
                output_start: 0,
                line_start: 0,
                joined_lf: false,
            });
            start = end;
        }
        let encoding = merge.encoding();
        let mut source_columns = [0; 3];
        for (side, doc) in merge.inputs().into_iter().enumerate() {
            for i in 0..doc.line_count() {
                if i.is_multiple_of(4096) {
                    op.check()?;
                }
                let body = doc.line_text(i);
                source_columns[side] =
                    source_columns[side].max(crate::selection::columns(body, op)?);
            }
        }
        let mut result = Self {
            source_columns,
            action_columns: [0; 3],
            unresolved: conflict_blocks.len(),
            merge: Arc::new(merge),
            profiles,
            matches_auto,
            rules: Arc::new(rules),
            saved: blocks.iter().map(|b| b.value.clone()).collect(),
            blocks,
            conflict_blocks,
            paths: req.paths().map(Path::to_path_buf),
            labels: [label(left), label(right)],
            undo: Vec::new(),
            redo: Vec::new(),
            saved_encoding: encoding,
            changed_blocks: 0,
            encoding,
        };
        result.reindex(0);
        // Only a block's first row shares horizontal space with the action buttons.
        for (i, b) in result.blocks.iter().enumerate() {
            if b.rows.is_empty() || (b.conflict.is_none() && result.automatic_origin(i).is_none()) {
                continue;
            }
            let (_, _, lines) = result.input_row(b.rows.start);
            for (side, line) in lines.into_iter().enumerate() {
                if let Some(n) = line {
                    let text = result.docs()[side].line_text(n);
                    result.action_columns[side] =
                        result.action_columns[side].max(crate::selection::columns(text, op)?);
                }
            }
        }
        op.check()?;
        Ok(result)
    }

    pub fn profile(&self) -> &str {
        self.rules.options().profile.name()
    }
    pub fn uses_profile(&self, name: &str) -> bool {
        name == self.profile() || name == "auto" && self.matches_auto
    }
    pub fn profiles(&self) -> &[String] {
        &self.profiles
    }
    pub fn rules(&self) -> &Arc<Rules> {
        &self.rules
    }
    pub fn input_spans(&self, side: usize, line: usize) -> &[crabwise_core::Span] {
        &self.merge.input_spans().expect("owned merge")[side][line]
    }
    pub fn docs(&self) -> [&Document; 3] {
        self.merge.inputs()
    }
    pub fn sections(&self) -> &[Section] {
        self.merge.sections()
    }
    /// Immutable conflict boundaries. Current decisions, including manual
    /// replacements, live on blocks indexed by `block_for_conflict`.
    pub fn conflicts(&self) -> &[Conflict] {
        self.merge.conflicts()
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    pub fn unresolved(&self) -> usize {
        self.unresolved
    }
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
    pub fn set_encoding(&mut self, encoding: Encoding) {
        self.encoding = encoding;
    }
    pub fn ending(&self) -> Ending {
        self.merge.separator()
    }
    pub fn dirty(&self) -> bool {
        self.changed_blocks != 0 || self.encoding != self.saved_encoding
    }
    pub fn needs_confirmation(&self) -> bool {
        self.dirty() || self.unresolved != 0
    }
    pub fn mark_saved(&mut self) {
        for (saved, block) in self.saved.iter_mut().zip(&self.blocks) {
            *saved = block.value.clone();
        }
        self.saved_encoding = self.encoding;
        self.changed_blocks = 0;
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn input_rows(&self) -> usize {
        self.merge.stats().rows
    }
    pub fn source_columns(&self) -> [(usize, usize); 3] {
        std::array::from_fn(|s| (self.source_columns[s], self.action_columns[s]))
    }
    pub fn max_columns(&self) -> usize {
        self.blocks.iter().map(|b| b.value.columns).fold(
            self.source_columns.into_iter().max().unwrap_or(0),
            usize::max,
        )
    }
    pub fn output_rows(&self) -> usize {
        let last = self.blocks.last().unwrap();
        last.output_start + last.output_rows()
    }
    pub fn block_for_conflict(&self, id: usize) -> Option<usize> {
        self.conflict_blocks.get(id.checked_sub(1)?).copied()
    }
    pub fn input_row(&self, row: usize) -> (usize, &Section, [Option<usize>; 3]) {
        let index = self.blocks.partition_point(|b| b.rows.end <= row);
        let s = &self.sections()[self.sections().partition_point(|s| s.rows.end <= row)];
        let offset = row - s.rows.start;
        let r = &s.ranges;
        let lines = [&r.base, &r.left, &r.right]
            .map(|range| (offset < range.len()).then_some(range.start + offset));
        (index, s, lines)
    }
    pub fn output_row(&self, row: usize) -> (usize, Option<usize>, &str) {
        let index = self.blocks.partition_point(|b| b.output_start <= row) - 1;
        let b = &self.blocks[index];
        let offset = row - b.output_start;
        let line = b.value.line(offset + usize::from(b.joined_lf));
        (
            index,
            line.map(|_| b.line_start + offset),
            line.unwrap_or_default(),
        )
    }
    /// Display ranges for the two concatenated source fragments.
    pub fn ordered_sources(&self, index: usize) -> Option<[(Range<usize>, Choice); 2]> {
        let b = self.blocks.get(index)?;
        if !matches!(
            b.choice(),
            Choice::Pick(Resolution::Both) | Choice::RightThenLeft
        ) {
            return None;
        }
        let mut parts = b.source_parts().map(|part| (part.rows, part.choice));
        Some([parts.next()?, parts.next()?])
    }

    pub fn navigate(&self, block: usize, forward: bool, pending_only: bool) -> Option<usize> {
        let n = self.conflict_blocks.len();
        if n == 0 {
            return None;
        }
        let start = self
            .conflict_blocks
            .partition_point(|&b| b < block || (forward && b == block));
        (0..n)
            .map(|d| {
                if forward {
                    (start + d) % n
                } else {
                    (start + n - 1 - d) % n
                }
            })
            .map(|i| self.conflict_blocks[i])
            .find(|&i| !pending_only || self.blocks[i].choice() == Choice::Pending)
    }

    fn reindex(&mut self, start: usize) {
        let (mut output, mut line) = match start.checked_sub(1) {
            None => (0, 0),
            Some(i) => {
                let prev = &self.blocks[i];
                (
                    prev.output_start + prev.output_rows(),
                    prev.line_start + prev.text_rows(),
                )
            }
        };
        // A CR at the end of one choice and an LF at the start of the next
        // become a single terminator on disk, even across a deleted block.
        let mut cr = self.blocks[..start]
            .iter()
            .rev()
            .find(|b| !b.text().is_empty() || b.choice() == Choice::Pending)
            .is_some_and(|b| b.text().ends_with('\r'));
        for block in &mut self.blocks[start..] {
            block.joined_lf = cr && block.text().starts_with('\n');
            if !block.text().is_empty() || block.choice() == Choice::Pending {
                cr = block.text().ends_with('\r');
            }
            block.output_start = output;
            block.line_start = line;
            output += block.output_rows();
            line += block.text_rows();
        }
    }

    /// Unilateral or agreed changes are individually overridable without
    /// pretending that they were conflicts in the original alignment.
    pub fn automatic_origin(&self, block: usize) -> Option<Origin> {
        let b = self.blocks.get(block)?;
        if b.conflict.is_some() {
            return None;
        }
        let origin = self.sections().get(b.sections.start)?.origin;
        (origin != Origin::Base).then_some(origin)
    }

    pub fn next_auto(&self, block: usize, forward: bool) -> Option<usize> {
        let n = self.blocks.len();
        (1..=n)
            .map(|i| {
                if forward {
                    (block + i) % n
                } else {
                    (block + n - i) % n
                }
            })
            .find(|&i| self.automatic_origin(i).is_some())
    }

    pub fn choose_block(&mut self, index: usize, choice: Choice) -> Result<(), String> {
        let b = self.blocks.get(index).ok_or("Unknown block")?;
        if let Some(id) = b.conflict {
            return self.choose(id, choice);
        }
        let text = if let Some(section) = self.sections().get(b.sections.start) {
            let r = &section.ranges;
            let source = match choice {
                Choice::Automatic => None,
                Choice::Pick(Resolution::Base) => Some((0, &r.base)),
                Choice::Pick(Resolution::Left) => Some((1, &r.left)),
                Choice::Pick(Resolution::Right) => Some((2, &r.right)),
                _ => return Err("Choose left, base, right or automatic".into()),
            };
            if let Some((side, range)) = source {
                self.docs()[side].slice(range.clone()).to_owned()
            } else {
                self.merge.fragment(
                    b.sections.start,
                    Fragment::Automatic,
                    RenderOptions::default(),
                    &operation(),
                )?
            }
        } else if choice == Choice::Automatic {
            String::new()
        } else {
            return Err("Empty input".into());
        };
        self.replace(index, vec![Value::new(choice, text)], None);
        Ok(())
    }

    pub fn choose(&mut self, id: usize, choice: Choice) -> Result<(), String> {
        let block = self.block_for_conflict(id).ok_or("Unknown conflict")?;
        let action = match choice {
            Choice::Pending => None,
            Choice::Pick(Resolution::Combine)
                if self.conflicts()[id - 1].kind != crabwise_core::merge::ConflictKind::Nearby =>
            {
                return Err("Combine is available only for nearby changes".into());
            }
            Choice::Pick(pick) => Some(Fragment::Pick(pick)),
            Choice::RightThenLeft => Some(Fragment::RightThenLeft),
            _ => return Err("Invalid conflict decision".into()),
        };
        let mut sources = Vec::new();
        let text = match action {
            None => String::new(),
            Some(a) => self.merge.fragment_with_sources(
                self.blocks[block].sections.start,
                a,
                RenderOptions::default(),
                &operation(),
                |side, row, end| {
                    if matches!(
                        choice,
                        Choice::Pick(Resolution::Both | Resolution::Combine)
                            | Choice::RightThenLeft
                    ) {
                        sources.push((side, row, end));
                    }
                },
            )?,
        };
        self.replace(
            block,
            vec![Value::new(choice, text).with_sources(sources)],
            None,
        );
        Ok(())
    }

    /// Return the original base for a pending decision, or its current text.
    pub fn edit_text(&self, block: usize) -> String {
        let b = &self.blocks[block];
        if b.choice() == Choice::Pending
            && let Some(id) = b.conflict
        {
            return self.docs()[0]
                .slice(self.conflicts()[id - 1].ranges.base.clone())
                .to_owned();
        }
        b.text().to_owned()
    }

    pub fn edit(&mut self, block: usize, text: String) -> Result<(), String> {
        self.edit_span(block..block.saturating_add(1), text, None)
    }

    /// A paste, cut, or replacement may span multiple decisions. Store it as
    /// one undo unit and leave the immutable input coordinates untouched.
    pub fn edit_span(
        &mut self,
        blocks: Range<usize>,
        text: String,
        caret: Option<(usize, usize)>,
    ) -> Result<(), String> {
        if blocks.is_empty() || blocks.end > self.blocks.len() {
            return Err("Unknown block".into());
        }
        if text.contains('\0') {
            return Err("The result cannot contain NUL".into());
        }
        let mut next = vec![Value::new(Choice::Manual, text)];
        next.resize_with(blocks.len(), || {
            let mut value = Value::new(Choice::Manual, String::new());
            value.absorbed = true;
            value
        });
        self.replace(blocks.start, next, caret);
        Ok(())
    }

    fn replace(&mut self, block: usize, next: Vec<Value>, caret: Option<(usize, usize)>) {
        let previous: Vec<_> = self.blocks[block..block + next.len()]
            .iter()
            .map(|b| b.value.clone())
            .collect();
        if previous.iter().zip(&next).all(|(p, n)| p.same(n)) {
            return;
        }
        let typing = next.len() == 1
            && previous[0].choice == Choice::Manual
            && next[0].choice == Choice::Manual
            && !previous[0].absorbed;
        let delta =
            typing.then(|| Delta::new(previous[0].text.as_bytes(), next[0].text.as_bytes()));
        self.set(block, &next);
        let action = match delta {
            Some(delta) => Modification::Typing(delta),
            None => Modification::Blocks { previous, next },
        };
        let change = Change {
            block,
            action,
            caret,
        };
        self.undo.push(change);
        self.redo.clear();
    }
    fn set(&mut self, block: usize, values: &[Value]) {
        for ((b, next), saved) in self.blocks[block..]
            .iter_mut()
            .zip(values)
            .zip(&self.saved[block..])
        {
            self.changed_blocks -= usize::from(!b.value.same(saved));
            self.changed_blocks += usize::from(!next.same(saved));
            self.unresolved -= usize::from(b.choice() == Choice::Pending);
            self.unresolved += usize::from(next.choice == Choice::Pending);
            b.value = next.clone();
        }
        self.reindex(block);
    }
    fn replay(&mut self, change: &Change, undo: bool) {
        match &change.action {
            Modification::Blocks { previous, next } => {
                self.set(change.block, if undo { previous } else { next });
            }
            Modification::Typing(delta) => {
                let restored = delta.apply(self.blocks[change.block].text().as_bytes(), undo);
                let text = String::from_utf8(restored)
                    .expect("undo restores the exact original UTF-8 bytes");
                self.set(change.block, &[Value::new(Choice::Manual, text)]);
            }
        }
    }
    pub fn history_caret(&self, redo: bool) -> Option<usize> {
        if redo {
            self.redo.last()?.caret.map(|p| p.1)
        } else {
            self.undo.last()?.caret.map(|p| p.0)
        }
    }
    pub fn undo(&mut self) -> Option<usize> {
        let c = self.undo.pop()?;
        self.replay(&c, true);
        let block = c.block;
        self.redo.push(c);
        Some(block)
    }
    pub fn redo(&mut self) -> Option<usize> {
        let c = self.redo.pop()?;
        self.replay(&c, false);
        let block = c.block;
        self.undo.push(c);
        Some(block)
    }

    pub fn snapshot(&self, markers: bool) -> Result<Snapshot, String> {
        if !markers && self.unresolved > 0 {
            return Err(if self.unresolved == 1 {
                "One unresolved conflict".to_string()
            } else {
                format!("{} unresolved conflicts", self.unresolved)
            });
        }
        let parts = self
            .blocks
            .iter()
            .map(|b| {
                if b.choice() == Choice::Pending {
                    Part::Pending(b.sections.start)
                } else {
                    Part::Text(b.value.text.clone())
                }
            })
            .collect();
        Ok(Snapshot {
            merge: self.merge.clone(),
            parts,
            paths: self.paths.clone(),
            labels: self.labels.clone(),
            encoding: self.encoding,
        })
    }

    pub fn bytes(&self, markers: bool, op: &Operation) -> Result<Vec<u8>, String> {
        self.snapshot(markers)?.bytes(op)
    }
}

enum Part {
    Text(Arc<str>),
    Pending(usize),
}

/// A save worker sees precisely the version displayed when Save was requested.
pub struct Snapshot {
    merge: Arc<Merge<'static>>,
    parts: Vec<Part>,
    paths: [PathBuf; 3],
    labels: [String; 2],
    encoding: Encoding,
}

impl Snapshot {
    pub fn prepare(&self, path: &Path, op: &Operation) -> Result<Destination, String> {
        Destination::prepare(path, self.paths.each_ref().map(PathBuf::as_path), true, op)
            .map_err(|e| e.to_string())
    }
    pub fn bytes(&self, op: &Operation) -> Result<Vec<u8>, String> {
        let options = RenderOptions {
            markers: true,
            left_label: &self.labels[0],
            right_label: &self.labels[1],
            max_bytes: None,
        };
        let mut text = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            op.check()?;
            text.push(match part {
                Part::Text(t) => std::borrow::Cow::Borrowed(t.as_ref()),
                Part::Pending(s) => std::borrow::Cow::Owned(self.merge.fragment(
                    *s,
                    Fragment::Markers,
                    options,
                    op,
                )?),
            });
        }
        self.merge
            .encode_fragments(text.iter().map(|t| t.as_ref()), self.encoding, op)
    }
}

pub fn operation() -> Operation {
    Operation::bounded()
}
