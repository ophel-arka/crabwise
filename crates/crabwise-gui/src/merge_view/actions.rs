use super::*;
use crate::commands::{Action, Branch, Entry as E, Group, Menus};
use crabwise_core::merge::ConflictKind;

pub(super) fn open_source(side: usize) -> (&'static str, &'static str) {
    match side {
        0 => (tr("merge-choose-base"), "Ctrl+2"),
        1 => (tr("merge-choose-left"), "Ctrl+1"),
        2 => (tr("merge-choose-right"), "Ctrl+3"),
        _ => unreachable!("invalid merge source"),
    }
}

pub(super) fn decision(c: Choice) -> &'static str {
    match c {
        Choice::Automatic => tr("merge-auto"),
        Choice::Pending => tr("merge-pending"),
        Choice::RightThenLeft => tr("merge-right-to-left"),
        Choice::Manual => tr("merge-manual"),
        Choice::Pick(Resolution::Left) => tr("controls-left"),
        Choice::Pick(Resolution::Right) => tr("controls-right"),
        Choice::Pick(Resolution::Base) => tr("merge-base"),
        Choice::Pick(Resolution::Both) => tr("merge-left-to-right"),
        Choice::Pick(Resolution::Combine) => tr("merge-combined"),
    }
}

pub(super) fn source_pick(side: usize) -> Choice {
    Choice::Pick([Resolution::Base, Resolution::Left, Resolution::Right][side])
}

/// Menu and toolbar actions in their display order for the selected block.
pub(super) struct ChoiceAction {
    pub choice: Choice,
    pub label: &'static str,
    pub shortcut: &'static str,
    pub selected: bool,
}

pub(super) fn choice_actions(m: &Review, index: usize) -> impl Iterator<Item = ChoiceAction> {
    let block = &m.blocks()[index];
    let current = block.choice();
    let conflict = block.conflict;
    let automatic = m.automatic_origin(index).is_some();
    let sources = conflict.is_some() || automatic;
    let nearby = conflict.is_some_and(|id| m.conflicts()[id - 1].kind == ConflictKind::Nearby);
    [
        (source_pick(ORDER[0]), "1", sources),
        (source_pick(ORDER[1]), "2", sources),
        (source_pick(ORDER[2]), "3", sources),
        (Choice::Pick(Resolution::Both), "4", conflict.is_some()),
        (Choice::RightThenLeft, "5", conflict.is_some()),
        (Choice::Pick(Resolution::Combine), "6", nearby),
        (
            Choice::Pending,
            "",
            conflict.is_some() && current != Choice::Pending,
        ),
        (
            Choice::Automatic,
            "",
            conflict.is_none() && current != Choice::Automatic,
        ),
    ]
    .into_iter()
    .filter(|&(_, _, available)| available)
    .map(move |(choice, shortcut, _)| ChoiceAction {
        choice,
        label: match choice {
            Choice::Automatic if automatic => tr("merge-restore-auto"),
            Choice::Automatic => tr("merge-restore"),
            Choice::Pending => tr("merge-reopen"),
            Choice::Pick(Resolution::Combine) => tr("merge-combine"),
            _ => decision(choice),
        },
        shortcut,
        selected: current == choice,
    })
}

impl MergeView {
    pub(super) fn output_encoding(&self) -> Option<Encoding> {
        self.review
            .as_ref()
            .map(Review::encoding)
            .or(self.req.encoding)
    }
}

impl Host for MergeView {
    type Cmd = MergeCmd;
    const MERGE: bool = true;
    fn menus(&mut self) -> &mut Menus {
        &mut self.commands
    }
    fn focus(&self) -> &FocusHandle {
        &self.focus
    }
    fn blocked(&self) -> bool {
        self.saving || self.dialog.is_some()
    }
    fn prepare_menu(&mut self) {
        self.menu = None;
        self.autoscroll = None;
    }

    fn profiles(&self) -> (&str, &[String]) {
        (
            &self.req.diff.profile,
            self.review
                .as_ref()
                .map(Review::profiles)
                .unwrap_or_else(|| controls::session_profiles(&self.req.diff.library)),
        )
    }

