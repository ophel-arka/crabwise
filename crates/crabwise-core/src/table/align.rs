use super::*;
use std::collections::{HashMap, HashSet, VecDeque};

pub(super) fn columns(
    t: &[Table; 2],
    by_name: bool,
    op: &Operation,
) -> Result<Vec<Column>, String> {
    use ColumnStatus::*;
    let width = t[0].width + t[1].width;
    op.reserve(width * (size_of::<Column>() + 2 * size_of::<usize>()))?;
    op.scratch(width * 224)?;
    let mut names = HashMap::<&str, VecDeque<usize>>::new();
    let mut duplicates = HashSet::new();
    let mut seen = HashSet::new();
    if by_name {
        for (s, table) in t.iter().enumerate() {
            seen.clear();
            for i in 0..table.width {
                op.checkpoint(i)?;
                if let Some(name) = table.label(i).filter(|n| !n.is_empty()) {
                    if !seen.insert(name) {
                        duplicates.insert(name);
                    }
                    if s == 1 {
                        names.entry(name).or_default().push_back(i);
                    }
                }
            }
        }
    }
    let mut cols = Vec::with_capacity(width);
    let mut used = vec![false; t[1].width];
    for i in 0..t[0].width {
        op.checkpoint(i)?;
        let name = t[0].label(i);
        let right = if !by_name {
            (i < t[1].width).then_some(i)
        } else if let Some(n) = name.filter(|s| !s.is_empty()) {
            names.get_mut(n).and_then(VecDeque::pop_front)
        } else {
            (i < t[1].width && t[1].label(i).is_none_or(str::is_empty)).then_some(i)
        };
        if let Some(j) = right {
            used[j] = true;
        }
        let status = match right {
            None => LeftOnly,
            Some(_) if name.is_some_and(|n| duplicates.contains(n)) => Ambiguous,
            Some(j) if name != t[1].label(j) => Renamed,
            Some(j) if i != j => Moved,
            _ => Same,
        };
        cols.push(Column {
            indices: [Some(i), right],
            status,
        });
    }
    for (j, paired) in used.into_iter().enumerate() {
        if !paired {
            cols.push(Column {
                indices: [None, Some(j)],
                status: RightOnly,
            });
        }
    }
    Ok(cols)
}

fn keys(c: &Comparison, cfg: &Config) -> Result<Vec<usize>, String> {
    if cfg.rows == Rows::Key && cfg.keys.is_empty() {
        return Err("select at least one --key column".into());
    }
    if cfg.rows == Rows::Position && !cfg.keys.is_empty() {
        return Err("choose --key or --rows position".into());
    }
    let mut keys = Vec::new();
    for key in &cfg.keys {
        let col = if let Some(n) = selector(key) {
            n.checked_sub(1).filter(|&i| i < c.columns.len())
        } else {
            let mut candidates = (0..c.columns.len())
                .filter(|&i| c.label(i, 0) == Some(key) && c.label(i, 1) == Some(key));
            let found = candidates.next();
            if key.is_empty()
                || candidates.next().is_some()
                || found.is_some_and(|i| c.columns[i].status == ColumnStatus::Ambiguous)
            {
                return Err(format!("ambiguous column {key:?}, use #N"));
            }
            found
        }
        .ok_or_else(|| format!("unknown key column {key:?}"))?;
        if c.columns[col].indices.contains(&None) {
            return Err(format!("key {key:?} must exist in both tables"));
        }
        if keys.contains(&col) {
            return Err(format!("repeated key column {key:?}"));
        }
        keys.push(col);
    }
    Ok(keys)
}

type Pair = ([Option<usize>; 2], Option<Reason>);

fn key<'a>(c: &'a Comparison, side: usize, r: &'a Record) -> Result<Vec<&'a str>, Reason> {
    c.keys
        .iter()
        .map(|&k| {
            let i = c.columns[k].indices[side].unwrap();
            let v = r.cells.get(i).ok_or(Reason::MissingKey)?.value.as_str();
            if v.is_empty() {
                Err(Reason::EmptyKey)
            } else {
                Ok(v)
            }
        })
        .collect()
}

