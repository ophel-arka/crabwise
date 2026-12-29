use super::{
    Cause, Conflict, ConflictKind, ConflictPolicy, Differences, MergeOptions, MergeStats, Origin,
    Ranges, Section,
};
use crate::{
    Class, ComparisonError, Edit, Operation, Prepared, PreparedLine, Rules, Stage, Stop,
    comparison::{classify, orphan},
};
use std::ops::Range;

/// For each base row, consume its preceding additions followed by zero or one
/// revision row. The terminal slot holds insertions at EOF.
#[derive(Default)]
struct Slot {
    additions: Range<usize>,
    present: bool,
}

fn slots(n: usize, script: &[Edit], op: &Operation) -> Result<Vec<Slot>, Stop> {
    op.reserve((n + 1).saturating_mul(size_of::<Slot>()))?;
    let mut result: Vec<_> = (0..=n).map(|_| Slot::default()).collect();
    let mut i = 0;
    walk(script, op, |a, b| {
        if a {
            result[i].present = b;
            i += 1;
        } else {
            result[i].additions.end += 1;
        }
        Ok(())
    })?;
    let mut pos = 0;
    for (index, slot) in result.iter_mut().enumerate() {
        op.checkpoint(index)?;
        slot.additions = pos..pos + slot.additions.end;
        pos = slot.additions.end + usize::from(slot.present);
    }
    Ok(result)
}

/// Reconstruct correspondence across an unmatched run even when the display
/// policy separates deletions and insertions. Otherwise deleting vs replacing
/// the same line can be mistaken for an agreed deletion and a new insertion.
fn walk(
    script: &[Edit],
    op: &Operation,
    mut emit: impl FnMut(bool, bool) -> Result<(), Stop>,
) -> Result<(), Stop> {
    let mut i = 0;
    while i < script.len() {
        let run = &script[i];
        let (mut a, mut b) = (run.left.len(), run.right.len());
        i += 1;
        if a == 0 || b == 0 {
            while i < script.len() && (script[i].left.is_empty() || script[i].right.is_empty()) {
                op.checkpoint(i)?;
                a += script[i].left.len();
                b += script[i].right.len();
                i += 1;
            }
        }
        for j in 0..a.max(b) {
            op.checkpoint(j)?;
            emit(j < a, j < b)?;
        }
    }
    Ok(())
}

struct Builder<'a> {
    op: &'a Operation,
    rules: &'a Rules,
    docs: [&'a [PreparedLine<'a>]; 3],
    pos: [usize; 3],
    sections: Vec<Section>,
    stats: MergeStats,
}

type Line<'a> = Option<&'a PreparedLine<'a>>;

// Equal includes the lexical context. Removing a multiline delimiter can
// change the role of otherwise identical bytes in every following line.
fn origin(diff: Differences) -> Origin {
    match (
        diff.base_left == Class::Equal,
        diff.base_right == Class::Equal,
    ) {
        (true, true) => Origin::Base,
        (false, true) => Origin::Left,
        (true, false) => Origin::Right,
        (false, false) if diff.left_right == Class::Equal => Origin::Both,
        _ => Origin::Conflict,
    }
}

