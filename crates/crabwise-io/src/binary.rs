//! Bounded, read-only binary input shared by the hex command and viewer.
use crate::read_buffer;
use crabwise_core::{
    Operation, Stage, Stop,
    binary::{self, Alignment, Comparison},
};
use std::{
    fs::{self, File, Metadata},
    path::Path,
};

#[derive(Debug)]
pub struct Pair {
    pub data: [Vec<u8>; 2],
    pub diff: Comparison,
}

impl Pair {
    pub fn open(paths: [&Path; 2], mode: Alignment, op: &Operation) -> Result<Self, String> {
        op.stage(Stage::Reading)?;
        let open = |p: &Path| -> Result<(File, Metadata), String> {
            let error = |e| format!("{}: {e}", p.display());
            if !fs::metadata(p).map_err(error)?.is_file() {
                return Err(format!("{}: expected a regular file", p.display()));
            }
            let file = File::open(p).map_err(error)?;
            let info = file.metadata().map_err(error)?;
            Ok((file, info))
        };
        let files = [open(paths[0])?, open(paths[1])?];
        let read = |s: usize| -> Result<Vec<u8>, String> {
            let (f, meta) = &files[s];
            if meta.len() > op.remaining_bytes() as u64 {
                return Err(Stop::Memory.into());
            }
            let data = read_buffer(paths[s], f, op)?;
            op.reserve(data.len())?;
            Ok(data)
        };
        let data = [read(0)?, read(1)?];
        for (i, (f, before)) in files.iter().enumerate() {
            let path = paths[i];
            let error = |e| format!("{}: {e}", path.display());
            if before.len() != data[i].len() as u64
                || [
                    f.metadata().map_err(error)?,
                    fs::metadata(path).map_err(error)?,
                ]
                .iter()
                .any(|after| {
                    !after.is_file()
                        || before.len() != after.len()
                        || before.modified().ok() != after.modified().ok()
                })
            {
                return Err(format!("{}: file changed during read", path.display()));
            }
        }
        let diff = binary::compare(&data[0], &data[1], mode, op)?;
        Ok(Self { data, diff })
    }
}
