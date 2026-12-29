//! Compose the text diff grid, detail panel and status bar.
mod chrome;

use super::*;
use crate::{
    controls::*,
    grid::{RAIL, ending},
    icons::{Icon, icon},
};
use chrome::button;
use crabwise_core::{Class, EditKind};

impl DiffView {
    fn detail(&self, m: &Diff, side: usize, cx: &mut Context<Self>) -> Div {
        let item = m.row(self.active).line(side);
        let prefix = if side == 0 {
            tr("controls-l")
        } else {
            tr("controls-r")
        };
        let (number, text, tail) = match item {
            Some(line) => {
                let text = m.text(side, line);
                let preview: String = text.chars().take(16384).collect();
                (
                    format!("{prefix}  {}", line + 1),
                    preview.replace('\t', "    "),
                    ending(m.docs[side].ending(line)),
                )
            }
            None => (prefix.into(), tr("controls-missing-line").into(), ""),
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .items_start()
            .gap(px(12.))
            .child(
                label(
                    number,
                    if side == 0 {
                        palette().minus
                    } else {
                        palette().plus
                    },
                )
                .font_weight(FontWeight::SEMIBOLD)
                .w(px(60.))
                .line_height(px(23.))
                .text_right(),
            )
            .child(
                div()
                    .id(("detail-text", self.active * 2 + side))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .text_color(rgb(if item.is_some() {
                        palette().ink
                    } else {
                        palette().muted
                    }))
                    .font_family("Consolas")
                    .whitespace_normal()
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .child(text),
            )
            .child(
                label(tail, palette().muted)
                    .text_size(px(11.))
                    .line_height(px(23.)),
            )
            .when(m.group(self.active).is_some(), |d| {
                let (glyph, title, ink, key) = line_action(side, item);
                d.child(
                    div()
                        .id(("line-transfer", side))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_none()
                        .w(px(170.))
                        .h(px(23.))
                        .gap(px(6.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(rgb(palette().border))
                        .bg(rgb(palette().paper))
                        .cursor_pointer()
                        .hover(move |d| d.bg(rgb(accent().tint)).border_color(rgb(ink)))
                        .child(icon(glyph, ink, 15.))
                        .child(
                            label(title, ink)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(12.)),
                        )
                        .tooltip(tooltip(format!("{title} · Alt+Shift+{key}")))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.command(Cmd::TransferLine(side), cx)
                        })),
                )
            })
            .pr(px(16.))
    }

    fn details(&self, m: &Diff, cx: &mut Context<Self>) -> Div {
        let e = m.edit(self.active);
        let kind = match (e.class, e.edit.kind) {
            (Class::Equal, _) => tr("controls-identical-line"),
            (Class::Unimportant, _) => tr("controls-unimportant-difference"),
            (Class::Substitution, _) => tr("controls-substitution"),
            (_, EditKind::Insert) => tr("controls-added-line"),
            (_, EditKind::Delete) => tr("controls-removed-line"),
            _ => tr("controls-changed-line"),
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h(px(98.))
            .overflow_hidden()
            .border_t_1()
            .border_color(rgb(palette().border))
            .bg(rgb(palette().panel))
            .pb(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(37.))
                    .pl(px(16.))
                    .pr(px(8.))
                    .gap(px(9.))
                    .child(label(kind, palette().ink).font_weight(FontWeight::SEMIBOLD))
                    .when_some(e.inline.as_ref(), |d, edits| {
                        let n = edits.iter().filter(|e| e.kind != EditKind::Equal).count();
                        d.child(
                            label(
                                if n == 0 {
                                    tr("controls-line-endings-only").into()
                                } else {
                                    format!("·   {}", msg!(count_spans, count = n))
                                },
                                palette().muted,
                            )
                            .text_size(px(12.)),
                        )
                    })
                    .child(div().flex_1())
                    .child(button(
                        "copy",
                        Icon::Copy,
                        if self.copied {
                            tr("controls-copied")
                        } else {
                            tr("controls-copy")
                        },
                        Cmd::Copy,
                        cx,
                    ))
                    .child(button("close-detail", Icon::Close, "", Cmd::Details, cx)),
            )
            .gap(px(3.))
            .child(self.detail(m, 0, cx))
            .child(self.detail(m, 1, cx))
    }

    fn status(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let mut bar = div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(37.))
            .gap(px(16.))
            .px(px(12.))
            .border_t_1()
            .border_color(rgb(palette().border))
            .text_size(px(12.));
        if let Some(m) = &self.model {
            let c = &m.counts;
            for (s, color) in [
                (
                    format!("+  {}", msg!(count_additions, count = c.added)),
                    palette().plus,
                ),
                (
                    format!("−  {}", msg!(count_removals, count = c.removed)),
                    palette().minus,
                ),
                (
                    format!("~  {}", msg!(count_changes, count = c.replaced)),
                    accent().color,
                ),
            ] {
                bar = bar.child(label(s, color).font_weight(FontWeight::SEMIBOLD));
            }
            if c.minor != 0 {
                bar = bar.child(label(
                    if self.request.ignore_unimportant {
                        msg!(count_hidden, count = c.minor)
                    } else {
                        msg!(count_unimportant, count = c.minor)
                    },
                    palette().change,
                ));
            }
            if m.encoding_changed {
                bar = bar.child(label(tr("controls-different-encoding"), palette().change));
            }
        }
        let side = if self.side == 0 {
            tr("controls-left")
        } else {
            tr("controls-right")
        };
        bar.child(div().flex_1())
            .when(self.saving, |d| {
                d.child(label(tr("controls-saving"), palette().muted))
            })
            .when(!self.message.is_empty() && self.model.is_some(), |d| {
                let ink = if matches!(self.message_key, Some(("diff-saved", _))) {
                    palette().plus
                } else {
                    palette().minus
                };
                d.child(
                    label(self.message.clone(), ink)
                        .min_w_0()
                        .truncate()
                        .id("diff-message")
                        .tooltip(tooltip(self.message.clone())),
                )
            })
            .when(self.column > 0, |d| {
                d.child(label(
                    msg!(cursor_column, column = self.column + 1),
                    accent().color,
                ))
            })
            .when(width >= 1050., |d| {
                d.child(label(
                    if self.copied {
                        tr("controls-copied")
                    } else {
                        side
                    },
                    palette().muted,
                ))
            })
            .when(width >= 1280., |d| {
                d.child(label(tr("controls-f7-next-f7-previous"), palette().muted))
            })
            .child(
                button(
                    "wrap",
                    Icon::Wrap,
                    if width >= 980. {
                        tr("controls-word-wrap")
                    } else {
                        ""
                    },
                    Cmd::WordWrap,
                    cx,
                )
                .when(settings::word_wrap(), |d| {
                    d.bg(rgb(accent().tint)).border_color(rgb(accent().color))
                }),
            )
            .child(
                button(
                    "detail",
                    Icon::Details,
                    tr("controls-details"),
                    Cmd::Details,
                    cx,
                )
                .when(self.details, |d| d.bg(rgb(accent().tint))),
            )
    }

    fn empty(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.jobs.busy();
        let text = if busy {
            match self.progress.lock().map(|s| *s).unwrap_or(Stage::Reading) {
                Stage::Reading => tr("controls-reading-files"),
                Stage::Preparing => tr("controls-analyzing-text"),
                Stage::Classifying => tr("controls-classifying"),
                Stage::Rendering => tr("controls-preparing-view"),
                _ => tr("controls-aligning"),
            }
            .to_owned()
        } else if !self.message.is_empty() {
            self.message.clone()
        } else if !self.request.ready() {
            tr("shell-open-or-drop-two-files-to-compare").into()
        } else if self.model.as_ref().is_some_and(|m| m.encoding_changed) {
            tr("controls-no-visible-lines-different-encoding").into()
        } else if self.request.changes_only || self.request.ignore_unimportant {
            tr("controls-no-differences-match-these-filters").into()
        } else {
            tr("controls-both-files-are-empty").into()
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(17.))
            .px(px(40.))
            .child(crate::icons::app_icon(48.))
            .child(div().text_size(px(16.)).text_center().child(text))
            .when(!busy && self.model.is_none() && self.request.ready(), |d| {
                let error = self.message_key.as_ref().map_or("", |(_, msg)| msg);
                d.children(codec_picker::retry(
                    error,
                    self.request.paths.each_ref().map(|p| p.as_path()),
                    |v: &mut Self, side, _, cx| v.choose_encoding(side, cx),
                    cx,
                ))
                .child(
                    panel_button("open-as-hex", tr("hex-open-hex"), Some(Icon::Hex)).on_click(
                        cx.listener(|v, _, w, cx| v.execute(commands::Action::Hex, w, cx)),
                    ),
                )
            })
            .child(if busy {
                button(
                    "cancel",
                    Icon::Close,
                    tr("controls-cancel-esc"),
                    Cmd::Cancel,
                    cx,
                )
            } else if !self.request.ready() {
                button(
                    "choose",
                    Icon::Open,
                    tr("controls-choose-file-caption"),
                    Cmd::Open(
                        if self.request.paths.iter().all(|p| p.as_os_str().is_empty()) {
                            None
                        } else {
                            Some(usize::from(!self.request.paths[0].as_os_str().is_empty()))
                        },
                    ),
                    cx,
                )
            } else if self.model.is_some()
                && (self.request.changes_only || self.request.ignore_unimportant)
            {
                button(
                    "view",
                    Icon::Filters,
                    tr("controls-filters"),
                    Cmd::Menu(Menu::Filters),
                    cx,
                )
            } else {
                button(
                    "retry",
                    Icon::Reload,
                    tr("controls-reload"),
                    Cmd::Reload,
                    cx,
                )
            })
    }
}

