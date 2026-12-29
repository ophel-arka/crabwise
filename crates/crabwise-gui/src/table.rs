//! Selection and navigation use aligned indices even when rows are filtered.
use crabwise_core::{
    Operation,
    table::{Comparison, Config, Status},
};
use std::path::PathBuf;

pub struct Grid {
    pub data: Comparison,
    changed: Vec<usize>,
    pub filtered: bool,
    pub slot: usize,
    pub column: usize,
    pub side: usize,
}

impl Grid {
    pub fn open(paths: &[PathBuf; 2], cfg: &Config, op: &Operation) -> Result<Self, String> {
        let data = crabwise_io::table::open([&paths[0], &paths[1]], cfg, op)?;
        op.reserve(data.different_rows * size_of::<usize>())?;
        let mut changed = Vec::with_capacity(data.different_rows);
        for (i, row) in data.rows.iter().enumerate() {
            if i % 1024 == 0 {
                op.check()?;
            }
            if row.status != Status::Same {
                changed.push(i);
            }
        }
        let slot = changed.first().copied().unwrap_or_default();
        let mut m = Self {
            data,
            changed,
            filtered: false,
            slot,
            column: 0,
            side: 0,
        };
        m.select_change();
        Ok(m)
    }
    pub fn count(&self) -> usize {
        if self.filtered {
            self.changed.len()
        } else {
            self.data.rows.len()
        }
    }
    pub fn index(&self, slot: usize) -> Option<usize> {
        if self.filtered {
            self.changed.get(slot).copied()
        } else {
            (slot < self.count()).then_some(slot)
        }
    }
    pub fn selected(&self) -> Option<usize> {
        self.index(self.slot)
    }
    pub fn current_change(&self) -> Option<usize> {
        self.changed.binary_search(&self.selected()?).ok()
    }
    pub fn filter(&mut self, active: bool) {
        if active == self.filtered {
            return;
        }
        self.slot = if active {
            self.changed
                .partition_point(|&i| i < self.slot)
                .min(self.changed.len().saturating_sub(1))
        } else {
            self.selected().unwrap_or_default()
        };
        self.filtered = active;
        if active {
            self.select_change();
        }
    }
    fn select_change(&mut self) {
        if let Some(i) = self.selected() {
            let row = &self.data.rows[i];
            self.column = row.changes.first().copied().unwrap_or_default();
            self.side = usize::from(self.data.cell(i, self.column, 0).is_none());
        }
    }
    pub fn navigate(&mut self, next: bool) {
        let n = self.changed.len();
        if n == 0 {
            return;
        }
        let current = self.selected().unwrap_or_default();
        let at = if next {
            self.changed.partition_point(|&i| i <= current) % n
        } else {
            (self.changed.partition_point(|&i| i < current) + n - 1) % n
        };
        self.slot = if self.filtered { at } else { self.changed[at] };
        self.select_change();
    }
    pub fn select(&mut self, slot: usize, column: usize, side: usize) {
        self.slot = slot.min(self.count().saturating_sub(1));
        self.column = column.min(self.data.columns.len().saturating_sub(1));
        self.side = side.min(1);
    }
    /// Cap marker work independently of row count.
    pub fn marks(&self) -> impl Iterator<Item = (std::ops::Range<usize>, Status)> + '_ {
        self.changed
            .iter()
            .enumerate()
            .step_by(self.changed.len().div_ceil(1500).max(1))
            .map(|(s, &i)| {
                let v = if self.filtered { s } else { i };
                (v..v + 1, self.data.rows[i].status)
            })
    }
}
