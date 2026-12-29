//! File and encoding pickers, unsaved-change guards and confirmation dialogs.
use super::*;
use codec_picker::{Action, Picker};
use std::path::Path;

impl DiffView {
    pub(super) fn file_path(&self, side: usize) -> Option<&Path> {
        let path = &self.request.paths[side];
        (!path.as_os_str().is_empty()).then_some(path.as_path())
    }

    pub(super) fn file_action(
        &mut self,
        side: usize,
        action: files::Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.dialog.is_some() {
            return;
        }
        self.menu = None;
        match action {
            files::Action::Edit => {
                let title = [tr("controls-left"), tr("controls-right")][side];
                self.dialog = Some(DiffDialog::Path(files::Editor::new(
                    files::Target::Input(side),
                    title,
                    self.file_path(side),
                    w,
                    cx,
                )));
            }
            files::Action::Copied => self.copied = true,
            files::Action::Missing => self.set_message("controls-folder-not-found", String::new()),
        }
        cx.notify();
    }

    pub(crate) fn finish_path(&mut self, apply: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(DiffDialog::Path(editor)) = self.dialog.as_mut() else {
            return;
        };
        let files::Target::Input(side) = editor.target else {
            return;
        };
        cx.notify();
        let path = if apply {
            let Some(p) = editor.path(cx) else { return };
            Some(p)
        } else {
            None
        };
        self.dialog = None;
        self.focus.focus(w, cx);
        if let Some(path) = path
            && !self
                .file_path(side)
                .is_some_and(|p| files::full_path(p) == path)
        {
            self.open(vec![path], Some(side), cx);
        }
    }

    pub(crate) fn navigate_session(&mut self, start: Start, cx: &mut Context<Self>) {
        if self.dirty(0) || self.dirty(1) {
            self.protect(Leave::Start(Box::new(start)), cx);
        } else {
            self.leave(start, cx);
        }
    }

    pub(super) fn protect(&mut self, leave: Leave, cx: &mut Context<Self>) -> bool {
        if self.dirty(0) || self.dirty(1) {
            self.menu = None;
            self.dialog = Some(DiffDialog::Leave(leave));
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(crate) fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        !self.saving && !self.protect(Leave::Close, cx)
    }

    pub(super) fn confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.dialog.take() {
            Some(DiffDialog::Leave(leave)) => {
                self.changes = None;
                match leave {
                    Leave::Close => window.remove_window(),
                    Leave::Start(start) => self.leave(*start, cx),
                    Leave::Reload => self.reload(cx),
                    Leave::Reopen(side, encoding) => {
                        self.request.encodings[side] = encoding;
                        self.reload(cx);
                    }
                    Leave::Open(paths, side) => self.open_files(paths, side, cx),
                    Leave::Merge => {
                        self.leave(Start::Merge(MergeRequest::from_diff(&self.request)), cx);
                    }
                }
            }
            Some(DiffDialog::Overwrite(save)) => self.publish(*save, cx),
            Some(edit @ DiffDialog::Encoding(_)) => self.dialog = Some(edit),
            Some(edit @ DiffDialog::Path(_)) => {
                self.dialog = Some(edit);
                self.finish_path(true, window, cx);
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn choose_encoding(&mut self, side: usize, cx: &mut Context<Self>) {
        if self.saving || self.jobs.busy() || self.dialog.is_some() {
            return;
        }
        self.menu = None;
        self.dialog = Some(DiffDialog::Encoding(Picker::input(side)));
        cx.notify();
    }

    fn encoding_action(
        &mut self,
        picker: Picker,
        action: Action,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dialog = None;
        let side = picker.side;
        match action {
            Action::Show(next) => self.dialog = Some(DiffDialog::Encoding(next)),
            Action::Cancel => {}
            Action::Hex => self.navigate_session(
                Start::Hex(self.request.paths.clone(), Default::default()),
                cx,
            ),
            Action::Choose(choice) if !picker.output => {
                if !self.protect(Leave::Reopen(side, choice), cx) {
                    self.request.encodings[side] = choice;
                    self.reload(cx);
                }
            }
            Action::Choose(Some(enc)) => {
                if let (Some(model), Some(changes)) = (&self.model, &mut self.changes) {
                    match changes.convert(model, side, enc) {
                        Ok(true) => self.recompute(
                            Reposition::AlignedRow(
                                model.shown.get(self.active).copied().unwrap_or(0),
                            ),
                            cx,
                        ),
                        Ok(false) => {}
                        Err(error) => self.set_message("controls-conversion-failed", error),
                    }
                }
            }
            Action::Choose(None) => {}
        }
        cx.notify();
    }

    pub(super) fn diff_dialog(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (title, description, confirm) = match self.dialog.as_ref()? {
            DiffDialog::Encoding(picker) => {
                let current = if picker.output {
                    self.changes.as_ref().map(|c| c.encodings()[picker.side])
                } else {
                    self.request.encodings[picker.side]
                };
                return Some(picker.render(
                    current,
                    self.model.is_some(),
                    self.request.ready(),
                    Self::encoding_action,
                    cx,
                ));
            }
            DiffDialog::Path(edit) => {
                return Some(edit.render(
                    |view| match &mut view.dialog {
                        Some(DiffDialog::Path(edit)) => Some(edit),
                        _ => None,
                    },
                    Self::finish_path,
                    cx,
                ));
            }
            DiffDialog::Leave(_) => (
                tr("controls-unsaved-changes"),
                tr("diff-discard-the-changes-to-the-compared-files").to_owned(),
                tr("diff-discard-changes"),
            ),
            DiffDialog::Overwrite(save) => (
                tr("diff-replace-file"),
                msg!(diff_overwrite, path = save.path.display().to_string()),
                tr("diff-replace"),
            ),
        };
        Some(
            controls::scrim().child(
                div()
                    .w(px(450.))
                    .bg(rgb(palette().paper))
                    .rounded(px(12.))
                    .shadow_lg()
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(div().text_color(rgb(palette().muted)).child(description))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("diff-cancel")
                                    .px(px(15.))
                                    .py(px(8.))
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(rgb(palette().border))
                                    .hover(|d| d.bg(rgb(accent().tint)))
                                    .child(tr("controls-cancel"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.command(Cmd::Cancel, cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("diff-confirm")
                                    .px(px(15.))
                                    .py(px(8.))
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .bg(rgb(accent().color))
                                    .text_color(rgb(palette().paper))
                                    .hover(|d| d.bg(rgb(accent().hover)))
                                    .child(confirm)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm_dialog(window, cx)
                                    })),
                            ),
                    ),
            ),
        )
    }
}
