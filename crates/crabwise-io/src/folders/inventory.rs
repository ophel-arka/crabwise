use super::*;
use regex::RegexSet;
use std::{
    collections::BTreeMap,
    fs::{self, Metadata},
    path::Path,
    time::UNIX_EPOCH,
};

pub(super) fn kind(meta: &Metadata) -> Kind {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Includes junctions, mount points and other reparse points.
        if meta.file_attributes() & 0x400 != 0 {
            return Kind::Link;
        }
    }
    if meta.is_symlink() {
        Kind::Link
    } else if meta.is_dir() {
        Kind::Directory
    } else if meta.is_file() {
        Kind::File
    } else {
        Kind::Special
    }
}

pub(super) fn modified(meta: &Metadata) -> Option<i128> {
    Some(match meta.modified().ok()?.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    })
}

pub(super) fn timestamp(path: &Path) -> Option<i128> {
    modified(&fs::symlink_metadata(path).ok()?)
}

/// Check the entire route, including links above a selected root. Do not
/// canonicalize first, as that would silently resolve the links to skip.
pub(super) fn check_dir(path: &Path) -> Result<(), String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    for dir in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        if kind(&meta) != Kind::Directory {
            return Err(format!(
                "{}: expected a directory without links or reparse points",
                dir.display()
            ));
        }
    }
    Ok(())
}

/// On Windows keep the common prefix of consecutive routes pinned with
/// non-delete-shared handles. Only the current chain is held, never a set of
/// previously visited subtrees. Fall back to rechecking unsupported filesystems.
#[derive(Default)]
pub(super) struct Route {
    #[cfg(windows)]
    held: Vec<(PathBuf, fs::File)>,
}

impl Route {
    pub(super) fn check(&mut self, dir: &Path) -> Result<(), String> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            if self.held.last().is_some_and(|(path, _)| path == dir) {
                return Ok(());
            }
            let path = std::path::absolute(dir).map_err(|e| e.to_string())?;
            let chain = path.ancestors().collect::<Vec<_>>();
            let shared = self
                .held
                .iter()
                .zip(chain.iter().rev())
                .take_while(|((held, _), next)| held == **next)
                .count();
            self.held.truncate(shared);
            for ancestor in chain.into_iter().rev().skip(shared) {
                // FILE_READ_ATTRIBUTES, share read/write, BACKUP_SEMANTICS
                // and OPEN_REPARSE_POINT. Never follow the leaf being checked.
                let Ok(handle) = fs::File::options()
                    .access_mode(0x80)
                    .share_mode(3)
                    .custom_flags(0x0220_0000)
                    .open(ancestor)
                else {
                    self.held.clear();
                    return check_dir(dir);
                };
                let meta = handle
                    .metadata()
                    .map_err(|e| format!("{}: {e}", ancestor.display()))?;
                if kind(&meta) != Kind::Directory {
                    return Err(format!(
                        "{}: directory replaced or linked",
                        ancestor.display()
                    ));
                }
                self.held.push((ancestor.to_owned(), handle));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        check_dir(dir)
    }
}

fn listed_metadata(child: &fs::DirEntry) -> std::io::Result<Metadata> {
    // On Windows a parent's listing can lag a directory's real write time
    // until the first visit to that directory. Polling relies on this stamp
    // even for filtered-out branches. Files still use the enumerated data.
    #[cfg(windows)]
    if child.file_type()?.is_dir() {
        return fs::symlink_metadata(child.path());
    }
    child.metadata()
}

fn differs(item: &Item, meta: &Metadata) -> bool {
    kind(meta) != item.kind
        || modified(meta) != item.modified_ns
        || item.size.is_some_and(|size| meta.len() != size)
}

