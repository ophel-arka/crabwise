//! Session toolbar, source headers and status bar.
use super::super::actions::open_source;
use super::*;

fn header_colors(side: usize) -> (u32, u32) {
    let p = palette();
    [
        (p.muted, p.base_bg),
        (p.left, p.left_bg),
        (p.right, p.right_bg),
    ][side]
}

impl MergeView {
    pub(super) fn top(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let r = self.review.as_ref();
        let pending = r.map_or(0, Review::unresolved);
        let all = r.map_or(0, |m| m.conflicts().len());
        let present = r.is_some();
        let wide = width >= 1330.;
        let nearby = self.req.policy != ConflictPolicy::Direct;
        controls::toolbar(width)
            .child(button(
                "policy",
                if nearby {
                    tr("merge-include-nearby")
                } else {
                    tr("merge-direct-only")
                },
                None,
                MergeCmd::Policy,
                true,
                cx,
            ))
            .child(if self.jobs.busy() {
                button(
                    "cancel",
                    tr("controls-cancel"),
                    Some(Icon::Close),
                    MergeCmd::Cancel,
                    true,
                    cx,
                )
            } else {
                button(
                    "reload",
                    "",
                    Some(Icon::Reload),
                    MergeCmd::Reload,
                    self.req.ready(),
                    cx,
                )
            })
            .child(controls::separator())
            .child(button(
                "undo",
                if wide { tr("controls-undo") } else { "" },
                Some(Icon::Undo),
                MergeCmd::Undo,
                r.is_some_and(Review::can_undo),
                cx,
            ))
            .child(button(
                "redo",
                if wide { tr("controls-redo") } else { "" },
                Some(Icon::Redo),
                MergeCmd::Redo,
                r.is_some_and(Review::can_redo),
                cx,
            ))
            .child(controls::layout_switch(
                width,
                settings::merge_mode(),
                false,
                |v, mode, w, cx| v.act(MergeCmd::Layout(mode), w, cx),
                cx,
            ))
            .child(div().flex_1())
            .when(present, |d| {
                d.child(button(
                    "prev",
                    "",
                    Some(Icon::Up),
                    MergeCmd::Next(false),
                    all > 0,
                    cx,
                ))
                .child(if pending > 0 {
                    chip(
                        if wide {
                            msg!(merge_open, pending = pending, total = all)
                        } else {
                            format!("{pending} / {all}")
                        },
                        palette().warn,
                        palette().warn_bg,
                    )
                } else {
                    chip(
                        if all > 0 {
                            tr("merge-all-resolved")
                        } else {
                            tr("merge-no-conflicts")
                        },
                        palette().plus,
                        palette().added,
                    )
                })
                .child(button(
                    "next",
                    "",
                    Some(Icon::Down),
                    MergeCmd::Next(true),
                    all > 0,
                    cx,
                ))
            })
            .child(controls::separator())
            .child(button(
                "save",
                if self.saving {
                    tr("controls-saving")
                } else {
                    tr("merge-save")
                },
                Some(Icon::Save),
                MergeCmd::Save(false),
                present && !self.saving,
                cx,
            ))
            .child(button(
                "save-as",
                if width > 1250. {
                    tr("merge-save-as")
                } else {
                    "…"
                },
                None,
                MergeCmd::Save(true),
                present && !self.saving,
                cx,
            ))
    }

