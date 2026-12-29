//! Grammar settings live above the current screen. Never reconfigure a running comparison.
use super::*;
use crabwise_io::grammars::Catalog;

#[derive(Default)]
pub(super) struct Grammars {
    catalog: Option<Catalog>,
    pub(super) busy: bool,
    pub(super) confirm: bool,
    status: Option<Result<Action, String>>,
    backup: Option<PathBuf>,
}

impl Grammars {
    pub(super) fn scanned(&self) -> bool {
        self.catalog.is_some()
    }
    pub(super) fn has_backup(&self) -> bool {
        self.backup.is_some()
    }
    pub(super) fn controls(&self) -> usize {
        if self.busy {
            0
        } else if self.confirm {
            2
        } else {
            3 + usize::from(self.has_backup())
        }
    }
}

enum Action {
    Scan,
    Import(PathBuf),
    Restore,
}

impl Workspace {
    /// Warm the session's immutable snapshot on a worker, also when starting at Home.
    pub(super) fn new_library_session(&mut self, cx: &mut Context<Self>) -> Session {
        let Some(library) = &self.library else {
            return Session::default();
        };
        let session = library.session();
        self.observe_library(&session, cx);
        session
    }

    // File drops and menu actions can be dispatched inside a Workspace update.
    // Wait for that update to finish before accessing the parent entity.
    pub(crate) fn observe_files(owner: &WeakEntity<Self>, session: &Session, cx: &mut App) {
        let owner = owner.clone();
        let session = session.clone();
        cx.defer(move |cx| {
            let _ = owner.update(cx, |v, cx| v.observe_library(&session, cx));
        });
    }