#[cfg(not(windows))]
pub(super) fn changed<'a>(
    root: &Path,
    items: impl Iterator<Item = &'a Item>,
    op: &Operation,
) -> bool {
    for item in items {
        if op.check().is_err() {
            return false;
        }
        let Ok(meta) = fs::symlink_metadata(root.join(&item.path)) else {
            return true;
        };
        if differs(item, &meta) {
            return true;
        }
    }
    false
}

/// Windows returns attributes in the listing. Check each watched parent
/// once, with the same route guards as discovery. Directory timestamps
/// cover additions, and excluded names need no individual metadata calls.
#[cfg(windows)]
pub(super) fn changed<'a>(
    root: &Path,
    items: impl Iterator<Item = &'a Item>,
    op: &Operation,
) -> bool {
    use std::collections::HashMap;
    let mut parents = BTreeMap::<_, HashMap<_, _>>::new();
    for item in items {
        if op.check().is_err() {
            return false;
        }
        let (parent, name) = item.path.rsplit_once('/').unwrap_or(("", &item.path));
        parents.entry(parent).or_default().insert(name, item);
    }
    let mut route = Route::default();
    for (parent, mut expected) in parents {
        if op.check().is_err() {
            return false;
        }
        let dir = root.join(parent);
        if route.check(&dir).is_err() {
            return true;
        }
        let Ok(children) = fs::read_dir(dir) else {
            return true;
        };
        for child in children {
            if op.check().is_err() {
                return false;
            }
            let Ok(child) = child else { return true };
            let name = child.file_name();
            let Some(item) = name.to_str().and_then(|n| expected.remove(n)) else {
                continue;
            };
            let Ok(meta) = listed_metadata(&child) else {
                return true;
            };
            if differs(item, &meta) {
                return true;
            }
            if expected.is_empty() {
                break;
            }
        }
        if !expected.is_empty() {
            return true;
        }
    }
    false
}

struct Masks {
    include: RegexSet,
    exclude: RegexSet,
    fold: bool,
}

fn masks(patterns: &[String], fold: bool) -> Result<RegexSet, String> {
    let mut expressions = Vec::new();
    for pattern in patterns {
        let path = pattern.replace('\\', "/");
        let path = path.trim_end_matches('/');
        if path.is_empty() || path.starts_with('/') || path.split('/').any(|s| s == "..") {
            return Err(format!("expected a non-empty relative mask: {pattern:?}"));
        }
        let mut re = if path.contains('/') {
            r"\A".to_owned()
        } else {
            r"\A(?:.*/)?".to_owned()
        };
        let mut chars = path.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '*' if chars.next_if_eq(&'*').is_some() => {
                    re.push_str(if chars.next_if_eq(&'/').is_some() {
                        "(?:.*/)?"
                    } else {
                        ".*"
                    });
                }
                '*' => re.push_str("[^/]*"),
                '?' => re.push_str("[^/]"),
                c => re.push_str(&regex::escape(&c.to_string())),
            }
        }
        re.push_str(r"\z");
        expressions.push(re);
    }
    regex::RegexSetBuilder::new(expressions)
        .case_insensitive(fold)
        .dot_matches_new_line(true)
        .build()
        .map_err(|e| format!("invalid folder masks: {e}"))
}

type Candidate = (Item, Option<String>);
type Listing = BTreeMap<String, [Vec<Candidate>; 2]>;

