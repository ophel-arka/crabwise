use super::{Block, Engine, Pairing, ResultOf, same};
use std::collections::HashMap;

enum Task {
    Search(Block),
    Pair(usize),
}

#[derive(Default)]
struct Occurrence {
    source: usize,
    repeated: bool,
    targets: usize,
}

fn use_standard(duplicates: usize, n: usize, m: usize) -> bool {
    duplicates > 1000 || n.max(m) > 5001
}

impl Engine<'_> {
    /// Build a strictly increasing subsequence of source indices in destination order.
    /// The smallest source tail wins at every length.
    fn anchors(&self, b: Block) -> ResultOf<(Vec<(usize, usize)>, usize)> {
        self.op.stage(super::Stage::Anchors)?;
        self.op
            .scratch((b.width() + b.height()).saturating_mul(128))?;
        let mut table = HashMap::new();
        let mut duplicates = 0;
        for (i, line) in self.left.iter().enumerate().take(b.end_x).skip(b.x) {
            self.op.checkpoint(i)?;
            if line.crc == u32::MAX {
                continue;
            }
            table
                .entry((line.crc, line.key.as_ref()))
                .and_modify(|entry: &mut Occurrence| {
                    entry.repeated = true;
                    duplicates += 1;
                })
                .or_insert(Occurrence {
                    source: i,
                    ..Default::default()
                });
        }
        let lookup = |j: usize| (self.right[j].crc, self.right[j].key.as_ref());
        for j in b.y..b.end_y {
            self.op.checkpoint(j)?;
            if let Some(entry) = table.get_mut(&lookup(j)) {
                entry.targets += 1;
            }
        }
        let mut tails = Vec::<usize>::new();
        let mut nodes = Vec::<(usize, usize, Option<usize>)>::new();
        for j in b.y..b.end_y {
            self.op.checkpoint(j)?;
            let Some(entry) = table.get(&lookup(j)) else {
                continue;
            };
            if entry.repeated || entry.targets != 1 {
                continue;
            }
            let i = entry.source;
            let k = tails.partition_point(|&t| nodes[t].0 < i);
            let prev = k.checked_sub(1).map(|p| tails[p]);
            if k == tails.len() {
                tails.push(nodes.len());
            } else {
                tails[k] = nodes.len();
            }
            nodes.push((i, j, prev));
        }
        let mut path = Vec::with_capacity(tails.len());
        let mut last = tails.last().copied();
        while let Some(t) = last {
            let (i, j, prev) = nodes[t];
            path.push((i, j));
            last = prev;
        }
        // Already in reverse order for the task stack.
        Ok((path, duplicates))
    }

    pub(super) fn patience(&mut self, initial: Block) -> ResultOf<()> {
        let mut tasks = vec![Task::Search(initial)];
        while let Some(task) = tasks.pop() {
            self.op.check()?;
            let mut b = match task {
                Task::Pair(n) => {
                    self.emit(n, n);
                    continue;
                }
                Task::Search(b) => b,
            };
            debug_assert_eq!(self.cursor(), (b.x, b.y));
            if b.empty_side() {
                self.remainder(b);
                continue;
            }
            self.charge(b.width() + b.height())?;
            let start = b.x;
            while !b.empty_side() && same(&self.left[b.x], &self.right[b.y]) {
                self.op.checkpoint(b.x)?;
                b.advance(1);
            }
            self.emit(b.x - start, b.x - start);
            let end = b.end_x;
            while !b.empty_side() && same(&self.left[b.end_x - 1], &self.right[b.end_y - 1]) {
                self.op.checkpoint(b.end_x)?;
                b.end_x -= 1;
                b.end_y -= 1;
            }
            if b.end_x < end {
                tasks.push(Task::Pair(end - b.end_x));
            }
            if b.empty_side() {
                self.remainder(b);
                continue;
            }
            let (anchors, duplicates) = self.anchors(b)?;
            if anchors.is_empty() {
                if !self.similarity {
                    if self.pairing == Pairing::Separate {
                        self.record("unpaired", b, None);
                        self.remainder(b);
                    } else {
                        self.position(b)?;
                    }
                } else if use_standard(duplicates, b.width(), b.height()) {
                    self.trace.standard_fallbacks += 1;
                    self.record(
                        if duplicates > 1000 {
                            "standard_duplicates"
                        } else {
                            "standard_length"
                        },
                        b,
                        None,
                    );
                    self.standard(b)?;
                } else {
                    self.dp(b, false)?;
                }
            } else {
                self.trace.patience_anchors += anchors.len();
                for (i, j) in anchors {
                    self.record(
                        "unique",
                        Block {
                            x: i,
                            y: j,
                            end_x: i + 1,
                            end_y: j + 1,
                        },
                        None,
                    );
                    if i + 1 != b.end_x || j + 1 != b.end_y {
                        tasks.push(Task::Search(Block {
                            x: i + 1,
                            y: j + 1,
                            ..b
                        }));
                    }
                    tasks.push(Task::Pair(1));
                    b = b.until(i, j);
                }
                if b.width() != 0 || b.height() != 0 {
                    tasks.push(Task::Search(b));
                }
            }
        }
        Ok(())
    }
}
