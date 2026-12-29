//! Two-way session state, asynchronous model replacement and edit history.
mod actions;
mod dialogs;
mod layout;
mod navigation;
mod save;

use super::*;
use codec_picker::Picker;
use crabwise_core::Encoding;
use save::PendingSave;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Line(i32, i32),
    Algorithm,
    Profile,
    Filters,
    Help,
}

#[derive(Clone, Copy)]
pub(super) enum Toggle {
    Changes,
    Minor,
    Whitespace,
    Case,
    Eol,
    Comments,
    Separate,
    ShowEndings,
}

#[derive(Clone)]
pub(super) enum Cmd {
    BackToFolders,
    Layout(ViewMode),
    ToggleTheme,
    Merge,
    Transfer(usize, usize),
    TransferLine(usize),
    Undo,
    Redo,
    Save(usize),
    SaveAs(usize),
    Open(Option<usize>),
    Swap,
    Reload,
    Cancel,
    Copy,
    SelectAll,
    Details,
    WordWrap,
    Navigate(bool),
    Menu(Menu),
    Algorithm(Algorithm),
    Profile(String),
    Toggle(Toggle),
}

enum Reposition {
    ChangeAtOrAfter(usize),
    AlignedRow(usize),
    Transfer {
        source: usize,
        line: Option<usize>,
        fallback: usize,
    },
}

impl Reposition {
    fn display(self, model: &Diff) -> usize {
        match self {
            Self::ChangeAtOrAfter(row) => {
                let i = model.starts.partition_point(|&start| start < row);
                model
                    .starts
                    .get(i)
                    .or_else(|| model.starts.last())
                    .copied()
                    .unwrap_or(row)
            }
            Self::AlignedRow(raw) => model
                .shown
                .partition_point(|&i| i < raw)
                .min(model.shown.len().saturating_sub(1)),
            Self::Transfer {
                source,
                line,
                fallback,
            } => line
                .and_then(|n| model.display_row_for_line(source, n))
                .unwrap_or(fallback),
        }
    }
}

pub(super) struct DiffView {
    pub(super) from_folders: bool,
    pub(super) commands: commands::Menus,
    pub(super) owner: WeakEntity<Workspace>,
    pub(super) focus_next: bool,
    pub(super) focus: FocusHandle,
    pub(super) find: find::Search,
    pub(super) request: Request,
    pub(super) jobs: Jobs,
    progress: Arc<Mutex<Stage>>,
    pub(super) model: Option<Rc<Diff>>,
    pub(super) message: String,
    message_key: Option<(&'static str, String)>,
    pub(super) changes: Option<Changes>,
    pub(super) dialog: Option<DiffDialog>,
    pub(super) saving: bool,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) flow: flow::Flow<2>,
    pub(super) connected: grid::connected::State,
    pub(super) panning: Option<flow::Drag>,
    pub(super) autoscroll: Option<flow::AutoScroll>,
    pub(super) menu: Option<Menu>,
    pub(super) active: usize,
    pub(super) side: usize,
    pub(super) selection: Option<Selection>,
    pub(super) dragging: bool,
    pub(super) resize: panes::Resize,
    pub(super) show_endings: bool,
    pub(super) details: bool,
    pub(super) column: usize,
    pub(super) copied: bool,
    pub(super) revision: u64,
}

pub(super) enum Leave {
    Close,
    Start(Box<Start>),
    Reload,
    Reopen(usize, Option<Encoding>),
    Open(Vec<PathBuf>, Option<usize>),
    Merge,
}

pub(super) enum DiffDialog {
    Encoding(Picker),
    Path(files::Editor),
    Leave(Leave),
    Overwrite(Box<PendingSave>),
}

