//! Read-only comparison of delimited records. All indexes are zero based,
//! except physical source lines and the #N selectors accepted from the user.
mod align;
mod parse;

use crate::{Document, Encoding, Operation, Stage};
use serde::Serialize;
use std::{ops::Range, str::FromStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Delimiter {
    #[default]
    Auto,
    Char(char),
}
impl FromStr for Delimiter {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Ok(match s {
            "auto" => Self::Auto,
            "tab" | "\\t" => Self::Char('\t'),
            "comma" => Self::Char(','),
            "semicolon" => Self::Char(';'),
            "pipe" => Self::Char('|'),
            _ if s.len() == 1 && s.is_ascii() && !matches!(s, "\0" | "\r" | "\n" | "\"") => {
                Self::Char(s.as_bytes()[0] as char)
            }
            _ => {
                return Err(
                    "expected auto, tab, comma, semicolon, pipe or one ASCII delimiter".into(),
                );
            }
        })
    }
}

macro_rules! mode {
    ($name:ident, $($id:ident = $text:literal),+) => {
        #[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize)]
        #[serde(rename_all="snake_case")]
        pub enum $name { #[default] Auto, $($id),+ }
        impl FromStr for $name {
            type Err = String;
            fn from_str(s: &str) -> Result<Self,String> {
                match s {
                    "auto" => Ok(Self::Auto),
                    $( $text => Ok(Self::$id), )+
                    _ => Err(concat!("expected auto", $(", ",$text),+).into()),
                }
            }
        }
    }
}
mode!(Headers, Yes = "yes", No = "no");
mode!(Columns, Name = "name", Position = "position");
mode!(Rows, Position = "position", Key = "key");

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// Per-input overrides used when opening the two files.
    pub encodings: [Option<Encoding>; 2],
    pub delimiter: Delimiter,
    pub headers: Headers,
    pub columns: Columns,
    pub rows: Rows,
    pub keys: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Cell {
    pub value: String,
    pub source_bytes: Range<usize>,
    pub line: usize,
    pub quoted: bool,
}
#[derive(Debug, Serialize)]
pub struct Record {
    pub line: usize,
    pub cells: Vec<Cell>,
}
#[derive(Debug, Serialize)]
pub struct Table {
    pub delimiter: char,
    pub encoding: Encoding,
    pub width: usize,
    pub header: Option<Record>,
    pub records: Vec<Record>,
}
impl Table {
    pub fn label(&self, index: usize) -> Option<&str> {
        Some(&self.header.as_ref()?.cells.get(index)?.value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnStatus {
    Same,
    LeftOnly,
    RightOnly,
    Moved,
    Renamed,
    Ambiguous,
}
#[derive(Debug, Serialize)]
pub struct Column {
    pub indices: [Option<usize>; 2],
    pub status: ColumnStatus,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Same,
    Changed,
    LeftOnly,
    RightOnly,
    Ambiguous,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    DuplicateKey,
    EmptyKey,
    MissingKey,
}
#[derive(Debug, Serialize)]
pub struct Row {
    pub indices: [Option<usize>; 2],
    pub status: Status,
    pub reason: Option<Reason>,
    /// Changed logical columns, including present fields of unpaired rows.
    pub changes: Vec<usize>,
}
#[derive(Debug, Serialize)]
pub struct Comparison {
    pub tables: [Table; 2],
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    pub by_name: bool,
    pub alignment: Rows,
    /// When nonempty, use these logical columns instead of sequential matching.
    pub keys: Vec<usize>,
    pub different_rows: usize,
    pub ambiguous_rows: usize,
    pub different_columns: usize,
}
impl Comparison {
    pub fn different(&self) -> bool {
        self.different_rows + self.different_columns > 0
    }
    pub fn cell(&self, row: usize, column: usize, side: usize) -> Option<&Cell> {
        let i = self.rows.get(row)?.indices[side]?;
        let j = self.columns.get(column)?.indices[side]?;
        self.tables[side].records[i].cells.get(j)
    }
    pub fn label(&self, column: usize, side: usize) -> Option<&str> {
        self.tables[side].label(self.columns.get(column)?.indices[side]?)
    }
}

pub fn compare(
    docs: [&Document; 2],
    hints: [bool; 2],
    config: &Config,
    op: &Operation,
) -> Result<Comparison, String> {
    op.stage(Stage::Table)?;
    let read = |s: usize| {
        parse::read(docs[s], config.delimiter, hints[s], op)
            .map_err(|e| format!("{}: {e}", ["left", "right"][s]))
    };
    let mut tables = [read(0)?, read(1)?];
    let named =
        config.columns == Columns::Name || config.keys.iter().any(|k| selector(k).is_none());
    let headers = match config.headers {
        Headers::Yes => true,
        Headers::No if named => return Err("named columns require headers".into()),
        Headers::No => false,
        Headers::Auto => named || tables.iter().any(parse::looks_like_header),
    };
    if headers {
        for t in &mut tables {
            if !t.records.is_empty() {
                t.header = Some(t.records.remove(0));
            }
        }
    }
    let by_name = headers && config.columns != Columns::Position;
    let columns = align::columns(&tables, by_name, op)?;
    let different_columns = columns
        .iter()
        .filter(|c| c.status != ColumnStatus::Same)
        .count();
    let mut result = Comparison {
        tables,
        columns,
        rows: Vec::new(),
        keys: Vec::new(),
        by_name,
        alignment: if config.keys.is_empty() {
            config.rows
        } else {
            Rows::Key
        },
        different_rows: 0,
        ambiguous_rows: 0,
        different_columns,
    };
    align::rows(&mut result, config, op)?;
    op.check()?;
    Ok(result)
}

fn selector(key: &str) -> Option<usize> {
    key.strip_prefix('#')?.parse().ok()
}
