//! Text diff toolbar, file headers and popup menus.
use super::*;
use crabwise_core::Outcome;

pub(super) fn button(
    id: &'static str,
    glyph: Icon,
    title: impl Into<SharedString>,
    cmd: Cmd,
    cx: &mut Context<DiffView>,
) -> Stateful<Div> {
    let primary = matches!(cmd, Cmd::Open(None));
    let menu = matches!(
        cmd,
        Cmd::Menu(Menu::Profile | Menu::Algorithm | Menu::Filters)
    );
    let title = title.into();
    let hint = match id {
        "undo" => Some(tr("controls-undo-tooltip")),
        "redo" => Some(tr("controls-redo-tooltip")),
        "save-left" | "save-right" => Some(tr("controls-save-tooltip")),
        "open" => Some(tr("controls-open-one-or-two-files-tooltip")),
        "swap" => Some(tr("controls-swap-sides-tooltip")),
        "reload" => Some(tr("controls-reload-files-tooltip")),
        "stop" => Some(tr("controls-cancel-comparison-esc")),
        "wrap" => Some(tr("controls-word-wrap-tooltip")),
        "detail" | "close-detail" => Some(tr("controls-show-or-hide-details-tooltip")),
        "copy" => Some(tr("controls-copy-selection-or-active-line-tooltip")),
        _ => None,
    };
    tool_button(id, Some(glyph), title, primary, menu)
        .when_some(hint, |d, text| d.tooltip(tooltip(text)))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            let disabled = match &cmd {
                Cmd::Undo => this.saving || !this.can_undo(),
                Cmd::Redo => this.saving || !this.can_redo(),
                Cmd::Save(side) => this.saving || !this.dirty(*side),
                _ => false,
            };
            if !disabled {
                this.command(cmd.clone(), cx);
            }
        }))
}

impl DiffView {
    pub(crate) fn filters(&self) -> [(Toggle, bool, &'static str); 8] {
        let r = &self.request;
        [
            (Toggle::Changes, r.changes_only, tr("controls-changes-only")),
            (
                Toggle::Minor,
                r.ignore_unimportant,
                tr("controls-hide-unimportant-differences"),
            ),
            (
                Toggle::Whitespace,
                r.options.ignore_inner_space,
                tr("controls-ignore-whitespace"),
            ),
            (
                Toggle::Case,
                r.options.ignore_case,
                tr("controls-ignore-case"),
            ),
            (
                Toggle::Eol,
                r.options.ignore_eol,
                tr("controls-ignore-line-endings"),
            ),
            (
                Toggle::Comments,
                r.options.keep_comments,
                tr("controls-treat-comments-as-important"),
            ),
            (
                Toggle::Separate,
                r.separate,
                tr("controls-separate-additions-and-removals"),
            ),
            (
                Toggle::ShowEndings,
                self.show_endings,
                tr("controls-show-line-endings"),
            ),
        ]
    }

    pub(super) fn toolbar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let algo = ALGORITHMS
            .iter()
            .find(|(a, _)| *a == self.request.alignment.algorithm)
            .map(|(_, name)| tr(name))
            .unwrap();
        let name = if self.request.profile == "auto" {
            self.model.as_ref().map_or("auto", |m| m.profile.as_str())
        } else {
            &self.request.profile
        };
        let count = self
            .filters()
            .iter()
            .filter(|(_, active, _)| *active)
            .count();
        let filters = if count == 0 {
            tr("controls-filters").to_owned()
        } else {
            msg!(active_filters, count = count)
        };
        let compact = width < 1250.;
        toolbar(width)
            .child(
                button(
                    "open",
                    Icon::Open,
                    if width < 960. {
                        ""
                    } else if compact {
                        tr("controls-open")
                    } else {
                        tr("controls-open-files")
                    },
                    Cmd::Open(None),
                    cx,
                )
                .ml(px(5.)),
            )
            .child(button("swap", Icon::Swap, "", Cmd::Swap, cx))
            .child(if self.jobs.busy() {
                button("stop", Icon::Close, "", Cmd::Cancel, cx)
            } else {
                button("reload", Icon::Reload, "", Cmd::Reload, cx)
            })
            .child(
                button("undo", Icon::Undo, "", Cmd::Undo, cx)
                    .when(!self.can_undo() || self.saving, |d| d.opacity(0.35)),
            )
            .child(
                button("redo", Icon::Redo, "", Cmd::Redo, cx)
                    .when(!self.can_redo() || self.saving, |d| d.opacity(0.35)),
            )
            .child(separator())
            .child(
                button(
                    "algorithm",
                    Icon::Align,
                    if compact { "" } else { algo },
                    Cmd::Menu(Menu::Algorithm),
                    cx,
                )
                .tooltip(tooltip(format!(
                    "{} · {algo}",
                    tr("controls-alignment-algorithm")
                ))),
            )
            .child(
                button(
                    "profile",
                    Icon::Code,
                    if compact {
                        String::new()
                    } else {
                        profile_label(name)
                    },
                    Cmd::Menu(Menu::Profile),
                    cx,
                )
                .tooltip(tooltip(format!(
                    "{} · {}",
                    tr("controls-text-grammar"),
                    profile_label(name)
                ))),
            )
            .child(
                button(
                    "filters",
                    Icon::Filters,
                    if compact {
                        String::new()
                    } else {
                        filters.clone()
                    },
                    Cmd::Menu(Menu::Filters),
                    cx,
                )
                .tooltip(tooltip(filters))
                .when(count > 0, |d| {
                    d.bg(rgb(accent().tint)).border_color(rgb(accent().border))
                }),
            )
            .child(layout_switch(
                width,
                settings::mode(),
                true,
                |v, mode, _, cx| v.command(Cmd::Layout(mode), cx),
                cx,
            ))
            .child(div().flex_1())
            .when_some(self.model.as_ref(), |d, m| {
                let empty = if m.outcome == Outcome::Identical {
                    tr("controls-identical")
                } else {
                    tr("controls-equivalent")
                };
                d.child(navigation(
                    width,
                    m.group(self.active),
                    m.groups.len(),
                    (empty, palette().plus),
                    |v, next, cx| v.command(Cmd::Navigate(next), cx),
                    cx,
                ))
            })
    }

