use clap::Args;
use crabwise_core::Operation;
pub use crabwise_io::Checked;
use serde::Serialize;
use std::{
    io::{self, Write},
    time::Duration,
};

#[derive(Args, Serialize)]
pub struct Execution {
    /// Cooperative timeout in milliseconds. Zero stops before reading any input.
    #[arg(long, global = true)]
    timeout_ms: Option<u64>,
    /// Budget for modeled text data and alignment buffers, in MiB (not process RSS).
    #[arg(long, global = true, default_value_t = Operation::DEFAULT_MEMORY_MIB)]
    max_memory_mib: usize,
    /// Maximum Myers frontier steps over the operation, including inline alignments.
    #[arg(long, global = true, default_value_t = Operation::DEFAULT_MYERS_WORK)]
    max_myers_work: u64,
    /// Print processing stages on stderr (text reports only).
    #[arg(long, global = true)]
    #[serde(skip)]
    pub progress: bool,
}

impl Execution {
    pub fn operation(&self, json: bool) -> Result<Operation, String> {
        if self.progress && json {
            return Err("--progress cannot be combined with a JSON report".into());
        }
        let bytes = self
            .max_memory_mib
            .checked_mul(1024 * 1024)
            .ok_or("memory budget too large")?;
        if bytes == 0 || self.max_myers_work == 0 {
            return Err("memory and Myers work limits must be positive".into());
        }
        let mut op = Operation::new(bytes, self.max_myers_work);
        if let Some(ms) = self.timeout_ms {
            op = op.with_timeout(Duration::from_millis(ms))?;
        }
        let token = op.cancellation();
        ctrlc::set_handler(move || token.cancel())
            .map_err(|e| format!("cannot install Ctrl+C handler: {e}"))?;
        if self.progress {
            op = op.with_progress(|stage| {
                let _ = writeln!(io::stderr().lock(), "crabwise-cli: stage {stage:?}");
            });
        }
        Ok(op)
    }
}

/// Keep report additions outside the payload so existing JSON readers can
/// continue to consume the fields they know. A schema bump denotes a break.
#[derive(Serialize)]
struct Report<'a, T> {
    schema_version: u32,
    kind: &'static str,
    limits: &'a Execution,
    #[serde(flatten)]
    data: &'a T,
}

pub fn report(
    out: &mut impl Write,
    kind: &'static str,
    limits: &Execution,
    data: &impl Serialize,
) -> Result<(), String> {
    serde_json::to_writer(
        &mut *out,
        &Report {
            schema_version: 1,
            kind,
            limits,
            data,
        },
    )
    .map_err(|e| format!("cannot write JSON: {e}"))?;
    writeln!(out).map_err(|e| format!("cannot write JSON: {e}"))
}