impl DiffView {
    pub(super) fn new(
        request: Request,
        owner: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let mut this = Self {
            from_folders: false,
            commands: Default::default(),
            owner,
            focus_next: true,
            find: find::Search::new(&focus, cx),
            focus,
            request,
            jobs: Jobs::default(),
            progress: Arc::new(Mutex::new(Stage::Reading)),
            model: None,
            message: String::new(),
            message_key: None,
            changes: None,
            dialog: None,
            saving: false,
            scroll: UniformListScrollHandle::new(),
            flow: flow::Flow::default(),
            connected: Default::default(),
            panning: None,
            autoscroll: None,
            menu: None,
            active: 0,
            side: 0,
            selection: None,
            dragging: false,
            resize: panes::Resize::default(),
            show_endings: false,
            details: true,
            column: 0,
            copied: false,
            revision: 0,
        };
        this.reload(cx);
        this
    }

    fn leave(&mut self, start: Start, cx: &mut Context<Self>) {
        self.jobs.cancel();
        let _ = self.owner.update(cx, |owner, cx| owner.show(start, cx));
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.changes = None;
        self.recompute(Reposition::ChangeAtOrAfter(0), cx);
    }

    fn clear_grid(&mut self) {
        self.model = None;
        self.find.invalidate();
        self.active = 0;
        self.scroll = UniformListScrollHandle::new();
        self.flow = flow::Flow::default();
        self.connected = Default::default();
        self.panning = None;
        self.autoscroll = None;
        self.column = 0;
    }