    pub(super) fn observe_library(&mut self, session: &Session, cx: &mut Context<Self>) {
        self.grammar_notice = None;
        let read = session.clone();
        let task =
            cx.background_spawn(
                async move { read.catalog().and_then(|c| c.errors.first()).cloned() },
            );
        self.scan_id += 1;
        let id = self.scan_id;
        cx.spawn(async move |this, cx| {
            let error = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.scan_id == id {
                    v.grammar_notice = error;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn scan_grammars(&mut self, cx: &mut Context<Self>) {
        self.scan_id += 1;
        self.grammar_notice = None;
        self.run_grammar_action(Action::Scan, cx);
    }

    pub(super) fn grammar_key(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(page), Some(library)) = (&self.settings_page, &self.library) else {
            return;
        };
        if index >= page.grammars.controls() {
            return;
        }
        if page.grammars.confirm {
            if index == 0 {
                self.back_from_settings(w, cx);
            } else {
                self.run_grammar_action(Action::Restore, cx);
            }
        } else {
            match index {
                0 => cx.open_with_system(library.path()),
                1 => self.choose_grammar(cx),
                2 => self.confirm_restore(cx),
                _ => {
                    if let Some(path) = &page.grammars.backup {
                        cx.open_with_system(path);
                    }
                }
            }
        }
    }

    fn confirm_restore(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.settings_page {
            page.grammars.confirm = true;
            page.grammars.status = None;
            page.grammars.backup = None;
            page.cursor = Some(0);
            cx.notify();
        }
    }

    fn choose_grammar(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("grammars-import-json").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = rx.await else { return };
            let _ = this.update(cx, |v, cx| match result {
                Ok(Some(paths)) => {
                    if let Some(file) = paths.into_iter().next() {
                        v.run_grammar_action(Action::Import(file), cx);
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    if let Some(page) = &mut v.settings_page {
                        page.grammars.status = Some(Err(error.to_string()));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn run_grammar_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let (Some(library), Some(page)) = (self.library.clone(), &mut self.settings_page) else {
            return;
        };
        if page.grammars.busy || (matches!(action, Action::Restore) && !page.grammars.confirm) {
            return;
        }
        page.cursor = None;
        let page = &mut page.grammars;
        page.busy = true;
        page.confirm = false;
        page.status = None;
        page.backup = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            let result = match &action {
                Action::Scan => None,
                Action::Import(path) => Some(library.import(path).map(|_| None)),
                Action::Restore => Some(library.restore()),
            };
            (library.scan(), result, action)
        });
        cx.spawn(async move |this, cx| {
            let (catalog, result, action) = task.await;
            let _ = this.update(cx, |v, cx| {
                let Some(page) = &mut v.settings_page else {
                    return;
                };
                let page = &mut page.grammars;
                page.busy = false;
                page.catalog = Some(catalog);
                page.status = result.map(|r| {
                    r.map(|backup| {
                        page.backup = backup;
                        action
                    })
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn notice(&self, message: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette();
        let message = i18n::diagnostic(message);
        div()
            .id("grammar-notice")
            .absolute()
            .right(px(24.))
            .bottom(px(36.))
            .occlude()
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(8.))
            .max_w(px(580.))
            .rounded(px(8.))
            .bg(rgb(p.panel))
            .text_size(px(13.))
            .text_color(rgb(p.ink))
            .border_1()
            .border_color(rgb(p.minus))
            .shadow_md()
            .child(
                controls::panel_button("grammar-errors", tr("grammars-title"), Some(Icon::Code))
                    .on_click(cx.listener(|v, _, w, cx| v.open_settings(Section::Grammars, w, cx))),
            )
            .child(div().min_w_0().truncate().child(message.to_owned()))
            .tooltip(controls::tooltip(message.to_owned()))
            .child(
                controls::panel_button("dismiss-grammar-error", "", Some(Icon::Close)).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.grammar_notice = None;
                        cx.notify();
                    }),
                ),
            )
    }

    pub(super) fn render_grammars(
        &self,
        settings: &settings_page::Page,
        cx: &mut Context<Self>,
    ) -> Div {
        let page = &settings.grammars;
        use controls::panel_button;
        let p = palette();
        let path_button = |id: &'static str, path: PathBuf, index: usize| {
            let title = path.display().to_string();
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(10.))
                .rounded(px(6.))
                .bg(rgb(p.panel))
                .text_color(rgb(accent().color))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(accent().tint)))
                .child(icon(Icon::Open, accent().color, 16.))
                .child(div().min_w_0().truncate().child(title.clone()))
                .border_1()
                .border_color(rgb(p.panel))
                .when(!page.confirm, |d| d.map(settings.highlight(index)))
                .tooltip(controls::tooltip(title))
                .on_click(move |_, _, cx| cx.open_with_system(&path))
        };
        let mut card = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(14.))
            .p(px(24.))
            .border_1()
            .border_color(rgb(p.border))
            .rounded(px(10.))
            .bg(rgb(p.paper))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(Icon::Code, accent().color, 20.))
                    .child(tr("grammars-title")),
            );
        if let Some(library) = &self.library {
            card = card.child(tr("grammars-folder-hint")).child(path_button(
                "grammar-folder",
                library.path().to_owned(),
                0,
            ));
            if let Some(catalog) = &page.catalog {
                card = card.child(div().text_color(rgb(p.muted)).child(msg!(
                    grammar_summary,
                    originals = catalog.names.len() - catalog.additions(),
                    modified = catalog.modified,
                    additional = catalog.additions()
                )));
            }
            if page.busy {
                card = card.child(
                    div()
                        .text_color(rgb(p.muted))
                        .child(tr("grammars-checking-grammars")),
                );
            } else if page.confirm {
                card = card
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("grammars-restore-original-grammars")),
                    )
                    .child(tr("grammars-restore-warning"))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(
                                panel_button("cancel-restore", tr("controls-cancel"), None)
                                    .map(settings.highlight(0))
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.back_from_settings(w, cx)),
                                    ),
                            )
                            .child(
                                panel_button(
                                    "confirm-restore",
                                    tr("merge-restore"),
                                    Some(Icon::Reload),
                                )
                                .map(settings.highlight(1))
                                .on_click(cx.listener(
                                    |v, _, _, cx| v.run_grammar_action(Action::Restore, cx),
                                )),
                            ),
                    );
            } else {
                card = card.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(
                            panel_button(
                                "import-grammar",
                                tr("grammars-import-json"),
                                Some(Icon::Open),
                            )
                            .bg(rgb(accent().tint))
                            .border_color(rgb(accent().color))
                            .map(settings.highlight(1))
                            .on_click(cx.listener(|v, _, _, cx| v.choose_grammar(cx))),
                        )
                        .child(
                            panel_button(
                                "restore-grammars",
                                tr("grammars-restore-originals"),
                                Some(Icon::Reload),
                            )
                            .map(settings.highlight(2))
                            .on_click(cx.listener(|v, _, _, cx| v.confirm_restore(cx))),
                        ),
                );
                if let Some(status) = &page.status {
                    let (color, message) = match status {
                        Ok(Action::Import(path)) => (
                            p.plus,
                            msg!(
                                grammar_imported,
                                file = path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            ),
                        ),
                        Ok(_) => (p.plus, tr("grammars-original-grammars-restored").to_owned()),
                        Err(msg) => (p.minus, i18n::diagnostic(msg)),
                    };
                    card = card.child(div().text_color(rgb(color)).child(message));
                }
                if let Some(path) = &page.backup {
                    card = card.child(tr("grammars-backup-folder")).child(path_button(
                        "grammar-backup",
                        path.clone(),
                        3,
                    ));
                }
            }
            if let Some(catalog) = &page.catalog
                && !catalog.errors.is_empty()
            {
                card = card
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("grammars-grammar-errors")),
                    )
                    .children(catalog.errors.iter().map(|message| {
                        div()
                            .text_color(rgb(p.minus))
                            .child(i18n::diagnostic(message))
                    }));
            }
        } else {
            card = card.child(tr("grammars-settings-unavailable"));
        }

        card
    }
}

