//! The installed grammar library and immutable, per-comparison snapshots.
//! Only the desktop and an explicit CLI request opt into the user directory.
use crate::{Destination, config_dir};
use crabwise_core::{Grammar, GrammarRegistry, Operation};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, OnceLock},
};
use tempfile::{Builder, NamedTempFile};

const LIMIT: u64 = 1024 * 1024;

struct Original {
    name: &'static str,
    file: String,
    bytes: Vec<u8>,
}

static ORIGINALS: LazyLock<Vec<Original>> = LazyLock::new(|| {
    GrammarRegistry::originals()
        .iter()
        .map(|g| {
            let mut bytes = serde_json::to_vec_pretty(g).expect("serializable built-in grammar");
            bytes.push(b'\n');
            Original {
                name: &g.name,
                file: format!("{}.json", g.name),
                bytes,
            }
        })
        .collect()
});

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("expected a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("exceeds the 1 MiB grammar limit".into());
    }
    Ok(bytes)
}

fn json(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes)
        .map(|s| s.strip_prefix('\u{feff}').unwrap_or(s))
        .map_err(|e| e.to_string())
}

fn install_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().unwrap())?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Library {
    dir: PathBuf,
}

#[derive(Default, Debug)]
pub struct Catalog {
    registry: GrammarRegistry,
    pub errors: Vec<String>,
    pub modified: usize,
    pub names: Vec<String>,
}

impl Catalog {
    pub fn additions(&self) -> usize {
        self.names.len().saturating_sub(ORIGINALS.len())
    }

    fn problem(&mut self, path: &Path, err: impl std::fmt::Display) {
        self.errors.push(format!("{}: {err}", path.display()));
    }

    // Dependencies between files are independent of their filenames.
    // Inside each bundle keep the same ordered semantics as --grammar.
    fn resolve(&mut self, mut pending: Vec<(PathBuf, Vec<Grammar>)>) {
        while !pending.is_empty() {
            let before = self.registry.iter().count();
            let mut deferred = Vec::new();
            for (path, specs) in pending {
                if self.missing_parent(&specs).is_some() {
                    deferred.push((path, specs));
                    continue;
                }
                if let Err(e) = self.registry.add_bundle(specs) {
                    self.problem(&path, e);
                }
            }
            if deferred.is_empty() {
                break;
            }
            // Every deferred bundle has to wait for at least one unavailable
            // parent. If none became available there is no further progress.
            if self.registry.iter().count() == before {
                for (path, specs) in deferred {
                    if let Some(name) = self.missing_parent(&specs) {
                        self.problem(
                            &path,
                            format!("missing, cyclic or out-of-order grammar dependency '{name}'"),
                        );
                    }
                }
                break;
            }
            pending = deferred;
        }
    }

    fn missing_parent<'a>(&self, specs: &'a [Grammar]) -> Option<&'a str> {
        specs.iter().enumerate().find_map(|(i, g)| {
            g.extends.as_deref().filter(|&parent| {
                self.registry.get(parent).is_err() && !specs[..i].iter().any(|s| s.name == parent)
            })
        })
    }
}

impl Library {
    pub fn user() -> Option<Self> {
        config_dir().map(Self::at)
    }