    fn recompute(&mut self, position: Reposition, cx: &mut Context<Self>) {
        self.jobs.cancel();
        self.revision += 1;
        // A transfer changes alignment, but is not a navigation command.
        // Keep the live handle and its sub-row offset. Connected also needs
        // a real line in the unchanged pane when the block height changes.
        let keep_viewport = matches!(position, Reposition::Transfer { .. });
        if !keep_viewport {
            self.clear_grid();
        }
        self.message.clear();
        self.message_key = None;
        self.menu = None;
        self.copied = false;
        self.selection = None;
        self.dragging = false;
        cx.notify();
        if !self.request.ready() {
            if self.request.paths.iter().any(|p| !p.as_os_str().is_empty()) {
                self.set_message(
                    "diff-choose-the-second-file-to-start-comparing",
                    String::new(),
                );
            }
            return;
        }
        let mut req = self.request.clone();
        if let Some(changes) = &self.changes {
            req.encodings = changes.encodings().map(Some);
        }
        let stage = Arc::new(Mutex::new(Stage::Reading));
        self.progress = stage.clone();
        let op = Operation::bounded().with_progress(move |value| {
            if let Ok(mut stage) = stage.lock() {
                *stage = value;
            }
        });
        let generation = self.jobs.begin(&op);
        let bytes = self.changes.as_ref().map(Changes::bytes);
        let task = cx.background_spawn(async move {
            let model = match &bytes {
                Some(bytes) => Diff::compute_bytes(&req, bytes, &op),
                None => Diff::compute(&req, &op),
            }?;
            // Creating the saved snapshot can copy hundreds of MB. Keep it
            // off the window thread and publish only the accepted generation.
            op.check()?;
            let initial = bytes.is_none().then(|| Changes::new(&model));
            Ok::<_, String>((model, initial))
        });
        let revision = self.revision;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if !this
                    .update(cx, |this, cx| {
                        if this.revision != revision || !this.jobs.busy() {
                            return false;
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
            let _ = this.update(cx, |this, cx| {
                if !this.jobs.accept(generation) {
                    return;
                }
                match result {
                    Ok((model, initial)) => {
                        if let Some(changes) = initial {
                            recent::remember(&this.request, None);
                            this.changes = Some(changes);
                        }
                        let jump = matches!(position, Reposition::ChangeAtOrAfter(_));
                        if let Reposition::Transfer { source, .. } = position
                            && settings::mode() == ViewMode::Connected
                            && let Some(old) = &this.model
                        {
                            this.connected.after_transfer(
                                old,
                                &model,
                                source,
                                &this.flow,
                                &this.scroll,
                            );
                        }
                        let row = position.display(&model);
                        this.flow.invalidate();
                        this.find.invalidate();
                        this.model = Some(Rc::new(model));
                        if keep_viewport {
                            this.activate(row, this.side);
                        } else if jump {
                            this.select_change(row);
                        } else {
                            this.select(row, ScrollStrategy::Center);
                        }
                    }
                    Err(err) => {
                        this.clear_grid();
                        this.set_message("diff-comparison-failed", err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, side: Option<usize>, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: side.is_none(),
            prompt: Some(
                if side.is_some() {
                    tr("controls-choose-file-caption")
                } else {
                    tr("diff-open-one-or-two-files")
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| match result {
                Ok(Some(paths)) => this.open(paths, side, cx),
                Ok(None) => {}
                Err(e) => {
                    this.set_message("diff-open-failed", e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn open(
        &mut self,
        paths: Vec<PathBuf>,
        side: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.dialog.is_some() {
            return;
        }
        if !matches!(paths.len(), 1 | 2) {
            self.set_message("diff-select-at-most-two-files", String::new());
            cx.notify();
            return;
        }
        if paths.iter().any(|path| !path.is_file()) {
            self.set_message("controls-choose-an-existing-file", String::new());
            cx.notify();
            return;
        }
        if self.protect(Leave::Open(paths.clone(), side), cx) {
            return;
        }
        self.open_files(paths, side, cx);
    }

    pub(super) fn open_files(
        &mut self,
        paths: Vec<PathBuf>,
        side: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        match paths.as_slice() {
            [path] => {
                let side = side.unwrap_or_else(|| {
                    usize::from(
                        self.request.paths[1].as_os_str().is_empty()
                            && !self.request.paths[0].as_os_str().is_empty(),
                    )
                });
                self.request.open(side, path.clone());
            }
            [l, r] => {
                self.request.open(0, l.clone());
                self.request.open(1, r.clone());
            }
            _ => return,
        }
        Workspace::observe_files(&self.owner, &self.request.library, cx);
        self.reload(cx);
    }
}

impl DiffView {
    pub(super) fn set_message(&mut self, key: &'static str, detail: String) {
        self.message_key = Some((key, detail));
        self.translate_message();
    }

    pub(super) fn translate_message(&mut self) {
        if let Some((key, detail)) = &self.message_key {
            self.message = if detail.is_empty() {
                tr(key).to_owned()
            } else {
                let text = if *key == "diff-saved" {
                    detail.clone()
                } else {
                    crate::i18n::diagnostic(detail)
                };
                msg!(error_detail, title = tr(key), detail = text)
            };
        }
    }

    pub(super) fn dirty(&self, side: usize) -> bool {
        self.changes.as_ref().is_some_and(|c| c.dirty(side))
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.jobs.busy()
            && !self.saving
            && self.dialog.is_none()
            && self.changes.as_ref().is_some_and(Changes::can_undo)
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.jobs.busy()
            && !self.saving
            && self.dialog.is_none()
            && self.changes.as_ref().is_some_and(Changes::can_redo)
    }

    pub(super) fn transfer(&mut self, group: Option<usize>, source: usize, cx: &mut Context<Self>) {
        if self.jobs.busy() {
            return;
        }
        let (Some(model), Some(changes)) = (&self.model, &mut self.changes) else {
            return;
        };
        let changed = match group {
            Some(i) => changes.transfer(model, i, source),
            None => changes.transfer_line(model, self.active, source),
        };
        let changed = match changed {
            Ok(value) => value,
            Err(error) => {
                self.set_message("controls-transfer-failed", error);
                cx.notify();
                return;
            }
        };
        if changed {
            // A gutter click can target a different block than the selection.
            let row = group.map_or(self.active, |i| model.starts[i]);
            let position = Reposition::Transfer {
                source,
                line: model.row(row).line(source),
                fallback: row,
            };
            self.side = 1 - source;
            self.recompute(position, cx);
        }
    }

    pub(super) fn history(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.jobs.busy() {
            return;
        }
        if let Some(changes) = &mut self.changes {
            let changed = if redo { changes.redo() } else { changes.undo() };
            if changed {
                self.recompute(Reposition::ChangeAtOrAfter(self.active), cx);
            }
        }
    }
}
