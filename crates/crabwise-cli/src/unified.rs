use crabwise_core::{Document, Edit, EditKind};
use std::{
    io::{self, Write},
    ops::Range,
    path::Path,
};

pub fn write_diff(
    out: &mut impl Write,
    (old_path, left): (&Path, &Document),
    (new_path, right): (&Path, &Document),
    edits: &[Edit],
    context: usize,
) -> io::Result<()> {
    writeln!(out, "--- {}", label(old_path))?;
    writeln!(out, "+++ {}", label(new_path))?;

    let mut changes = edits
        .iter()
        .enumerate()
        .filter_map(|(i, e)| (e.kind != EditKind::Equal).then_some(i))
        .peekable();
    while let Some(first) = changes.next() {
        let mut last = first;
        // Join hunks whose context overlaps or touches. The intervening
        // unchanged rows have equal length on both sides.
        while let Some(&next) = changes.peek() {
            let gap = edits[next].left.start - edits[last].left.end;
            if gap > context.saturating_mul(2) {
                break;
            }
            last = next;
            changes.next();
        }
        let start = &edits[first];
        let end = &edits[last];
        let before = context.min(start.left.start);
        let after = context.min(left.line_count() - end.left.end);
        let old = start.left.start - before..end.left.end + after;
        let new = start.right.start - before..end.right.end + after;
        writeln!(out, "@@ -{} +{} @@", coordinates(&old), coordinates(&new))?;

        rows(out, ' ', left.slice(old.start..start.left.start))?;
        for edit in &edits[first..=last] {
            if edit.kind == EditKind::Equal {
                rows(out, ' ', left.slice(edit.left.clone()))?;
            } else {
                rows(out, '-', left.slice(edit.left.clone()))?;
                rows(out, '+', right.slice(edit.right.clone()))?;
            }
        }
        rows(out, ' ', left.slice(end.left.end..old.end))?;
    }
    Ok(())
}

fn label(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text.contains(|c: char| c.is_control() || matches!(c, ' ' | '"' | '\\')) {
        format!("{text:?}")
    } else {
        text.into_owned()
    }
}

pub(super) fn coordinates(lines: &Range<usize>) -> String {
    match lines.len() {
        0 => format!("{},0", lines.start),
        1 => (lines.start + 1).to_string(),
        n => format!("{},{n}", lines.start + 1),
    }
}

fn rows(out: &mut impl Write, prefix: char, text: &str) -> io::Result<()> {
    for line in text.split_inclusive('\n') {
        write!(out, "{prefix}{line}")?;
        if !line.ends_with('\n') {
            writeln!(out, "\n\\ No newline at end of file")?;
        }
    }
    Ok(())
}
