//! Folder-only controls and background jobs. Kept off the diff/merge render path.
use super::*;
use crabwise_core::Cancellation;
use crabwise_gui::tree::Tree;
use crabwise_io::folders::{self as engine, Config, Filter, Progress, Status, Text};
use inspect::{Inspect, Panel};
mod actions;
mod layout;
#[cfg(test)]
pub(crate) mod smoke;

struct OptionsPanel {
    fields: [Entity<field::Field>; 2],
    picking_profile: bool,
    fold: bool,
    text_mode: bool,
    text: Text,
}

impl OptionsPanel {
    fn new(cfg: &Config, rules: &Text, cx: &mut Context<FolderView>) -> Self {
        let fields = [cfg.include.join("; "), cfg.exclude.join("; ")].map(|text| {
            cx.new(|cx| {
                let mut field = field::Field::new(cx);
                field.text = text;
                field
            })
        });
        Self {
            fields,
            picking_profile: false,
            fold: cfg.ignore_name_case,
            text_mode: cfg.text.is_some(),
            text: rules.clone(),
        }
    }
}

struct Scan {
    progress: Progress,
    preview: Option<engine::Report>,
}

impl Default for Scan {
    fn default() -> Self {
        Self {
            progress: Progress::Discovering(0),
            preview: None,
        }
    }
}

pub(super) struct FolderView {
    panel: Panel,
    config: Config,
    rules: Text,
    tree: Tree,
    jobs: Jobs,
    stop: Option<Cancellation>,
    progress: Arc<Mutex<Scan>>,
    watch: Option<Task<()>>,
    options: Option<OptionsPanel>,
    message: String,
}

impl FolderView {
    #[cfg(feature = "measure-gui")]
    pub(super) fn measured_rows(&self) -> (usize, bool) {
        (self.tree.visible.len(), self.jobs.busy())
    }

    pub(super) fn new(
        config: Config,
        filter: Filter,
        library: crabwise_io::grammars::Session,
        owner: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut v = Self {
            panel: Panel::new(owner, false, cx),
            rules: config.text.clone().unwrap_or_else(|| Text {
                library,
                ..Default::default()
            }),
            config,
            tree: Tree::new(filter),
            jobs: Jobs::default(),
            stop: None,
            progress: Arc::default(),
            watch: None,
            options: None,
            message: String::new(),
        };
        v.scan(cx);
        v
    }

    pub(super) fn resume(&mut self, cx: &mut Context<Self>) {
        self.panel.focus_next = true;
        self.scan(cx);
    }

