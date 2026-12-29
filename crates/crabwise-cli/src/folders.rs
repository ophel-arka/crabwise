use crate::{
    args::{Format, TextInputs},
    execution::{self, Execution},
    output_error,
};
use clap::Args;
use crabwise_core::Operation;
use crabwise_io::folders::{self, Config, Counts, Entry, Filter, Progress};
use serde::Serialize;
use std::{
    io::{self, Write},
    process::ExitCode,
};

#[derive(Args)]
pub struct FolderArgs {
    #[command(flatten)]
    input: TextInputs,
    /// Compare changed text with language rules. Text options also enable this mode.
    #[arg(long)]
    text: bool,
    /// Count equivalent text separately but exclude it from changes and the exit code.
    #[arg(long)]
    ignore_unimportant: bool,
    /// Match relative names exactly or without case. Auto ignores case on Windows.
    #[arg(long,default_value="auto",value_parser=["auto","exact","ignore"])]
    name_case: String,
    /// Include file names or relative patterns (*, ?, **). Repeat for alternatives.
    #[arg(long, value_name = "GLOB")]
    include: Vec<String>,
    /// Exclude names or relative patterns, pruning matching subtrees. Repeatable.
    #[arg(long, value_name = "GLOB")]
    exclude: Vec<String>,
    /// Filter rows, retaining ancestors and original counts. Use all, changes, issues,
    /// identical, equivalent, different, left-only, right-only, type-conflict, directory, skipped, pending or error.
    #[arg(long, default_value = "all")]
    status: Filter,
    #[arg(long, value_enum, default_value = "text")]
    pub format: Format,
}

#[derive(Serialize)]
struct Payload<'a> {
    roots: &'a [std::path::PathBuf; 2],
    mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_encodings: Option<[Option<crabwise_core::Encoding>; 2]>,
    ignore_name_case: bool,
    ignore_unimportant: bool,
    include: &'a [String],
    exclude: &'a [String],
    inventory_complete: bool,
    interrupted: Option<&'a str>,
    counts: Counts,
    entries: Vec<&'a Entry>,
}

impl FolderArgs {
    pub fn run(
        self,
        out: &mut impl Write,
        op: &Operation,
        limits: &Execution,
    ) -> Result<ExitCode, String> {
        let text = self.input.folder_text(self.text, self.ignore_unimportant)?;
        let mut cfg = Config::new(self.input.left, self.input.right);
        cfg.text = text;
        cfg.ignore_name_case = match self.name_case.as_str() {
            "ignore" => true,
            "exact" => false,
            _ => cfg.ignore_name_case,
        };
        cfg.include = self.include;
        cfg.exclude = self.exclude;
        let result = folders::compare(&cfg, op, |event| {
            if !limits.progress {
                return;
            }
            match event {
                Progress::Discovering(n) => {
                    let _ = writeln!(io::stderr().lock(), "crabwise-cli: scanning {n}");
                }
                Progress::Comparing { done, total }
                    if done == total || done.is_multiple_of(128) =>
                {
                    let _ = writeln!(
                        io::stderr().lock(),
                        "crabwise-cli: comparing {done}/{total}"
                    );
                }
                _ => {}
            }
        })?;
        let rows = result.visible(self.status, self.ignore_unimportant);
        let counts = result.counts;
        let mode = if cfg.text.is_some() { "text" } else { "bytes" };
        if self.format == Format::Json {
            execution::report(
                out,
                "folders",
                limits,
                &Payload {
                    roots: &cfg.roots,
                    mode,
                    input_encodings: cfg
                        .text
                        .as_ref()
                        .map(|t| t.encodings)
                        .filter(|pair| *pair != [None; 2]),
                    ignore_name_case: cfg.ignore_name_case,
                    ignore_unimportant: self.ignore_unimportant,
                    include: &cfg.include,
                    exclude: &cfg.exclude,
                    inventory_complete: result.inventory_complete,
                    interrupted: result.interrupted.as_deref(),
                    counts,
                    entries: rows.iter().map(|&i| &result.entries[i]).collect(),
                },
            )?;
        } else {
            for i in rows {
                let e = &result.entries[i];
                let detail = e
                    .error
                    .as_deref()
                    .or(e.profile.as_deref())
                    .unwrap_or_default();
                write!(
                    out,
                    "{:<14} {:<9?} {}",
                    e.status.as_str(),
                    e.criterion,
                    e.path.escape_debug()
                )
                .map_err(output_error)?;
                if let Some(other) = &e.right
                    && other.path != e.path
                {
                    write!(out, " ↔ {}", other.path.escape_debug()).map_err(output_error)?;
                }
                if !detail.is_empty() {
                    write!(out, "  {detail}").map_err(output_error)?;
                }
                writeln!(out).map_err(output_error)?;
            }
            if let Some(stop) = &result.interrupted {
                writeln!(out, "Incomplete: {stop}").map_err(output_error)?;
            }
            writeln!(out,"{} entries, {} changes | {} identical, {} equivalent, {} different, {} left only, {} right only, {} type conflicts, {} directories, {} skipped, {} errors, {} pending",
                counts.total(),counts.changes(self.ignore_unimportant),counts.identical,counts.equivalent,counts.different,
                counts.left_only,counts.right_only,counts.type_conflict,counts.directory,counts.skipped,counts.error,counts.pending).map_err(output_error)?;
        }
        Ok(ExitCode::from(result.exit_code(self.ignore_unimportant)))
    }
}