#[cfg(test)]
impl Workspace {
    pub(crate) async fn exercise_grammars(
        handle: WindowHandle<Self>,
        cx: &mut AsyncApp,
        output: &std::path::Path,
    ) -> Result<(), String> {
        async fn ready(handle: WindowHandle<Workspace>, cx: &mut AsyncApp) -> Result<(), String> {
            for _ in 0..100 {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if handle
                    .update(cx, |v, _, _| {
                        v.settings_page
                            .as_ref()
                            .is_some_and(|p| p.section == Section::Grammars && !p.grammars.busy)
                    })
                    .map_err(|e| e.to_string())?
                {
                    return Ok(());
                }
            }
            Err("grammar settings did not open or complete".into())
        }
        ready(handle, cx).await?;
        let root = output.parent().unwrap().join("config/grammars");
        let path = root.join("rust.json");
        handle
            .update(cx, |v, _, cx| {
                assert_eq!(v.library.as_ref().unwrap().path(), root);
                let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../examples/grammars/notes.json");
                v.run_grammar_action(Action::Import(source), cx);
            })
            .map_err(|e| e.to_string())?;
        ready(handle, cx).await?;
        let original = std::fs::read(&path).map_err(|e| e.to_string())?;
        std::fs::write(&path, "{").map_err(|e| e.to_string())?;
        handle
            .update(cx, |v, w, cx| {
                let page = &mut v.settings_page.as_mut().unwrap().grammars;
                assert!(matches!(page.status, Some(Ok(_))));
                assert!(
                    page.catalog
                        .as_ref()
                        .unwrap()
                        .names
                        .iter()
                        .any(|name| name == "notes")
                );
                page.confirm = true;
                v.back_from_settings(w, cx);
                assert!(!v.settings_page.as_ref().unwrap().grammars.confirm);
                v.settings_page.as_mut().unwrap().grammars.confirm = true;
                v.run_grammar_action(Action::Restore, cx);
            })
            .map_err(|e| e.to_string())?;
        ready(handle, cx).await?;
        handle
            .update(cx, |v, _, cx| {
                let page = &v.settings_page.as_ref().unwrap().grammars;
                let backup = page.backup.as_ref().unwrap().join("rust.json");
                assert_eq!(std::fs::read(backup).unwrap(), b"{");
                assert_eq!(std::fs::read(path).unwrap(), original);
                assert_eq!(page.catalog.as_ref().unwrap().additions(), 1);
                let view = v.diff();
                let session = &view.read(cx).request.library;
                assert_eq!(session.catalog().unwrap().additions(), 0);
            })
            .map_err(|e| e.to_string())
    }
}
