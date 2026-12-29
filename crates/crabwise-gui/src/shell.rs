//! The window owns exactly one live session. Sessions only keep a weak route back.
use super::*;
mod grammar_page;
mod language;
mod settings_page;
use crabwise_io::grammars::{Library, Session};
use folders::FolderView;
use hex_view::HexView;
use icons::{Icon, icon};
pub(crate) use settings_page::Section;
use table_view::TableView;

pub(super) enum Screen {
    Home,
    Hex(Entity<HexView>),
    Table(Entity<TableView>),
    Folders(Entity<FolderView>),
    Diff(Entity<DiffView>),
    Merge(Entity<MergeView>),
}

pub(super) struct Workspace {
    pub(super) screen: Screen,
    previous_tree: Option<Entity<FolderView>>,
    focus: FocusHandle,
    focus_next: bool,
    home_scroll: ScrollHandle,
    recent_focus: Vec<FocusHandle>,
    invalid_drop: bool,
    library: Option<Library>,
    settings_page: Option<settings_page::Page>,
    languages: Option<language::Picker>,
    grammar_notice: Option<String>,
    scan_id: u64,
}

impl Workspace {
    pub(super) fn new(
        start: Start,
        tool: Option<git_merge::Session>,
        initial: Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |this, cx| {
                if this.languages.is_some() {
                    this.close_languages(None, w, cx);
                    return false;
                }
                if this.settings_page.is_some() {
                    this.back_from_settings(w, cx);
                    return false;
                }
                match &this.screen {
                    Screen::Home | Screen::Folders(_) | Screen::Hex(_) | Screen::Table(_) => true,
                    Screen::Diff(d) => d.update(cx, |d, cx| d.can_close(cx)),
                    Screen::Merge(m) => m.update(cx, |m, cx| m.can_close(cx)),
                }
            })
            .unwrap_or(true)
        });
        let mut this = Self {
            screen: Screen::Home,
            previous_tree: None,
            focus: cx.focus_handle(),
            focus_next: false,
            home_scroll: ScrollHandle::new(),
            recent_focus: Vec::new(),
            invalid_drop: false,
            library: initial.library().cloned(),
            settings_page: None,
            languages: None,
            grammar_notice: None,
            scan_id: 0,
        };
        this.observe_library(&initial, cx);
        this.start_session(start, initial, cx);
        // Only the launch session can complete a merge requested by the caller.
        if let (Some(tool), Screen::Merge(view)) = (tool, &this.screen) {
            view.update(cx, |view, _| view.bind_git(tool));
        }
        this
    }

    pub(super) fn show(&mut self, start: Start, cx: &mut Context<Self>) {
        self.invalid_drop = false;
        if matches!(start, Start::BackToFolders)
            && let Some(view) = self.previous_tree.take()
        {
            view.update(cx, |v, cx| v.resume(cx));
            self.screen = Screen::Folders(view);
            cx.notify();
            return;
        }
        if matches!(start, Start::Hex(..) | Start::Table(..)) {
            if let Screen::Folders(view) = &self.screen {
                self.previous_tree = Some(view.clone());
            }
        } else {
            self.previous_tree = None;
        }
        let session = self.new_library_session(cx);
        self.start_session(start, session, cx);
    }

    fn start_session(&mut self, start: Start, session: Session, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        self.screen = match start {
            Start::Table(paths, cfg) => {
                let back = self.previous_tree.is_some();
                Screen::Table(cx.new(|cx| TableView::new(paths, cfg, back, owner, cx)))
            }
            Start::Hex(paths, alignment) => {
                let back = self.previous_tree.is_some();
                Screen::Hex(cx.new(|cx| HexView::new(paths, alignment, back, owner, cx)))
            }
            Start::Folders(mut config, filter) => {
                if let Some(text) = &mut config.text {
                    text.library = session.clone();
                }
                Screen::Folders(cx.new(|cx| FolderView::new(*config, filter, session, owner, cx)))
            }
            Start::Home | Start::BackToFolders => {
                self.focus_next = true;
                Screen::Home
            }
            Start::Diff(mut req) => {
                req.library = session;
                Screen::Diff(cx.new(|cx| DiffView::new(req, owner, cx)))
            }
            Start::Merge(mut req) => {
                req.diff.library = session;
                Screen::Merge(cx.new(|cx| MergeView::new(req, owner, cx)))
            }
        };
        cx.notify();
    }

    pub(super) fn inspect_pair(&mut self, mut req: Request, cx: &mut Context<Self>) {
        let Screen::Folders(tree) = &self.screen else {
            return;
        };
        self.previous_tree = Some(tree.clone());
        req.library = self.new_library_session(cx);
        let owner = cx.weak_entity();
        self.screen = Screen::Diff(cx.new(|cx| {
            let mut view = DiffView::new(req, owner, cx);
            view.from_folders = true;
            view
        }));
        cx.notify();
    }

    #[cfg(test)]
    pub(super) fn diff(&self) -> Entity<DiffView> {
        let Screen::Diff(view) = &self.screen else {
            panic!("expected diff session")
        };
        view.clone()
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.key == "tab" && !k.modifiers.control && !k.modifiers.alt {
            if k.modifiers.shift {
                w.focus_prev(cx);
            } else {
                w.focus_next(cx);
            }
            if let Some(i) = self.recent_focus.iter().position(|f| f.is_focused(w)) {
                self.home_scroll.scroll_to_item(i + 1);
            } else {
                self.home_scroll.set_offset(point(px(0.), px(0.)));
            }
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match k.key.as_str() {
            "f9" if k.modifiers == Default::default() => {
                self.open_settings(Section::Appearance, w, cx)
            }
            _ if !(k.modifiers.control || k.modifiers.platform) => return,
            "o" => {
                self.show(Start::blank(false), cx);
                if let Screen::Diff(d) = &self.screen {
                    d.update(cx, |v, cx| v.command(Cmd::Open(None), cx));
                }
            }
            "m" if k.modifiers.shift => self.show(Start::blank(true), cx),
            "l" => self.open_languages(w, cx),
            "," => self.open_settings(Section::Appearance, w, cx),
            "t" if k.modifiers.shift => theme::toggle(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn card(&self, merge: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette();
        let (title, description, glyph, ink, tint) = if merge {
            (
                tr("controls-three-way-merge"),
                tr("shell-left-base-and-right-files"),
                Icon::Connected,
                p.right,
                p.right_bg,
            )
        } else {
            (
                tr("shell-compare-files"),
                tr("shell-two-text-files"),
                Icon::SideBySide,
                p.left,
                p.left_bg,
            )
        };
        div()
            .flex_1()
            .min_w_0()
            .id(("new-session", usize::from(merge)))
            .tab_index(if merge { 2 } else { 1 })
            .focus_visible(move |d| d.border_color(rgb(ink)).bg(rgb(tint)))
            .flex()
            .items_center()
            .gap(px(16.))
            .p(px(20.))
            .rounded(px(11.))
            .border_1()
            .border_color(rgb(p.border))
            .bg(rgb(p.paper))
            .cursor_pointer()
            .hover(move |d| d.border_color(rgb(ink)).bg(rgb(tint)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(44.))
                    .rounded(px(9.))
                    .bg(rgb(tint))
                    .child(icon(glyph, ink, 26.)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_color(rgb(p.muted)).child(description)),
            )
            .child(icon(Icon::CopyRight, p.muted, 18.))
            .on_click(cx.listener(move |v, _, _, cx| v.show(Start::blank(merge), cx)))
    }

    fn inspect_card(&self, kind: Icon, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette();
        let (tab, id, glyph, title, caption) = if matches!(kind, Icon::Table) {
            (
                4,
                "new-table",
                Icon::Table,
                tr("table-title"),
                tr("table-csv-and-tsv"),
            )
        } else if matches!(kind, Icon::Hex) {
            (
                5,
                "new-hex",
                Icon::Hex,
                tr("hex-title"),
                tr("table-bytes-and-offsets"),
            )
        } else {
            (
                3,
                "new-folders",
                Icon::Open,
                tr("folders-compare-folders"),
                tr("table-two-local-folders"),
            )
        };
        div()
            .id(id)
            .tab_index(tab)
            .focus_visible(|d| d.border_color(rgb(accent().color)).bg(rgb(accent().tint)))
            .flex()
            .flex_1()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(14.))
            .rounded(px(11.))
            .border_1()
            .border_color(rgb(p.border))
            .bg(rgb(p.paper))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(accent().tint)).border_color(rgb(accent().color)))
            .child(icon(glyph, accent().color, 24.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(title),
                    )
                    .child(div().text_color(rgb(p.muted)).child(caption)),
            )
            .child(icon(Icon::CopyRight, p.muted, 14.))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.show(
                    match kind {
                        Icon::Table => Start::table(),
                        Icon::Hex => Start::hex(),
                        _ => Start::folders(),
                    },
                    cx,
                )
            }))
    }

    fn home(&mut self, w: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let recent = recent::list();
        // Keep handles only for rows that need revealing in a short window.
        self.recent_focus.truncate(recent.len());
        while self.recent_focus.len() < recent.len() {
            let index = 10 + self.recent_focus.len() as isize;
            self.recent_focus
                .push(cx.focus_handle().tab_index(index).tab_stop(true));
        }
        let mut body = div()
            .w(px(724.))
            .flex()
            .flex_col()
            .gap(px(17.))
            .pt(px((f32::from(w.viewport_size().height) * 0.13).min(108.)))
            .pb(px(17.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(13.))
                    .child(icons::app_icon(46.))
                    .child(
                        div()
                            .text_size(px(29.))
                            .font_weight(FontWeight::BOLD)
                            .child("Crabwise"),
                    )
                    .child(div().flex_1())
                    .child(
                        controls::panel_button(
                            "open-settings",
                            tr("shell-settings"),
                            Some(Icon::Filters),
                        )
                        .tab_index(6)
                        .focus_visible(|d| d.border_color(rgb(accent().color)))
                        .on_click(
                            cx.listener(|v, _, w, cx| v.open_settings(Section::Appearance, w, cx)),
                        ),
                    )
                    .child(
                        div()
                            .id("home-theme")
                            .tab_index(7)
                            .focus_visible(|d| d.bg(rgb(accent().tint)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .py(px(6.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .hover(|d| d.bg(rgb(accent().tint)))
                            .child(icon(Icon::Palette, p.muted, 17.))
                            .child(if settings::CURRENT.get().dark {
                                tr("shell-light-theme")
                            } else {
                                tr("shell-dark-theme")
                            })
                            .on_click(cx.listener(|_, _, _, cx| {
                                theme::toggle();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("home-language")
                            .tab_index(8)
                            .focus_visible(|d| d.bg(rgb(accent().tint)))
                            .cursor_pointer()
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .hover(|d| d.bg(rgb(accent().tint)))
                            .child(i18n::locale().to_ascii_uppercase())
                            .tooltip(controls::tooltip(tr("controls-change-language-tooltip")))
                            .on_click(cx.listener(|v, _, w, cx| v.open_languages(w, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(self.card(false, cx))
                    .child(self.card(true, cx)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(self.inspect_card(Icon::Open, cx))
                    .child(self.inspect_card(Icon::Table, cx))
                    .child(self.inspect_card(Icon::Hex, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .text_color(rgb(if self.invalid_drop { p.warn } else { p.muted }))
                    .child(icon(Icon::Open, p.muted, 17.))
                    .child(tr("folders-drop-hint")),
            )
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("shell-recent-sessions")),
                    )
                    .when(!recent.is_empty(), |d| {
                        d.child(
                            div()
                                .id("clear-recent")
                                .tab_index(9)
                                .focus_visible(|d| d.text_color(rgb(accent().color)).underline())
                                .cursor_pointer()
                                .text_color(rgb(p.muted))
                                .hover(|d| d.text_color(rgb(accent().color)))
                                .child(tr("shell-clear-history"))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.focus_next = true;
                                    recent::clear();
                                    cx.notify();
                                })),
                        )
                    }),
            );
        if recent.is_empty() {
            body = body.child(
                div()
                    .text_color(rgb(p.muted))
                    .child(tr("shell-empty-recents")),
            );
        }
        let mut rows = Vec::with_capacity(recent.len());
        for (i, files) in recent.into_iter().enumerate() {
            let merge = files.len() == 3;
            let name = files
                .iter()
                .map(|p| p.file_name().unwrap_or_default().to_string_lossy())
                .collect::<Vec<_>>()
                .join("   ·   ");
            let paths = files
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("   ·   ");
            rows.push(
                div()
                    .id(("recent", i))
                    .w(px(724.))
                    .flex_none()
                    .track_focus(&self.recent_focus[i])
                    .focus_visible(|d| d.bg(rgb(accent().tint)).border_color(rgb(accent().color)))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(10.))
                    .py(px(9.))
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(accent().tint)))
                    .child(if merge {
                        icon(Icon::Connected, p.right, 19.)
                    } else {
                        icon(Icon::SideBySide, p.left, 19.)
                    })
                    .child(div().w(px(68.)).text_color(rgb(p.muted)).child(if merge {
                        tr("controls-merge")
                    } else {
                        tr("merge-compare")
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(rgb(p.muted))
                                    .child(paths.clone()),
                            ),
                    )
                    .tooltip(controls::tooltip(paths))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(start) = Start::files(&files) {
                            v.show(start, cx);
                        }
                    })),
            );
        }
        div()
            .size_full()
            .track_focus(&self.focus)
            .bg(rgb(p.panel))
            .text_color(rgb(p.ink))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .on_key_down(cx.listener(Self::key))
            .on_drag_move(files::drag_enter)
            .on_drop(cx.listener(|v, paths: &ExternalPaths, _, cx| {
                if let Some(start) = Start::files(paths.paths()) {
                    v.show(start, cx);
                } else {
                    v.invalid_drop = true;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("home")
                    .tab_group()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .overflow_y_scroll()
                    .track_scroll(&self.home_scroll)
                    .pb(px(16.))
                    .child(body.flex_none())
                    .children(rows),
            )
    }
}

impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = if let Some(page) = &self.settings_page {
            self.render_settings(page, cx).into_any_element()
        } else {
            match &self.screen {
                Screen::Home => {
                    if self.focus_next {
                        self.focus_next = false;
                        self.focus.focus(w, cx);
                    }
                    self.home(w, cx).into_any_element()
                }
                Screen::Diff(d) => d.clone().into_any_element(),
                Screen::Folders(f) => f.clone().into_any_element(),
                Screen::Table(t) => t.clone().into_any_element(),
                Screen::Hex(h) => h.clone().into_any_element(),
                Screen::Merge(m) => m.clone().into_any_element(),
            }
        };
        if let Some(picker) = &self.languages {
            div()
                .size_full()
                .relative()
                .child(screen)
                .child(self.render_languages(picker, cx))
                .into_any_element()
        } else if self.settings_page.is_none()
            && let Some(message) = &self.grammar_notice
        {
            div()
                .size_full()
                .relative()
                .child(screen)
                .child(self.notice(message, cx))
                .into_any_element()
        } else {
            screen
        }
    }
}