    fn ready(&self) -> bool {
        self.config.roots.iter().all(|p| !p.as_os_str().is_empty())
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        self.watch = None;
        self.jobs.cancel();
        self.stop = None;
        self.message.clear();
        cx.notify();
        if !self.ready() {
            return;
        }
        let op = Operation::bounded();
        self.stop = Some(op.cancellation());
        let generation = self.jobs.begin(&op);
        let cfg = self.config.clone();
        // Keep the full tree, selection and scroll position on a refresh.
        // A new pair of roots starts with no rows and benefits from a preview.
        let initial = self.tree.report.entries.is_empty();
        let progress = Arc::new(Mutex::new(Scan::default()));
        self.progress = progress.clone();
        let current = progress.clone();
        let task = cx.background_spawn(async move {
            let preview = initial.then_some(|report| {
                if let Ok(mut p) = progress.lock() {
                    p.preview = Some(report);
                }
            });
            engine::compare_with_preview(
                &cfg,
                &op,
                |event| {
                    if let Ok(mut p) = progress.lock() {
                        p.progress = event;
                    }
                },
                preview,
            )
        });
        cx.spawn(async move |this, cx| {
            let mut delay = if initial { 24 } else { 130 };
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                delay = 130;
                if !this
                    .update(cx, |v, cx| {
                        if !v.jobs.busy() || !Arc::ptr_eq(&v.progress, &current) {
                            return false;
                        }
                        if let Some(top) = current.lock().unwrap().preview.take()
                            && v.stop.is_some()
                        {
                            v.tree.publish(top, v.config.ignore_unimportant());
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                if !v.jobs.accept(generation) {
                    return;
                }
                v.stop = None;
                match result {
                    Ok(report) => {
                        let monitor = report.inventory_complete && report.interrupted.is_none();
                        let before = v.tree.selected;
                        v.tree.publish(report, v.config.ignore_unimportant());
                        if v.tree.selected != before && !v.tree.visible.is_empty() {
                            v.panel
                                .scroll
                                .scroll_to_item(v.tree.selected, ScrollStrategy::Nearest);
                        }
                        if monitor {
                            v.monitor(cx);
                        }
                    }
                    Err(e) => {
                        v.tree = Tree::new(v.tree.filter);
                        v.message = e;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Only the active tree has a watcher. Check cheap attributes off the UI
    // thread. Re-entering from a diff or pressing F5 always verifies content.
    fn monitor(&mut self, cx: &mut Context<Self>) {
        let cfg = self.config.clone();
        let report = self.tree.report.clone();
        self.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let cfg = cfg.clone();
                let report = report.clone();
                let changed = cx
                    .background_executor()
                    .spawn(async move { report.changed_on_disk(&cfg, &Operation::default()) })
                    .await;
                if changed {
                    let _ = this.update(cx, |v, cx| v.scan(cx));
                    break;
                }
            }
        }));
    }

    fn set_options(&mut self, apply: bool, cx: &mut Context<Self>) {
        let Some(panel) = self.options.take() else {
            return;
        };
        self.panel.focus_next = true;
        if apply {
            let masks = |i: usize| {
                panel.fields[i]
                    .read(cx)
                    .text
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            };
            self.config.include = masks(0);
            self.config.exclude = masks(1);
            self.config.ignore_name_case = panel.fold;
            self.rules = panel.text;
            self.config.text = panel.text_mode.then(|| self.rules.clone());
            self.scan(cx);
        }
        cx.notify();
    }

    fn inspect(&mut self, table: bool, cx: &mut Context<Self>) {
        if self.jobs.busy() || !self.tree.can_open_hex() {
            return;
        }
        let Some(entry) = self.tree.current() else {
            return;
        };
        match entry.checked_paths(&self.config) {
            Ok(paths) => {
                self.watch = None;
                let _ = self.panel.owner.update(cx, |owner, cx| {
                    owner.show(
                        if table {
                            Start::Table(
                                paths,
                                crabwise_core::table::Config {
                                    encodings: self
                                        .config
                                        .text
                                        .as_ref()
                                        .map_or([None; 2], |t| t.encodings),
                                    ..Default::default()
                                },
                            )
                        } else {
                            Start::Hex(paths, Default::default())
                        },
                        cx,
                    )
                });
            }
            Err(error) => self.message = error,
        }
        cx.notify();
    }

    fn activate(&mut self, cx: &mut Context<Self>) {
        if self.tree.current().is_some_and(|e| e.descendants.is_some()) {
            self.tree.toggle();
        } else if self.tree.current().is_some_and(|e| e.binary) {
            self.inspect(false, cx);
        } else if self.tree.can_open() && !self.jobs.busy() {
            match self.tree.request(&self.config) {
                Ok(req) => {
                    self.watch = None;
                    let _ = self
                        .panel
                        .owner
                        .update(cx, |owner, cx| owner.inspect_pair(req, cx));
                }
                Err(e) => self.message = e,
            }
        }
        cx.notify();
    }

    fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.tree.filter(filter);
        if !self.tree.visible.is_empty() {
            self.panel
                .scroll
                .scroll_to_item(self.tree.selected, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        if self.options.as_ref().is_some_and(|o| o.picking_profile) {
            if k.key == "escape" {
                self.options.as_mut().unwrap().picking_profile = false;
            }
        } else if self.options.is_some() {
            match k.key.as_str() {
                "escape" => self.set_options(false, cx),
                "enter" => self.set_options(true, cx),
                _ => return,
            }
        } else {
            match k.key.as_str() {
                "escape" => self.cancel(cx),
                "enter" if ctrl => self.inspect(k.modifiers.shift, cx),
                "enter" => self.activate(cx),
                "left" | "right" => {
                    if let Some(e) = self.tree.current() {
                        if e.descendants.is_some() && self.tree.collapsed(e) == (k.key == "right") {
                            self.tree.toggle();
                        } else if k.key == "left"
                            && let Some(p) = e.parent
                            && let Ok(i) = self.tree.visible.binary_search(&p)
                        {
                            self.tree.selected = i;
                            self.panel.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
                        }
                    }
                }
                "up" | "down" | "home" | "end" if !self.tree.visible.is_empty() => {
                    let last = self.tree.visible.len() - 1;
                    self.tree.selected = match k.key.as_str() {
                        "up" => self.tree.selected.saturating_sub(1),
                        "down" => (self.tree.selected + 1).min(last),
                        "home" => 0,
                        _ => last,
                    };
                    self.panel
                        .scroll
                        .scroll_to_item(self.tree.selected, ScrollStrategy::Nearest);
                }
                _ => return,
            }
        }
        cx.notify();
        cx.stop_propagation();
        w.prevent_default();
    }
}