    pub fn at(config: PathBuf) -> Self {
        Self {
            dir: config.join("grammars"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    pub fn session(&self) -> Session {
        Session(Some(Arc::new(Snapshot {
            library: self.clone(),
            catalog: OnceLock::new(),
        })))
    }

    fn directory(&self) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        if !fs::symlink_metadata(&self.dir)?.is_dir() {
            return Err(io::Error::other("expected a directory, not a link"));
        }
        Ok(())
    }

    fn files(
        &self,
        mut report: impl FnMut(io::Error),
    ) -> io::Result<BTreeMap<String, Vec<PathBuf>>> {
        self.directory()?;
        let mut files = BTreeMap::<String, Vec<PathBuf>>::new();
        for entry in fs::read_dir(&self.dir)? {
            match entry {
                Ok(entry) => {
                    let path = entry.path();
                    if is_json(&path) {
                        files
                            .entry(filename(&path).to_ascii_lowercase())
                            .or_default()
                            .push(path);
                    }
                }
                Err(error) => report(error),
            }
        }
        Ok(files)
    }

    fn collect(&self, catalog: &mut Catalog) -> io::Result<()> {
        let mut files = self.files(|e| catalog.problem(&self.dir, e))?;
        // Never silently pick one of two files differing only by case.
        for (name, paths) in &files {
            if paths.len() > 1 {
                catalog.problem(&self.dir, format!("duplicate grammar filename '{name}'"));
            }
        }
        for original in ORIGINALS.iter() {
            let path = if let Some(mut found) = files.remove(&original.file) {
                if found.len() != 1 {
                    continue;
                }
                found.pop().unwrap()
            } else {
                let path = self.dir.join(&original.file);
                match install_new(&path, &original.bytes) {
                    Ok(()) => continue,
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => path,
                    Err(e) => {
                        catalog.problem(&path, e);
                        continue;
                    }
                }
            };
            let result = read_entry(&path).and_then(|bytes| {
                if bytes != original.bytes {
                    catalog
                        .registry
                        .replace_original(original.name, json(&bytes)?)?;
                    catalog.modified += 1;
                }
                Ok(())
            });
            if let Err(e) = result {
                catalog.problem(&path, e);
            }
        }
        let mut pending = Vec::new();
        for path in files
            .into_values()
            .filter(|paths| paths.len() == 1)
            .flatten()
        {
            match read_entry(&path).and_then(|bytes| GrammarRegistry::parse_json(json(&bytes)?)) {
                Ok(specs) => pending.push((path, specs)),
                Err(e) => catalog.problem(&path, e),
            }
        }
        catalog.resolve(pending);
        Ok(())
    }

    pub fn scan(&self) -> Catalog {
        let mut catalog = Catalog::default();
        if let Err(e) = self.collect(&mut catalog) {
            catalog.problem(&self.dir, e);
        }
        catalog.names = catalog.registry.iter().map(|g| g.name.clone()).collect();
        catalog
    }

    /// Validate the exact bytes to be published, including collisions with
    /// existing profiles. A failed import must never displace a valid entry.
    pub fn import(&self, source: &Path) -> Result<PathBuf, String> {
        let perform = || -> Result<PathBuf, String> {
            if !is_json(source) {
                return Err("choose a .json file".into());
            }
            let name = filename(source);
            if ORIGINALS.iter().any(|g| g.file.eq_ignore_ascii_case(&name)) {
                return Err("this filename is reserved for an original grammar".into());
            }
            let bytes = read_entry(source)?;
            self.directory()
                .map_err(|e| format!("{}: {e}", self.dir.display()))?;
            let mut current = self.scan();
            for entry in fs::read_dir(&self.dir).map_err(|e| e.to_string())? {
                let path = entry.map_err(|e| e.to_string())?.path();
                if filename(&path).eq_ignore_ascii_case(&name) {
                    return Err(format!("'{}' already exists", path.display()));
                }
            }
            current.registry.add_json(json(&bytes)?)?;
            let dest = self.dir.join(source.file_name().unwrap());
            install_new(&dest, &bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
            Ok(dest)
        };
        perform().map_err(|err| format!("{}: {err}", source.display()))
    }

    /// Back up all modified originals before replacing any. Unrelated JSON
    /// files are never opened for writing, including invalid additions.
    pub fn restore(&self) -> Result<Option<PathBuf>, String> {
        let mut unreadable = None;
        let mut files = self
            .files(|err| unreadable = Some(err))
            .map_err(|e| format!("{}: {e}", self.dir.display()))?;
        if let Some(e) = unreadable {
            return Err(format!("{}: {e}", self.dir.display()));
        }
        let op = Operation::default();
        let mut backup: Option<PathBuf> = None;
        let mut pending = Vec::new();
        for original in ORIGINALS.iter() {
            let path = match files.remove(&original.file) {
                None => self.dir.join(&original.file),
                Some(mut paths) if paths.len() == 1 => paths.pop().unwrap(),
                Some(_) => {
                    return Err(format!(
                        "{}: duplicate grammar filename '{}'",
                        self.dir.display(),
                        original.file
                    ));
                }
            };
            // A read-only original that already matches needs no write access.
            if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                && crate::matches_bytes(&path, &original.bytes, &op)?
            {
                continue;
            }
            let target = Destination::prepare(&path, [], true, &op)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            if target.exists() {
                if backup.is_none() {
                    let root = self.dir.with_file_name("grammar-backups");
                    fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
                    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                        return Err(format!(
                            "{}: expected a backup directory, not a link",
                            root.display()
                        ));
                    }
                    let dir = Builder::new()
                        .prefix("originals-")
                        .tempdir_in(&root)
                        .map_err(|e| format!("{}: {e}", root.display()))?;
                    backup = Some(dir.keep());
                }
                let dest = backup.as_ref().unwrap().join(&original.file);
                let mut copy =
                    File::create_new(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
                File::open(&path)
                    .and_then(|mut source| io::copy(&mut source, &mut copy))
                    .and_then(|_| copy.sync_all())
                    .map_err(|e| format!("{}: {e}", dest.display()))?;
            }
            pending.push((path, target, &original.bytes));
        }
        for (path, target, bytes) in pending {
            target
                .save(bytes, &op)
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(backup)
    }
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn is_json(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}
fn read_entry(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("expected a regular JSON file, not a link or directory".into());
    }
    if meta.len() > LIMIT {
        return Err("exceeds the 1 MiB grammar limit".into());
    }
    read(path)
}

#[derive(Debug)]
struct Snapshot {
    library: Library,
    catalog: OnceLock<Catalog>,
}

/// Cloning an open request shares the original registry. A fresh request
/// creates another snapshot. The default never accesses the user profile.
#[derive(Clone, Debug, Default)]
pub struct Session(Option<Arc<Snapshot>>);

impl Session {
    pub fn library(&self) -> Option<&Library> {
        self.0.as_ref().map(|s| &s.library)
    }

    pub fn fresh(&self) -> Self {
        self.library().map_or_else(Self::default, Library::session)
    }
    pub fn catalog(&self) -> Option<&Catalog> {
        self.0
            .as_ref()
            .map(|s| s.catalog.get_or_init(|| s.library.scan()))
    }
    pub fn cached(&self) -> Option<&Catalog> {
        self.0.as_ref()?.catalog.get()
    }
    pub fn load(&self, files: &[PathBuf]) -> Result<GrammarRegistry, String> {
        let mut registry = self
            .catalog()
            .map(|c| c.registry.clone())
            .unwrap_or_default();
        for path in files {
            read(path)
                .and_then(|bytes| registry.add_json(json(&bytes)?))
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(registry)
    }
}