    fn entries(&self, rows: &mut Vec<E<MergeCmd>>) {
        use Group::*;
        use MergeCmd as M;
        let m = self.review.as_ref();
        let ready = m.is_some();
        let conflicts = m.is_some_and(|m| !m.conflicts().is_empty());
        let connected = settings::merge_mode() == ViewMode::Connected;
        rows.push(E::new(
            Session,
            tr("shell-compare-left-and-right"),
            "",
            M::Diff,
        ));
        rows.extend(ORDER.map(|side| {
            let (title, shortcut) = open_source(side);
            E::new(File, title, shortcut, M::Open(side))
        }));
        rows.extend([
            E::new(File, tr("controls-reload"), "Ctrl+R", M::Reload).enabled(self.req.ready()),
            E::new(File, tr("merge-save"), "Ctrl+S", M::Save(false)).enabled(ready),
            E::new(File, tr("merge-save-as"), "Ctrl+Shift+S", M::Save(true)).enabled(ready),
            E::branch(
                File,
                tr("merge-output-encoding"),
                "Ctrl+E",
                Branch::Encoding,
            ),
            E::new(Edit, tr("controls-undo"), "Ctrl+Z", M::Undo)
                .enabled(m.is_some_and(Review::can_undo)),
            E::new(Edit, tr("controls-redo"), "Ctrl+Y", M::Redo)
                .enabled(m.is_some_and(Review::can_redo)),
            E::new(Edit, tr("shell-edit-result"), "F2", M::Edit).enabled(ready),
            E::new(Edit, tr("shell-select-all"), "Ctrl+A", M::SelectAll)
                .enabled(self.editing || self.input.active()),
            E::new(Edit, tr("controls-copy"), "Ctrl+C", M::Copy)
                .enabled(ready && (!self.editing || self.has_selected_text())),
            E::new(Edit, tr("shell-cut"), "Ctrl+X", M::Cut)
                .enabled(self.editing && self.has_selected_text()),
            E::new(Edit, tr("shell-paste"), "Ctrl+V", M::Paste).enabled(self.editing),
            E::action(Edit, tr("controls-find"), "Ctrl+F", Action::Find).enabled(ready),
            E::branch(View, tr("shell-source-layout"), "", Branch::Layout),
            E::new(
                View,
                tr("controls-side-by-side"),
                if connected { "Ctrl+U" } else { "" },
                M::Layout(ViewMode::SideBySide),
            )
            .under(Branch::Layout)
            .checked(!connected),
            E::new(
                View,
                tr("controls-connected"),
                if connected { "" } else { "Ctrl+U" },
                M::Layout(ViewMode::Connected),
            )
            .under(Branch::Layout)
            .checked(connected),
            E::branch(View, tr("merge-result"), "", Branch::Result),
            E::new(
                View,
                tr("shell-result-connections"),
                "Ctrl+Shift+U",
                M::ResultLayout,
            )
            .under(Branch::Result)
            .checked(settings::result_connected()),
            E::new(
                View,
                tr("shell-link-result-scrolling"),
                "Ctrl+Shift+L",
                M::LinkScroll,
            )
            .under(Branch::Result)
            .checked(settings::link_result_scroll()),
            E::new(View, tr("controls-word-wrap"), "Ctrl+Shift+W", M::WordWrap)
                .checked(settings::word_wrap()),
            E::new(
                Task,
                tr("shell-previous-conflict"),
                "Shift+F7",
                M::Next(false),
            )
            .enabled(conflicts),
            E::new(Task, tr("shell-next-conflict"), "F7", M::Next(true)).enabled(conflicts),
            E::new(
                Task,
                tr("shell-previous-automatic-change"),
                "Shift+F8",
                M::NextAuto(false),
            )
            .enabled(self.auto_count > 0),
            E::new(
                Task,
                tr("shell-next-automatic-change"),
                "F8",
                M::NextAuto(true),
            )
            .enabled(self.auto_count > 0),
            E::new(Settings, tr("shell-include-nearby-changes"), "", M::Policy)
                .checked(self.req.policy != ConflictPolicy::Direct),
            E::branch(Settings, tr("controls-text-grammar"), "", Branch::Grammar),
        ]);
        if self.can_retry_patience() {
            rows.push(E::new(
                Task,
                tr("merge-retry-patience"),
                "",
                M::RetryPatience,
            ));
        }
        let current = self.output_encoding();
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ] {
            rows.push(
                E::new(File, encoding.label(), "", M::SetEncoding(encoding))
                    .under(Branch::Encoding)
                    .checked(current == Some(encoding)),
            );
        }
        rows.push(
            E::new(File, tr("controls-more-encodings"), "", M::Encoding).under(Branch::Encoding),
        );
        rows.extend(E::preferences(M::ToggleTheme, M::Help));
        if let Some(m) = m {
            for action in choice_actions(m, self.active) {
                rows.push(
                    E::new(
                        Task,
                        action.label,
                        if self.editing { "" } else { action.shortcut },
                        M::Choose(action.choice),
                    )
                    .checked(action.selected),
                );
            }
        }
        if self.editing {
            rows.push(E::new(
                Edit,
                tr("shell-finish-editing"),
                "Ctrl+Enter",
                M::Cancel,
            ));
        }
        if self.jobs.busy() {
            rows.push(E::new(File, tr("shell-cancel-merge"), "Esc", M::Cancel));
        }
    }

    fn execute(&mut self, action: Action<MergeCmd>, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.dialog.is_some() {
            return;
        }
        match action {
            Action::Run(cmd) => self.act(cmd, w, cx),
            Action::Open(branch) => self.open_submenu(branch, w, cx),
            Action::Profile(name) => self.set_profile(&name, w, cx),
            Action::Language => {
                Workspace::show_languages(&self.owner, w, cx);
            }
            Action::Preferences(section) => {
                Workspace::show_settings(&self.owner, section, w, cx);
            }
            Action::Home => self.leave(Leave::Start(Box::new(Start::Home)), w, cx),
            Action::Folders => self.leave(Leave::Start(Box::new(Start::folders())), w, cx),
            Action::Table => self.leave(Leave::Start(Box::new(Start::table())), w, cx),
            Action::Hex => self.leave(Leave::Start(Box::new(Start::hex())), w, cx),
            Action::New(merge) => self.leave(Leave::Start(Box::new(Start::blank(merge))), w, cx),
            Action::Find => self.find.show(
                if self.editing {
                    find::RESULT
                } else {
                    self.pane
                },
                w,
                cx,
            ),
            Action::Zoom(key) => {
                settings::zoom(key);
                if self.editing {
                    self.reveal(w, cx);
                } else if let Some(b) = self
                    .review
                    .as_ref()
                    .and_then(|m| m.blocks().get(self.active))
                {
                    self.connected.navigate(
                        &self.source,
                        &self.sources,
                        b.rows.start,
                        ScrollStrategy::Nearest,
                    );
                    self.result.scroll_to_item(
                        self.output.first(b.output_start()),
                        ScrollStrategy::Nearest,
                    );
                }
            }
        }
        cx.notify();
    }
}
