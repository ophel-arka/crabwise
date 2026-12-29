use crate::{Algorithm, AlignmentOptions, Diagnostics, Operation, Settings, Stage, Stop, weighted};
use crate::{
    Document, Edit, EditKind, Element, Options, Pairing, Prepared, PreparedLine, Rules,
    alignment::align,
};
use serde::Serialize;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Equal,
    Unimportant,
    Substitution,
    Important,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Identical,
    Equivalent,
    Different,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Identical => "identical",
            Self::Equivalent => "equivalent",
            Self::Different => "different",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Row {
    #[serde(flatten)]
    pub edit: Edit,
    pub class: Class,
    pub visible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline: Option<Vec<Edit>>,
}

#[derive(Debug, Serialize, Clone, Copy)]
pub struct View {
    pub pairing: Pairing,
    pub ignore_unimportant: bool,
    pub inline: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            pairing: Pairing::ByPosition,
            ignore_unimportant: false,
            inline: false,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Comparison<'a> {
    pub algorithm: Algorithm,
    pub settings: Settings,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Diagnostics>,
    pub rules: &'a Options,
    pub view: View,
    pub left: Prepared<'a>,
    pub right: Prepared<'a>,
    pub encoding_changed: bool,
    pub outcome: Outcome,
    pub edits: Vec<Row>,
}

impl Comparison<'_> {
    pub fn different(&self) -> bool {
        self.outcome == Outcome::Different
            || (self.outcome == Outcome::Equivalent && !self.view.ignore_unimportant)
    }
}

impl Rules {
    /// Compare two documents using Myers with the default alignment options.
    pub fn compare<'a>(&'a self, a: &'a Document, b: &'a Document, view: View) -> Comparison<'a> {
        self.compare_with(
            a,
            b,
            view,
            AlignmentOptions {
                algorithm: Algorithm::Myers,
                ..Default::default()
            },
        )
        .expect("default Myers options are valid")
    }

    pub fn compare_with<'a>(
        &'a self,
        a: &'a Document,
        b: &'a Document,
        view: View,
        options: AlignmentOptions,
    ) -> Result<Comparison<'a>, String> {
        self.compare_in(a, b, view, options, &Operation::default())
    }

    pub fn compare_in<'a>(
        &'a self,
        a: &'a Document,
        b: &'a Document,
        view: View,
        options: AlignmentOptions,
        op: &Operation,
    ) -> Result<Comparison<'a>, String> {
        let settings = options.resolve(view.pairing)?;
        let algorithm = options.algorithm;
        let left = self.prepare_in(a, op)?;
        let right = self.prepare_in(b, op)?;
        let encoding_changed = left.encoding != right.encoding;
        let mut outcome = if encoding_changed {
            Outcome::Equivalent
        } else {
            Outcome::Identical
        };
        let (script, trace) = self.align_lines(
            &left.lines,
            &right.lines,
            view.pairing,
            options,
            settings.similarity,
            op,
        )?;
        op.stage(Stage::Classifying)?;
        let presentation = if algorithm == Algorithm::Myers {
            view.pairing
        } else {
            Pairing::ByPosition
        };
        let mut edits = Vec::<Row>::new();
        for run in script
            .into_iter()
            .flat_map(|run| present(run, presentation))
        {
            let (mut i, mut j) = (run.left.start, run.right.start);
            for step in 0..run.left.len().max(run.right.len()) {
                op.checkpoint(step)?;
                let x = (i < run.left.end).then(|| &left.lines[i]);
                let y = (j < run.right.end).then(|| &right.lines[j]);
                let class = match (x, y) {
                    (Some(a), Some(b)) => classify(a, b, &self.options),
                    (Some(line), None) | (None, Some(line)) => orphan(line, &self.options),
                    _ => unreachable!(),
                };
                match class {
                    Class::Important => outcome = Outcome::Different,
                    Class::Unimportant | Class::Substitution if outcome == Outcome::Identical => {
                        outcome = Outcome::Equivalent
                    }
                    _ => {}
                }
                let kind = match (x, y, class) {
                    (_, None, _) => EditKind::Delete,
                    (None, _, _) => EditKind::Insert,
                    (_, _, Class::Equal) => EditKind::Equal,
                    _ => EditKind::Replace,
                };
                let inline = match (x, y) {
                    (Some(a), Some(b)) if view.inline && kind == EditKind::Replace => {
                        let changes = inline_in(a.text, b.text, op)?;
                        op.reserve(changes.len().saturating_mul(size_of::<Edit>()))?;
                        Some(changes)
                    }
                    _ => None,
                };
                let start = (i, j);
                i += usize::from(x.is_some());
                j += usize::from(y.is_some());
                if inline.is_none()
                    && let Some(prev) = edits.last_mut()
                    && prev.inline.is_none()
                    && prev.class == class
                    && prev.edit.kind == kind
                {
                    prev.edit.left.end = i;
                    prev.edit.right.end = j;
                } else {
                    let edit = Edit {
                        kind,
                        left: start.0..i,
                        right: start.1..j,
                    };
                    let visible = !view.ignore_unimportant
                        || matches!(class, Class::Equal | Class::Important);
                    op.reserve(size_of::<Row>())?;
                    edits.push(Row {
                        edit,
                        class,
                        visible,
                        inline,
                    });
                }
            }
        }
        op.check()?;
        Ok(Comparison {
            algorithm,
            settings,
            diagnostics: options.diagnostics.then_some(trace),
            rules: &self.options,
            view,
            left,
            right,
            encoding_changed,
            outcome,
            edits,
        })
    }
}

