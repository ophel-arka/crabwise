//! Settings share one navigation stack with the live session underneath.
use super::*;
use controls::{panel_button, tooltip};
use grammar_page::Grammars;
mod report;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    Appearance,
    Grammars,
    About,
}

impl Section {
    const ALL: [Self; 3] = [Self::Appearance, Self::Grammars, Self::About];

    fn title(self) -> &'static str {
        match self {
            Self::Appearance => tr("controls-appearance"),
            Self::Grammars => tr("grammars-title"),
            Self::About => tr("settings-about"),
        }
    }
}

pub(super) struct Page {
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    scroll: ScrollHandle,
    pub(super) section: Section,
    pub(super) cursor: Option<usize>,
    pub(super) grammars: Grammars,
    licenses: Option<PathBuf>,
    report: report::Status,
}

// Resolve relative to the installed program, never to the directory being compared.
fn licenses() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.join("licenses");
    dir.join("NOTICE.txt").is_file().then_some(dir)
}

impl Page {
    fn report_index(&self) -> usize {
        if self.licenses.is_some() { 2 } else { 0 }
    }

    pub(super) fn highlight(&self, index: usize) -> impl FnOnce(Stateful<Div>) -> Stateful<Div> {
        let focused = self.cursor == Some(index);
        move |button| button.when(focused, |d| d.border_color(rgb(palette().ink)))
    }

    fn step(&mut self, reverse: bool, n: usize) {
        if n == 0 {
            return;
        }
        let next = match (self.cursor, reverse) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        self.cursor = Some(next);
        // Keep the active controls visible even at the minimum window height.
        let bottom = match self.section {
            Section::Appearance => {
                (2..theme::PICKER_ITEMS).contains(&next) || next > theme::PICKER_ITEMS
            }
            Section::Grammars => self.grammars.has_backup() && next == n - 1,
            Section::About => true,
        };
        self.scroll.set_offset(point(
            px(0.),
            if bottom {
                -self.scroll.max_offset().y
            } else {
                px(0.)
            },
        ));
    }
}

impl Workspace {
    pub(crate) fn show_settings(
        owner: &WeakEntity<Self>,
        section: Section,
        w: &mut Window,
        cx: &mut App,
    ) {
        let owner = owner.clone();
        w.defer(cx, move |w, cx| {
            let _ = owner.update(cx, |v, cx| v.open_settings(section, w, cx));
        });
    }

    pub(super) fn open_settings(
        &mut self,
        section: Section,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.settings_page.get_or_insert_with(|| {
            let previous = w.focused(cx);
            let focus = cx.focus_handle();
            focus.focus(w, cx);
            Page {
                focus,
                previous,
                section,
                cursor: None,
                scroll: ScrollHandle::new(),
                grammars: Grammars::default(),
                licenses: None,
                report: report::Status::Idle,
            }
        });
        if page.grammars.busy || page.grammars.confirm {
            return;
        }
        page.section = section;
        page.cursor = None;
        page.scroll = ScrollHandle::new();
        if section == Section::About {
            page.licenses = licenses();
        }
        if section == Section::Grammars && !page.grammars.scanned() {
            self.scan_grammars(cx);
        }
        cx.notify();
    }