impl Masks {
    fn list(
        &self,
        dir: &Path,
        prefix: &str,
        side: usize,
        entries: &mut Listing,
        op: &Operation,
        found: &mut impl FnMut(),
    ) -> Result<(), String> {
        let error = |e| format!("{}: {e}", dir.display());
        for child in fs::read_dir(dir).map_err(error)? {
            if op.check().is_err() {
                break;
            }
            let child = child.map_err(error)?;
            let raw = child.file_name();
            let name = raw.to_string_lossy();
            let path = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            if self.exclude.is_match(&path) {
                continue;
            }
            let key = if self.fold {
                name.to_lowercase()
            } else {
                name.into_owned()
            };
            let mut item = Item {
                path,
                kind: Kind::Unknown,
                size: None,
                modified_ns: None,
            };
            let problem = if raw.to_str().is_none() {
                Some("file name cannot be represented as UTF-8".into())
            } else {
                // Recheck live paths when descending and before and after reading pairs.
                match listed_metadata(&child) {
                    Ok(meta) => {
                        item.kind = kind(&meta);
                        item.size = (item.kind == Kind::File).then_some(meta.len());
                        item.modified_ns = modified(&meta);
                        None
                    }
                    Err(e) => Some(format!("{}: {e}", child.path().display())),
                }
            };
            let group = entries.entry(key).or_default();
            if group[0].is_empty() && group[1].is_empty() {
                found();
            }
            group[side].push((item, problem));
        }
        Ok(())
    }
}

fn entry(a: Option<Candidate>, b: Option<Candidate>, parent: Option<usize>, depth: usize) -> Entry {
    use Status::*;
    let path = a.as_ref().or(b.as_ref()).unwrap().0.path.clone();
    let mut error = None;
    let mut extract = |(item, problem): Candidate| {
        if problem.is_some() {
            error = problem;
        }
        item
    };
    let left = a.map(&mut extract);
    let right = b.map(extract);
    let kinds = [left.as_ref(), right.as_ref()].map(|i| i.map(|v| v.kind));
    let status = if error.is_some() {
        Error
    } else if kinds
        .iter()
        .any(|k| matches!(k, Some(Kind::Link | Kind::Special)))
    {
        Skipped
    } else {
        match kinds {
            [Some(_), None] => LeftOnly,
            [None, Some(_)] => RightOnly,
            [Some(Kind::Directory), Some(Kind::Directory)] => Directory,
            [Some(Kind::File), Some(Kind::File)] => Pending,
            _ => TypeConflict,
        }
    };
    let descendants = kinds.contains(&Some(Kind::Directory)).then(Counts::default);
    let criterion = if matches!(status, Pending | Error | Skipped) {
        Criterion::None
    } else {
        Criterion::Metadata
    };
    Entry {
        path,
        left,
        right,
        status,
        criterion,
        profile: None,
        binary: false,
        error,
        descendants,
        parent,
        depth,
    }
}

fn expand(
    list: Listing,
    stack: &mut Vec<Entry>,
    parent: Option<usize>,
    depth: usize,
    masks: &Masks,
    complete: bool,
) {
    for [mut a, mut b] in list.into_values().rev() {
        if a.len() > 1 || b.len() > 1 {
            // Never arbitrarily choose one of several files with the same folded name.
            let mut rows: Vec<_> = a
                .into_iter()
                .map(|v| entry(Some(v), None, parent, depth))
                .chain(b.into_iter().map(|v| entry(None, Some(v), parent, depth)))
                .collect();
            rows.sort_by(|x, y| y.path.cmp(&x.path));
            for mut row in rows {
                row.fail("ambiguous path with case-insensitive matching".into());
                stack.push(row);
            }
        } else {
            let mut row = entry(a.pop(), b.pop(), parent, depth);
            if row.descendants.is_none()
                && row.error.is_none()
                && !masks.include.is_empty()
                && !masks.include.is_match(&row.path)
            {
                continue;
            }
            if !complete {
                row.status = Status::Pending;
                row.criterion = Criterion::None;
            }
            stack.push(row);
        }
    }
}