    pub(super) fn empty_inputs(&self, widths: [f32; 3], cx: &mut Context<Self>) -> Div {
        if self.req.ready() {
            let msg = if self.jobs.busy() {
                tr("merge-merging").to_owned()
            } else {
                self.status.text().unwrap_or_default()
            };
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(15.))
                .px(px(32.))
                .child(crate::icons::app_icon(48.))
                .child(div().text_size(px(16.)).text_center().child(msg))
                .when(self.can_retry_patience(), |d| {
                    d.child(button(
                        "retry-patience",
                        tr("merge-retry-patience"),
                        Some(Icon::Reload),
                        MergeCmd::RetryPatience,
                        true,
                        cx,
                    ))
                })
                .children(codec_picker::retry(
                    self.status.file_error(),
                    self.req.paths(),
                    |v: &mut Self, side, _, cx| {
                        v.dialog = Some(Dialog::Encoding(codec_picker::Picker::input(side)));
                        cx.notify();
                    },
                    cx,
                ));
        }
        let p = palette();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .children(ORDER.into_iter().zip(widths).map(|(side, width)| {
                let path = self.req.paths()[side];
                let color = header_colors(side).0;
                let (label, shortcut) = open_source(side);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                let empty = name.is_none();
                let title = name.unwrap_or_else(|| label.to_owned());
                let tip = if empty {
                    format!("{title}  ·  {shortcut}")
                } else {
                    path.display().to_string()
                };
                div()
                    .w(px(width))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(side != 2, |d| d.border_r_1().border_color(rgb(p.border)))
                    .child(
                        div()
                            .id(("choose-source", side))
                            .flex()
                            .flex_col()
                            .items_center()
                            .max_w(px((width - 16.).max(0.)))
                            .p(px(16.))
                            .gap(px(8.))
                            .border_1()
                            .rounded(px(9.))
                            .border_color(rgb(p.border))
                            .cursor_pointer()
                            .hover(move |d| d.bg(rgb(p.panel)).border_color(rgb(color)))
                            .child(icon(
                                if empty { Icon::Open } else { Icon::File },
                                color,
                                24.,
                            ))
                            .child(
                                div()
                                    .max_w_full()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .when(empty, |d| {
                                d.child(
                                    controls::label(tr("merge-drop-here"), p.muted)
                                        .text_size(px(12.)),
                                )
                            })
                            .tooltip(controls::tooltip(tip))
                            .on_click(
                                cx.listener(move |v, _, w, cx| v.act(MergeCmd::Open(side), w, cx)),
                            ),
                    )
            }))
    }

