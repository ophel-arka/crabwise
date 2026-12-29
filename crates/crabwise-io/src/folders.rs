//! Read-only directory comparison. The same ordered inventory and verdicts are
//! consumed by the CLI and the virtualized desktop tree.
mod inventory;
mod pair;
use crabwise_core::{AlignmentOptions, Operation, Options, View};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub roots: [PathBuf; 2],
    pub ignore_name_case: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub text: Option<Text>,
}

impl Config {
    pub fn new(left: PathBuf, right: PathBuf) -> Self {
        Self {
            roots: [left, right],
            ignore_name_case: cfg!(windows),
            include: vec![],
            exclude: vec![],
            text: None,
        }
    }

    pub fn ignore_unimportant(&self) -> bool {
        self.text
            .as_ref()
            .is_some_and(|t| t.view.ignore_unimportant)
    }
}

#[derive(Clone, Debug)]
pub struct Text {
    pub encodings: [Option<crabwise_core::Encoding>; 2],
    pub profile: String,
    pub grammars: Vec<PathBuf>,
    pub library: crate::grammars::Session,
    pub options: Options,
    pub alignment: AlignmentOptions,
    pub view: View,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            encodings: [None; 2],
            profile: "auto".into(),
            grammars: vec![],
            library: Default::default(),
            options: Options::default(),
            alignment: AlignmentOptions::default(),
            view: View::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    File,
    Directory,
    Link,
    Special,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    /// Relative spelling on this side, always with forward separators.
    pub path: String,
    pub kind: Kind,
    pub size: Option<u64>,
    pub modified_ns: Option<i128>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Criterion {
    #[default]
    None,
    Metadata,
    Bytes,
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Directory,
    LeftOnly,
    RightOnly,
    TypeConflict,
    Identical,
    Equivalent,
    Different,
    Skipped,
    Error,
    Pending,
}

impl Status {
    pub const ALL: [Self; 10] = [
        Self::Directory,
        Self::LeftOnly,
        Self::RightOnly,
        Self::TypeConflict,
        Self::Identical,
        Self::Equivalent,
        Self::Different,
        Self::Skipped,
        Self::Error,
        Self::Pending,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::LeftOnly => "left_only",
            Self::RightOnly => "right_only",
            Self::TypeConflict => "type_conflict",
            Self::Identical => "identical",
            Self::Equivalent => "equivalent",
            Self::Different => "different",
            Self::Skipped => "skipped",
            Self::Error => "error",
            Self::Pending => "pending",
        }
    }

    pub fn changed(self, ignore_unimportant: bool) -> bool {
        matches!(
            self,
            Self::LeftOnly | Self::RightOnly | Self::TypeConflict | Self::Different
        ) || self == Self::Equivalent && !ignore_unimportant
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Changes,
    Issues,
    Only(Status),
}

impl std::str::FromStr for Filter {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "all" => Ok(Self::All),
            "changes" => Ok(Self::Changes),
            "issues" => Ok(Self::Issues),
            _ => Status::ALL
                .into_iter()
                .find(|status| status.as_str() == s.replace('-', "_"))
                .map(Self::Only)
                .ok_or_else(|| format!("unknown folder status: {s}")),
        }
    }
}