impl Rules {
    /// Also used on slices of prepared documents for concurrent insertions.
    /// Re-tokenizing an isolated slice could lose a multiline lexical context.
    pub(crate) fn align_lines(
        &self,
        left: &[PreparedLine<'_>],
        right: &[PreparedLine<'_>],
        pairing: Pairing,
        options: AlignmentOptions,
        similarity: bool,
        op: &Operation,
    ) -> Result<(Vec<Edit>, Diagnostics), crate::ComparisonError> {
        if options.algorithm == Algorithm::Myers {
            Ok((
                align(
                    left.iter().map(|l| (l.crc, l.key.as_ref())),
                    right.iter().map(|l| (l.crc, l.key.as_ref())),
                    Pairing::ByPosition,
                    op,
                )?,
                Diagnostics::default(),
            ))
        } else {
            weighted::run(
                left,
                right,
                pairing,
                options,
                similarity,
                self.options.ignore_unimportant_orphans,
                op,
            )
        }
    }
}

// The logical view splits the paired portion before the excess rows. For
// [A,B] vs [C] this yields -A,+C,-B. A unified patch still emits -A,-B,+C.
fn present(mut run: Edit, pairing: Pairing) -> impl Iterator<Item = Edit> {
    let tail = if pairing == Pairing::Separate && run.kind == EditKind::Replace {
        let add = Edit {
            kind: EditKind::Insert,
            left: run.left.end..run.left.end,
            right: run.right.clone(),
        };
        run.kind = EditKind::Delete;
        run.right.end = run.right.start;
        Some(add)
    } else {
        None
    };
    std::iter::once(run).chain(tail)
}

pub(crate) fn classify(a: &PreparedLine, b: &PreparedLine, rules: &Options) -> Class {
    if a.text == b.text && a.ending == b.ending {
        // The same bytes can close a multiline literal on one side and
        // open one on the other. Preserve that change of lexical context.
        return if a.spans == b.spans {
            Class::Equal
        } else {
            Class::Important
        };
    }
    if !rules.ignore_eol && a.ending != b.ending {
        return Class::Important;
    }
    if a.canonical() == b.canonical() {
        // Folded spellings can align even when only one side is a keyword.
        // A sequence field can change value, but adding a field is visible.
        if !rules.ignore_case && word_roles(a).zip(word_roles(b)).any(|(x, y)| x != y)
            || sequence_fields(a) != sequence_fields(b)
        {
            return Class::Important;
        }
        return Class::Unimportant;
    }
    if a.effective() == b.effective() {
        return Class::Substitution;
    }
    Class::Important
}

fn word_roles<'a>(line: &'a PreparedLine<'_>) -> impl Iterator<Item = Element> + 'a {
    line.spans
        .iter()
        .filter(|s| s.significant && matches!(s.element, Element::Keyword | Element::Identifier))
        .map(|s| s.element)
}

fn sequence_fields(line: &PreparedLine<'_>) -> (bool, bool) {
    let mut fields = (false, false);
    for s in &line.spans {
        if s.element == Element::LineNumber {
            if s.range.start == 0 {
                fields.0 = true;
            } else {
                fields.1 = true;
            }
        }
    }
    fields
}

pub(crate) fn orphan(line: &PreparedLine, rules: &Options) -> Class {
    if (rules.ignore_unimportant_orphans && !line.significant)
        || (rules.ignore_blank_lines && line.text.trim_matches([' ', '\t']).is_empty())
    {
        Class::Unimportant
    } else {
        Class::Important
    }
}

/// Byte ranges in the original UTF-8 line bodies, each spanning whole graphemes.
pub fn inline_diff(a: &str, b: &str) -> Vec<Edit> {
    inline_in(a, b, &Operation::default()).expect("unlimited inline diff")
}

fn inline_in(a: &str, b: &str, op: &Operation) -> Result<Vec<Edit>, Stop> {
    // Bound quadratic work on minified or generated input. A single whole-line
    // change still preserves complete coverage and valid grapheme boundaries.
    if a.len().saturating_add(b.len()) > 16_384 {
        let kind = match (a.is_empty(), b.is_empty()) {
            (true, _) => EditKind::Insert,
            (_, true) => EditKind::Delete,
            _ if a == b => EditKind::Equal,
            _ => EditKind::Replace,
        };
        return Ok(vec![Edit {
            kind,
            left: 0..a.len(),
            right: 0..b.len(),
        }]);
    }
    let left: Vec<_> = a.graphemes(true).collect();
    let right: Vec<_> = b.graphemes(true).collect();
    let mut edits = align(left.iter(), right.iter(), Pairing::ByPosition, op)?;
    let (mut i, mut j) = (0, 0);
    for e in &mut edits {
        let start = (i, j);
        i += left[e.left.clone()].iter().map(|s| s.len()).sum::<usize>();
        j += right[e.right.clone()]
            .iter()
            .map(|s| s.len())
            .sum::<usize>();
        e.left = start.0..i;
        e.right = start.1..j;
    }
    Ok(edits)
}