    fn header(&self, side: usize, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.req.paths()[side];
        let name = path.file_name().map_or_else(
            || tr("controls-choose-file").into(),
            |s| s.to_string_lossy().into_owned(),
        );
        let (fg, bg) = header_colors(side);
        let info = if let Some(r) = &self.review {
            let doc = r.docs()[side];
            doc.line_count().to_string()
        } else {
            open_source(side).1.to_owned()
        };
        div()
            .id(("input", side))
            .w(px(width))
            .flex_none()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(13.))
            .when(side != 2, |d| {
                d.border_r_1().border_color(rgb(palette().border))
            })
            .child(chip(decision(source_pick(side)), fg, bg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        controls::label(name, palette().ink)
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.)),
                    )
                    .child(
                        controls::label(
                            if width >= 360. {
                                format!(
                                    "{}   {}",
                                    path.parent()
                                        .map_or_else(String::new, |p| p.display().to_string()),
                                    info
                                )
                            } else {
                                info
                            },
                            palette().muted,
                        )
                        .truncate()
                        .text_ellipsis_start()
                        .text_size(px(12.)),
                    ),
            )
            .child(codec_picker::button(
                side,
                self.review
                    .as_ref()
                    .map(|r| r.docs()[side].encoding())
                    .or(self.input_encoding(side)),
                move |v: &mut Self, _, cx| {
                    if !v.saving && v.dialog.is_none() {
                        v.menu = None;
                        v.dialog = Some(Dialog::Encoding(codec_picker::Picker::input(side)));
                        cx.notify();
                    }
                },
                cx,
            ))
            .child(files::controls(
                self.file_path(files::Target::Input(side)),
                width >= 418.,
                false,
                move |v, action, w, cx| {
                    v.file_action(files::Target::Input(side), action, None, w, cx)
                },
                cx,
            ))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(accent().tint)))
            .on_click(cx.listener(move |v, _, w, cx| v.act(MergeCmd::Open(side), w, cx)))
    }

    pub(super) fn footer(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let r = self.review.as_ref();
        let pending = r.is_some_and(Review::dirty);
        let git_pending = self.git.as_ref().is_some_and(git_merge::Session::pending);
        let incomplete = git_pending || r.is_some_and(Review::needs_confirmation);
        let encoding = self.output_encoding();
        let profile =
            controls::profile_label(r.map_or(self.req.diff.profile.as_str(), Review::profile));
        let message = if let Some(message) = self.status.text() {
            message
        } else if self.saving {
            tr("controls-saving").into()
        } else if self.jobs.busy() {
            tr("controls-aligning").into()
        } else if !self.req.ready() {
            tr("merge-open-hint").into()
        } else if self.editing {
            tr("merge-editing-esc-to-return-to-block-actions").into()
        } else if pending {
            tr("controls-unsaved-changes").into()
        } else if git_pending && r.is_some_and(|m| m.unresolved() == 0) {
            tr("merge-git-save-reminder").into()
        } else if let Some(path) = &self.req.output {
            path.display().to_string()
        } else {
            tr("merge-f7-next-conflict-f8-auto-f2-edit").into()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(FOOTER_HEIGHT))
            .gap(px(12.))
            .px(px(13.))
            .border_t_1()
            .border_color(rgb(palette().border))
            .when(r.is_some(), |d| {
                d.child(controls::label(
                    if incomplete { "●" } else { "✓" },
                    if incomplete {
                        palette().warn
                    } else {
                        palette().plus
                    },
                ))
            })
            .child(
                controls::label(
                    message.clone(),
                    if self.status.is_error() {
                        palette().minus
                    } else {
                        palette().muted
                    },
                )
                .truncate()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .id("merge-message")
                .tooltip(controls::tooltip(message)),
            )
            .when(self.column > 0, |d| {
                d.child(controls::label(
                    msg!(cursor_column, column = self.column + 1),
                    accent().color,
                ))
            })
            .when(width >= 910., |d| {
                d.child(
                    controls::label(
                        controls::ALGORITHMS
                            .iter()
                            .find(|(algo, _)| *algo == self.req.diff.alignment.algorithm)
                            .map(|(_, key)| tr(key))
                            .unwrap(),
                        palette().muted,
                    )
                    .text_size(px(12.)),
                )
            })
            .child(
                button(
                    "wrap",
                    if width >= 980. {
                        tr("controls-word-wrap")
                    } else {
                        ""
                    },
                    Some(Icon::Wrap),
                    MergeCmd::WordWrap,
                    true,
                    cx,
                )
                .when(settings::word_wrap(), |d| {
                    d.bg(rgb(accent().tint)).border_color(rgb(accent().color))
                })
                .tooltip(controls::tooltip(tr("controls-word-wrap-tooltip"))),
            )
            .child(
                button(
                    "profile",
                    profile.clone(),
                    Some(Icon::Code),
                    MergeCmd::Grammar,
                    r.is_some(),
                    cx,
                )
                .max_w(px(190.))
                .overflow_hidden()
                .tooltip(controls::tooltip(format!(
                    "{} · {}",
                    tr("controls-text-grammar"),
                    profile
                ))),
            )
            .when(r.is_none(), |d| {
                d.child(button(
                    "encoding",
                    encoding.map_or(tr("merge-encoding"), Encoding::label),
                    Some(Icon::Down),
                    MergeCmd::Encoding,
                    true,
                    cx,
                ))
            })
    }

    pub(super) fn source_headers(
        &self,
        widths: [f32; 3],
        band: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut header = controls::sources(RAIL);
        for (i, side) in ORDER.into_iter().enumerate() {
            if i > 0 && band > 0. {
                header = header.child(
                    div()
                        .flex_none()
                        .w(px(band))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(
                            Icon::Connected,
                            if i == 1 {
                                palette().left
                            } else {
                                palette().right
                            },
                            20.,
                        )),
                );
            }
            header = header.child(self.header(side, widths[i], cx));
        }
        header
    }
}
