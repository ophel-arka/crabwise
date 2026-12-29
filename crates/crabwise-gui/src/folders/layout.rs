use super::*;
use controls::{bytes, panel_button as button};
use crabwise_io::folders::{Criterion, Entry, Kind};
use icons::{Icon, icon};

const MIDDLE: f32 = 154.;

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Directory => tr("folders-folders"),
        Status::LeftOnly => tr("folders-left-only"),
        Status::RightOnly => tr("folders-right-only"),
        Status::Different => tr("folders-different"),
        Status::Identical => tr("controls-identical"),
        Status::Equivalent => tr("controls-equivalent"),
        Status::Error => tr("folders-errors"),
        Status::Skipped => tr("folders-skipped"),
        Status::Pending => tr("folders-not-checked-yet"),
        Status::TypeConflict => tr("folders-type-conflict"),
    }
}

pub(super) fn label(filter: Filter) -> &'static str {
    match filter {
        Filter::All => tr("folders-all-entries"),
        Filter::Changes => tr("controls-changes-only"),
        Filter::Issues => tr("folders-unverified"),
        Filter::Only(s) => status_name(s),
    }
}

fn color(status: Status) -> u32 {
    let p = palette();
    match status {
        Status::LeftOnly => p.left,
        Status::RightOnly => p.right,
        Status::Different => p.change,
        Status::Identical => p.muted,
        Status::Equivalent => p.auto,
        Status::TypeConflict | Status::Error => p.warn,
        _ => p.muted,
    }
}

fn detail(e: &Entry) -> String {
    if let Some(error) = &e.error {
        return i18n::diagnostic(error);
    }
    let method = match e.criterion {
        Criterion::None if e.status == Status::Skipped => {
            tr("folders-link-or-special-file-skipped")
        }
        Criterion::None => status_name(e.status),
        Criterion::Metadata => tr("folders-metadata"),
        Criterion::Bytes => tr("folders-byte-comparison"),
        Criterion::Text => tr("folders-text-rules"),
    };
    let mut result = format!("{}   ·   {method}", e.path);
    if let Some(name) = &e.profile {
        result.push_str(&format!("   ·   {}", controls::profile_label(name)));
    }
    if e.binary {
        result.push_str(&format!(
            "   ·   {}",
            tr("folders-binary-or-unsupported-text")
        ));
    }
    result
}