#[derive(Default)]
struct Occurrences {
    counts: [usize; 2],
    right: Option<usize>,
}
fn by_key(c: &Comparison, pairs: &mut Vec<Pair>, op: &Operation) -> Result<(), String> {
    let mut index = HashMap::<Vec<&str>, Occurrences>::new();
    for (s, t) in c.tables.iter().enumerate() {
        for (i, r) in t.records.iter().enumerate() {
            op.checkpoint(i)?;
            if let Ok(k) = key(c, s, r) {
                let item = index.entry(k).or_default();
                item.counts[s] += 1;
                if s == 1 {
                    item.right = Some(i);
                }
            }
        }
    }
    // Iterate in file order, never in hash order. A duplicate on either side
    // invalidates the entire group, including any unique counterpart.
    for (s, t) in c.tables.iter().enumerate() {
        for (i, r) in t.records.iter().enumerate() {
            op.checkpoint(i)?;
            let mut ids = [None, None];
            ids[s] = Some(i);
            let reason = match key(c, s, r) {
                Err(why) => Some(why),
                Ok(k) => {
                    let item = &index[&k];
                    if item.counts.iter().any(|&v| v > 1) {
                        Some(Reason::DuplicateKey)
                    } else if s == 1 && item.counts[0] == 1 {
                        continue;
                    } else {
                        ids[1] = item.right;
                        None
                    }
                }
            };
            pairs.push((ids, reason));
        }
    }
    Ok(())
}

fn positional(mut pos: [usize; 2], end: [usize; 2], pairs: &mut Vec<Pair>) {
    while pos != end {
        let ids = std::array::from_fn(|s| {
            let i = pos[s];
            if i == end[s] {
                None
            } else {
                pos[s] += 1;
                Some(i)
            }
        });
        pairs.push((ids, None));
    }
}

