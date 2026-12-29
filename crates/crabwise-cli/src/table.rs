use crate::{
    args::Format,
    execution::{self, Execution},
    output_error,
};
use clap::Args;
use crabwise_core::{Operation, Stage, table::*};
use std::{io::Write, path::PathBuf, process::ExitCode};

#[derive(Args)]
pub struct TableArgs {
    #[command(flatten)]
    encodings: crate::args::Encodings,
    left: PathBuf,
    right: PathBuf,
    /// auto (per file), comma, tab, semicolon, pipe or one ASCII character.
    #[arg(long, default_value = "auto")]
    delimiter: Delimiter,
    /// Treat the first record as column names (auto, yes, no).
    #[arg(long, default_value = "auto")]
    headers: Headers,
    /// Align columns by name with headers, otherwise by position (auto, name, position).
    #[arg(long, default_value = "auto")]
    columns: Columns,
    /// Align automatically (auto), use strict position or join by key (implied by --key).
    #[arg(long, default_value = "auto")]
    rows: Rows,
    /// Join on a header name or #N (1-based logical column). Repeat for composite keys.
    #[arg(long = "key", value_name = "COLUMN")]
    keys: Vec<String>,
    #[arg(long, value_enum, default_value = "text")]
    pub format: Format,
}
impl TableArgs {
    pub fn run(
        self,
        out: &mut impl Write,
        op: &Operation,
        limits: &Execution,
    ) -> Result<ExitCode, String> {
        let cfg = Config {
            encodings: self.encodings.pair(),
            delimiter: self.delimiter,
            headers: self.headers,
            columns: self.columns,
            rows: self.rows,
            keys: self.keys,
        };
        let result = crabwise_io::table::open([&self.left, &self.right], &cfg, op)?;
        op.stage(Stage::Rendering)?;
        if self.format == Format::Json {
            execution::report(out, "table", limits, &result)?;
        } else {
            for (j, col) in result
                .columns
                .iter()
                .enumerate()
                .filter(|(_, v)| v.status != ColumnStatus::Same)
            {
                let field = |s: usize| {
                    col.indices[s].map_or_else(
                        || "<missing>".into(),
                        |n| {
                            let name = result
                                .label(j, s)
                                .map_or_else(String::new, |v| format!(" {v:?}"));
                            format!("#{}{name}", n + 1)
                        },
                    )
                };
                writeln!(
                    out,
                    "column #{} {:?}  {} -> {}",
                    j + 1,
                    col.status,
                    field(0),
                    field(1)
                )
                .map_err(output_error)?;
            }
            for (i, row) in result
                .rows
                .iter()
                .enumerate()
                .filter(|(_, v)| v.status != Status::Same)
            {
                op.check()?;
                let line = |s: usize| {
                    row.indices[s].map_or_else(
                        || "-".into(),
                        |r| result.tables[s].records[r].line.to_string(),
                    )
                };
                writeln!(
                    out,
                    "L {} R {} {:?}{}",
                    line(0),
                    line(1),
                    row.status,
                    row.reason.map_or_else(String::new, |v| format!(" {v:?}"))
                )
                .map_err(output_error)?;
                for &j in &row.changes {
                    let value = |s| {
                        result
                            .cell(i, j, s)
                            .map_or_else(|| "<missing>".into(), |v| format!("{:?}", v.value))
                    };
                    let name = result
                        .label(j, 0)
                        .or_else(|| result.label(j, 1))
                        .unwrap_or("");
                    writeln!(out, "  #{} {name:?}  {} -> {}", j + 1, value(0), value(1))
                        .map_err(output_error)?;
                }
            }
            writeln!(
                out,
                "{:?} | {} / {} records | {} different rows ({} ambiguous) | {} different columns",
                result.alignment,
                result.tables[0].records.len(),
                result.tables[1].records.len(),
                result.different_rows,
                result.ambiguous_rows,
                result.different_columns
            )
            .map_err(output_error)?;
        }
        op.check()?;
        Ok(ExitCode::from(u8::from(result.different())))
    }
}
