//! Presentation state for a folder session. The report stays immutable so a
//! background metadata check never has to lock or clone the full tree.
use crate::Request;
use crabwise_core::Pairing;
use crabwise_io::folders::{Config, Entry, Filter, Report, Status, Text};
use std::{collections::HashSet, sync::Arc};

pub fn rules(request: &Request) -> Text {
    Text {
        profile: request.profile.clone(),
        encodings: request.encodings,
        grammars: request.grammars.clone(),
        library: request.library.clone(),
        options: request.options.clone(),
        alignment: request.alignment,
        view: request.view(false),
    }
}

pub struct Tree {
    pub report: Arc<Report>,
    pub visible: Vec<usize>,
    pub filter: Filter,
    pub selected: usize,
    collapsed: HashSet<String>,
    ignore: bool,
}

impl Default for Tree {
    fn default() -> Self {
        Self {
            report: Arc::default(),
            visible: vec![],
            filter: Filter::All,
            selected: 0,
            collapsed: HashSet::new(),
            ignore: false,
        }
    }
}

impl Tree {
    pub fn new(filter: Filter) -> Self {
        Self {
            filter,
            ..Self::default()
        }
    }

    pub fn entry(&self, slot: usize) -> Option<&Entry> {
        self.report.entries.get(*self.visible.get(slot)?)
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entry(self.selected)
    }

    pub fn publish(&mut self, report: Report, ignore: bool) {
        let path = self.current().map(|e| e.path.clone());
        self.report = Arc::new(report);
        self.ignore = ignore;
        self.rebuild(path.as_deref());
    }

    pub fn filter(&mut self, filter: Filter) {
        let path = self.current().map(|e| e.path.clone());
        self.filter = filter;
        self.rebuild(path.as_deref());
    }

    pub fn collapsed(&self, e: &Entry) -> bool {
        self.collapsed.contains(&e.path)
    }

    pub fn has_collapsed(&self) -> bool {
        !self.collapsed.is_empty()
    }

    pub fn expand_all(&mut self, expand: bool) {
        let path = self.current().map(|e| {
            let mut selected = e;
            if !expand {
                while let Some(parent) = selected.parent {
                    selected = &self.report.entries[parent];
                }
            }
            selected.path.clone()
        });
        self.collapsed.clear();
        if !expand {
            self.collapsed.extend(
                self.report
                    .entries
                    .iter()
                    .filter(|e| e.descendants.is_some())
                    .map(|e| e.path.clone()),
            );
        }
        self.rebuild(path.as_deref());
    }

    pub fn toggle(&mut self) {
        let Some(e) = self.current() else { return };
        if e.descendants.is_none() {
            return;
        }
        let path = e.path.clone();
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path.clone());
        }
        self.rebuild(Some(&path));
    }

    fn rebuild(&mut self, path: Option<&str>) {
        self.visible = self.report.visible(self.filter, self.ignore);
        if !self.collapsed.is_empty() {
            let mut hidden_below = None;
            self.visible.retain(|&i| {
                let e = &self.report.entries[i];
                if hidden_below.is_some_and(|depth| e.depth > depth) {
                    return false;
                }
                hidden_below = self.collapsed.contains(&e.path).then_some(e.depth);
                true
            });
        }
        self.selected = path
            .and_then(|path| {
                self.visible
                    .iter()
                    .position(|&i| self.report.entries[i].path == path)
            })
            .unwrap_or(self.selected)
            .min(self.visible.len().saturating_sub(1));
    }

    pub fn can_open(&self) -> bool {
        self.can_open_hex() && self.current().is_some_and(|e| !e.binary)
    }

    pub fn can_open_hex(&self) -> bool {
        self.current().is_some_and(|e| {
            e.files().is_some()
                && matches!(
                    e.status,
                    Status::Identical | Status::Equivalent | Status::Different
                )
        })
    }

    pub fn request(&self, config: &Config) -> Result<Request, String> {
        if !self.can_open() {
            return Err("select a compared file pair".into());
        }
        let [a, b] = self.current().unwrap().checked_paths(config)?;
        let mut req = Request::files(a, b);
        if let Some(text) = &config.text {
            req.profile = text.profile.clone();
            req.encodings = text.encodings;
            req.grammars = text.grammars.clone();
            req.library = text.library.clone();
            req.alignment = text.alignment;
            req.options = text.options.clone();
            req.ignore_unimportant = text.view.ignore_unimportant;
            req.separate = text.view.pairing == Pairing::Separate;
        }
        Ok(req)
    }
}
