//! Diff command execution and keyboard routing.
use super::*;

impl DiffView {
    pub(crate) fn command(&mut self, cmd: Cmd, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if self.dialog.is_some() {
            if matches!(cmd, Cmd::Cancel) {
                self.dialog = None;
                cx.notify();
            }
            return;
        }
        let prev = self.menu.take();
        self.copied = false;
        match cmd {
            Cmd::BackToFolders => self.navigate_session(Start::BackToFolders, cx),
            Cmd::Layout(mode) => self.switch_view(mode),
            Cmd::ToggleTheme => theme::toggle(),
            Cmd::Merge => {
                if !self.protect(Leave::Merge, cx) {
                    self.leave(Start::Merge(MergeRequest::from_diff(&self.request)), cx);
                }
            }
            Cmd::Transfer(group, source) => self.transfer(Some(group), source, cx),
            Cmd::TransferLine(source) => self.transfer(None, source, cx),
            Cmd::Undo => self.history(false, cx),
            Cmd::Redo => self.history(true, cx),
            Cmd::Save(side) => self.begin_save(side, false, cx),
            Cmd::SaveAs(side) => self.begin_save(side, true, cx),
            Cmd::Reload => {
                if self.model.is_none() && self.changes.is_some() && !self.jobs.busy() {
                    self.recompute(Reposition::ChangeAtOrAfter(0), cx);
                } else if !self.protect(Leave::Reload, cx) {
                    self.reload(cx);
                }
            }
            Cmd::Menu(m) => {
                if prev != Some(m) {
                    self.menu = Some(m);
                }
            }
            Cmd::Open(side) => self.choose(side, cx),
            Cmd::Cancel => {
                if prev.is_none() {
                    if self.jobs.busy() {
                        self.jobs.cancel();
                        self.clear_grid();
                        self.set_message("diff-comparison-cancelled-tooltip", String::new());
                    } else {
                        self.selection = None;
                        self.dragging = false;
                    }
                }
            }
            Cmd::Navigate(forward) => {
                if let Some(row) = self
                    .model
                    .as_ref()
                    .and_then(|m| m.navigate(self.active, forward))
                {
                    self.select_change(row);
                }
            }
            Cmd::Details => self.details = !self.details,
            Cmd::WordWrap => settings::toggle_wrap(),
            Cmd::SelectAll => {
                self.selection = self
                    .model
                    .as_ref()
                    .and_then(|m| Selection::all_in(m.view(settings::mode()), self.side));
            }
            Cmd::Copy => {
                if let Some(m) = &self.model {
                    let text = match self.selection {
                        Some(s) if s.anchor != s.head => s.copy_in(m.view(settings::mode())),
                        _ => m
                            .shown
                            .get(self.active)
                            .and_then(|&r| m.rows[r].line(self.side))
                            .map(|line| m.text(self.side, line).to_owned())
                            .unwrap_or_default(),
                    };
                    if !text.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        self.copied = true;
                    }
                }
            }
            Cmd::Toggle(Toggle::ShowEndings) => self.show_endings = !self.show_endings,
            other => {
                let req = &mut self.request;
                let mut position = Reposition::ChangeAtOrAfter(self.active);
                match other {
                    Cmd::Swap => {
                        req.paths.swap(0, 1);
                        req.encodings.swap(0, 1);
                        self.side = 1 - self.side;
                        if let Some(changes) = &mut self.changes {
                            changes.swap();
                        }
                    }
                    Cmd::Algorithm(a) => req.alignment.algorithm = a,
                    Cmd::Profile(p) => req.profile = p,
                    Cmd::Toggle(t) => match t {
                        Toggle::Changes => {
                            if let Some(&raw) =
                                self.model.as_ref().and_then(|m| m.shown.get(self.active))
                            {
                                position = Reposition::AlignedRow(raw);
                            }
                            req.changes_only = !req.changes_only;
                        }
                        Toggle::Minor => req.ignore_unimportant = !req.ignore_unimportant,
                        Toggle::Case => req.options.ignore_case = !req.options.ignore_case,
                        Toggle::Eol => req.options.ignore_eol = !req.options.ignore_eol,
                        Toggle::Whitespace => req
                            .options
                            .set_ignore_whitespace(!req.options.ignore_inner_space),
                        Toggle::Comments => req.options.keep_comments = !req.options.keep_comments,
                        Toggle::Separate => req.separate = !req.separate,
                        Toggle::ShowEndings => unreachable!(),
                    },
                    _ => unreachable!(),
                }
                self.recompute(position, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        if flow::AutoScroll::stop_for_key(&mut self.autoscroll, key, window, cx) {
            return;
        }
        if self.dialog.is_some() {
            match key.key.as_str() {
                "enter" => self.confirm_dialog(window, cx),
                "escape" if matches!(self.dialog, Some(DiffDialog::Path(_))) => {
                    self.finish_path(false, window, cx)
                }
                "escape" => self.command(Cmd::Cancel, cx),
                _ => return,
            }
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if self.saving {
            return;
        }
        if self.menu_key(e, window, cx) {
            return;
        }
        if self.menu.is_none()
            && (self.model.is_some() || self.find.open)
            && self.find.key(e, self.side, window, cx)
        {
            return;
        }
        let ctrl = key.modifiers.control || key.modifiers.platform;
        if self.shortcut(e, window, cx) {
            return;
        }
        match (ctrl, key.key.as_str()) {
            (_, "escape") => self.command(Cmd::Cancel, cx),
            (_, "left") => self.pan(if ctrl { -40 } else { -6 }),
            (_, "right") => self.pan(if ctrl { 40 } else { 6 }),
            (_, "home") => self.select_item(0, ScrollStrategy::Top),
            (_, "end") => self.select_item(usize::MAX, ScrollStrategy::Bottom),
            (_, "up" | "down") if settings::mode() == ViewMode::Connected => {
                self.connected_step(key.key == "down")
            }
            (_, "up") => self.select_item(
                self.active_item().saturating_sub(1),
                ScrollStrategy::Nearest,
            ),
            (_, "down") => self.select_item(self.active_item() + 1, ScrollStrategy::Nearest),
            (_, "pageup" | "pagedown") => self.page(key.key == "pagedown"),
            (_, "tab") => {
                if settings::mode() != ViewMode::SideBySide {
                    if let Some(m) = &self.model
                        && !m.shown.is_empty()
                        && m.row(self.active).line(1 - self.side).is_some()
                    {
                        self.side = 1 - self.side;
                        self.select(self.active, ScrollStrategy::Nearest);
                    }
                } else {
                    self.side = 1 - self.side;
                    self.selection = None;
                }
            }
            _ => return,
        }
        self.copied = false;
        cx.notify();
        cx.stop_propagation();
        window.prevent_default();
    }
}