impl Filter {
    pub fn matches(self, status: Status, ignore_unimportant: bool) -> bool {
        match self {
            Self::All => true,
            Self::Changes => status.changed(ignore_unimportant),
            Self::Issues => matches!(status, Status::Error | Status::Skipped | Status::Pending),
            Self::Only(wanted) => status == wanted,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub directory: usize,
    pub left_only: usize,
    pub right_only: usize,
    pub type_conflict: usize,
    pub identical: usize,
    pub equivalent: usize,
    pub different: usize,
    pub skipped: usize,
    pub error: usize,
    pub pending: usize,
}

impl Counts {
    pub fn matching(self, filter: Filter, ignore: bool) -> usize {
        use Status::*;
        match filter {
            Filter::All => self.total(),
            Filter::Changes => self.changes(ignore),
            Filter::Issues => self.skipped + self.error + self.pending,
            Filter::Only(s) => match s {
                Directory => self.directory,
                LeftOnly => self.left_only,
                RightOnly => self.right_only,
                TypeConflict => self.type_conflict,
                Different => self.different,
                Identical => self.identical,
                Equivalent => self.equivalent,
                Skipped => self.skipped,
                Pending => self.pending,
                Error => self.error,
            },
        }
    }

    fn add(&mut self, status: Status, below: Self) {
        use Status::*;
        self.directory += below.directory + usize::from(status == Directory);
        self.left_only += below.left_only + usize::from(status == LeftOnly);
        self.right_only += below.right_only + usize::from(status == RightOnly);
        self.type_conflict += below.type_conflict + usize::from(status == TypeConflict);
        self.identical += below.identical + usize::from(status == Identical);
        self.equivalent += below.equivalent + usize::from(status == Equivalent);
        self.different += below.different + usize::from(status == Different);
        self.skipped += below.skipped + usize::from(status == Skipped);
        self.error += below.error + usize::from(status == Error);
        self.pending += below.pending + usize::from(status == Pending);
    }

    pub fn changes(self, ignore_unimportant: bool) -> usize {
        self.left_only
            + self.right_only
            + self.type_conflict
            + self.different
            + if ignore_unimportant {
                0
            } else {
                self.equivalent
            }
    }

    pub fn total(self) -> usize {
        self.changes(false)
            + self.directory
            + self.identical
            + self.skipped
            + self.error
            + self.pending
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub path: String,
    pub left: Option<Item>,
    pub right: Option<Item>,
    pub status: Status,
    pub criterion: Criterion,
    pub profile: Option<String>,
    pub binary: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub descendants: Option<Counts>,
    #[serde(skip)]
    pub parent: Option<usize>,
    #[serde(skip)]
    pub depth: usize,
}

impl Entry {
    pub fn files(&self) -> Option<[&Item; 2]> {
        let sides = [self.left.as_ref()?, self.right.as_ref()?];
        sides.iter().all(|i| i.kind == Kind::File).then_some(sides)
    }

    fn fail(&mut self, error: String) {
        self.status = Status::Error;
        self.error = Some(error);
    }
}

#[derive(Default, Debug, Serialize)]
pub struct Report {
    #[serde(skip)]
    pub profiles: Vec<String>,
    #[serde(skip)]
    hidden_dirs: Vec<(usize, Item)>,
    #[serde(skip)]
    root_times: [Option<i128>; 2],
    pub inventory_complete: bool,
    pub interrupted: Option<String>,
    pub counts: Counts,
    pub entries: Vec<Entry>,
}

impl Report {
    /// Lightweight invalidation for an open folder view. Directory timestamps
    /// cover new/removed files. Explicit refresh always rechecks actual bytes.
    pub fn changed_on_disk(&self, config: &Config, op: &Operation) -> bool {
        if self.interrupted.is_some() || !self.inventory_complete {
            return false;
        }
        for (i, root) in config.roots.iter().enumerate() {
            if inventory::check_dir(root).is_err()
                || self.root_times[i] != inventory::timestamp(root)
            {
                return true;
            }
        }
        config.roots.iter().enumerate().any(|(i, root)| {
            let visible = self
                .entries
                .iter()
                .filter_map(|e| {
                    if i == 0 {
                        e.left.as_ref()
                    } else {
                        e.right.as_ref()
                    }
                })
                .filter(|item| item.kind != Kind::Unknown);
            let hidden = self
                .hidden_dirs
                .iter()
                .filter_map(|(side, item)| (*side == i).then_some(item));
            inventory::changed(root, visible.chain(hidden), op)
        })
    }

    /// Matching entries plus their ancestors, with unfiltered totals.
    pub fn visible(&self, filter: Filter, ignore_unimportant: bool) -> Vec<usize> {
        if filter == Filter::All {
            return (0..self.entries.len()).collect();
        }
        let mut visible = vec![false; self.entries.len()];
        for (i, e) in self.entries.iter().enumerate().rev() {
            visible[i] |= filter.matches(e.status, ignore_unimportant);
            if visible[i]
                && let Some(p) = e.parent
            {
                visible[p] = true;
            }
        }
        visible
            .into_iter()
            .enumerate()
            .filter_map(|(i, show)| show.then_some(i))
            .collect()
    }

    pub fn exit_code(&self, ignore_unimportant: bool) -> u8 {
        if self.interrupted.is_some()
            || !self.inventory_complete
            || self.counts.error + self.counts.pending > 0
        {
            2
        } else {
            u8::from(self.counts.changes(ignore_unimportant) > 0)
        }
    }

    fn aggregate(&mut self) {
        for i in (0..self.entries.len()).rev() {
            let item = &self.entries[i];
            let below = item.descendants.unwrap_or_default();
            let status = item.status;
            if let Some(parent) = item.parent {
                self.entries[parent]
                    .descendants
                    .get_or_insert_default()
                    .add(status, below);
            } else {
                self.counts.add(status, below);
            }
        }
        debug_assert_eq!(self.counts.total(), self.entries.len());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Discovering(usize),
    Comparing { done: usize, total: usize },
}

pub fn compare(
    config: &Config,
    op: &Operation,
    notify: impl FnMut(Progress),
) -> Result<Report, String> {
    compare_with_preview(config, op, notify, None::<fn(Report)>)
}

/// Optionally publish the aligned top level before descending or reading
/// file pairs. The preview has no final verdicts for pairs or common folders.
/// Only the returned report is suitable for export and disk monitoring.
pub fn compare_with_preview(
    config: &Config,
    op: &Operation,
    mut notify: impl FnMut(Progress),
    preview: Option<impl FnOnce(Report)>,
) -> Result<Report, String> {
    let mut engine = pair::Engine::new(config)?;
    let mut report = Report {
        profiles: engine.profile_names(),
        ..Default::default()
    };
    notify(Progress::Discovering(0));
    inventory::scan(config, &mut report, op, &mut notify, preview)?;
    if report.inventory_complete {
        let total = report
            .entries
            .iter()
            .filter(|e| e.status == Status::Pending)
            .count();
        let mut done = 0;
        notify(Progress::Comparing { done, total });
        for entry in &mut report.entries {
            if op.check().is_err() {
                break;
            }
            if entry.status != Status::Pending {
                continue;
            }
            if let Err(message) = engine.check(entry, op) {
                if op.check().is_err() {
                    break;
                }
                entry.fail(message);
            }
            done += 1;
            notify(Progress::Comparing { done, total });
        }
    }
    if let Err(stop) = op.check() {
        report.interrupted = Some(stop.to_string());
    }
    report.aggregate();
    Ok(report)
}
