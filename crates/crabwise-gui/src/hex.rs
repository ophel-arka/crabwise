//! Hex-view coordinates are independent of the window and of the row width.
use crabwise_core::{
    Operation,
    binary::{Alignment, Cell, Kind},
};
use crabwise_io::binary::Pair;
use std::{ops::Range, path::PathBuf};

pub struct Hex {
    pub pair: Pair,
    pub column: usize,
    pub side: usize,
    pub overview: Vec<(Range<usize>, Kind)>,
}

impl Hex {
    pub fn open(
        paths: &[PathBuf; 2],
        alignment: Alignment,
        op: &Operation,
    ) -> Result<Self, String> {
        let pair = Pair::open([&paths[0], &paths[1]], alignment, op)?;
        let diff = &pair.diff;
        let column = diff.changes.first().map_or(0, |c| c.column);
        let side = usize::from(diff.cell(column).is_some_and(|c| c.offsets[0].is_none()));
        // Limit painting cost in the minimap even if every other byte differs.
        let bin = diff.columns.div_ceil(1024).max(1);
        let mut overview: Vec<(Range<usize>, Kind)> = Vec::new();
        for (i, c) in diff.changes.iter().enumerate() {
            if i.is_multiple_of(1024) {
                op.check()?;
            }
            let end = c.column + c.width();
            if let Some((r, kind)) = overview.last_mut()
                && c.column / bin == r.start / bin
            {
                r.end = end;
                if c.kind != *kind {
                    *kind = Kind::Replace;
                }
            } else {
                overview.push((c.column..end, c.kind));
            }
        }
        Ok(Self {
            pair,
            column,
            side,
            overview,
        })
    }

    pub fn current(&self) -> Option<Cell> {
        self.pair.diff.cell(self.column)
    }

    pub fn select(&mut self, column: usize, side: usize) {
        self.column = column.min(self.pair.diff.columns.saturating_sub(1));
        self.side = if self.current().is_some_and(|c| c.offsets[side].is_none()) {
            1 - side
        } else {
            side
        };
    }

    pub fn seek(&mut self, side: usize, address: &str) -> bool {
        let s = address.trim();
        let value = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s);
        let Ok(offset) = usize::from_str_radix(value, 16) else {
            return false;
        };
        let Some(col) = self.pair.diff.column_for(side, offset) else {
            return false;
        };
        self.select(col, side);
        true
    }

    pub fn navigate(&mut self, forward: bool) {
        let edits = &self.pair.diff.changes;
        if edits.is_empty() {
            return;
        }
        let i = if forward {
            edits.partition_point(|c| c.column <= self.column) % edits.len()
        } else {
            let count = edits.partition_point(|c| c.column + c.width() <= self.column);
            count.checked_sub(1).unwrap_or(edits.len() - 1)
        };
        self.select(edits[i].column, self.side);
    }

    pub fn row(&self, index: usize, width: usize) -> Vec<Cell> {
        let start = index * width;
        (start..(start + width).min(self.pair.diff.columns))
            .filter_map(|column| self.pair.diff.cell(column))
            .collect()
    }
}

pub fn ascii(byte: u8) -> char {
    if (32..=126).contains(&byte) {
        byte as char
    } else {
        '·'
    }
}
