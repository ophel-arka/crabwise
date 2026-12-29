//! Local text inputs, grammar selection and guarded output publication.
pub mod binary;
pub mod folders;
pub mod grammars;
mod output;
pub mod table;
use crabwise_core::{Document, Encoding, GrammarRegistry, Operation, Profile, Stage};
pub use output::Destination;
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};

pub fn read_text(path: &Path, op: &Operation) -> Result<Document, String> {
    read_text_as(path, None, op)
}

pub fn read_text_as(
    path: &Path,
    encoding: Option<Encoding>,
    op: &Operation,
) -> Result<Document, String> {
    op.stage(Stage::Reading)?;
    let error = |err: io::Error| format!("{}: {err}", path.display());
    let file = File::open(path).map_err(error)?;
    Document::decode_as_in(read_buffer(path, file, op)?, encoding, op)
        .map_err(|err| format!("{}: {err}", path.display()))
}

fn read_buffer(path: &Path, mut file: impl Read, op: &Operation) -> Result<Vec<u8>, String> {
    let error = |err: io::Error| format!("{}: {err}", path.display());
    let mut bytes = Vec::new();
    let mut block = [0; 65536];
    loop {
        op.check()?;
        let n = file.read(&mut block).map_err(error)?;
        if n == 0 {
            break;
        }
        if n > op.remaining_bytes() - bytes.len() {
            return Err(crabwise_core::Stop::Memory.into());
        }
        bytes
            .try_reserve(n)
            .map_err(|_| "cannot allocate input buffer")?;
        bytes.extend_from_slice(&block[..n]);
    }
    Ok(bytes)
}

pub fn same_bytes(left: &Path, right: &Path, op: &Operation) -> Result<bool, String> {
    op.stage(Stage::Reading)?;
    let open = |p: &Path| File::open(p).map_err(|err| format!("{}: {err}", p.display()));
    equal_streams([open(left)?, open(right)?], [left, right], op)
}

/// Compare with the exact input snapshot, independent of how it was decoded.
pub fn matches_bytes(path: &Path, mut expected: &[u8], op: &Operation) -> Result<bool, String> {
    op.stage(Stage::Reading)?;
    let mut file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    equal_streams(
        [&mut file as &mut dyn Read, &mut expected],
        [path, path],
        op,
    )
}

fn equal_streams(
    files: [impl Read; 2],
    [left, right]: [&Path; 2],
    op: &Operation,
) -> Result<bool, String> {
    let [mut a, mut b] = files.map(BufReader::new);
    loop {
        op.check()?;
        let x = a
            .fill_buf()
            .map_err(|err| format!("{}: {err}", left.display()))?;
        let y = b
            .fill_buf()
            .map_err(|err| format!("{}: {err}", right.display()))?;
        let n = x.len().min(y.len());
        if n == 0 {
            return Ok(x.is_empty() && y.is_empty());
        }
        if !crabwise_core::identical(&x[..n], &y[..n]) {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

pub fn load_grammars(files: &[PathBuf]) -> Result<GrammarRegistry, String> {
    grammars::Session::default().load(files)
}

/// Resolve the application configuration once, never relative to a compared path.
pub fn config_dir() -> Option<PathBuf> {
    let var = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let root = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|p| p.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|p| p.join(".config")))
    }?;
    Some(root.join("Crabwise"))
}

pub fn resolve_profile(
    registry: &GrammarRegistry,
    requested: &str,
    left: &Path,
    right: &Path,
    base: Option<&Path>,
) -> Result<Profile, String> {
    let detect =
        |p: &Path| registry.for_extension(p.extension().and_then(|e| e.to_str()).unwrap_or(""));
    Ok(match requested {
        "auto" => {
            let a = detect(left);
            if a == detect(right) && base.is_none_or(|b| a == detect(b)) {
                a
            } else {
                Profile::Plain
            }
        }
        name => registry.profile(name)?,
    })
}

pub fn label(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .replace(['\n', '\r'], " ")
}

/// Limits each write to a cancellable block.
pub struct Checked<'a, W>(pub &'a Operation, pub W);

impl<W: Write> Write for Checked<'_, W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.check().map_err(io::Error::other)?;
        self.1.write(&data[..data.len().min(64 * 1024)])
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.check().map_err(io::Error::other)?;
        self.1.flush()
    }
}