    pub(super) fn back_from_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = &mut self.settings_page else {
            return;
        };
        if page.grammars.busy {
            return;
        }
        if page.grammars.confirm {
            page.grammars.confirm = false;
            page.cursor = None;
        } else if let Some(page) = self.settings_page.take() {
            if matches!(self.screen, Screen::Home) {
                self.focus_next = true;
            } else if let Some(previous) = page.previous {
                previous.focus(w, cx);
            }
        }
        cx.notify();
    }

    fn settings_zoom(&self, key: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        // Use the same reveal logic as the document's own zoom keys.
        match &self.screen {
            Screen::Diff(view) => {
                view.update(cx, |v, cx| v.execute(commands::Action::Zoom(key), w, cx))
            }
            Screen::Merge(view) => {
                view.update(cx, |v, cx| v.execute(commands::Action::Zoom(key), w, cx))
            }
            _ => {
                settings::zoom(key);
            }
        }
        cx.notify();
    }

    fn settings_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = &mut self.settings_page else {
            return;
        };
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let key = k.key.as_str();
        match key {
            "escape" => self.back_from_settings(w, cx),
            "l" if ctrl => self.open_languages(w, cx),
            "t" if ctrl && k.modifiers.shift => theme::toggle(),
            "+" | "=" | "add" if ctrl => self.settings_zoom("+", w, cx),
            "-" | "subtract" if ctrl => self.settings_zoom("-", w, cx),
            "0" if ctrl => self.settings_zoom("0", w, cx),
            "left" | "right" if !ctrl => {
                let n = Section::ALL.len();
                let i = (page.section as usize + if key == "left" { n - 1 } else { 1 }) % n;
                self.open_settings(Section::ALL[i], w, cx);
            }
            "tab" | "up" | "down" => {
                let count = match page.section {
                    Section::Appearance => theme::PICKER_ITEMS + 4,
                    Section::Grammars if self.library.is_some() => page.grammars.controls(),
                    Section::About => page.report_index() + 1,
                    _ => 0,
                };
                page.step(key == "up" || (key == "tab" && k.modifiers.shift), count);
            }
            "pageup" | "pagedown" | "home" | "end" => {
                let scroll = &page.scroll;
                let y = match key {
                    "pageup" => scroll.offset().y + scroll.bounds().size.height,
                    "pagedown" => scroll.offset().y - scroll.bounds().size.height,
                    "home" => px(0.),
                    _ => -scroll.max_offset().y,
                };
                scroll.set_offset(point(px(0.), y.clamp(-scroll.max_offset().y, px(0.))));
            }
            "enter" | "space" if !ctrl => {
                let Some(i) = page.cursor else { return };
                match page.section {
                    Section::Appearance if i < theme::PICKER_ITEMS => theme::apply_picker(i),
                    Section::Appearance if i == theme::PICKER_ITEMS => self.open_languages(w, cx),
                    Section::Appearance => {
                        self.settings_zoom(["-", "+", "0"][i - theme::PICKER_ITEMS - 1], w, cx)
                    }
                    Section::Grammars => self.grammar_key(i, w, cx),
                    Section::About if i == page.report_index() => self.save_report(w, cx),
                    Section::About => {
                        if let Some(dir) = &page.licenses {
                            if i == 0 {
                                cx.open_with_system(&dir.join("NOTICE.txt"));
                            } else {
                                cx.open_with_system(dir);
                            }
                        }
                    }
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }

    pub(super) fn render_settings(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let a = accent();
        let busy = page.grammars.confirm || page.grammars.busy;
        let content = match page.section {
            Section::Appearance => self.appearance(page, cx),
            Section::Grammars => self.render_grammars(page, cx),
            Section::About => about(page, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.panel))
            .font_family("Segoe UI")
            .text_size(px(14.))
            .text_color(rgb(p.ink))
            .track_focus(&page.focus)
            .on_key_down(cx.listener(Self::settings_key))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .px(px(18.))
                    .h(px(54.))
                    .bg(rgb(p.paper))
                    .border_b_1()
                    .border_color(rgb(p.border))
                    .child(
                        panel_button(
                            "settings-back",
                            tr("controls-back"),
                            Some(Icon::ChevronLeft),
                        )
                        .tooltip(tooltip("Esc"))
                        .on_click(cx.listener(|v, _, w, cx| v.back_from_settings(w, cx))),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("shell-settings")),
                    )
                    .child(div().flex_1())
                    .children(Section::ALL.into_iter().map(|section| {
                        let active = section == page.section;
                        div()
                            .id(("settings-section", section as usize))
                            .h(px(54.))
                            .flex()
                            .min_w_0()
                            .items_center()
                            .px(px(8.))
                            .border_b_2()
                            .border_color(rgb(if active { a.color } else { p.border }))
                            .text_color(rgb(if active { a.color } else { p.muted }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(!busy, |d| {
                                d.cursor_pointer().hover(|d| d.bg(rgb(a.tint))).on_click(
                                    cx.listener(move |v, _, w, cx| v.open_settings(section, w, cx)),
                                )
                            })
                            .child(div().truncate().child(section.title()))
                            .tooltip(tooltip(section.title()))
                    })),
            )
            .child(
                div()
                    .id(("settings-content", page.section as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&page.scroll)
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(792.))
                            .flex_none()
                            .p(px(20.))
                            .child(content),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .py(px(6.))
                    .px(px(20.))
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .child(tr("settings-navigation")),
            )
    }

    #[cfg(test)]
    pub(crate) fn settings_section(&self) -> Option<Section> {
        self.settings_page.as_ref().map(|p| p.section)
    }
}

fn card() -> Div {
    let p = palette();
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(20.))
        .border_1()
        .border_color(rgb(p.border))
        .rounded(px(10.))
        .bg(rgb(p.paper))
}

