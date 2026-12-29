use super::*;

impl Host for DiffView {
    type Cmd = Cmd;
    const MERGE: bool = false;
    fn has_tree(&self) -> bool {
        self.from_folders
    }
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
            &self.request.profile,
            self.model
                .as_ref()
                .map(|m| m.profiles.as_slice())
                .unwrap_or_else(|| controls::session_profiles(&self.request.library)),
        )
    }

    fn entries(&self, rows: &mut Vec<Entry<Cmd>>) {
        use Entry as E;
        use Group::*;
        if self.from_folders {
            rows.insert(
                0,
                E::new(
                    Session,
                    tr("folders-back-to-folders"),
                    "Alt+Up",
                    Cmd::BackToFolders,
                ),
            );
        }
        let model = self.model.as_ref();
        let visible = model.is_some_and(|m| !m.shown.is_empty());
        let changes = model.is_some_and(|m| !m.groups.is_empty());
        let group = model.and_then(|m| m.group(self.active));
        let can_transfer = group.is_some() && !self.jobs.busy();
        let save = |i| self.dirty(i) && !self.jobs.busy();
        let key = |i, k| if self.side == i { k } else { "" };
        rows.extend([
            E::new(
                Session,
                tr("shell-merge-these-files"),
                "Ctrl+Shift+M",
                Cmd::Merge,
            ),
            E::new(File, tr("controls-open-files"), "Ctrl+O", Cmd::Open(None)),
            E::new(File, tr("merge-choose-left"), "Ctrl+1", Cmd::Open(Some(0))),
            E::new(File, tr("merge-choose-right"), "Ctrl+2", Cmd::Open(Some(1))),
            E::new(File, tr("controls-swap-sides"), "Ctrl+Shift+S", Cmd::Swap),
            E::new(File, tr("controls-reload"), "Ctrl+R", Cmd::Reload)
                .enabled(self.request.ready()),
            E::new(File, tr("shell-save-left"), key(0, "Ctrl+S"), Cmd::Save(0)).enabled(save(0)),
            E::new(
                File,
                tr("shell-save-left-as"),
                key(0, "Ctrl+Alt+S"),
                Cmd::SaveAs(0),
            )
            .enabled(save(0)),
            E::new(File, tr("shell-save-right"), key(1, "Ctrl+S"), Cmd::Save(1)).enabled(save(1)),
            E::new(
                File,
                tr("shell-save-right-as"),
                key(1, "Ctrl+Alt+S"),
                Cmd::SaveAs(1),
            )
            .enabled(save(1)),
            E::new(Edit, tr("controls-undo"), "Ctrl+Z", Cmd::Undo).enabled(self.can_undo()),
            E::new(Edit, tr("controls-redo"), "Ctrl+Y", Cmd::Redo).enabled(self.can_redo()),
            E::new(Edit, tr("shell-select-all"), "Ctrl+A", Cmd::SelectAll).enabled(visible),
            E::new(Edit, tr("controls-copy"), "Ctrl+C", Cmd::Copy).enabled(visible),
            E::action(Edit, tr("controls-find"), "Ctrl+F", Action::Find).enabled(model.is_some()),
            E::new(
                Task,
                tr("controls-previous-change"),
                "Shift+F7",
                Cmd::Navigate(false),
            )
            .enabled(changes),
            E::new(Task, tr("controls-next-change"), "F7", Cmd::Navigate(true)).enabled(changes),
            E::new(
                Task,
                tr("shell-copy-change-to-right"),
                "Alt+→",
                Cmd::Transfer(group.unwrap_or(0), 0),
            )
            .enabled(can_transfer),
            E::new(
                Task,
                tr("shell-copy-change-to-left"),
                "Alt+←",
                Cmd::Transfer(group.unwrap_or(0), 1),
            )
            .enabled(can_transfer),
        ]);
        for (i, key) in ["Alt+Shift+→", "Alt+Shift+←"].into_iter().enumerate() {
            let item = model
                .filter(|_| visible)
                .and_then(|m| m.row(self.active).line(i));
            let name = if group.is_some() {
                controls::line_action(i, item).1
            } else if i == 0 {
                tr("controls-copy-line-to-right")
            } else {
                tr("controls-copy-line-to-left")
            };
            rows.push(E::new(Task, name, key, Cmd::TransferLine(i)).enabled(can_transfer));
        }
        rows.push(E::branch(View, tr("shell-layout"), "", Branch::Layout));
        for (mode, name) in [
            (ViewMode::SideBySide, tr("controls-side-by-side")),
            (ViewMode::Unified, tr("controls-unified")),
            (ViewMode::Connected, tr("controls-connected")),
        ] {
            let key = if settings::mode().other() == mode {
                "Ctrl+U"
            } else {
                ""
            };
            rows.push(
                E::new(View, name, key, Cmd::Layout(mode))
                    .under(Branch::Layout)
                    .checked(settings::mode() == mode),
            );
        }
        rows.extend([
            E::branch(View, tr("shell-line-visibility"), "", Branch::Lines),
            E::new(View, tr("controls-details"), "Ctrl+D", Cmd::Details).checked(self.details),
            E::new(
                View,
                tr("controls-word-wrap"),
                "Ctrl+Shift+W",
                Cmd::WordWrap,
            )
            .checked(settings::word_wrap()),
            E::branch(
                Task,
                tr("controls-alignment-algorithm"),
                "",
                Branch::Algorithm,
            ),
            E::branch(Task, tr("controls-text-grammar"), "", Branch::Grammar),
            E::branch(Task, tr("controls-filters"), "", Branch::Filters),
        ]);
        rows.extend(E::preferences(Cmd::ToggleTheme, Cmd::Menu(Menu::Help)));
        for (algorithm, name) in controls::ALGORITHMS {
            rows.push(
                E::new(Task, tr(name), "", Cmd::Algorithm(algorithm))
                    .under(Branch::Algorithm)
                    .checked(self.request.alignment.algorithm == algorithm),
            );
        }
        for (toggle, on, label) in self.filters() {
            let (group, parent, key) = match toggle {
                Toggle::Changes => (View, Branch::Lines, "Ctrl+M"),
                Toggle::Minor => (View, Branch::Lines, "Ctrl+I"),
                Toggle::ShowEndings => (View, Branch::Lines, ""),
                _ => (Task, Branch::Filters, ""),
            };
            rows.push(
                E::new(group, label, key, Cmd::Toggle(toggle))
                    .under(parent)
                    .checked(on),
            );
        }
        if self.jobs.busy() {
            rows.push(E::new(
                File,
                tr("shell-cancel-comparison"),
                "Esc",
                Cmd::Cancel,
            ));
        }
    }

    fn execute(&mut self, action: Action<Cmd>, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.dialog.is_some() {
            return;
        }
        match action {
            Action::Run(cmd) => self.command(cmd, cx),
            Action::Open(branch) => self.open_submenu(branch, w, cx),
            Action::Profile(name) => self.command(Cmd::Profile(name), cx),
            Action::Language => {
                Workspace::show_languages(&self.owner, w, cx);
            }
            Action::Preferences(section) => {
                Workspace::show_settings(&self.owner, section, w, cx);
            }
            Action::Home => self.navigate_session(Start::Home, cx),
            Action::Table => {
                let paths = self.request.paths.clone();
                self.navigate_session(
                    Start::Table(
                        paths,
                        crabwise_core::table::Config {
                            encodings: self.request.encodings,
                            ..Default::default()
                        },
                    ),
                    cx,
                );
            }
            Action::Hex => {
                let start = Start::Hex(self.request.paths.clone(), Default::default());
                self.navigate_session(start, cx);
            }
            Action::Folders => self.navigate_session(
                if self.from_folders {
                    Start::BackToFolders
                } else {
                    Start::folders()
                },
                cx,
            ),
            Action::New(merge) => self.navigate_session(Start::blank(merge), cx),
            Action::Find => self.find.show(self.side, w, cx),
            Action::Zoom(key) => {
                settings::zoom(key);
                if let Some(m) = &self.model {
                    let slot = m.view(settings::mode()).list_index(self.active_item());
                    if settings::mode() == ViewMode::Connected {
                        self.connected
                            .reveal(slot, self.side, ScrollStrategy::Nearest);
                    } else {
                        self.scroll
                            .scroll_to_item(self.flow.first(slot), ScrollStrategy::Nearest);
                    }
                }
            }
        }
        cx.notify();
    }
}