    pub(super) fn header(
        &self,
        side: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let path = &self.request.paths[side];
        let dirty = self.dirty(side);
        let caption = path
            .parent()
            .map_or_else(String::new, |p| p.display().to_string());
        let mut name = path.file_name().map_or_else(
            || tr("controls-choose-file").into(),
            |n| n.to_string_lossy().into_owned(),
        );
        if dirty {
            name.insert_str(0, "* ");
        }
        let meta = self.model.as_ref().map(|m| {
            let d = &m.docs[side];
            msg!(count_lines, count = d.line_count())
        });
        let encoding = self
            .model
            .as_ref()
            .map(|m| m.docs[side].encoding())
            .or(self.request.encodings[side]);
        let head = div().id(("file", side)).tooltip(tooltip(format!(
            "{}  ·  Ctrl+{}{}",
            if path.as_os_str().is_empty() {
                tr("controls-choose-file-caption").to_owned()
            } else {
                path.display().to_string()
            },
            side + 1,
            if dirty {
                format!("  ·  {}", tr("controls-unsaved-changes"))
            } else {
                String::new()
            }
        )));
        source_header(
            head,
            side,
            width,
            Source {
                glyph: Icon::File,
                name,
                caption,
                meta,
                dirty,
            },
        )
        .child(codec_picker::button(
            side,
            encoding,
            move |v: &mut Self, _, cx| v.choose_encoding(side, cx),
            cx,
        ))
        .child(files::controls(
            self.file_path(side),
            width >= if dirty { 448. } else { 396. },
            false,
            move |v, action, w, cx| v.file_action(side, action, w, cx),
            cx,
        ))
        .when(dirty, |d| {
            d.child(
                button(
                    if side == 0 { "save-left" } else { "save-right" },
                    Icon::Save,
                    "",
                    Cmd::Save(side),
                    cx,
                )
                .when(self.saving, |d| d.opacity(0.35)),
            )
        })
        .on_click(cx.listener(move |this, _, _, cx| this.command(Cmd::Open(Some(side)), cx)))
    }