fn heading(title: &'static str) -> Div {
    div()
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

impl Workspace {
    fn appearance(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let lang = i18n::language(i18n::locale());
        let font = settings::font_size();
        let first = theme::PICKER_ITEMS;
        let mut zoom = div().flex().items_center().gap(px(8.));
        for (i, (id, key, label, tip)) in [
            ("smaller", "-", "−", tr("shell-decrease-font-size")),
            ("larger", "+", "+", tr("shell-increase-font-size")),
            (
                "reset-size",
                "0",
                tr("settings-reset"),
                tr("shell-reset-font-size"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 1 {
                zoom = zoom.child(div().w(px(42.)).text_center().child(format!("{font} px")));
            }
            if i == 2 {
                zoom = zoom.child(div().flex_1());
            }
            zoom = zoom.child(
                panel_button(id, label, None)
                    .map(page.highlight(first + i + 1))
                    .tooltip(tooltip(tip))
                    .on_click(cx.listener(move |v, _, w, cx| v.settings_zoom(key, w, cx))),
            );
        }
        div()
            .flex()
            .gap(px(16.))
            .child(
                card()
                    .flex_1()
                    .min_w_0()
                    .child(heading(tr("controls-appearance")))
                    .child(theme::appearance(cx, page.cursor)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        card().child(heading(tr("shell-language"))).child(
                            panel_button("settings-language", lang.name, None)
                                .map(page.highlight(first))
                                .justify_between()
                                .min_w_0()
                                .overflow_hidden()
                                .child(icon(Icon::Down, p.muted, 15.))
                                .tooltip(tooltip(tr("controls-change-language-tooltip")))
                                .on_click(cx.listener(|v, _, w, cx| v.open_languages(w, cx))),
                        ),
                    )
                    .child(
                        card()
                            .flex_1()
                            .child(heading(tr("shell-font-size")))
                            .child(zoom)
                            .child(
                                div()
                                    .bg(rgb(p.panel))
                                    .rounded(px(7.))
                                    .p(px(12.))
                                    .truncate()
                                    .font_family("Consolas")
                                    .text_size(px(font))
                                    .child("Aa  0123  { }  →"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(p.muted))
                                    .child(tr("settings-appearance-hint")),
                            ),
                    ),
            )
    }
}

fn about(page: &Page, cx: &mut Context<Workspace>) -> Div {
    let p = palette();
    let mut info = card()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(icons::app_icon(52.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(24.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Crabwise"),
                        )
                        .child(
                            div()
                                .text_color(rgb(p.muted))
                                .child(msg!(settings_version, version = env!("CARGO_PKG_VERSION"))),
                        ),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("build-platform")
                        .text_color(rgb(p.muted))
                        .child(match env!("CRABWISE_TARGET") {
                            "x86_64-pc-windows-msvc" => "Windows x64 · MSVC",
                            "x86_64-pc-windows-gnu" => "Windows x64 · GNU",
                            "x86_64-unknown-linux-gnu" => "Linux x64 · GNU",
                            target => target,
                        })
                        .tooltip(tooltip(env!("CRABWISE_TARGET"))),
                ),
        )
        .child(
            div()
                .border_t_1()
                .border_color(rgb(p.border))
                .pt(px(14.))
                .child(heading(tr("settings-notices"))),
        )
        .children(
            [
                ("GPUI", "Apache-2.0"),
                ("Fluent", "Apache-2.0 OR MIT"),
                ("Rust", "Apache-2.0 OR MIT"),
            ]
            .into_iter()
            .map(|(name, license)| {
                div()
                    .flex()
                    .justify_between()
                    .child(name)
                    .child(div().text_color(rgb(p.muted)).child(license))
            }),
        );
    if let Some(dir) = &page.licenses {
        let notice = dir.join("NOTICE.txt");
        let folder = dir.clone();
        info = info.child(
            div()
                .flex()
                .gap(px(10.))
                .child(
                    panel_button("notices", tr("settings-open-notices"), Some(Icon::File))
                        .map(page.highlight(0))
                        .tooltip(tooltip(notice.display().to_string()))
                        .on_click(move |_, _, cx| cx.open_with_system(&notice)),
                )
                .child(
                    panel_button("licenses", tr("settings-open-licenses"), Some(Icon::Open))
                        .map(page.highlight(1))
                        .tooltip(tooltip(folder.display().to_string()))
                        .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                ),
        );
    } else {
        info = info.child(
            div()
                .text_color(rgb(p.muted))
                .child(tr("settings-missing-notices")),
        );
    }
    info.child(report::controls(page, cx))
}
