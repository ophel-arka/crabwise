//! GPUI three-way session. Blocking file and comparison work stays off the
//! window thread. Destructive transitions are routed through the same guard.
mod actions;
mod connected;
mod editor;
mod feedback;
use feedback::Feedback;
#[cfg(test)]
pub(super) mod git_test;
mod inputs;
mod layout;
mod result_map;
mod save;
mod scroll;
#[cfg(test)]
pub(crate) mod smoke;
use super::*;
use crabwise_core::{
    ComparisonError, Encoding,
    merge::{ConflictPolicy, Resolution},
};
use crabwise_gui::review::{Choice, Review, operation};
use editor::Editor;
use save::Save;
use std::path::Path;

const RAIL: f32 = 14.;
// Visual order is left, base, right. Swapping the first two slots also
// converts a document index back to its column in the layout.
const ORDER: [usize; 3] = [1, 0, 2];

fn source_widths(w: &Window) -> [f32; 3] {
    panes::sizes()
        .merge_widths((f32::from(w.viewport_size().width) - RAIL - 2. * connected::width()).max(0.))
}

const TAG_WIDTH: f32 = 200.;

/// Only horizontal guides at actual row boundaries pass over the text.
fn guide(
    bounds: Bounds<Pixels>,
    x: std::ops::Range<Pixels>,
    y: f32,
    ink: u32,
    dashed: bool,
    strong: bool,
    w: &mut Window,
) {
    let height = f32::from(bounds.size.height);
    let stroke = if strong { 1.5 } else { 1. };
    if height < stroke || !(0. ..=height).contains(&y) || x.start >= x.end {
        return;
    }
    let y = bounds.top() + px(y.clamp(stroke / 2., height - stroke / 2.));
    let mut path = PathBuilder::stroke(px(stroke));
    if dashed {
        path = path.dash_array(&[px(5.), px(4.)]);
    }
    path.move_to(point(x.start, y));
    path.line_to(point(x.end, y));
    if let Ok(path) = path.build() {
        let alpha = match (dashed, strong) {
            (true, true) => 0xda,
            (true, false) => 0xa0,
            (false, true) => 0x9a,
            (false, false) => 0x6a,
        };
        w.paint_path(path, rgba((ink << 8) | alpha));
    }
}

fn number_width(m: &Review) -> f32 {
    if m.input_rows() >= 10000 { 53. } else { 32. }
}

fn result_capacity(w: &Window) -> usize {
    flow::capacity(
        f32::from(w.viewport_size().width) - RAIL - result_map::width() - 67. - 9.,
        flow::advance(w),
    )
}

