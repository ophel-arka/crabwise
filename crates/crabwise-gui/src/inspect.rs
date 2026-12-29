//! Shared menus, file commands and source headers for read-only comparisons.
//! Each comparison contributes its own options, navigation and model operations.
mod pair;
pub(super) use pair::{FileLoad, FilePair};

use super::*;
use codec_picker::Picker;
use commands::{Action, Entry, Group, Menus};
use controls::{Source, tool_button, tooltip};
use crabwise_core::Encoding;
use icons::Icon;
use std::path::Path;

pub(super) struct Panel {
    pub owner: WeakEntity<Workspace>,
    pub focus: FocusHandle,
    pub from_folders: bool,
    pub focus_next: bool,
    pub scroll: UniformListScrollHandle,
    pub autoscroll: Option<flow::AutoScroll>,
    drag: Option<flow::Drag>,
    menus: Menus,
    editor: Option<files::Editor>,
    picker: Option<Picker>,
}

impl Panel {
    pub fn new<T: 'static>(
        owner: WeakEntity<Workspace>,
        from_folders: bool,
        cx: &mut Context<T>,
    ) -> Self {
        Self {
            owner,
            from_folders,
            focus: cx.focus_handle(),
            focus_next: true,
            scroll: UniformListScrollHandle::new(),
            autoscroll: None,
            drag: None,
            menus: Menus::default(),
            editor: None,
            picker: None,
        }
    }
    pub fn editing(&self) -> bool {
        self.editor.is_some() || self.picker.is_some()
    }

    pub fn stop_scrolling(&mut self) {
        self.autoscroll = None;
        self.drag = None;
    }

    pub fn focus_on_render(&mut self, w: &mut Window, cx: &mut App) {
        if std::mem::take(&mut self.focus_next) {
            self.focus.focus(w, cx);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Tables,
    Hex,
    Folders,
}

#[derive(Clone, Copy)]
pub(super) enum Command<L> {
    Open(Option<usize>),
    Swap,
    Reload,
    Cancel,
    CopyPath(usize),
    Theme,
    Local(L),
}

pub(super) trait Inspect: Sized + 'static {
    type Local: Copy + 'static;
    const MODE: Mode;
    fn panel(&self) -> &Panel;
    fn panel_mut(&mut self) -> &mut Panel;
    fn paths(&self) -> &[PathBuf; 2];
    fn busy(&self) -> bool;
    /// Requested and detected encoding. Binary modes have no text selector.
    fn encoding(&self, _side: usize) -> Option<(Option<Encoding>, Option<Encoding>)> {
        None
    }
    fn reopen(&mut self, _side: usize, _encoding: Option<Encoding>, _cx: &mut Context<Self>) {}

    fn choose_encoding(&mut self, side: usize, cx: &mut Context<Self>) {
        self.panel_mut().stop_scrolling();
        self.panel_mut().picker = Some(Picker::input(side));
        cx.notify();
    }

    fn encoding_action(
        &mut self,
        picker: Picker,
        action: codec_picker::Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use codec_picker::Action;
        self.panel_mut().picker = None;
        self.panel().focus.focus(w, cx);
        match action {
            Action::Show(next) => self.panel_mut().picker = Some(next),
            Action::Choose(choice) => self.reopen(picker.side, choice, cx),
            Action::Hex => {
                let start = Start::Hex(self.paths().clone(), Default::default());
                let _ = self.panel().owner.update(cx, |v, cx| v.show(start, cx));
            }
            Action::Cancel => {}
        }
        cx.notify();
    }
    fn modal(&self) -> bool {
        false
    }
    fn set_paths(&mut self, paths: &[PathBuf], side: usize, cx: &mut Context<Self>);
    fn swap(&mut self, cx: &mut Context<Self>);
    fn refresh(&mut self, cx: &mut Context<Self>);
    fn cancel(&mut self, cx: &mut Context<Self>);
    fn options(&self, rows: &mut Vec<Entry<Command<Self::Local>>>);
    fn run(&mut self, cmd: Self::Local, w: &mut Window, cx: &mut Context<Self>);

    fn choose(&mut self, side: Option<usize>, cx: &mut Context<Self>) {
        let folders = Self::MODE == Mode::Folders;
        let prompt = match (folders, side.is_none()) {
            (true, true) => tr("folders-choose-one-or-two-folders"),
            (true, false) => tr("folders-choose-folder"),
            (false, true) => tr("diff-open-one-or-two-files"),
            (false, false) => tr("controls-choose-file-caption"),
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !folders,
            directories: folders,
            multiple: side.is_none(),
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |v, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = v.update(cx, |v, cx| {
                    let side = side.unwrap_or_else(|| usize::from(v.path(0).is_some()));
                    v.set_paths(&paths, side, cx);
                });
            }
        })
        .detach();
    }

    fn path(&self, side: usize) -> Option<&Path> {
        let path = &self.paths()[side];
        (!path.as_os_str().is_empty()).then_some(path.as_path())
    }

    fn panel_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if flow::AutoScroll::stop_for_key(&mut self.panel_mut().autoscroll, &e.keystroke, w, cx) {
            return true;
        }
        if let Some(picker) = self.panel().picker {
            if e.keystroke.key == "escape" {
                self.encoding_action(picker, codec_picker::Action::Cancel, w, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
            return true;
        }
        if self.panel().editing() {
            match e.keystroke.key.as_str() {
                "enter" => self.finish_path(true, w, cx),
                "escape" => self.finish_path(false, w, cx),
                _ => return true,
            }
            w.prevent_default();
            cx.stop_propagation();
            return true;
        }
        !self.modal() && (self.menu_key(e, w, cx) || self.shortcut(e, w, cx))
    }

    fn finish_path(&mut self, ok: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.panel_mut().editor else {
            return;
        };
        let files::Target::Input(side) = editor.target else {
            return;
        };
        cx.notify();
        let path = if ok {
            let Some(p) = editor.path(cx) else {
                return;
            };
            Some(p)
        } else {
            None
        };
        self.panel_mut().editor = None;
        self.panel().focus.focus(w, cx);
        if let Some(p) = path
            && self.path(side).is_none_or(|old| files::full_path(old) != p)
        {
            self.set_paths(&[p], side, cx);
        }
    }

    fn move_thumb(&mut self, drag: flow::Drag, position: Point<Pixels>) {
        let panel = self.panel_mut();
        drag.apply(position, &mut 0, &panel.scroll);
        panel.drag = Some(drag);
    }

    fn release_thumb(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let panel = self.panel_mut();
        if let Some(drag) = panel.drag.take() {
            drag.apply(event.position, &mut 0, &panel.scroll);
            cx.notify();
        }
    }

    fn frame(
        &self,
        key: fn(&mut Self, &KeyDownEvent, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        let p = palette();
        div()
            .relative()
            .track_focus(&self.panel().focus)
            .flex()
            .flex_col()
            .size_full()
            .font_family("Segoe UI")
            .text_size(px(13.))
            .text_color(rgb(p.ink))
            .bg(rgb(p.paper))
            .on_key_down(cx.listener(move |view, event, w, cx| {
                if !view.panel_key(event, w, cx) {
                    key(view, event, w, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_thumb))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_thumb))
            .on_drag_move(files::drag_enter)
    }

    fn with_overlays(&mut self, frame: Div, w: &Window, cx: &mut Context<Self>) -> Div {
        let frame = frame
            .when_some(self.panel().autoscroll.as_ref(), |d, scroll| {
                d.child(scroll.overlay(|v| &mut v.panel_mut().autoscroll, cx))
            })
            .when_some(self.panel().drag, |d, drag| {
                d.child(flow::overlay(drag, Self::move_thumb, cx))
            });
        let popup = if let Some(picker) = self.panel().picker {
            let current = self.encoding(picker.side).and_then(|e| e.0);
            let hex = Self::MODE == Mode::Tables
                && self.paths().iter().all(|p| !p.as_os_str().is_empty());
            Some(picker.render(current, false, hex, Self::encoding_action, cx))
        } else if let Some(editor) = &self.panel().editor {
            Some(editor.render(|v| v.panel_mut().editor.as_mut(), Self::finish_path, cx))
        } else {
            self.command_popup(w, cx)
        };
        frame.when_some(popup, |d, popup| d.child(popup))
    }

    fn source(
        &self,
        side: usize,
        width: f32,
        meta: Option<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let folder = Self::MODE == Mode::Folders;
        let path = self.path(side);
        let full = path.map(files::full_path);
        let display = full.as_deref().map_or_else(
            || {
                if folder {
                    tr("folders-choose-folder").to_owned()
                } else {
                    tr("controls-choose-file").to_owned()
                }
            },
            |p| p.display().to_string(),
        );
        let name = full
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(|| display.clone(), |n| n.to_string_lossy().into_owned());
        let caption = full
            .as_deref()
            .and_then(Path::parent)
            .map_or_else(String::new, |p| p.display().to_string());
        let title = [tr("controls-left"), tr("controls-right")][side];
        let head = div().id(("source", side)).tooltip(tooltip(format!(
            "{title}  ·  {display}  ·  Ctrl+{}",
            side + 1
        )));
        controls::source_header(
            head,
            side,
            width,
            Source {
                name,
                caption,
                meta,
                dirty: false,
                glyph: if folder { Icon::Open } else { Icon::File },
            },
        )
        .when_some(self.encoding(side), |d, (requested, actual)| {
            d.child(codec_picker::button(
                side,
                actual.or(requested),
                move |v: &mut Self, _, cx| {
                    v.choose_encoding(side, cx);
                },
                cx,
            ))
        })
        .child(files::path_controls(
            path,
            width
                >= if self.encoding(side).is_some() {
                    396.
                } else {
                    290.
                },
            false,
            folder,
            move |v, action, w, cx| {
                if matches!(action, files::Action::Edit | files::Action::Missing) {
                    v.panel_mut().stop_scrolling();
                    let editor =
                        files::Editor::new(files::Target::Input(side), title, v.path(side), w, cx)
                            .folder(folder);
                    v.panel_mut().editor = Some(editor);
                    cx.notify();
                }
            },
            cx,
        ))
        .on_click(cx.listener(move |v, _, _, cx| v.choose(Some(side), cx)))
        .on_drop(cx.listener(move |v, p: &ExternalPaths, _, cx| {
            v.set_paths(p.paths(), side, cx);
            cx.stop_propagation();
        }))
    }

    fn tools(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let folders = Self::MODE == Mode::Folders;
        let title = if width < 960. {
            ""
        } else if width < 1250. {
            tr("controls-open")
        } else if folders {
            tr("inspect-open-folders")
        } else {
            tr("controls-open-files")
        };
        let busy = self.busy();
        controls::toolbar(width)
            .child(
                tool_button("open", Some(Icon::Open), title, true, false)
                    .ml(px(5.))
                    .tooltip(tooltip(if folders {
                        tr("inspect-open-folders-tooltip")
                    } else {
                        tr("controls-open-one-or-two-files-tooltip")
                    }))
                    .on_click(cx.listener(|v, _, _, cx| v.choose(None, cx))),
            )
            .child(
                tool_button("swap", Some(Icon::Swap), "", false, false)
                    .tooltip(tooltip(tr("controls-swap-sides-tooltip")))
                    .on_click(cx.listener(|v, _, _, cx| v.swap(cx))),
            )
            .child(
                tool_button(
                    "refresh",
                    Some(if busy { Icon::Close } else { Icon::Reload }),
                    "",
                    false,
                    false,
                )
                .tooltip(tooltip(if busy {
                    tr("controls-cancel-comparison-esc")
                } else if folders {
                    tr("inspect-refresh-folders-tooltip")
                } else {
                    tr("controls-reload-files-tooltip")
                }))
                .on_click(cx.listener(|v, _, _, cx| {
                    if v.busy() {
                        v.cancel(cx)
                    } else {
                        v.refresh(cx)
                    }
                })),
            )
            .child(controls::separator())
    }
}

impl<V: Inspect> Host for V {
    type Cmd = Command<V::Local>;
    const MERGE: bool = false;
    fn group_name(group: Group) -> &'static str {
        if group != Group::Session {
            return group.name(false);
        }
        match V::MODE {
            Mode::Tables => tr("inspect-tables"),
            Mode::Folders => tr("folders-folders"),
            Mode::Hex => tr("inspect-hex"),
        }
    }
    fn has_tree(&self) -> bool {
        self.panel().from_folders
    }
    fn menus(&mut self) -> &mut Menus {
        &mut self.panel_mut().menus
    }
    fn focus(&self) -> &FocusHandle {
        &self.panel().focus
    }
    fn prepare_menu(&mut self) {
        self.panel_mut().stop_scrolling()
    }
    fn blocked(&self) -> bool {
        self.panel().editing() || self.modal()
    }
    fn profiles(&self) -> (&str, &[String]) {
        ("auto", &[])
    }
    fn entries(&self, rows: &mut Vec<Entry<Self::Cmd>>) {
        use Command::*;
        use Group::*;
        let folder = Self::MODE == Mode::Folders;
        if self.has_tree() {
            rows.insert(
                0,
                Entry::action(
                    Session,
                    tr("folders-back-to-folders"),
                    "Alt+Up",
                    Action::Folders,
                ),
            );
        }
        rows.extend([
            Entry::new(
                File,
                if folder {
                    tr("inspect-open-folders")
                } else {
                    tr("controls-open-files")
                },
                "Ctrl+O",
                Open(None),
            ),
            Entry::new(File, tr("merge-choose-left"), "Ctrl+1", Open(Some(0))),
            Entry::new(File, tr("merge-choose-right"), "Ctrl+2", Open(Some(1))),
            Entry::new(File, tr("controls-swap-sides"), "Ctrl+Shift+S", Swap),
            Entry::new(File, tr("controls-reload"), "Ctrl+R", Reload)
                .enabled(self.path(0).is_some() && self.path(1).is_some()),
            Entry::new(Edit, tr("inspect-copy-left-path"), "", CopyPath(0))
                .enabled(self.path(0).is_some()),
            Entry::new(Edit, tr("inspect-copy-right-path"), "", CopyPath(1))
                .enabled(self.path(1).is_some()),
        ]);
        if self.busy() {
            rows.push(Entry::new(
                File,
                tr("shell-cancel-comparison"),
                "Esc",
                Cancel,
            ));
        }
        self.options(rows);
        rows.extend(Entry::appearance(Theme));
    }

    fn execute(&mut self, action: Action<Self::Cmd>, w: &mut Window, cx: &mut Context<Self>) {
        use Command::*;
        let pair = || {
            if Self::MODE == Mode::Folders {
                Default::default()
            } else {
                self.paths().clone()
            }
        };
        let start = match action {
            Action::Language => {
                Workspace::show_languages(&self.panel().owner, w, cx);
                None
            }
            Action::Preferences(section) => {
                Workspace::show_settings(&self.panel().owner, section, w, cx);
                None
            }
            Action::Home => Some(Start::Home),
            Action::New(merge) => Some(Start::blank(merge)),
            Action::Folders => Some(if self.has_tree() {
                Start::BackToFolders
            } else {
                Start::folders()
            }),
            Action::Hex => Some(if Self::MODE == Mode::Hex {
                Start::hex()
            } else {
                Start::Hex(pair(), Default::default())
            }),
            Action::Table => Some(if Self::MODE == Mode::Tables {
                Start::table()
            } else {
                Start::Table(pair(), Default::default())
            }),
            Action::Open(branch) => {
                self.open_submenu(branch, w, cx);
                None
            }
            Action::Zoom(key) => {
                settings::zoom(key);
                None
            }
            Action::Run(command) => {
                match command {
                    Open(s) => self.choose(s, cx),
                    Swap => self.swap(cx),
                    Reload => self.refresh(cx),
                    Cancel => self.cancel(cx),
                    Theme => theme::toggle(),
                    CopyPath(s) => {
                        if let Some(path) = self.path(s) {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                files::full_path(path).display().to_string(),
                            ));
                        }
                    }
                    Local(cmd) => self.run(cmd, w, cx),
                }
                None
            }
            Action::Find | Action::Profile(_) => None,
        };
        if let Some(start) = start {
            let _ = self.panel().owner.update(cx, |v, cx| v.show(start, cx));
        }
        cx.notify();
    }
}
