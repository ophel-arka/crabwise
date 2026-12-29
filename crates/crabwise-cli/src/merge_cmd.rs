use crate::{
    args::{Format, TextInputs},
    output_error, read_text_as,
};
use clap::{Args, ValueEnum};
use crabwise_core::{
    Encoding, Operation,
    merge::{ConflictPolicy, MergeOptions, RenderOptions, Resolution},
};
use crabwise_io::{Destination, label};
use std::{
    collections::HashSet,
    io::{self, Write},
    ops::Range,
    path::PathBuf,
    process::ExitCode,
};

#[derive(Args)]
#[command(
    after_help = "Exit codes: 0 merged, 1 unresolved (even with --markers), 2 error. Without --markers, unresolved conflicts leave stdout and the destination untouched."
)]
pub struct MergeArgs {
    /// Common ancestor of the two revisions.
    #[arg(long)]
    base: PathBuf,
    /// Input encoding of the common ancestor. Overrides --encoding.
    #[arg(long)]
    base_encoding: Option<crabwise_core::InputEncoding>,
    #[command(flatten)]
    text: TextInputs,
    /// Write to a separate file instead of stdout.
    #[arg(short = 'o', long)]
    output: Option<PathBuf>,
    /// Allow replacement of an existing output, never of any input.
    #[arg(long, requires = "output")]
    overwrite: bool,
    /// Include unresolved alternatives in CVS-style conflict markers.
    #[arg(long)]
    markers: bool,
    /// Nearby also flags opposing edits separated by at most N rows.
    #[arg(long, value_enum, default_value = "nearby")]
    conflicts: Policy,
    /// Maximum intervening rows for nearby conflicts (default 1).
    #[arg(long)]
    context_lines: Option<usize>,
    /// Select left, right, base, both, or combine (nearby only). Repeat for multiple conflicts.
    #[arg(long,value_name="ID=CHOICE",value_parser=parse_resolution)]
    resolve: Vec<(usize, Resolution)>,
    /// Override encoding agreement. UTF-16 includes a BOM unless -no-bom is specified.
    #[arg(long)]
    output_encoding: Option<Encoding>,
    /// Reject a larger encoded result before publication, including BOM and markers.
    #[arg(long)]
    max_output_bytes: Option<usize>,
    /// Format of the diagnostic report on stderr. stdout always carries merged bytes only.
    #[arg(long, value_enum, default_value = "text")]
    pub(crate) format: Format,
}

#[derive(ValueEnum, Clone, Copy)]
enum Policy {
    Direct,
    Nearby,
}

fn parse_resolution(s: &str) -> Result<(usize, Resolution), String> {
    let (id, choice) = s.split_once('=').ok_or("expected ID=CHOICE")?;
    let id = id.parse::<usize>().map_err(|_| "invalid conflict number")?;
    let choice = match choice {
        "left" => Resolution::Left,
        "right" => Resolution::Right,
        "base" => Resolution::Base,
        "both" => Resolution::Both,
        "combine" => Resolution::Combine,
        _ => return Err(format!("invalid resolution '{choice}'")),
    };
    Ok((id, choice))
}

fn lines(range: &Range<usize>) -> String {
    match range.len() {
        0 => format!("after {}", range.start),
        1 => (range.start + 1).to_string(),
        _ => format!("{}-{}", range.start + 1, range.end),
    }
}

impl MergeArgs {
    pub fn run(
        self,
        out: &mut impl Write,
        op: &Operation,
        limits: &crate::execution::Execution,
    ) -> Result<ExitCode, String> {
        let conflicts = match self.conflicts {
            Policy::Direct if self.context_lines.is_some() => {
                return Err("--context-lines requires --conflicts nearby".into());
            }
            Policy::Direct => ConflictPolicy::Direct,
            Policy::Nearby => ConflictPolicy::Nearby(self.context_lines.unwrap_or(1)),
        };
        let (rules, pairing, alignment) = self.text.merge_rules(&self.base)?;
        let encoding = self.output_encoding;
        let [lc, rc] = self.text.encodings.pair();
        let (left, right) = (&self.text.left, &self.text.right);
        let destination = self
            .output
            .as_ref()
            .map(|p| {
                Destination::prepare(p, [self.base.as_path(), left, right], self.overwrite, op)
                    .map_err(|e| format!("{}: {e}", p.display()))
            })
            .transpose()?;
        let (b, l, r) = (
            read_text_as(
                &self.base,
                self.base_encoding.unwrap_or(self.text.encodings.encoding).0,
                op,
            )?,
            read_text_as(left, lc, op)?,
            read_text_as(right, rc, op)?,
        );
        let mut merge = rules.merge_in(
            &b,
            &l,
            &r,
            MergeOptions {
                alignment,
                pairing,
                conflicts,
                encoding,
            },
            op,
        )?;
        let mut ids = HashSet::new();
        for (id, choice) in self.resolve {
            if !ids.insert(id) {
                return Err(format!("duplicate resolution for conflict {id}"));
            }
            merge.resolve(id, Some(choice))?;
        }
        let unresolved = merge.unresolved() != 0;
        let bytes = if !unresolved || self.markers {
            Some(merge.render_in(
                RenderOptions {
                    markers: self.markers,
                    left_label: &label(left),
                    right_label: &label(right),
                    max_bytes: self.max_output_bytes,
                },
                op,
            )?)
        } else {
            None
        };
        op.check()?;
        let mut err = io::BufWriter::new(crate::execution::Checked(op, io::stderr().lock()));
        if self.format == Format::Json {
            crate::execution::report(&mut err, "merge", limits, &merge)?;
        } else if unresolved {
            for c in merge.conflicts().iter().filter(|c| c.resolution.is_none()) {
                writeln!(
                    err,
                    "conflict {} ({:?}): base {}, left {}, right {}",
                    c.id,
                    c.kind,
                    lines(&c.ranges.base),
                    lines(&c.ranges.left),
                    lines(&c.ranges.right)
                )
                .map_err(output_error)?;
            }
            if !self.markers {
                writeln!(
                    err,
                    "No output written. Use --resolve ID=CHOICE or --markers."
                )
                .map_err(output_error)?;
            }
        }
        err.flush()
            .map_err(|e| format!("cannot write merge report: {e}"))?;
        drop(err);
        op.check()?;
        if let Some(data) = bytes {
            if let Some(target) = destination {
                target
                    .save(&data, op)
                    .map_err(|e| format!("cannot save merge: {e}"))?;
            } else {
                out.write_all(&data).map_err(output_error)?;
            }
        }
        Ok(if unresolved {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        })
    }
}