    pub(super) fn popup(
        &self,
        menu: Menu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let size = window.viewport_size();
        let w = f32::from(size.width);
        let x = if w >= 1250. { 288. } else { 205. };
        let menu_step = if w < 1250. { 58. } else { 132. };
        let mut rows: Vec<(String, bool, Cmd)> = vec![];
        let (title, left, width) = match menu {
            Menu::Line(_, _) => (tr("controls-copy-active-line"), 0., 268.),
            Menu::Algorithm => {
                for (a, name) in ALGORITHMS {
                    rows.push((
                        tr(name).into(),
                        self.request.alignment.algorithm == a,
                        Cmd::Algorithm(a),
                    ));
                }
                (tr("controls-alignment"), x, 203.)
            }
            Menu::Profile => {
                let (current, profiles) = self.profiles();
                for name in profile_names(profiles) {
                    rows.push((
                        profile_label(name),
                        current == name,
                        Cmd::Profile(name.into()),
                    ));
                }
                (tr("controls-grammar"), x + menu_step, 222.)
            }
            Menu::Filters => {
                for (t, active, name) in self.filters() {
                    rows.push((name.into(), active, Cmd::Toggle(t)));
                }
                (tr("controls-view-and-rules"), x + 2. * menu_step, 321.)
            }
            Menu::Help => (tr("controls-shortcuts"), (w - 408.) / 2., 408.),
        };
        let mut content = div()
            .id("menu")
            .flex()
            .flex_col()
            .p(px(6.))
            .overflow_y_scroll()
            .max_h(px(f32::from(size.height) - 82.))
            .bg(rgb(palette().paper))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(palette().border))
            .shadow_lg()
            .child(
                label(title, palette().ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .px(px(10.))
                    .py(px(8.))
                    .flex_none(),
            );
        let mut top = commands::HEIGHT + 42.;
        let mut left = left.min(w - width - 12.);
        if let Menu::Line(x, y) = menu
            && let Some(m) = self.model.as_ref()
        {
            left = (x as f32).min(w - width - 6.).max(0.);
            top = (y as f32).min(f32::from(size.height) - 128.).max(0.);
            for side in 0..2 {
                let (glyph, title, ink, key) = line_action(side, m.row(self.active).line(side));
                content = content.child(
                    div()
                        .id(("context-transfer", side))
                        .flex()
                        .items_center()
                        .flex_none()
                        .h(px(34.))
                        .rounded(px(5.))
                        .gap(px(8.))
                        .px(px(9.))
                        .hover(|d| d.bg(rgb(accent().tint)))
                        .cursor_pointer()
                        .child(icon(glyph, ink, 16.))
                        .child(label(title, ink).flex_1())
                        .child(
                            label(format!("Alt+Shift+{key}"), palette().muted).text_size(px(11.)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.command(Cmd::TransferLine(side), cx)
                        })),
                );
            }
        }
        if menu == Menu::Help {
            for (name, key) in [
                (tr("shell-search-commands"), "Ctrl+Shift+P"),
                (tr("controls-open-files"), "Ctrl+O"),
                (tr("controls-three-way-merge"), "Ctrl+Shift+M"),
                (tr("controls-left-right"), "Ctrl+1 / 2"),
                (tr("controls-swap-sides"), "Ctrl+Shift+S"),
                (tr("controls-reload"), "Ctrl+R"),
                (tr("controls-find"), "Ctrl+F"),
                (tr("controls-next-change"), "F7"),
                (tr("controls-previous-change"), "Shift+F7"),
                (tr("controls-changes-only"), "Ctrl+M"),
                (tr("controls-hide-unimportant"), "Ctrl+I"),
                (tr("controls-details"), "Ctrl+D"),
                (tr("controls-word-wrap"), "Ctrl+Shift+W"),
                (tr("controls-switch-diff-view"), "Ctrl+U"),
                (tr("controls-switch-side"), "Tab"),
                (tr("controls-select-all-copy"), "Ctrl+A / C"),
                (tr("controls-horizontal-scroll"), "←  /  →"),
                ("Zoom", "Ctrl + / − / 0"),
                (tr("controls-undo"), "Ctrl+Z"),
                (tr("controls-redo"), "Ctrl+Y"),
                (tr("controls-save-active-side"), "Ctrl+S"),
                (tr("controls-save-active-side-as"), "Ctrl+Alt+S"),
                (
                    tr("controls-copy-change-to-the-left-or-right"),
                    "Alt+← / Alt+→",
                ),
                (tr("controls-copy-active-line"), "Alt+Shift+← / →"),
                (tr("controls-change-language"), "Ctrl+L"),
                (tr("controls-appearance"), "Ctrl+,"),
                (tr("controls-toggle-light-dark"), "Ctrl+Shift+T"),
                (tr("controls-cancel"), "Esc"),
            ] {
                content = content.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .px(px(10.))
                        .h(px(28.))
                        .child(label(name, palette().ink))
                        .child(label(key, palette().muted).font_weight(FontWeight::MEDIUM)),
                );
            }
        }
        for (i, (name, on, cmd)) in rows.into_iter().enumerate() {
            content = content.child(
                div()
                    .id(("choice", i))
                    .flex()
                    .items_center()
                    .flex_none()
                    .h(px(33.))
                    .rounded(px(5.))
                    .gap(px(9.))
                    .px(px(9.))
                    .when(on, |d| d.bg(rgb(accent().tint)))
                    .hover(|d| d.bg(rgb(palette().track)))
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(15.))
                            .flex_none()
                            .when(on, |d| d.child(icon(Icon::Tick, accent().color, 15.))),
                    )
                    .child(label(name, if on { accent().color } else { palette().ink }).truncate())
                    .on_click(cx.listener(move |this, _, _, cx| this.command(cmd.clone(), cx))),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |v, e, w, cx| {
                    if matches!(menu, Menu::Line(..)) {
                        v.line_menu(e, w, cx);
                    } else {
                        v.menu = None;
                        cx.notify();
                        cx.stop_propagation();
                    }
                }),
            )
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                }),
            ))
            .when(menu == Menu::Help, |d| {
                d.flex().items_center().justify_center()
            })
            .child(
                div()
                    .when(menu != Menu::Help, |d| {
                        d.absolute().top(px(top)).left(px(left))
                    })
                    .w(px(width))
                    .occlude()
                    .when(matches!(menu, Menu::Line(..)), |d| {
                        d.on_mouse_down(MouseButton::Right, cx.listener(Self::line_menu))
                    })
                    .child(content),
            )
    }
}
