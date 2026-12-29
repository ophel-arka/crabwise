//! Bidirectional Myers on exact line IDs or bytes. Only the two current frontiers are needed.

use crate::{Operation, Stop};
use std::ops::Range;

enum Task {
    Search(Range<usize>, Range<usize>),
    Equal(usize, usize, usize),
}

/// Visit common runs in document order. An explicit stack keeps skewed splits
/// from consuming the thread stack. Unmatched gaps are handled by the caller.
pub(super) fn matches<T: Eq>(
    a: &[T],
    b: &[T],
    op: &Operation,
    mut emit: impl FnMut(usize, usize, usize),
) -> Result<(), Stop> {
    let mut tasks = vec![Task::Search(0..a.len(), 0..b.len())];
    while let Some(task) = tasks.pop() {
        op.check()?;
        let (mut left, mut right) = match task {
            Task::Equal(x, y, len) => {
                emit(x, y, len);
                continue;
            }
            Task::Search(left, right) => (left, right),
        };
        let prefix = a[left.clone()]
            .iter()
            .zip(&b[right.clone()])
            .take_while(|(x, y)| x == y)
            .count();
        if prefix > 0 {
            emit(left.start, right.start, prefix);
            left.start += prefix;
            right.start += prefix;
        }
        let suffix = a[left.clone()]
            .iter()
            .rev()
            .zip(b[right.clone()].iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        if suffix > 0 {
            left.end -= suffix;
            right.end -= suffix;
            tasks.push(Task::Equal(left.end, right.end, suffix));
        }
        // Even a single line can have multiple valid matches. Keep the same
        // overlap rule at every size instead of picking its first occurrence.
        if !left.is_empty()
            && !right.is_empty()
            && let Some((x, y)) = bisect(&a[left.clone()], &b[right.clone()], op)?
        {
            let (i, j) = (left.start + x, right.start + y);
            tasks.push(Task::Search(i..left.end, j..right.end));
            tasks.push(Task::Search(left.start..i, right.start..j));
        }
    }
    Ok(())
}

/// The ends already differ. A path with a match costs at most n + m - 2,
/// so if no overlap is found before ceil((n + m) / 2), the gap is disjoint.
fn bisect<T: Eq>(a: &[T], b: &[T], op: &Operation) -> Result<Option<(usize, usize)>, Stop> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let delta = n - m;
    let odd = delta % 2 != 0;
    let radius = (n + m + 1) / 2;
    let mut front = vec![-1; (2 * radius + 1) as usize];
    let mut back = front.clone();
    front[radius as usize] = 0;
    back[radius as usize] = 0;

    for d in 1..radius {
        for reverse in [false, true] {
            let (current, other) = if reverse {
                (&mut back, &front)
            } else {
                (&mut front, &back)
            };
            // k = x - y. At depth d there can be at most n removals and
            // m insertions. Neighbours belong to the previous (opposite) parity.
            let first = (-d).max(d - 2 * m);
            let last = d.min(2 * n - d);
            op.myers(((last - first) / 2 + 1) as usize)?;
            // Both passes visit *global* diagonals in ascending order. In
            // coordinates measured from EOF the global diagonal is delta - k.
            for step in (0..=last - first).step_by(2) {
                op.checkpoint(step as usize)?;
                let k = if reverse { last - step } else { first + step };
                let i = (radius + k) as usize;
                let remove = current[i - 1];
                let insert = current[i + 1];
                if remove < 0 && insert < 0 {
                    current[i] = -1;
                    continue;
                }
                let mut x = if remove < insert { insert } else { remove + 1 };
                let mut y = x - k;
                if x > n || y > m {
                    current[i] = -1;
                    continue;
                }
                while x < n && y < m {
                    op.checkpoint(x as usize)?;
                    let (u, v) = if reverse {
                        (n - 1 - x, m - 1 - y)
                    } else {
                        (x, y)
                    };
                    if a[u as usize] != b[v as usize] {
                        break;
                    }
                    x += 1;
                    y += 1;
                }
                current[i] = x;

                // Odd distances meet after the forward pass (d and d-1).
                // Even distances meet after the reverse pass (d and d).
                let opposite = delta - k;
                let other_depth = if reverse { d } else { d - 1 };
                if odd != reverse && opposite.abs() <= other_depth {
                    let reached = other[(radius + opposite) as usize];
                    if reached >= 0 && x + reached >= n {
                        let point = if reverse { (n - x, m - y) } else { (x, y) };
                        debug_assert!(point != (0, 0) && point != (n, m));
                        return Ok(Some((point.0 as usize, point.1 as usize)));
                    }
                }
            }
        }
    }
    Ok(None)
}
