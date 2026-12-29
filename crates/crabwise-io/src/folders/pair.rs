use super::*;
use crate::{equal_streams, read_buffer, resolve_profile};
use crabwise_core::{Document, GrammarRegistry, Outcome, Rules, TextError};
use std::{
    collections::HashMap,
    fs::{self, File, Metadata},
    path::Path,
};

struct Profiles {
    registry: GrammarRegistry,
    compiled: HashMap<String, Rules>,
}

impl Profiles {
    fn new(text: &Text) -> Result<Self, String> {
        let registry = text.library.load(&text.grammars)?;
        let mut profiles = Self {
            registry,
            compiled: HashMap::new(),
        };
        // Validate explicit rules even when the tree is empty.
        profiles.resolve(text, [Path::new(""), Path::new("")])?;
        Ok(profiles)
    }

    fn resolve(&mut self, text: &Text, [a, b]: [&Path; 2]) -> Result<(String, &Rules), String> {
        let profile = resolve_profile(&self.registry, &text.profile, a, b, None)?;
        let name = profile.name().to_owned();
        if !self.compiled.contains_key(&name) {
            let options = Options {
                profile,
                ..text.options.clone()
            };
            self.compiled
                .insert(name.clone(), Rules::with_registry(options, &self.registry)?);
        }
        let rules = &self.compiled[&name];
        Ok((name, rules))
    }
}

fn verify(path: &Path, item: &Item, meta: &Metadata) -> Result<(), String> {
    if inventory::kind(meta) != Kind::File
        || Some(meta.len()) != item.size
        || inventory::modified(meta) != item.modified_ns
    {
        Err(format!("{}: file changed since inventory", path.display()))
    } else {
        Ok(())
    }
}

fn check_path(path: &Path, item: &Item, route: &mut inventory::Route) -> Result<(), String> {
    route.check(path.parent().ok_or("missing parent directory")?)?;
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    verify(path, item, &meta)
}

impl Entry {
    /// Revalidate the inventory before handing files to a text comparison.
    pub fn checked_paths(&self, config: &Config) -> Result<[PathBuf; 2], String> {
        let [a, b] = self.files().ok_or("expected two regular files")?;
        let paths = [config.roots[0].join(&a.path), config.roots[1].join(&b.path)];
        let mut route = inventory::Route::default();
        check_path(&paths[0], a, &mut route)?;
        check_path(&paths[1], b, &mut route)?;
        Ok(paths)
    }
}

fn open(path: &Path, item: &Item, route: &mut inventory::Route) -> Result<File, String> {
    check_path(path, item, route)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: do not dereference a replaced leaf.
        options.custom_flags(0x0020_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    verify(
        path,
        item,
        &file
            .metadata()
            .map_err(|e| format!("{}: {e}", path.display()))?,
    )?;
    Ok(file)
}

pub(super) struct Engine<'a> {
    config: &'a Config,
    profiles: Option<Profiles>,
    routes: [inventory::Route; 2],
}

impl<'a> Engine<'a> {
    pub(super) fn profile_names(&self) -> Vec<String> {
        self.profiles
            .as_ref()
            .map(|p| p.registry.iter().map(|g| g.name.clone()).collect())
            .unwrap_or_default()
    }

    pub(super) fn new(config: &'a Config) -> Result<Self, String> {
        let profiles = config.text.as_ref().map(Profiles::new).transpose()?;
        Ok(Self {
            config,
            profiles,
            routes: Default::default(),
        })
    }

    pub(super) fn check(&mut self, row: &mut Entry, op: &Operation) -> Result<(), String> {
        let [a, b] = row.files().ok_or("invalid file pair")?;
        let left = self.config.roots[0].join(&a.path);
        let right = self.config.roots[1].join(&b.path);
        let paths = [left.as_path(), right.as_path()];
        let mut files = [
            open(&left, a, &mut self.routes[0])?,
            open(&right, b, &mut self.routes[1])?,
        ];
        let mut criterion = Criterion::Metadata;
        let mut profile = None;
        let mut binary = false;
        let mut status = Status::Different;
        if a.size == b.size {
            criterion = Criterion::Bytes;
            if equal_streams(files.each_mut(), paths, op)? {
                status = Status::Identical;
            }
        }
        // The same bytes may mean different text under per-side overrides.
        if (status == Status::Different
            || self
                .config
                .text
                .as_ref()
                .is_some_and(|t| t.encodings[0] != t.encodings[1]))
            && let (Some(text), Some(profiles)) = (&self.config.text, &mut self.profiles)
        {
            use std::io::Seek;
            let resolved = profiles.resolve(text, paths)?;
            let verdict = op.with_temporary_buffers(|| {
                let mut docs = Vec::with_capacity(2);
                for ((file, path), encoding) in files.iter_mut().zip(paths).zip(text.encodings) {
                    file.rewind()
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    match Document::decode_as_in(read_buffer(path, file, op)?, encoding, op) {
                        Ok(doc) => docs.push(doc),
                        Err(TextError::Stopped(e)) => return Err(e.into()),
                        Err(_) => return Ok(None),
                    }
                }
                let cmp =
                    resolved
                        .1
                        .compare_in(&docs[0], &docs[1], text.view, text.alignment, op)?;
                Ok(Some(cmp.outcome))
            })?;
            if let Some(outcome) = verdict {
                criterion = Criterion::Text;
                profile = Some(resolved.0);
                status = match outcome {
                    Outcome::Identical => Status::Identical,
                    Outcome::Equivalent => Status::Equivalent,
                    Outcome::Different => Status::Different,
                };
            } else {
                // Binary or unsupported encoding. The exact length/byte verdict stands.
                binary = true;
            }
        }
        for (((file, path), item), route) in
            files.iter().zip(paths).zip([a, b]).zip(&mut self.routes)
        {
            verify(
                path,
                item,
                &file
                    .metadata()
                    .map_err(|e| format!("{}: {e}", path.display()))?,
            )?;
            check_path(path, item, route)?;
        }
        op.check()?;
        row.status = status;
        row.criterion = criterion;
        row.profile = profile;
        row.binary = binary;
        Ok(())
    }
}
