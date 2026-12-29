//! Merge dialogs and grammar picker.
use super::*;

impl MergeView {
    fn grammar_menu(&self, height: f32, cx: &mut Context<Self>) -> Div {
        let (current, profiles) = self.profiles();
        let mut menu = div()
            .id("merge-profiles")
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .max_h(px(height - 70.))
            .w(px(235.))
            .p(px(6.))
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(palette().border))
            .bg(rgb(palette().paper))
            .shadow_lg()
            .occlude()
            .child(
                controls::label(tr("controls-grammar"), palette().ink)
                    .px(px(10.))
                    .py(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_none(),
            );
        for (i, name) in controls::profile_names(profiles).enumerate() {
            let selected = name == current;
            let name = name.to_owned();
            menu = menu.child(
                div()
                    .id(("merge-profile", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(32.))
                    .gap(px(8.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(rgb(accent().tint)))
                    .hover(|d| d.bg(rgb(palette().track)))
                    .child(
                        div()
                            .size(px(15.))
                            .flex_none()
                            .when(selected, |d| d.child(icon(Icon::Tick, accent().color, 15.))),
                    )
                    .child(
                        controls::label(
                            controls::profile_label(&name),
                            if selected {
                                accent().color
                            } else {
                                palette().ink
                            },
                        )
                        .truncate(),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| v.set_profile(&name, w, cx))),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.act(MergeCmd::Cancel, w, cx)),
            ))
            .child(menu.absolute().bottom(px(42.)).right(px(110.)))
    }

    pub(super) fn overlay(&self, dialog: &Dialog, height: f32, cx: &mut Context<Self>) -> Div {
        let n = self.review.as_ref().map_or(0, Review::unresolved);
        let (heading, body, ok) = match dialog {
            Dialog::Path(edit) => {
                return edit.render(
                    |view| match &mut view.dialog {
                        Some(Dialog::Path(edit)) => Some(edit),
                        _ => None,
                    },
                    Self::finish_path,
                    cx,
                );
            }
            Dialog::Grammar => return self.grammar_menu(height, cx),
            Dialog::Leave(action) => {
                let unsaved = self.review.as_ref().is_some_and(Review::dirty);
                let mut summary = Vec::new();
                if unsaved {
                    summary.push(tr("merge-your-unsaved-changes-will-be-lost").to_owned());
                }
                if n > 0 {
                    summary.push(msg!(merge_unresolved, count = n));
                }
                if self.git.is_some() {
                    if matches!(action, Leave::Replace(next) if next.output.is_some()) {
                        summary.push(tr("merge-git-reload-warning").to_owned());
                    } else {
                        summary.push(tr("merge-git-close-warning").to_owned());
                    }
                }
                let title = match action {
                    Leave::Close => tr("merge-close-the-merge"),
                    Leave::Diff => tr("merge-return-to-the-comparison"),
                    _ => tr("merge-replace-the-current-merge"),
                };
                (
                    title,
                    summary.join(" "),
                    Some(tr("merge-discard-and-continue")),
                )
            }
            Dialog::Overwrite(s) => (
                tr("merge-replace-existing-file"),
                msg!(merge_overwrite, path = s.path.display().to_string()),
                Some(tr("diff-replace")),
            ),
            Dialog::Markers(_) => (
                tr("merge-export-a-copy"),
                msg!(merge_markers, count = n),
                Some(tr("merge-export-with-markers")),
            ),
            Dialog::Encoding(picker) => {
                let current = if picker.output {
                    self.output_encoding()
                } else {
                    self.input_encoding(picker.side)
                };
                let can_hex = self.req.ready();
                return picker.render(current, false, can_hex, Self::encoding_action, cx);
            }
            Dialog::Help => (
                tr("controls-three-way-merge"),
                tr("merge-editor-hint").into(),
                None,
            ),
        };
        let mut card = div()
            .flex()
            .flex_col()
            .w(px(525.))
            .p(px(22.))
            .gap(px(14.))
            .bg(rgb(palette().paper))
            .rounded(px(13.))
            .shadow_lg()
            .child(
                controls::label(heading, palette().ink)
                    .text_size(px(19.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(rgb(palette().muted))
                    .child(body),
            );
        if matches!(dialog, Dialog::Help) {
            let mut keys = div()
                .id("merge-shortcuts")
                .overflow_y_scroll()
                .max_h(px((height - 221.).max(105.)))
                .flex()
                .flex_col()
                .gap(px(3.));
            for (name, key) in [
                (tr("shell-search-commands"), "Ctrl+Shift+P"),
                (tr("merge-left-base-right"), "1, 2, 3"),
                (tr("merge-both-orders"), "4, 5"),
                (tr("merge-combine-nearby-changes"), "6"),
                (tr("controls-find"), "Ctrl+F"),
                (tr("merge-previous-next-conflict"), "Shift+F7, F7"),
                (tr("merge-previous-next-auto-change"), "Shift+F8, F8"),
                (tr("merge-edit-block-actions"), "F2, Esc"),
                (tr("controls-connected"), "Ctrl+U"),
                (tr("merge-connected-result"), "Ctrl+Shift+U"),
                (tr("merge-link-vertical-scrolling"), "Ctrl+Shift+L"),
                (tr("controls-word-wrap"), "Ctrl+Shift+W"),
                (tr("merge-undo-redo-copy"), "Ctrl+Z, Ctrl+Y, Ctrl+C"),
                (tr("merge-save-save-as"), "Ctrl+S, Ctrl+Shift+S"),
                (
                    tr("merge-encoding-reload-language"),
                    "Ctrl+E, Ctrl+R, Ctrl+L",
                ),
                ("Zoom", "Ctrl + / − / 0"),
                (tr("controls-appearance"), "Ctrl+,"),
                (tr("controls-toggle-light-dark"), "Ctrl+Shift+T"),
            ] {
                keys = keys.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .child(controls::label(name, palette().ink))
                        .child(controls::label(key, palette().muted)),
                );
            }
            card = card.child(keys);
        }
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1())
                .child(button(
                    "dismiss",
                    if matches!(dialog, Dialog::Help) {
                        tr("merge-close")
                    } else {
                        tr("controls-cancel")
                    },
                    None,
                    MergeCmd::Cancel,
                    true,
                    cx,
                ))
                .when_some(ok, |d, title| {
                    d.child(button("confirm", title, None, MergeCmd::Confirm, true, cx))
                }),
        );
        controls::scrim().child(card)
    }
}
