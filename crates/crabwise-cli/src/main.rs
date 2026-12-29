mod args;
mod execution;
mod folders;
mod hex;
mod merge_cmd;
mod table;
mod unified;

use args::{Cli, Command, Format};
use clap::Parser;
use crabwise_core::{Class, Comparison, PreparedLine};
use crabwise_core::{EditKind, Pairing, Stage, diff_in};
use crabwise_io::{read_text_as, same_bytes};
use std::{
    io::{self, BufWriter, Write},
    process::ExitCode,
};

fn main() -> ExitCode {
    let mut out = BufWriter::new(io::stdout().lock());
    match run(&mut out).and_then(|code| {
        out.flush().map_err(output_error)?;
        Ok(code)
    }) {
        Ok(code) => code,
        Err(message) => {
            let _ = writeln!(io::stderr().lock(), "crabwise-cli: {message}");
            ExitCode::from(2)
        }
    }
}

fn output_error(error: io::Error) -> String {
    format!("cannot write stdout: {error}")
}

fn run(out: &mut impl Write) -> Result<ExitCode, String> {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) if !e.use_stderr() => {
            write!(out, "{e}").map_err(output_error)?;
            return Ok(ExitCode::SUCCESS);
        }
        Err(e) => return Err(e.to_string()),
    };
    let op = cli.execution.operation(cli.command.json())?;
    if let Command::Folders(args) = cli.command {
        // A stopped inventory still has a useful, serializable partial report.
        return args.run(out, &op, &cli.execution);
    }
    op.check()?;
    let out = &mut execution::Checked(&op, out);
    let (inputs, context) = match cli.command {
        Command::Hex(args) => return args.run(out, &op, &cli.execution),
        Command::Table(args) => return args.run(out, &op, &cli.execution),
        Command::Folders(_) => unreachable!(),
        Command::Merge(command) => return command.run(out, &op, &cli.execution),
        Command::Profiles { grammars, show } => {
            let registry = grammars.load(true)?;
            if let Some(name) = show {
                let spec = registry.get(&name)?;
                serde_json::to_writer_pretty(&mut *out, spec).map_err(|e| e.to_string())?;
                writeln!(out).map_err(output_error)?;
            } else {
                for spec in registry.iter() {
                    let ext = if spec.extensions.is_empty() {
                        "(explicit)".into()
                    } else {
                        spec.extensions.join(", ")
                    };
                    writeln!(out, "{:<14} {ext}", spec.name).map_err(output_error)?;
                }
            }
            return Ok(ExitCode::SUCCESS);
        }
        Command::Compare(inputs) => (inputs, None),
        Command::Diff {
            inputs,
            context_lines,
            ..
        } => (inputs, Some(context_lines)),
    };
    let (left, right) = (&inputs.text.left, &inputs.text.right);
    let rules = inputs.rules()?;
    let [lc, rc] = inputs.text.encodings.pair();
    let different = if rules.is_none() && context.is_none() && lc.is_none() && rc.is_none() {
        let same = same_bytes(left, right, &op)?;
        writeln!(out, "{}", if same { "identical" } else { "different" }).map_err(output_error)?;
        !same
    } else {
        let a = read_text_as(left, lc, &op)?;
        let b = read_text_as(right, rc, &op)?;
        if let Some((rules, view, alignment)) = rules {
            let comparison = rules.compare_in(&a, &b, view, alignment, &op)?;
            op.stage(Stage::Rendering)?;
            if inputs.format == Format::Json {
                execution::report(out, "comparison", &cli.execution, &comparison)?;
            } else if context.is_none() {
                writeln!(out, "{}", comparison.outcome.as_str()).map_err(output_error)?;
            } else if comparison.different() {
                write_report(out, &comparison).map_err(output_error)?;
            }
            comparison.different()
        } else {
            let changed = a.encoding() != b.encoding() || a.as_str() != b.as_str();
            op.check()?;
            if context.is_none() {
                writeln!(out, "{}", if changed { "different" } else { "identical" })
                    .map_err(output_error)?;
            } else if changed {
                let encodings = (a.encoding(), b.encoding());
                let (a, b) = (a.into_patch_view_in(&op)?, b.into_patch_view_in(&op)?);
                let edits = diff_in(&a, &b, Pairing::Separate, &op)?;
                op.stage(Stage::Rendering)?;
                if !encodings.0.is_utf8() || !encodings.1.is_utf8() {
                    writeln!(
                        out,
                        "# UTF-8 preview ({} -> {}), display only",
                        encodings.0, encodings.1
                    )
                    .map_err(output_error)?;
                }
                if edits.iter().any(|e| e.kind != EditKind::Equal) {
                    unified::write_diff(
                        out,
                        (left, &a),
                        (right, &b),
                        &edits,
                        context.unwrap_or_default(),
                    )
                    .map_err(output_error)?;
                }
            }
            changed
        }
    };
    op.check()?;
    Ok(if different {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn write_report(out: &mut impl Write, report: &Comparison) -> io::Result<()> {
    writeln!(
        out,
        "# Crabwise text report ({:?}, {:?}, similarity={}, filtered={})",
        report.algorithm,
        report.rules.profile,
        report.settings.similarity,
        report.view.ignore_unimportant
    )?;
    if report.encoding_changed && !report.view.ignore_unimportant {
        writeln!(
            out,
            "# encoding {} -> {}",
            report.left.encoding, report.right.encoding
        )?;
    }
    for row in &report.edits {
        if row.class == Class::Equal || !row.visible {
            continue;
        }
        let e = &row.edit;
        writeln!(
            out,
            "@@ -{} +{} @@ {:?}",
            unified::coordinates(&e.left),
            unified::coordinates(&e.right),
            row.class
        )?;
        for (marker, lines) in [
            ('-', &report.left.lines[e.left.clone()]),
            ('+', &report.right.lines[e.right.clone()]),
        ] {
            for PreparedLine { text, ending, .. } in lines {
                writeln!(out, "{marker}{text} [{ending:?}]")?;
            }
        }
    }
    Ok(())
}