impl Render for DiffView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_next {
            self.focus_next = false;
            self.focus.focus(window, cx);
        }
        let width = f32::from(window.viewport_size().width);
        let height = f32::from(window.viewport_size().height);
        let populated = self.model.as_ref().filter(|m| !m.shown.is_empty()).cloned();
        let split = settings::mode() != ViewMode::Unified;
        let band = grid::connected::width();
        let width_for_files = (width - RAIL - band).max(0.);
        let widths = if split {
            panes::sizes().diff_widths(width_for_files)
        } else {
            [width_for_files / 2.; 2]
        };
        if let Some((_, columns)) =
            flow::AutoScroll::tick(&mut self.autoscroll, window, &self.scroll, &self.scroll)
        {
            self.pan(columns);
        }
        let mut root = div()
            .relative()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(palette().paper))
            .text_color(rgb(palette().ink))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .on_key_down(cx.listener(Self::key))
            .on_drag_move(files::drag_enter)
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_pointer))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_pointer))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.open(paths.paths().to_vec(), None, cx)
            }))
            .child(self.menubar(cx))
            .child(self.toolbar(width, cx));
        // Refresh matches before constructing the counter for this frame.
        if let Some(m) = &populated {
            self.layout_rows(m, window, cx);
        } else if self.model.is_some() {
            self.find.refresh(0, |_| "", cx);
        }
        if self.find.open {
            root = root.child(self.find.bar(
                &[(0, tr("controls-left")), (1, tr("controls-right"))],
                self.request.changes_only || self.request.ignore_unimportant,
                |v| &mut v.find,
                cx,
            ));
        }
        let files = div().relative().flex().flex_col().flex_1().min_h_0().child(
            sources(RAIL)
                .child(self.header(0, widths[0], cx))
                .when(band > 0., |d| {
                    d.child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(band))
                            .h_full()
                            .child(icon(Icon::Connected, palette().muted, 20.)),
                    )
                })
                .child(self.header(1, widths[1], cx)),
        );
        let zones = files::drop_zones(
            [widths[0] + band / 2., widths[1] + band / 2.],
            [0, 1],
            |v, side, paths, _, cx| v.open(paths.to_vec(), Some(side), cx),
            cx,
        );
        if let Some(m) = populated {
            root = root.child(files.child(self.grid(m.clone(), cx)).child(zones).when(
                split,
                |d| {
                    d.child(
                        self.resize
                            .handle(panes::Split::Diff, widths[0], width_for_files, cx),
                    )
                },
            ));
            if self.flow.extent.needed() {
                root = root.child(flow::scrollbar(
                    self.flow.extent,
                    self.column,
                    false,
                    Self::drag_bar,
                    cx,
                ));
            }
            if self.details && height >= 420. {
                root = root.child(self.details(&m, cx));
            }
        } else {
            root = root.child(files.child(self.empty(cx)).child(zones));
        }
        root.child(self.status(width, cx))
            .children(self.resize.overlay(cx))
            .children(
                self.autoscroll
                    .as_ref()
                    .map(|scroll| scroll.overlay(|v| &mut v.autoscroll, cx)),
            )
            .children(
                self.panning
                    .map(|drag| flow::overlay(drag, Self::drag_bar, cx)),
            )
            .when_some(self.menu, |d, menu| d.child(self.popup(menu, window, cx)))
            .children(self.command_popup(window, cx))
            .when_some(self.diff_dialog(cx), |d, overlay| d.child(overlay))
            .into_any_element()
    }
}