// A new record next to a modified one must not steal its counterpart.
// Refine only small gaps between exact anchors. Bound both the matrix and
// the volume of strings inspected, including very wide or multiline records.
fn gap(
    c: &Comparison,
    left_map: &[usize],
    start: [usize; 2],
    end: [usize; 2],
    pairs: &mut Vec<Pair>,
    op: &Operation,
) -> Result<(), String> {
    let [n, m] = [end[0] - start[0], end[1] - start[1]];
    let cost = |s: usize| {
        c.tables[s].records[start[s]..end[s]]
            .iter()
            .flat_map(|r| &r.cells)
            .map(|v| 16 + v.value.len())
            .sum::<usize>()
    };
    if n == 0
        || m == 0
        || n * m == 1
        || n * m > 16384
        || cost(0)
            .saturating_mul(m)
            .saturating_add(cost(1).saturating_mul(n))
            > 4 * 1024 * 1024
    {
        positional(start, end, pairs);
        return Ok(());
    }
    let size = (n + 1) * (m + 1);
    op.scratch(size * size_of::<u32>())?;
    let mut scores = vec![0u32; size];
    for i in (0..n).rev() {
        op.check()?;
        let a = &c.tables[0].records[start[0] + i].cells;
        for j in (0..m).rev() {
            let b = &c.tables[1].records[start[1] + j].cells;
            let shared = a
                .iter()
                .enumerate()
                .filter(|(k, v)| {
                    !v.value.is_empty()
                        && c.columns[left_map[*k]].indices[1]
                            .and_then(|idx| b.get(idx))
                            .is_some_and(|w| v.value == w.value)
                })
                .count();
            // Even two completely different rows can be a replacement.
            // One unchanged non-empty field can outweigh a small shift.
            let weight = 1 + (12 * shared / a.len().max(b.len())) as u32;
            let at = i * (m + 1) + j;
            scores[at] = (scores[at + m + 2] + weight)
                .max(scores[at + 1])
                .max(scores[at + m + 1]);
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        let at = i * (m + 1) + j;
        let (x, y) = (Some(start[0] + i), Some(start[1] + j));
        let ids = if scores[at] == scores[at + m + 1] {
            i += 1;
            [x, None]
        } else if scores[at] == scores[at + 1] {
            j += 1;
            [None, y]
        } else {
            i += 1;
            j += 1;
            [x, y]
        };
        pairs.push((ids, None));
    }
    positional([start[0] + i, start[1] + j], end, pairs);
    Ok(())
}

fn sequential(
    c: &Comparison,
    map: &[Vec<usize>; 2],
    pairs: &mut Vec<Pair>,
    op: &Operation,
) -> Result<(), String> {
    let ends = c.tables.each_ref().map(|t| t.records.len());
    let mut pos = [0, 0];
    if c.alignment == Rows::Auto {
        // Intern sparse rows by their actual values. A hash collision cannot
        // produce an anchor, and a missing cell differs from a present "".
        let mut ids = HashMap::new();
        let mut sequences = [Vec::new(), Vec::new()];
        for (s, t) in c.tables.iter().enumerate() {
            for (i, r) in t.records.iter().enumerate() {
                op.checkpoint(i)?;
                let mut values: Vec<_> = r
                    .cells
                    .iter()
                    .enumerate()
                    .map(|(j, cell)| (map[s][j], cell.value.as_str()))
                    .collect();
                values.sort_unstable_by_key(|x| x.0);
                let next = ids.len();
                sequences[s].push(*ids.entry(values).or_insert(next));
            }
        }
        drop(ids);
        // Bias equivalent transpositions toward consuming a left record first.
        let mut anchors = Vec::new();
        crate::myers::matches(&sequences[1], &sequences[0], op, |j, i, n| {
            anchors.push((i, j, n));
        })?;
        for (i, j, n) in anchors {
            gap(c, &map[0], pos, [i, j], pairs, op)?;
            pos = [i + n, j + n];
            positional([i, j], pos, pairs);
        }
        gap(c, &map[0], pos, ends, pairs, op)?;
    } else {
        positional(pos, ends, pairs);
    }
    Ok(())
}

pub(super) fn rows(c: &mut Comparison, cfg: &Config, op: &Operation) -> Result<(), String> {
    c.keys = keys(c, cfg)?;
    let count = c.tables.iter().map(|t| t.records.len()).sum::<usize>();
    let cells = c
        .tables
        .iter()
        .flat_map(|t| &t.records)
        .map(|r| r.cells.len())
        .sum::<usize>();
    op.reserve(count * (size_of::<Row>() + size_of::<Pair>()) + cells * 2 * size_of::<usize>())?;
    if c.alignment != Rows::Position {
        op.scratch(count * 160 + cells * size_of::<(usize, &str)>())?;
    }
    let mut map = c.tables.each_ref().map(|t| vec![0; t.width]);
    for (col, m) in c.columns.iter().enumerate() {
        for (s, index) in m.indices.iter().enumerate() {
            if let Some(j) = *index {
                map[s][j] = col;
            }
        }
    }
    let mut pairs = Vec::with_capacity(count);
    if c.keys.is_empty() {
        sequential(c, &map, &mut pairs, op)?;
    } else {
        by_key(c, &mut pairs, op)?;
    }
    c.rows = Vec::with_capacity(pairs.len());
    for (i, (indices, reason)) in pairs.into_iter().enumerate() {
        op.checkpoint(i)?;
        let mut changes = Vec::new();
        for (s, idx) in indices.iter().enumerate() {
            let Some(r) = *idx else { continue };
            let other = 1 - s;
            for (j, cell) in c.tables[s].records[r].cells.iter().enumerate() {
                let k = map[s][j];
                let counterpart = indices[other].and_then(|row| {
                    c.tables[other].records[row]
                        .cells
                        .get(c.columns[k].indices[other]?)
                });
                if counterpart.is_none_or(|v| s == 0 && v.value != cell.value) {
                    changes.push(k);
                }
            }
        }
        changes.sort_unstable();
        let status = match indices {
            _ if reason.is_some() => Status::Ambiguous,
            [None, _] => Status::RightOnly,
            [_, None] => Status::LeftOnly,
            _ if changes.is_empty() => Status::Same,
            _ => Status::Changed,
        };
        c.different_rows += usize::from(status != Status::Same);
        c.ambiguous_rows += usize::from(status == Status::Ambiguous);
        c.rows.push(Row {
            indices,
            status,
            reason,
            changes,
        });
    }
    Ok(())
}
