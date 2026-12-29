//! Successful file sets in visual order. Never retain the merge output or document text.
use super::*;
use serde_json::{Value, json};
use std::{cell::RefCell, path::Path};

const LIMIT: usize = 8;
type Files = Vec<PathBuf>;

#[derive(Default)]
struct History {
    initial: Vec<Files>,
    opened: Vec<Files>,
    cleared: bool,
}

thread_local! {
    static HISTORY: RefCell<History> = RefCell::default();
}

fn parse(data: &Value) -> Vec<Files> {
    let Some(rows) = data["recent_sessions"].as_array() else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let paths = row.as_array()?;
            if !matches!(paths.len(), 2 | 3) {
                return None;
            }
            paths
                .iter()
                .map(|p| {
                    let path = PathBuf::from(p.as_str()?);
                    path.is_absolute().then_some(path)
                })
                .collect::<Option<Files>>()
        })
        .take(LIMIT)
        .collect()
}

fn eligible(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let git_temp = ["_BASE_", "_LOCAL_", "_REMOTE_", "_BACKUP_"]
        .iter()
        .any(|marker| {
            name.rsplit_once(marker)
                .is_some_and(|(_, tail)| tail.starts_with(|c: char| c.is_ascii_digit()))
        });
    !git_temp && path.to_str().is_some() && !path.starts_with(std::env::temp_dir())
}

impl History {
    fn record(&mut self, files: Files) {
        self.opened.retain(|prev| prev != &files);
        self.opened.insert(0, files);
        self.opened.truncate(LIMIT);
    }

    fn entries(&self, mut previous: Vec<Files>) -> Vec<Files> {
        if self.cleared {
            previous.clear();
        }
        previous.retain(|entry| !self.opened.contains(entry));
        self.opened
            .iter()
            .cloned()
            .chain(previous)
            .take(LIMIT)
            .collect()
    }
}

pub(super) fn load(data: &Value) {
    HISTORY.replace(History {
        initial: parse(data),
        ..History::default()
    });
}

pub(super) fn remember(req: &Request, base: Option<&Path>) {
    if !req.ready() {
        return;
    }
    let [l, r] = req.paths.each_ref();
    let files = std::iter::once(l.as_path())
        .chain(base)
        .chain([r.as_path()])
        .map(std::path::absolute)
        .collect::<std::io::Result<Files>>();
    if let Ok(files) = files
        && files.iter().all(|p| eligible(p))
    {
        HISTORY.with_borrow_mut(|h| h.record(files));
    }
}

pub(super) fn clear() {
    HISTORY.replace(History {
        cleared: true,
        ..History::default()
    });
}

pub(super) fn list() -> Vec<Files> {
    HISTORY.with_borrow(|h| h.entries(h.initial.clone()))
}

pub(super) fn changed() -> bool {
    HISTORY.with_borrow(|h| h.cleared || !h.opened.is_empty())
}

pub(super) fn save(data: &mut Value) {
    if changed() {
        data["recent_sessions"] = HISTORY.with_borrow(|h| json!(h.entries(parse(data))));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HISTORY, LIMIT, Request, Value, changed, clear, json, list, load, parse, remember, save,
    };
    #[test]
    fn history_merges_other_instances_and_never_resurrects_cleared_items() {
        let path = |n: usize| std::path::absolute(format!("source{n}.txt")).unwrap();
        let initial = json!({"recent_sessions":[[path(1),path(2)], [], ["relative","paths"]]});
        load(&initial);
        assert_eq!(list(), [vec![path(1), path(2)]]);
        let mut concurrent = json!({"recent_sessions":[[path(3),path(4)]]});
        HISTORY.with_borrow_mut(|h| {
            for _ in 0..2 {
                h.record(vec![path(1), path(5), path(2)]);
            }
        });
        save(&mut concurrent);
        assert_eq!(
            parse(&concurrent),
            [vec![path(1), path(5), path(2)], vec![path(3), path(4)]]
        );
        clear();
        save(&mut concurrent);
        assert!(parse(&concurrent).is_empty());
        for i in 0..12 {
            HISTORY.with_borrow_mut(|h| h.record(vec![path(1), path(i)]));
        }
        assert_eq!(list().len(), LIMIT);
    }

    #[test]
    fn incomplete_sessions_and_git_scratch_files_stay_private() {
        load(&Value::Null);
        remember(&Request::files("left.cpp".into(), Default::default()), None);
        let temp = std::env::temp_dir().join("left.cpp");
        remember(&Request::files(temp, "right.cpp".into()), None);
        remember(
            &Request::files("a_LOCAL_453.cpp".into(), "right.cpp".into()),
            None,
        );
        assert!(!changed());
    }
}