fn tag_columns(w: &Window) -> usize {
    (TAG_WIDTH / flow::advance(w)).ceil() as usize
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MergeCmd {
    ToggleTheme,
    Diff,
    Open(usize),
    Reload,
    RetryPatience,
    Policy,
    Grammar,
    Layout(ViewMode),
    ResultLayout,
    LinkScroll,
    WordWrap,
    Next(bool),
    Choose(Choice),
    Edit,
    NextAuto(bool),
    Undo,
    Redo,
    Save(bool),
    Encoding,
    SetEncoding(Encoding),
    Cancel,
    Confirm,
    Copy,
    Cut,
    Paste,
    SelectAll,
    Help,
}

enum Leave {
    Close,
    Start(Box<Start>),
    Diff,
    Replace(Box<MergeRequest>),
}
enum Dialog {
    Path(files::Editor),
    Grammar,
    Leave(Leave),
    Markers(bool),
    Overwrite(Box<Save>),
    Encoding(codec_picker::Picker),
    Help,
}
pub(super) struct MergeView {
    commands: commands::Menus,
    owner: WeakEntity<Workspace>,
    focus: FocusHandle,
    find: find::Search,
    pane: usize,
    focus_next: bool,
    req: MergeRequest,
    git: Option<git_merge::Session>,
    jobs: Jobs,
    highlight_jobs: Jobs,
    review: Option<Review>,
    auto_count: usize,
    resize: panes::Resize,
    source: UniformListScrollHandle,
    sources: flow::Flow<3>,
    connected: connected::State,
    linked: scroll::Link,
    output: flow::Flow<1>,
    panning: Option<flow::Drag>,
    autoscroll: Option<flow::AutoScroll>,
    result: UniformListScrollHandle,
    revision: usize,
    active: usize,
    column: usize,
    status: Feedback,
    editor: Editor,
    editing: bool,
    input: inputs::InputSelection,
    menu: Option<Point<Pixels>>,
    result_column: usize,
    dialog: Option<Dialog>,
    saving: bool,
}

impl MergeView {
    pub(super) fn diagnostic_state(&self) -> (Algorithm, bool, bool) {
        (
            self.req.diff.alignment.algorithm,
            self.jobs.busy(),
            self.git.is_some(),
        )
    }

    #[cfg(feature = "measure-gui")]
    pub(super) fn measured_conflicts(&self) -> Option<usize> {
        self.review.as_ref().map(Review::unresolved)
    }

    #[cfg(feature = "measure-gui")]
    pub(super) fn measured_scroll(&self) -> Option<&UniformListScrollHandle> {
        self.review.as_ref().map(|_| &self.source)
    }

    pub fn new(req: MergeRequest, owner: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let mut this = Self {
            commands: Default::default(),
            owner,
            req,
            git: None,
            find: find::Search::new(&focus, cx),
            pane: 1,
            focus,
            focus_next: true,
            jobs: Jobs::default(),
            highlight_jobs: Jobs::default(),
            resize: panes::Resize::default(),
            source: UniformListScrollHandle::new(),
            sources: flow::Flow::default(),
            connected: connected::State::default(),
            linked: scroll::Link::default(),
            output: flow::Flow::default(),
            panning: None,
            autoscroll: None,
            result: UniformListScrollHandle::new(),
            revision: 0,
            review: None,
            auto_count: 0,
            active: 0,
            column: 0,
            status: Feedback::default(),
            editor: Editor::default(),
            editing: false,
            input: Default::default(),
            menu: None,
            result_column: 0,
            dialog: None,
            saving: false,
        };
        this.load(cx);
        this
    }

    pub(super) fn bind_git(&mut self, mut tool: git_merge::Session) {
        tool.reset();
        self.git = Some(tool);
    }

    fn can_retry_patience(&self) -> bool {
        self.review.is_none()
            && !self.jobs.busy()
            && self.req.ready()
            && self.req.diff.alignment.algorithm == Algorithm::Standard
            && matches!(
                self.status,
                Feedback::Error(ComparisonError::AlignmentWorkLimit(_))
            )
    }

    fn operation_failed(&mut self, message: impl Into<ComparisonError>, cx: &mut Context<Self>) {
        if let Some(tool) = &mut self.git {
            tool.fail();
        }
        self.fail(message, cx);
    }

    fn fail(&mut self, message: impl Into<ComparisonError>, cx: &mut Context<Self>) {
        self.status = Feedback::Error(message.into());
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if let Some(tool) = &mut self.git {
            tool.reset();
            // Opening other inputs clears the request's output. They cannot
            // complete the original invocation, even if saved under its name.
            if self.req.output.is_none() {
                self.git = None;
            }
        }
        self.jobs.cancel();
        self.highlight_jobs.cancel();
        self.find.invalidate();
        self.review = None;
        self.auto_count = 0;
        self.editor = Editor::default();
        self.editing = false;
        self.input.clear();
        self.menu = None;
        self.result_column = 0;
        self.revision += 1;
        self.source = UniformListScrollHandle::new();
        self.sources = flow::Flow::default();
        self.connected = connected::State::default();
        self.linked = scroll::Link::default();
        self.output = flow::Flow::default();
        self.panning = None;
        self.autoscroll = None;
        self.result = UniformListScrollHandle::new();
        self.column = 0;
        self.active = 0;
        self.status = Feedback::default();
        cx.notify();
        if !self.req.ready() {
            return;
        }
        let op = operation();
        let id = self.jobs.begin(&op);
        let req = self.req.clone();
        let task = cx.background_spawn(async move { Review::compute(&req, &op) });
        cx.spawn(async move |this, cx| {
            let value = task.await;
            let _ = this.update(cx, |this, cx| {
                if !this.jobs.accept(id) {
                    return;
                }
                match value {
                    Ok(review) => {
                        this.editor.refresh(&review);
                        let first = review
                            .block_for_conflict(1)
                            .or_else(|| {
                                review.blocks().iter().position(|b| {
                                    review.sections().get(b.sections.start).is_some_and(|s| {
                                        s.origin != crabwise_core::merge::Origin::Base
                                    })
                                })
                            })
                            .unwrap_or(0);
                        recent::remember(&this.req.diff, Some(&this.req.base));
                        this.auto_count = (0..review.blocks().len())
                            .filter(|&i| review.automatic_origin(i).is_some())
                            .count();
                        this.review = Some(review);
                        this.highlight_result(cx);
                        this.select(first, true);
                        cx.notify();
                    }
                    Err(e) => {
                        if e == ComparisonError::OutputEncodingRequired {
                            this.dialog = Some(Dialog::Encoding(codec_picker::Picker::result()));
                        }
                        this.operation_failed(e, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn select(&mut self, index: usize, center: bool) {
        if let Some(m) = &self.review
            && let Some(b) = m.blocks().get(index)
        {
            self.active = index;
            self.editing = false;
            self.input.clear();
            self.editor.jump(index);
            self.result_column = 0;
            self.linked.drive(false);
            let strategy = if center {
                ScrollStrategy::Center
            } else {
                ScrollStrategy::Nearest
            };
            if !b.rows.is_empty() && (center || !connected::enabled()) {
                self.connected
                    .navigate(&self.source, &self.sources, b.rows.start, strategy);
            }
            self.result.scroll_to_item(
                self.output
                    .first(b.output_start().min(self.editor.rows() - 1)),
                strategy,
            );
        }
    }

    fn select_input(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = &self.review {
            let (index, _, _) = m.input_row(row);
            let block = &m.blocks()[index];
            self.active = index;
            self.editing = false;
            self.editor.reset_selection();
            self.menu = None;
            self.linked.drive(false);
            self.focus.focus(w, cx);
            let offset = (row - block.rows.start).min(block.output_rows().saturating_sub(1));
            self.result.scroll_to_item(
                self.output
                    .first((block.output_start() + offset).min(self.editor.rows() - 1)),
                ScrollStrategy::Nearest,
            );
            cx.notify();
        }
    }

    fn protected(&self) -> bool {
        self.review.as_ref().is_some_and(Review::needs_confirmation)
    }

    pub fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.saving {
            return false;
        }
        if self.protected() {
            self.menu = None;
            self.dialog = Some(Dialog::Leave(Leave::Close));
            self.focus_next = true;
            cx.notify();
            return false;
        }
        if let Some(tool) = &mut self.git {
            tool.close();
        }
        true
    }

    fn set_profile(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.focus_next = true;
        if self.req.diff.profile != name {
            let unchanged = self.review.as_ref().is_some_and(|m| m.uses_profile(name));
            if unchanged {
                self.req.diff.profile = name.to_owned();
            } else {
                let mut next = self.req.clone();
                next.diff.profile = name.to_owned();
                self.leave(Leave::Replace(Box::new(next)), w, cx);
            }
        }
        cx.notify();
    }

    fn leave(&mut self, action: Leave, w: &mut Window, cx: &mut Context<Self>) {
        let other_session = match &action {
            Leave::Start(_) | Leave::Diff => true,
            Leave::Replace(next) => next.output.is_none(),
            Leave::Close => false,
        };
        // Reloading also invalidates a previous publication. Make that visible
        // before losing a resolved result that Git would otherwise accept.
        if self.protected()
            || self
                .git
                .as_ref()
                .is_some_and(|git| other_session || !git.pending())
        {
            self.dialog = Some(Dialog::Leave(action));
            self.focus_next = true;
            cx.notify();
        } else {
            self.finish_leave(action, w, cx);
        }
    }

    fn finish_leave(&mut self, action: Leave, w: &mut Window, cx: &mut Context<Self>) {
        match action {
            Leave::Close => w.remove_window(),
            Leave::Diff | Leave::Start(_) => {
                self.jobs.cancel();
                self.highlight_jobs.cancel();
                let start = match action {
                    Leave::Start(start) => *start,
                    _ => Start::Diff(self.req.diff.clone()),
                };
                let _ = self.owner.update(cx, |owner, cx| owner.show(start, cx));
            }
            Leave::Replace(next) => {
                if next.diff.library.cached().is_none() {
                    Workspace::observe_files(&self.owner, &next.diff.library, cx);
                }
                self.req = *next;
                self.load(cx);
            }
        }
    }

    fn file_path(&self, target: files::Target) -> Option<&Path> {
        match target {
            files::Target::Input(side) => {
                let path = self.req.paths()[side];
                (!path.as_os_str().is_empty()).then_some(path)
            }
            files::Target::Output => self.req.output.as_deref(),
        }
    }

    fn file_action(
        &mut self,
        target: files::Target,
        action: files::Action,
        proposal: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.dialog.is_some() {
            return;
        }
        self.menu = None;
        match action {
            files::Action::Edit if target == files::Target::Output && self.git.is_some() => {
                self.fail("Git sets the result path. Use Save As to save a copy.", cx);
            }
            files::Action::Edit => {
                let title = match target {
                    files::Target::Input(side) => {
                        [tr("merge-base"), tr("controls-left"), tr("controls-right")][side]
                    }
                    files::Target::Output => tr("merge-result"),
                };
                self.focus_next = false;
                let path = proposal.or_else(|| self.file_path(target));
                self.dialog = Some(Dialog::Path(files::Editor::new(target, title, path, w, cx)));
            }
            files::Action::Copied => {
                self.status = Feedback::PathCopied;
            }
            files::Action::Missing => self.fail("Folder not found.", cx),
        }
        cx.notify();
    }

    fn finish_path(&mut self, apply: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Path(editor)) = self.dialog.as_mut() else {
            return;
        };
        let target = editor.target;
        cx.notify();
        let path = if apply {
            let Some(p) = editor.path(cx) else { return };
            Some(p)
        } else {
            None
        };
        self.dialog = None;
        self.focus.focus(w, cx);
        let Some(path) = path else { return };
        if self
            .file_path(target)
            .is_some_and(|p| files::full_path(p) == path)
        {
            return;
        }
        match target {
            files::Target::Input(side) => self.change_paths(side, &[path], cx),
            files::Target::Output => {
                self.req.output = Some(path);
                self.status = Feedback::default();
            }
        }
    }

    fn change_paths(&mut self, side: usize, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.saving || self.dialog.is_some() {
            return;
        }
        if paths.iter().any(|path| !path.is_file()) {
            self.fail("Choose an existing file.", cx);
            return;
        }
        let mut next = self.req.clone();
        match paths {
            [path] => next.open(side, path.clone()),
            [left, base, right] => {
                next.open(1, left.clone());
                next.open(0, base.clone());
                next.open(2, right.clone());
            }
            _ => {
                self.fail(
                    "Drop one file or three files in left, base, right order.",
                    cx,
                );
                return;
            }
        }
        if self.protected() || self.git.is_some() {
            self.dialog = Some(Dialog::Leave(Leave::Replace(Box::new(next))));
            cx.notify();
        } else {
            Workspace::observe_files(&self.owner, &next.diff.library, cx);
            self.req = next;
            self.load(cx);
        }
    }

    fn open(&mut self, side: usize, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("controls-choose-file-caption").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = rx.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| match result {
                Ok(Some(paths)) => this.change_paths(side, &paths, cx),
                Ok(None) => {}
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    fn input_encoding(&self, side: usize) -> Option<Encoding> {
        if side == 0 {
            self.req.base_encoding
        } else {
            self.req.diff.encodings[side - 1]
        }
    }

    fn encoding_action(
        &mut self,
        picker: codec_picker::Picker,
        action: codec_picker::Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use codec_picker::Action;
        self.dialog = None;
        self.focus_next = true;
        match action {
            Action::Show(next) => self.dialog = Some(Dialog::Encoding(next)),
            Action::Choose(Some(enc)) if picker.output => {
                self.act(MergeCmd::SetEncoding(enc), w, cx)
            }
            Action::Choose(choice) if !picker.output => {
                let mut next = self.req.clone();
                if picker.side == 0 {
                    next.base_encoding = choice;
                } else {
                    next.diff.encodings[picker.side - 1] = choice;
                }
                self.leave(Leave::Replace(Box::new(next)), w, cx);
            }
            Action::Hex => {
                let pair = if picker.side == 2 {
                    [self.req.base.clone(), self.req.diff.paths[1].clone()]
                } else {
                    [self.req.diff.paths[0].clone(), self.req.base.clone()]
                };
                self.leave(
                    Leave::Start(Box::new(Start::Hex(pair, Default::default()))),
                    w,
                    cx,
                );
            }
            _ => {}
        }
        cx.notify();
    }

    fn act(&mut self, action: MergeCmd, w: &mut Window, cx: &mut Context<Self>) {
        use MergeCmd::*;
        if self.saving {
            return;
        }
        if self.dialog.is_some() && !matches!(action, Cancel | Confirm | SetEncoding(_)) {
            return;
        }
        if self.menu.take().is_some() && action == Cancel {
            cx.notify();
            return;
        }
        match action {
            Cancel => {
                if self.dialog.take().is_some() {
                    self.focus_next = true;
                } else if self.editing {
                    self.editing = false;
                    self.editor.reset_selection();
                } else if self.input.active() {
                    self.input.clear();
                } else if self.jobs.busy() {
                    self.jobs.cancel();
                    self.status = Feedback::Cancelled;
                }
            }
            Confirm => match self.dialog.take() {
                Some(Dialog::Leave(leave)) => self.finish_leave(leave, w, cx),
                Some(Dialog::Markers(save_as)) => self.begin_save(save_as, true, cx),
                Some(Dialog::Overwrite(save)) => self.publish(*save, cx),
                _ => {}
            },
            Diff => self.leave(Leave::Diff, w, cx),
            Reload => self.leave(Leave::Replace(Box::new(self.req.clone())), w, cx),
            RetryPatience => {
                if self.can_retry_patience() {
                    let mut next = self.req.clone();
                    next.diff.alignment.algorithm = Algorithm::Patience;
                    self.leave(Leave::Replace(Box::new(next)), w, cx);
                }
            }
            Grammar => self.dialog = Some(Dialog::Grammar),
            Layout(mode) => self.switch_layout(mode),
            ResultLayout => {
                settings::toggle_result_view();
                self.panning = None;
                if self.editing {
                    self.reveal(w, cx);
                }
            }
            LinkScroll => {
                settings::toggle_result_scroll();
                self.linked = scroll::Link::default();
                self.linked.drive(self.editing || self.pane == find::RESULT);
            }
            WordWrap => {
                settings::toggle_wrap();
                if self.editing {
                    self.reveal(w, cx);
                }
            }
            Policy => {
                let mut next = self.req.clone();
                next.policy = if next.policy == ConflictPolicy::Direct {
                    ConflictPolicy::default()
                } else {
                    ConflictPolicy::Direct
                };
                self.leave(Leave::Replace(Box::new(next)), w, cx);
            }
            Open(side) => self.open(side, cx),
            ToggleTheme => theme::toggle(),
            Help => self.dialog = Some(Dialog::Help),
            Encoding => self.dialog = Some(Dialog::Encoding(codec_picker::Picker::result())),
            SetEncoding(encoding) => {
                self.dialog = None;
                self.req.encoding = Some(encoding);
                if let Some(m) = self.review.as_mut() {
                    m.set_encoding(encoding);
                    self.status = Feedback::default();
                } else {
                    self.load(cx);
                }
            }
            Save(save_as) => self.begin_save(save_as, false, cx),
            Next(forward) => {
                if let Some(m) = &self.review
                    && let Some(next) = m.navigate(self.active, forward, m.unresolved() > 0)
                {
                    self.select(next, true);
                }
            }
            NextAuto(forward) => {
                if let Some(m) = &self.review
                    && let Some(i) = m.next_auto(self.active, forward)
                {
                    self.select(i, true);
                }
            }
            Choose(choice) => {
                if let Some(m) = self.review.as_mut() {
                    if let Err(e) = m.choose_block(self.active, choice) {
                        self.fail(e, cx);
                        return;
                    }
                    self.editor.refresh(m);
                    self.highlight_result(cx);
                    self.status = Feedback::default();
                    self.select(self.active, false);
                }
            }
            Edit => {
                if self.review.is_some() {
                    self.focus_result(w, cx);
                }
            }
            Undo | Redo => {
                if let Some(m) = self.review.as_mut() {
                    let caret = m.history_caret(action == Redo);
                    let Some(index) = (if action == Undo { m.undo() } else { m.redo() }) else {
                        return;
                    };
                    self.editor.refresh(m);
                    self.highlight_result(cx);
                    self.status = Feedback::default();
                    self.input.clear();
                    if self.editing
                        && let Some(at) = caret
                    {
                        self.editor.move_to(at, false);
                        self.reveal(w, cx);
                        w.notify_text_input_changed(&self.focus);
                    } else {
                        self.select(index, true);
                    }
                }
            }
            Copy | Cut | Paste | SelectAll if self.editing => {
                self.editor_command(action, w, cx);
            }
            SelectAll => {
                if let Some(m) = &self.review {
                    self.input.select_all(m);
                }
            }
            Cut | Paste => {}
            Copy => {
                if let Some(m) = &self.review {
                    let text = self
                        .input
                        .copy(m)
                        .unwrap_or_else(|| m.blocks()[self.active].text().to_owned());
                    if !text.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        self.status = Feedback::Copied;
                    }
                }
            }
        }
        cx.notify();
    }

    fn drag_bar(&mut self, drag: flow::Drag, at: Point<Pixels>) {
        self.panning = Some(drag);
        if drag.output {
            drag.apply(at, &mut self.result_column, &self.result);
        } else {
            drag.apply(at, &mut self.column, &self.source);
        }
    }

    fn release_pointer(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.panning {
            self.drag_bar(drag, event.position);
            self.panning = None;
            cx.notify();
        }
        self.resize.end(event, cx);
        self.input.release();
        self.editor.release();
    }

    fn pan(&mut self, output: bool, delta: isize) {
        let (column, extent) = if output {
            (&mut self.result_column, self.output.extent)
        } else {
            (&mut self.column, self.sources.extent)
        };
        *column = if extent.needed() {
            column.saturating_add_signed(delta).min(extent.max)
        } else {
            0
        };
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        use MergeCmd::*;
        let key = &e.keystroke;
        if flow::AutoScroll::stop_for_key(&mut self.autoscroll, key, w, cx) {
            return;
        }
        let ctrl = key.modifiers.control || key.modifiers.platform;
        if self.dialog.is_none() && !self.saving && self.menu_key(e, w, cx) {
            return;
        }
        if self.dialog.is_none()
            && self.menu.is_none()
            && !self.saving
            && (self.review.is_some() || self.find.open)
            && self.find.key(
                e,
                if self.editing {
                    find::RESULT
                } else {
                    self.pane
                },
                w,
                cx,
            )
        {
            return;
        }
        if matches!(self.dialog, Some(Dialog::Path(_))) {
            if matches!(key.key.as_str(), "enter" | "escape") {
                self.finish_path(key.key == "enter", w, cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        let action = match (ctrl, key.key.as_str()) {
            (_, "escape") => Cancel,
            _ if self.dialog.is_some() || self.menu.is_some() || self.saving => return,
            _ if self.editing
                && !ctrl
                && matches!(
                    key.key.as_str(),
                    "enter" | "1" | "2" | "3" | "4" | "5" | "6"
                ) =>
            {
                self.editor_key(e, w, cx);
                return;
            }
            _ if self.shortcut(e, w, cx) => return,
            _ if self.editing => {
                self.editor_key(e, w, cx);
                return;
            }
            (_, "left" | "right") => {
                let step = if ctrl { 36 } else { 6 };
                let delta = if key.key == "right" { step } else { -step };
                self.pan(false, delta);
                self.pan(true, delta);
                cx.notify();
                return;
            }
            (_, "up" | "down" | "home" | "end") => {
                if let Some(m) = &self.review {
                    let last = m.blocks().len() - 1;
                    let dest = match key.key.as_str() {
                        "up" => self.active.saturating_sub(1),
                        "down" => (self.active + 1).min(last),
                        "end" => last,
                        _ => 0,
                    };
                    self.select(dest, true);
                    cx.notify();
                }
                return;
            }
            _ => return,
        };
        self.act(action, w, cx);
        cx.stop_propagation();
        w.prevent_default();
    }
}
