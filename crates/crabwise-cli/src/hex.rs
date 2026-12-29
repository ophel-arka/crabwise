use crate::{
    args::Format,
    execution::{self, Execution},
    output_error,
};
use clap::Args;
use crabwise_core::{
    Operation, Stage,
    binary::{Alignment, Kind},
};
use crabwise_io::binary::Pair;
use std::{io::Write, path::PathBuf, process::ExitCode};

#[derive(Args)]
pub struct HexArgs {
    left: PathBuf,
    right: PathBuf,
    /// Align shifted data automatically, or compare the same addresses (position).
    #[arg(long, default_value = "auto")]
    alignment: Alignment,
    #[arg(long, value_enum, default_value = "text")]
    pub format: Format,
}

impl HexArgs {
    pub fn run(
        self,
        out: &mut impl Write,
        op: &Operation,
        limits: &Execution,
    ) -> Result<ExitCode, String> {
        let Pair { data, diff } = Pair::open([&self.left, &self.right], self.alignment, op)?;
        op.stage(Stage::Rendering)?;
        if self.format == Format::Json {
            execution::report(out, "hex", limits, &diff)?;
        } else {
            for change in &diff.changes {
                let name = match change.kind {
                    Kind::Insert => "insert",
                    Kind::Delete => "delete",
                    Kind::Replace => "replace",
                };
                writeln!(
                    out,
                    "{name:<7} L {:08X}..{:08X}  R {:08X}..{:08X}",
                    change.left.start, change.left.end, change.right.start, change.right.end
                )
                .map_err(output_error)?;
                for (i, label) in ["L", "R"].into_iter().enumerate() {
                    let bytes = &data[i][change.range(i).clone()];
                    if bytes.is_empty() {
                        continue;
                    }
                    write!(out, "        {label}").map_err(output_error)?;
                    for byte in bytes.iter().take(16) {
                        write!(out, " {byte:02X}").map_err(output_error)?;
                    }
                    if bytes.len() > 16 {
                        write!(out, " ... (+{})", bytes.len() - 16).map_err(output_error)?;
                    }
                    writeln!(out).map_err(output_error)?;
                }
            }
            writeln!(
                out,
                "{} changes | {} / {} bytes | {:?} | {} positional fallbacks",
                diff.changes.len(),
                diff.sizes[0],
                diff.sizes[1],
                diff.alignment,
                diff.positional_fallbacks
            )
            .map_err(output_error)?;
        }
        op.check()?;
        Ok(ExitCode::from(u8::from(!diff.changes.is_empty())))
    }
}