// Directories are always traversed for inclusions. Keep the ancestors of
// included paths even when no directory itself matches "*.rs".
fn prune(report: &mut Report, masks: &Masks) {
    let entries = &mut report.entries;
    let mut keep = vec![false; entries.len()];
    for (i, e) in entries.iter().enumerate().rev() {
        keep[i] |= e.status == Status::Error || masks.include.is_match(&e.path);
        if keep[i]
            && let Some(p) = e.parent
        {
            keep[p] = true;
        }
    }
    let mut remap = vec![0; entries.len()];
    let (mut old, mut new) = (0, 0);
    entries.retain_mut(|e| {
        let retain = keep[old];
        if retain {
            remap[old] = new;
            new += 1;
            e.parent = e.parent.map(|p| remap[p]);
        } else {
            // A previously hidden directory can gain a matching file.
            for (i, item) in [e.left.take(), e.right.take()].into_iter().enumerate() {
                if let Some(item) = item.filter(|item| item.kind == Kind::Directory) {
                    report.hidden_dirs.push((i, item));
                }
            }
        }
        old += 1;
        retain
    });
}

pub(super) fn scan(
    config: &Config,
    report: &mut Report,
    op: &Operation,
    progress: &mut impl FnMut(Progress),
    preview: Option<impl FnOnce(Report)>,
) -> Result<(), String> {
    let fold = config.ignore_name_case;
    let masks = Masks {
        include: masks(&config.include, fold)?,
        exclude: masks(&config.exclude, fold)?,
        fold,
    };
    let mut stack = Vec::new();
    let mut routes = [Route::default(), Route::default()];
    let mut discovered = 0usize;
    let mut found = || {
        discovered += 1;
        if discovered.is_multiple_of(128) {
            progress(Progress::Discovering(discovered));
        }
    };
    let mut children =
        |paths: [Option<&str>; 2], parent, depth, stack: &mut Vec<Entry>| -> Result<(), String> {
            let mut listing = Listing::new();
            for (i, path) in paths.into_iter().enumerate() {
                if let Some(prefix) = path {
                    if op.check().is_err() {
                        break;
                    }
                    let dir = config.roots[i].join(prefix);
                    routes[i].check(&dir)?;
                    masks.list(&dir, prefix, i, &mut listing, op, &mut found)?;
                }
            }
            expand(listing, stack, parent, depth, &masks, op.check().is_ok());
            Ok(())
        };
    if config.roots.iter().any(|p| p.as_os_str().is_empty()) {
        return Err("select two folder roots".into());
    }
    report.root_times = config.roots.each_ref().map(|p| timestamp(p));
    if let Err(message) = children([Some(""), Some("")], None, 0, &mut stack) {
        let mut root = entry(
            Some((
                Item {
                    path: ".".into(),
                    kind: Kind::Directory,
                    size: None,
                    modified_ns: None,
                },
                Some(message),
            )),
            None,
            None,
            0,
        );
        root.left = None;
        report.entries.push(root);
        return Ok(());
    }
    // Include masks may prune an entire branch after discovery. Wait for
    // the real result in that case, rather than flashing unmatched folders.
    if let Some(publish) = preview
        && masks.include.is_empty()
        && op.check().is_ok()
        && stack
            .iter()
            .any(|e| e.descendants.is_some() || e.status == Status::Pending)
    {
        let mut top = Report {
            entries: stack.iter().rev().cloned().collect(),
            ..Default::default()
        };
        for row in &mut top.entries {
            if row.status == Status::Directory {
                row.status = Status::Pending;
                row.criterion = Criterion::None;
            }
        }
        top.aggregate();
        publish(top);
    }
    while let Some(mut row) = stack.pop() {
        if row.descendants.is_some() && !matches!(row.status, Status::Error | Status::Skipped) {
            if op.check().is_err() {
                row.status = Status::Pending;
                row.criterion = Criterion::None;
            } else {
                let paths = [row.left.as_ref(), row.right.as_ref()].map(|v| {
                    v.filter(|i| i.kind == Kind::Directory)
                        .map(|i| i.path.as_str())
                });
                if let Err(e) =
                    children(paths, Some(report.entries.len()), row.depth + 1, &mut stack)
                {
                    row.fail(e);
                }
            }
        }
        report.entries.push(row);
    }
    report.inventory_complete = op.check().is_ok();
    if !masks.include.is_empty() {
        prune(report, &masks);
    }
    Ok(())
}