impl FolderView {
    fn toolbar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        use actions::Choice;
        use controls::{tool_button, tooltip};
        let can_open = self.tree.can_open() && !self.jobs.busy();
        let pair = self.tree.can_open_hex() && !self.jobs.busy();
        let expand = self.tree.has_collapsed();
        let options = if self.config.text.is_some() {
            tr("folders-text-rules")
        } else {
            tr("folders-bytes")
        };
        let filter = label(self.tree.filter);
        let mut bar = self
            .tools(width, cx)
            .child(
                tool_button("folder-options", Some(Icon::Filters), options, false, false)
                    .tooltip(tooltip(tr("folders-comparison-options")))
                    .on_click(cx.listener(|v, _, w, cx| v.run(Choice::Options, w, cx))),
            )
            .child(
                tool_button("status", None, filter, false, true)
                    .tooltip(tooltip(tr("inspect-filter-by-status")))
                    .when(self.tree.filter != Filter::All, |d| {
                        d.bg(rgb(accent().tint))
                    })
                    .on_click(
                        cx.listener(|v, _, w, cx| v.toolbar_menu(commands::Branch::Filters, w, cx)),
                    ),
            )
            .child(
                tool_button(
                    "fold",
                    None,
                    if expand {
                        tr("folders-expand-all")
                    } else {
                        tr("folders-collapse-all")
                    },
                    false,
                    false,
                )
                .on_click(cx.listener(move |v, _, w, cx| v.run(Choice::Expand(expand), w, cx))),
            )
            .child(div().flex_1());
        for (id, glyph, tip, choice, enabled) in [
            (
                "folder-table",
                Icon::Table,
                tr("table-table-compare-tooltip"),
                Choice::Table,
                pair,
            ),
            (
                "folder-hex",
                Icon::Hex,
                tr("hex-hex-compare-tooltip"),
                Choice::Hex,
                pair,
            ),
            (
                "folder-open",
                Icon::SideBySide,
                tr("folders-open-diff"),
                Choice::Compare,
                can_open,
            ),
        ] {
            let text = if id == "folder-open" && width >= 960. {
                tip
            } else {
                ""
            };
            bar = bar.child(
                tool_button(id, Some(glyph), text, false, false)
                    .tooltip(tooltip(tip))
                    .when(!enabled, |b| b.opacity(0.45).cursor_default())
                    .when(enabled, |b| {
                        b.on_click(cx.listener(move |v, _, w, cx| v.run(choice, w, cx)))
                    }),
            );
        }
        bar
    }

    fn counters(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let c = self.tree.report.counts;
        [
            (Status::LeftOnly, c.left_only),
            (Status::Different, c.different),
            (Status::RightOnly, c.right_only),
            (Status::Equivalent, c.equivalent),
            (Status::Error, c.error),
        ]
        .into_iter()
        .enumerate()
        .filter(|(i, (_, n))| *i < 3 || *n > 0)
        .map(|(i, (status, n))| {
            let filter = Filter::Only(status);
            let on = self.tree.filter == filter;
            div()
                .id(("folder-count", i))
                .px(px(5.))
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(rgb(color(status)))
                .hover(|d| d.bg(rgb(palette().track)))
                .when(on, |d| d.bg(rgb(accent().tint)))
                .child(format!("{}  {n}", status_name(status)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.filter(if on { Filter::All } else { filter }, cx)
                }))
        })
        .collect()
    }

    fn cell(&self, e: &Entry, i: usize) -> Div {
        let p = palette();
        let mut cell = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(7.))
            .h_full()
            .pl(px(10. + e.depth.min(12) as f32 * 14.))
            .pr(px(10.));
        if let Some(item) = [&e.left, &e.right][i] {
            let folder = item.kind == Kind::Directory;
            let name = item.path.rsplit('/').next().unwrap_or_default().to_owned();
            let ink = if folder {
                p.ink
            } else if matches!(e.status, Status::LeftOnly | Status::RightOnly) {
                color(e.status)
            } else {
                p.muted
            };
            cell = cell
                .child(div().w(px(12.)).flex_none().when(
                    folder && e.descendants.is_some_and(|c| c.total() > 0),
                    |d| {
                        d.child(icon(
                            if self.tree.collapsed(e) {
                                Icon::ChevronRight
                            } else {
                                Icon::Down
                            },
                            p.muted,
                            12.,
                        ))
                    },
                ))
                .child(icon(if folder { Icon::Open } else { Icon::File }, ink, 16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(settings::font_size()))
                        .when(folder, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(name),
                )
                .when_some(item.size, |d, size| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(p.muted))
                            .child(bytes(size)),
                    )
                });
        }
        cell
    }

    fn row(&self, slot: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette();
        let e = self.tree.entry(slot).unwrap();
        let folder = e.descendants.is_some();
        let counts = e.descendants.unwrap_or_default();
        let changes = counts.changes(self.config.ignore_unimportant());
        let issues = counts.error + counts.pending + counts.skipped;
        let mut ink = color(e.status);
        let mut title = status_name(e.status).to_string();
        if e.status == Status::Directory {
            if issues > 0 {
                ink = p.warn;
            } else if changes > 0 {
                ink = p.change;
            }
            title = if counts.total() == 0 {
                tr("merge-empty").into()
            } else {
                format!(
                    "{} / {}{}",
                    changes,
                    counts.total(),
                    if issues > 0 { "  !" } else { "" }
                )
            };
        }
        let hint = if folder && self.jobs.busy() && !self.tree.report.inventory_complete {
            format!("{}   ·   {}", e.path, tr("folders-scanning"))
        } else if folder && e.error.is_none() {
            msg!(
                folder_summary,
                path = e.path.as_str(),
                changes = msg!(count_changes, count = changes),
                entries = msg!(count_entries, count = counts.total()),
                issues = msg!(count_unverified, count = issues)
            )
        } else {
            detail(e)
        };
        let selected = self.tree.selected == slot;
        div()
            .id(("folder-item", slot))
            .flex()
            .w_full()
            .h(px(30_f32.max(settings::font_size() + 9.)))
            .items_center()
            .cursor_pointer()
            .border_l_2()
            .border_color(rgb(if selected { accent().color } else { p.paper }))
            .when(folder, |d| d.bg(rgb(p.panel)))
            .when(selected, |d| d.bg(rgb(accent().tint)))
            .when(!selected, |d| d.hover(|d| d.bg(rgb(p.track))))
            .child(self.cell(e, 0))
            .child(
                div()
                    .flex_none()
                    .w(px(MIDDLE))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(ink))
                    .border_x_1()
                    .border_color(rgb(p.divider))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(self.cell(e, 1))
            .tooltip(controls::tooltip(hint))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, event: &MouseDownEvent, _, cx| {
                    v.tree.selected = slot;
                    if (folder && event.click_count == 1) || (!folder && event.click_count == 2) {
                        v.activate(cx);
                    }
                    cx.notify();
                }),
            )
    }

    fn profile_chooser(&self, panel: &OptionsPanel, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let names = if self.tree.report.profiles.is_empty() {
            controls::session_profiles(&self.rules.library)
        } else {
            &self.tree.report.profiles
        };
        let mut choices = div()
            .id("folder-grammars")
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .max_h(px(310.))
            .overflow_y_scroll();
        for (i, name) in controls::profile_names(names).enumerate() {
            let selected = name == panel.text.profile;
            let name = name.to_owned();
            choices = choices.child(
                div()
                    .id(("folder-profile", i))
                    .w(px(198.))
                    .h(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(rgb(accent().tint)).text_color(rgb(accent().color))
                    })
                    .hover(|d| d.bg(rgb(p.track)))
                    .child(
                        div()
                            .w(px(14.))
                            .when(selected, |d| d.child(icon(Icon::Tick, accent().color, 14.))),
                    )
                    .child(div().truncate().child(controls::profile_label(&name)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(o) = &mut v.options {
                            o.text.profile = name.clone();
                            o.picking_profile = false;
                        }
                        cx.notify();
                    })),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(rgba(p.overlay))
            .child(
                div()
                    .w(px(670.))
                    .flex()
                    .flex_col()
                    .p(px(18.))
                    .gap(px(14.))
                    .rounded(px(11.))
                    .bg(rgb(p.paper))
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(
                                button(
                                    "back-options",
                                    tr("folders-comparison-options"),
                                    Some(Icon::ChevronLeft),
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        if let Some(o) = &mut v.options {
                                            o.picking_profile = false;
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("controls-text-grammar")),
                            ),
                    )
                    .child(choices),
            )
    }

    fn options_panel(&self, panel: &OptionsPanel, cx: &mut Context<Self>) -> Div {
        if panel.picking_profile {
            return self.profile_chooser(panel, cx);
        }
        let p = palette();
        let mut card = div()
            .flex()
            .flex_col()
            .w(px(670.))
            .gap(px(9.))
            .p(px(18.))
            .rounded(px(11.))
            .shadow_lg()
            .bg(rgb(p.paper))
            .occlude()
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("folders-comparison-options")),
            )
            .child(
                div()
                    .text_color(rgb(p.muted))
                    .child(tr("folders-masks-hint"))
                    .child("   *.rs; src/**/*.ts"),
            );
        for (i, title) in [tr("folders-include"), tr("folders-exclude")]
            .into_iter()
            .enumerate()
        {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .gap(px(8.))
                    .child(div().w(px(146.)).child(title))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(panel.fields[i].clone()),
                    ),
            );
        }
        if panel.text_mode {
            card = card.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().w(px(146.)).child(tr("controls-text-grammar")))
                    .child(
                        button(
                            "pick-folder-profile",
                            controls::profile_label(&panel.text.profile),
                            Some(Icon::Down),
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.panel.focus.focus(w, cx);
                            if let Some(o) = &mut v.options {
                                o.picking_profile = true;
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        let opt = &panel.text.options;
        let mut switches = div().flex().flex_wrap().gap(px(4.));
        for (i, (on, title)) in [
            (panel.fold, tr("folders-ignore-case-in-names")),
            (panel.text_mode, tr("folders-use-text-rules")),
            (opt.ignore_inner_space, tr("controls-ignore-whitespace")),
            (opt.ignore_case, tr("controls-ignore-case")),
            (opt.ignore_eol, tr("controls-ignore-line-endings")),
            (
                opt.keep_comments,
                tr("controls-treat-comments-as-important"),
            ),
            (
                panel.text.view.ignore_unimportant,
                tr("folders-ignore-equivalent-files-in-changes"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 1 && !panel.text_mode {
                break;
            }
            switches = switches.child(
                div()
                    .id(("folder-option", i))
                    .w(px(310.))
                    .h(px(28.))
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(16.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(if on { accent().color } else { p.thumb }))
                            .when(on, |d| {
                                d.bg(rgb(accent().tint)).child(icon(
                                    Icon::Tick,
                                    accent().color,
                                    14.,
                                ))
                            }),
                    )
                    .child(title)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(o) = &mut v.options {
                            let rules = &mut o.text.options;
                            match i {
                                0 => o.fold = !o.fold,
                                1 => o.text_mode = !o.text_mode,
                                2 => rules.set_ignore_whitespace(!rules.ignore_inner_space),
                                3 => rules.ignore_case = !rules.ignore_case,
                                4 => rules.ignore_eol = !rules.ignore_eol,
                                5 => rules.keep_comments = !rules.keep_comments,
                                _ => {
                                    o.text.view.ignore_unimportant = !o.text.view.ignore_unimportant
                                }
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(p.overlay))
            .flex()
            .items_center()
            .justify_center()
            .child(
                card.child(switches).child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("discard-options", tr("controls-cancel"), None)
                                .on_click(cx.listener(|v, _, _, cx| v.set_options(false, cx))),
                        )
                        .child(
                            button("apply-options", tr("folders-apply"), None)
                                .bg(rgb(accent().tint))
                                .text_color(rgb(accent().color))
                                .on_click(cx.listener(|v, _, _, cx| v.set_options(true, cx))),
                        ),
                ),
            )
    }

    fn footer(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let r = &self.tree.report;
        let mut warning = false;
        let info = if !self.message.is_empty() {
            warning = true;
            i18n::diagnostic(&self.message)
        } else if self.jobs.busy() {
            match self.progress.lock().unwrap().progress {
                Progress::Discovering(n) => msg!(scan_progress, count = n),
                Progress::Comparing { done, total } => {
                    msg!(compare_progress, done = done, total = total)
                }
            }
        } else if r.interrupted.is_some() {
            warning = true;
            msg!(scan_interrupted, count = r.counts.pending)
        } else if let Some(e) = self.tree.current() {
            warning = e.error.is_some();
            detail(e)
        } else {
            tr("folders-read-only-scan").to_string()
        };
        let c = r.counts;
        div()
            .h(px(36.))
            .flex_none()
            .flex()
            .gap(px(14.))
            .px(px(12.))
            .items_center()
            .border_t_1()
            .border_color(rgb(p.border))
            .bg(rgb(p.panel))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(if warning { p.warn } else { p.muted }))
                    .child(info),
            )
            .children(self.counters(cx))
            .when(width >= 1080., |d| {
                d.child(div().text_color(rgb(p.muted)).child(msg!(
                    folder_totals,
                    entries = msg!(count_entries, count = c.total()),
                    changes = msg!(
                        count_changes,
                        count = c.changes(self.config.ignore_unimportant())
                    )
                )))
            })
    }
}

impl Render for FolderView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.panel.focus_on_render(w, cx);
        let p = palette();
        let count = self.tree.visible.len();
        let mut body = div().flex().flex_1().min_h_0().overflow_hidden();
        if count > 0 {
            flow::AutoScroll::tick_vertical(&mut self.panel.autoscroll, w, &self.panel.scroll);
            body = body
                .on_mouse_down(
                    MouseButton::Middle,
                    flow::AutoScroll::start(false, |v| &mut v.panel.autoscroll, cx),
                )
                .child(
                    div().flex_1().min_w_0().h_full().child(
                        uniform_list(
                            "folder-tree",
                            count,
                            cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                                range.map(|slot| v.row(slot, cx)).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.panel.scroll)
                        .size_full(),
                    ),
                )
                .child(flow::vertical_scrollbar(
                    &self.panel.scroll,
                    grid::RAIL,
                    count,
                    vec![],
                    false,
                    Self::move_thumb,
                    cx,
                ));
        } else {
            self.panel.autoscroll = None;
            let hint = if !self.ready() {
                tr("folders-choose-or-drop-two-folders-to-compare")
            } else if self.jobs.busy() {
                tr("folders-scanning")
            } else if self.tree.report.interrupted.is_some() {
                tr("folders-scan-interrupted")
            } else if !self.message.is_empty() {
                tr("folders-check-the-comparison-options")
            } else {
                tr("folders-no-entries-match-the-current-filters")
            };
            body = body
                .flex_col()
                .justify_center()
                .items_center()
                .gap(px(14.))
                .text_color(rgb(p.muted))
                .child(icon(Icon::Open, p.thumb, 42.))
                .child(hint);
        }
        let width = f32::from(w.viewport_size().width);
        let half = (width - grid::RAIL) / 2.;
        let frame = self
            .frame(Self::key, cx)
            .on_drop(cx.listener(|v, paths: &ExternalPaths, _, cx| {
                if v.options.is_none() && !v.panel.editing() {
                    let side = usize::from(!v.config.roots[0].as_os_str().is_empty());
                    v.set_paths(paths.paths(), side, cx);
                }
            }))
            .child(self.menubar(cx))
            .child(self.toolbar(width, cx))
            .child(
                controls::sources(grid::RAIL)
                    .child(self.source(0, half, None, cx))
                    .child(self.source(1, half, None, cx)),
            )
            .child(body)
            .child(self.footer(width, cx));
        self.with_overlays(frame, w, cx)
            .when_some(self.options.as_ref(), |d, o| {
                d.child(self.options_panel(o, cx))
            })
    }
}