fn reason([base, left, right]: [Line<'_>; 3], diff: Differences) -> Cause {
    let (Some(a), Some(b)) = (left, right) else {
        return Cause::DeleteModify;
    };
    if a.text == b.text && a.ending == b.ending {
        Cause::LexicalContext
    } else if a.text == b.text {
        Cause::LineEnding
    } else if diff.left_right != Class::Important {
        Cause::EquivalentChanges
    } else if base.is_none() {
        Cause::ConcurrentInsertion
    } else {
        Cause::DifferentChanges
    }
}

impl Builder<'_> {
    fn emit(&mut self, mask: [bool; 3]) -> Result<(), Stop> {
        self.op.checkpoint(self.stats.rows)?;
        let before = self.pos;
        let lines = std::array::from_fn(|i| mask[i].then(|| &self.docs[i][before[i]]));
        let [base, left, right] = lines;
        let options = self.rules.options();
        let difference = |a: Line<'_>, b: Line<'_>| match (a, b) {
            (Some(x), Some(y)) => classify(x, y, options),
            (Some(x), None) | (None, Some(x)) => orphan(x, options),
            _ => Class::Equal,
        };
        let differences = Differences {
            base_left: difference(base, left),
            base_right: difference(base, right),
            left_right: difference(left, right),
        };
        let origin = origin(differences);
        let cause = (origin == Origin::Conflict).then(|| reason(lines, differences));
        for (i, present) in mask.iter().enumerate() {
            self.pos[i] += usize::from(*present);
        }
        let [b, l, r] = self.pos;
        let ranges = Ranges {
            base: before[0]..b,
            left: before[1]..l,
            right: before[2]..r,
        };
        let row = self.stats.rows;
        self.stats.rows += 1;
        if let Some(last) = self.sections.last_mut()
            && last.origin == origin
            && last.cause == cause
            && last.differences == differences
            && last.ranges.base.is_empty() == ranges.base.is_empty()
            && last.ranges.left.is_empty() == ranges.left.is_empty()
            && last.ranges.right.is_empty() == ranges.right.is_empty()
        {
            last.ranges = last.ranges.through(&ranges);
            last.rows.end += 1;
        } else {
            self.op.reserve(size_of::<Section>())?;
            self.sections.push(Section {
                rows: row..row + 1,
                ranges,
                origin,
                differences,
                cause,
                conflict: None,
            });
        }
        Ok(())
    }

    fn align(
        &mut self,
        a: &[PreparedLine<'_>],
        b: &[PreparedLine<'_>],
        opts: MergeOptions,
        similarity: bool,
    ) -> Result<Vec<Edit>, ComparisonError> {
        let mut alignment = opts.alignment;
        alignment.max_work = alignment.max_work.saturating_sub(self.stats.work);
        let (script, trace) =
            self.rules
                .align_lines(a, b, opts.pairing, alignment, similarity, self.op)?;
        self.stats.work += trace.work;
        self.stats.dp_cells += trace.dp_cells;
        self.stats.standard_fallbacks += trace.standard_fallbacks;
        Ok(script)
    }
}

pub(super) fn compose(
    rules: &Rules,
    prepared: &[Prepared<'_>; 3],
    options: MergeOptions,
    similarity: bool,
    op: &Operation,
) -> Result<(Vec<Section>, MergeStats), ComparisonError> {
    let docs = prepared.each_ref().map(|p| p.lines.as_slice());
    let [base, left, right] = docs;
    let mut builder = Builder {
        op,
        rules,
        docs,
        pos: [0; 3],
        sections: Vec::new(),
        stats: MergeStats::default(),
    };
    let a = slots(
        base.len(),
        &builder.align(base, left, options, similarity)?,
        op,
    )?;
    let b = slots(
        base.len(),
        &builder.align(base, right, options, similarity)?,
        op,
    )?;
    op.stage(Stage::Merging)?;
    for (i, (x, y)) in a.into_iter().zip(b).enumerate() {
        let (l, r) = (&left[x.additions], &right[y.additions]);
        if !l.is_empty() && !r.is_empty() {
            builder.stats.insertion_alignments += 1;
            let script = builder.align(l, r, options, similarity)?;
            walk(&script, op, |a, b| builder.emit([false, a, b]))?;
        } else {
            for _ in 0..l.len() {
                builder.emit([false, true, false])?;
            }
            for _ in 0..r.len() {
                builder.emit([false, false, true])?;
            }
        }
        if i < base.len() {
            builder.emit([true, x.present, y.present])?;
        }
    }
    if builder.pos != docs.map(|d| d.len()) {
        return Err("incomplete merge alignment".into());
    }
    Ok((builder.sections, builder.stats))
}

/// Direct conflicts are contiguous runs of incompatible rows. In nearby mode
/// bridge changes separated by up to N aligned context rows. Shared changes
/// may lie inside a bridge but cannot trigger a conflict by themselves.
pub(super) fn conflicts(
    sections: &mut [Section],
    policy: ConflictPolicy,
    op: &Operation,
) -> Result<Vec<Conflict>, Stop> {
    let mut conflicts = vec![];
    let mut start = 0;
    while start < sections.len() {
        op.checkpoint(start)?;
        let active = |s: &Section| match policy {
            ConflictPolicy::Direct => s.origin == Origin::Conflict,
            ConflictPolicy::Nearby(_) => {
                matches!(s.origin, Origin::Left | Origin::Right | Origin::Conflict)
            }
        };
        if !active(&sections[start]) {
            start += 1;
            continue;
        }
        let gap = match policy {
            ConflictPolicy::Direct => 0,
            ConflictPolicy::Nearby(n) => n,
        };
        let mut last = start;
        let mut direct = sections[start].origin == Origin::Conflict;
        let mut opposite = false;
        for i in start + 1..sections.len() {
            op.checkpoint(i)?;
            if sections[i].rows.start - sections[last].rows.end > gap {
                break;
            }
            if active(&sections[i]) {
                last = i;
                direct |= sections[i].origin == Origin::Conflict;
                opposite |= sections[i].origin != sections[start].origin;
            }
        }
        if direct || opposite {
            op.reserve(size_of::<Conflict>())?;
            let id = conflicts.len() + 1;
            let ranges = sections[start].ranges.through(&sections[last].ranges);
            let kind = if direct {
                ConflictKind::Direct
            } else {
                ConflictKind::Nearby
            };
            for s in &mut sections[start..=last] {
                s.conflict = Some(id);
            }
            conflicts.push(Conflict {
                id,
                kind,
                ranges,
                sections: start..last + 1,
                resolution: None,
            });
        }
        start = last + 1;
    }
    Ok(conflicts)
}
