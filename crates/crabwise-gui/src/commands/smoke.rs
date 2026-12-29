//! Exercise the real menus at the minimum window size, without system input.
use super::*;
use crate::window_test::click;
use crabwise_gui::review::MergeRequest;
use std::path::Path;

type Outcome = Result<(), String>;

async fn repaint(cx: &AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
}

fn ensure(ok: bool, detail: &str) -> Outcome {
    ok.then_some(()).ok_or_else(|| detail.to_string())
}

// Check every group in both languages on the real narrow window. Mouse hit targets
// must be within the panel, including disabled commands and the last row.
async fn audit<T: Host>(window: AnyWindowHandle, host: &Entity<T>, cx: &mut AsyncApp) -> Outcome {
    let initial = settings::CURRENT.get();
    for language in ["en", "it"] {
        settings::CURRENT.set(settings::Settings {
            language,
            ..initial
        });
        for group in Group::BAR {
            window
                .update(cx, |_, w, cx| {
                    host.update(cx, |v, cx| v.show_menu(group, w, cx))
                })
                .map_err(|e| e.to_string())?;
            repaint(cx).await;
            window
                .update(cx, |_, w, cx| {
                    host.update(cx, |v, cx| -> Outcome {
                        let mut keys = std::collections::HashSet::new();
                        for item in v.registry() {
                            ensure(Group::BAR.contains(&item.group), "palette-only action")?;
                            if let Some(parent) = item.parent {
                                ensure(
                                    v.filtered(item.group, cx)
                                        .iter()
                                        .any(|e| e.opens() == Some(parent)),
                                    "orphaned submenu command",
                                )?;
                            }
                            if !item.key.is_empty() && !keys.insert(item.key) {
                                return Err(format!("duplicate shortcut {}", item.key));
                            }
                        }
                        let entries = v.filtered(group, cx);
                        ensure(!entries.is_empty(), "empty menu")?;
                        let scroll = &v.menus().root.scroll;
                        let panel = scroll.bounds();
                        ensure(
                            panel.right() <= w.viewport_size().width
                                && panel.bottom() <= w.viewport_size().height,
                            "offscreen menu",
                        )?;
                        for (i, item) in entries.iter().enumerate() {
                            if !scroll
                                .bounds_for_item(i)
                                .is_some_and(|b| panel.contains(&b.center()))
                            {
                                return Err(format!("unreachable menu entry {}", item.name));
                            }
                        }
                        Ok(())
                    })
                })
                .map_err(|e| e.to_string())??;
        }
    }
    settings::CURRENT.set(initial);
    window
        .update(cx, |_, w, cx| host.update(cx, |v, cx| v.close_menu(w, cx)))
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    Ok(())
}

pub(crate) async fn audit_inspector<T: inspect::Inspect>(
    window: AnyWindowHandle,
    host: &Entity<T>,
    cx: &mut AsyncApp,
) -> Outcome {
    audit(window, host, cx).await?;
    let owner = host
        .read_with(cx, |v, _| v.panel().owner.upgrade())
        .ok_or("missing inspector owner")?;
    settings_round_trip(window, &owner, cx).await?;
    let initial = i18n::locale();
    let next = if initial == "en" { "it" } else { "en" };
    key(window, "ctrl-l", cx).await?;
    choose_language(window, next, cx).await?;
    key(window, "ctrl-l", cx).await?;
    choose_language(window, "pl-PL", cx).await?;
    key(window, "ctrl-l", cx).await?;
    choose_language(window, initial, cx).await?;
    // The path editor must stop the click before the source opens a file picker.
    window
        .update(cx, |_, w, cx| {
            let x = (f32::from(w.viewport_size().width) - grid::RAIL) / 2. - 29.;
            let y = HEIGHT + controls::TOOLBAR_HEIGHT + controls::SOURCE_HEIGHT / 2.;
            click(w, cx, point(px(x), px(y)));
        })
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    ensure(
        host.read_with(cx, |v, _| v.panel().editing()),
        "path button did not open the editor",
    )?;
    key(window, "escape", cx).await?;
    ensure(
        host.read_with(cx, |v, _| !v.panel().editing()),
        "path editor did not close",
    )?;
    if T::MODE == inspect::Mode::Tables {
        // First picker after Open, Swap and Reload in the compact toolbar.
        window
            .update(cx, |_, w, cx| {
                click(
                    w,
                    cx,
                    point(px(170.), px(HEIGHT + controls::TOOLBAR_HEIGHT / 2.)),
                );
            })
            .map_err(|e| e.to_string())?;
        repaint(cx).await;
        ensure(
            host.update(cx, |v, _| v.menus().child == Some(Branch::Delimiter)),
            "missing toolbar delimiter picker",
        )?;
        hit(window, host, tr("merge-auto"), false, cx).await?;
    }
    Ok(())
}

async fn open<T: Host>(
    window: AnyWindowHandle,
    host: &Entity<T>,
    group: Group,
    cx: &mut AsyncApp,
) -> Outcome {
    let x = 8.
        + Group::BAR
            .iter()
            .take_while(|&&g| g != group)
            .map(|g| g.width())
            .sum::<f32>()
        + group.width() / 2.;
    window
        .update(cx, |_, w, cx| click(w, cx, point(px(x), px(HEIGHT / 2.))))
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    window
        .update(cx, |_, _, cx| {
            host.update(cx, |v, _| {
                ensure(v.menus().popup == Some(group), "menu did not open")
            })
        })
        .map_err(|e| e.to_string())?
}

async fn hit<T: Host>(
    window: AnyWindowHandle,
    host: &Entity<T>,
    label: &str,
    hover: bool,
    cx: &mut AsyncApp,
) -> Outcome {
    let (scroll, i, expected) = window
        .update(cx, |_, w, cx| {
            host.update(cx, |v, cx| -> Result<_, String> {
                let group = v
                    .menus()
                    .popup
                    .ok_or_else(|| format!("no menu for {label}"))?;
                let child = v.menus().child;
                let entries = match child {
                    Some(branch) => v.children(group, branch),
                    None => v.filtered(group, cx),
                };
                let i = entries
                    .iter()
                    .position(|e| e.name.as_ref() == label && e.enabled)
                    .ok_or_else(|| format!("unavailable {label}"))?;
                let menus = v.menus();
                let scroll = if child.is_some() {
                    let root = menus.root.scroll.bounds();
                    let panel = menus.nested.scroll.bounds();
                    ensure(
                        panel.left() >= px(0.)
                            && panel.right() <= w.viewport_size().width
                            && panel.top() > px(HEIGHT)
                            && panel.bottom() <= w.viewport_size().height
                            && (panel.right() <= root.left() || panel.left() >= root.right()),
                        "child panel offscreen or covering its parent",
                    )?;
                    &menus.nested.scroll
                } else {
                    &menus.root.scroll
                };
                scroll.scroll_to_item(i);
                cx.notify();
                Ok((scroll.clone(), i, entries[i].opens()))
            })
        })
        .map_err(|e| e.to_string())??;
    repaint(cx).await;
    let pos = scroll
        .bounds_for_item(i)
        .ok_or_else(|| format!("no bounds for {label}"))?
        .center()
        + scroll.offset();
    ensure(
        scroll.bounds().contains(&pos),
        "menu entry outside viewport",
    )?;
    window
        .update(cx, |_, w, cx| {
            if hover {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: pos,
                        ..Default::default()
                    }),
                    cx,
                );
            } else {
                click(w, cx, pos);
            }
        })
        .map_err(|e| e.to_string())?;
    if hover {
        cx.background_executor()
            .timer(Duration::from_millis(200))
            .await;
    }
    repaint(cx).await;
    window
        .update(cx, |_, _, cx| {
            host.update(cx, |v, _| {
                let menus = v.menus();
                ensure(
                    menus.child == expected && menus.popup.is_some() == expected.is_some(),
                    label,
                )
            })
        })
        .map_err(|e| e.to_string())?
}

pub(crate) async fn pick<T: Host>(
    window: AnyWindowHandle,
    host: &Entity<T>,
    group: Group,
    path: &[&str],
    cx: &mut AsyncApp,
) -> Outcome {
    open(window, host, group, cx).await?;
    for label in path {
        hit(window, host, label, false, cx).await?;
    }
    Ok(())
}

async fn key(window: AnyWindowHandle, name: &'static str, cx: &mut AsyncApp) -> Outcome {
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse(name).unwrap(), cx)
        })
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    Ok(())
}

pub(crate) async fn settings_round_trip(
    window: AnyWindowHandle,
    owner: &Entity<Workspace>,
    cx: &mut AsyncApp,
) -> Outcome {
    key(window, "f9", cx).await?;
    ensure(
        owner.read_with(cx, |v, _| v.settings_section()) == Some(shell::Section::Appearance),
        "shortcut did not open settings",
    )?;
    key(window, "left", cx).await?;
    ensure(
        owner.read_with(cx, |v, cx| {
            v.settings_section() == Some(shell::Section::About) && v.check_report(cx)
        }),
        "unexpected data in local diagnostic report",
    )?;
    key(window, "escape", cx).await?;
    ensure(
        owner.read_with(cx, |v, _| v.settings_section().is_none()),
        "escape did not close settings",
    )
}

pub(crate) async fn choose_language(
    window: AnyWindowHandle,
    code: &str,
    cx: &mut AsyncApp,
) -> Outcome {
    let index = i18n::LANGUAGES
        .iter()
        .position(|l| l.code == code)
        .ok_or("locale missing")?;
    key(window, "home", cx).await?;
    for _ in 0..index {
        key(window, "down", cx).await?;
    }
    key(window, "enter", cx).await?;
    ensure(
        i18n::locale() == code,
        "language selector did not apply choice",
    )
}

pub(crate) async fn exercise(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
    output: &Path,
) -> Outcome {
    use Group::*;
    let window = AnyWindowHandle::from(handle);
    let initial = settings::CURRENT.get();
    settings::CURRENT.set(settings::Settings::default());
    let owner = handle
        .update(cx, |_, w, cx| {
            w.resize(size(px(810.), px(440.)));
            cx.entity()
        })
        .map_err(|e| e.to_string())?;
    let diff = handle
        .update(cx, |v, _, _| v.diff())
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    audit(window, &diff, cx).await?;
    #[cfg(feature = "dpi-tests")]
    audit_scaling(window, &diff, &owner, cx).await?;
    pick(window, &diff, Settings, &[tr("grammars-title")], cx).await?;
    Workspace::exercise_grammars(handle, cx, output).await?;
    use shell::Section;
    let section = |cx: &AsyncApp| owner.read_with(cx, |v, _| v.settings_section());
    key(window, "left", cx).await?;
    ensure(
        section(cx) == Some(Section::Appearance),
        "missing appearance tab",
    )?;
    let prefs = settings::CURRENT.get();
    for k in ["tab", "tab", "enter", "ctrl-="] {
        key(window, k, cx).await?;
    }
    ensure(
        settings::CURRENT.get().dark && settings::font_size() == 16.,
        "theme or font controls inactive",
    )?;
    key(window, "ctrl-0", cx).await?;
    key(window, "ctrl-l", cx).await?;
    choose_language(window, "it", cx).await?;
    key(window, "left", cx).await?;
    ensure(
        section(cx) == Some(Section::About),
        "language picker lost settings focus",
    )?;
    key(window, "ctrl-l", cx).await?;
    choose_language(window, "en", cx).await?;
    key(window, "right", cx).await?;
    key(window, "tab", cx).await?;
    key(window, "enter", cx).await?;
    ensure(
        settings::CURRENT.get() == prefs,
        "settings did not restore original preferences",
    )?;
    key(window, "escape", cx).await?;
    ensure(
        owner.read_with(cx, |v, _| {
            v.settings_section().is_none() && v.diff() == diff
        }),
        "leaving grammar settings changed the session",
    )?;
    pick(window, &diff, Settings, &[tr("settings-about")], cx).await?;
    ensure(section(cx) == Some(Section::About), "about menu target")?;
    key(window, "escape", cx).await?;
    settings_round_trip(window, &owner, cx).await?;
    open(window, &diff, Settings, cx).await?;
    hit(window, &diff, tr("controls-appearance"), true, cx).await?;
    ensure(
        diff.read_with(cx, |v, _| v.menu.is_none()),
        "appearance opened a toolbar popup",
    )?;
    let before = settings::CURRENT.get().dark;
    key(window, "ctrl-shift-t", cx).await?;
    ensure(
        settings::CURRENT.get().dark != before
            && diff.read_with(cx, |v, _| v.commands.child == Some(Branch::Appearance)),
        "theme did not update inside the submenu",
    )?;
    key(window, "ctrl-shift-t", cx).await?;
    key(window, "escape", cx).await?;
    ensure(
        diff.read_with(cx, |v, _| {
            v.commands.popup == Some(Settings) && v.commands.child.is_none()
        }),
        "escape did not return to Settings",
    )?;
    key(window, "escape", cx).await?;
    open(window, &diff, View, cx).await?;
    key(window, "down", cx).await?;
    key(window, "right", cx).await?;
    ensure(
        diff.read_with(cx, |v, _| v.commands.child == Some(Branch::Layout)),
        "right did not open layout",
    )?;
    key(window, "left", cx).await?;
    ensure(
        diff.read_with(cx, |v, _| v.commands.child.is_none()),
        "left did not leave layout",
    )?;
    key(window, "escape", cx).await?;
    pick(window, &diff, Task, &[tr("controls-text-grammar")], cx).await?;
    ensure(
        diff.read_with(cx, |v, _| v.menu.is_none()),
        "grammar jumped to the toolbar",
    )?;
    key(window, "up", cx).await?;
    ensure(
        diff.read_with(cx, |v, _| v.commands.nested.scroll.offset().y < px(0.)),
        "grammar list did not scroll",
    )?;
    key(window, "escape", cx).await?;
    key(window, "escape", cx).await?;
    pick(
        window,
        &diff,
        Task,
        &[tr("controls-filters"), tr("controls-show-line-endings")],
        cx,
    )
    .await?;
    ensure(
        diff.read_with(cx, |v, _| v.show_endings),
        "filters did not apply line endings",
    )?;
    pick(
        window,
        &diff,
        View,
        &[
            tr("shell-line-visibility"),
            tr("controls-show-line-endings"),
        ],
        cx,
    )
    .await?;
    ensure(
        diff.read_with(cx, |v, _| !v.show_endings),
        "visibility and filters disagree",
    )?;
    pick(
        window,
        &diff,
        View,
        &[tr("shell-layout"), tr("controls-unified")],
        cx,
    )
    .await?;
    ensure(
        settings::mode() == ViewMode::Unified,
        "mouse did not change diff layout",
    )?;
    pick(
        window,
        &diff,
        Task,
        &[tr("controls-copy-line-to-right")],
        cx,
    )
    .await?;
    pick(
        window,
        &diff,
        Session,
        &[tr("shell-home-and-recent-sessions")],
        cx,
    )
    .await?;
    window
        .update(cx, |_, w, cx| {
            ensure(
                matches!(
                    diff.read(cx).dialog,
                    Some(DiffDialog::Leave(Leave::Start(_)))
                ),
                "home dropped a pending diff",
            )?;
            w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
            Ok::<(), String>(())
        })
        .map_err(|e| e.to_string())??;
    repaint(cx).await;
    pick(window, &diff, Edit, &[tr("controls-undo")], cx).await?;
    pick(window, &diff, Edit, &[tr("controls-redo")], cx).await?;
    pick(window, &diff, Edit, &[tr("controls-undo")], cx).await?;
    // Check optional native input and keyboard execution separately from mouse-only actions.
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("ctrl-shift-p").unwrap(), cx)
        })
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    window
        .update(cx, |_, w, cx| -> Outcome {
            let field = diff
                .read(cx)
                .commands
                .search
                .clone()
                .ok_or("command search did not open")?;
            ensure(
                field.read(cx).focus.is_focused(w),
                "command input missing focus",
            )?;
            field.update(cx, |f, cx| {
                f.replace_text_in_range(None, "vIeW wrAp", w, cx)
            });
            Ok(())
        })
        .map_err(|e| e.to_string())??;
    repaint(cx).await;
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx)
        })
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    ensure(settings::word_wrap(), "search did not execute Word wrap")?;
    key(window, "ctrl-shift-p", cx).await?;
    window
        .update(cx, |_, w, cx| {
            let input = diff
                .read(cx)
                .commands
                .search
                .clone()
                .ok_or("missing search input")?;
            input.update(cx, |f, cx| {
                f.replace_text_in_range(None, "text grammar", w, cx)
            });
            Ok::<(), String>(())
        })
        .map_err(|e| e.to_string())??;
    repaint(cx).await;
    key(window, "enter", cx).await?;
    ensure(
        diff.read_with(cx, |v, _| {
            v.commands.popup == Some(Search)
                && v.commands.child == Some(Branch::Grammar)
                && v.commands.nested.scroll.bounds().size.height > px(0.)
                && v.menu.is_none()
        }),
        "command search opened a different menu",
    )?;
    key(window, "escape", cx).await?;
    window
        .update(cx, |_, w, cx| {
            let menus = &diff.read(cx).commands;
            let field = menus.search.as_ref().ok_or("lost search input")?.read(cx);
            ensure(
                menus.child.is_none() && field.focus.is_focused(w) && field.text == "text grammar",
                "returning from grammar lost the search query or focus",
            )
        })
        .map_err(|e| e.to_string())??;
    key(window, "escape", cx).await?;
    let state = |v: &DiffView, _: &App| {
        (
            v.active,
            v.side,
            v.selection,
            v.revision,
            v.scroll.0.borrow().base_handle.offset(),
        )
    };
    let before = diff.read_with(cx, state);
    key(window, "ctrl-l", cx).await?;
    key(window, "down", cx).await?;
    key(window, "escape", cx).await?;
    ensure(
        i18n::locale() == "en",
        "cancelling the language picker applied a change",
    )?;
    pick(window, &diff, Settings, &[tr("shell-language")], cx).await?;
    choose_language(window, "it", cx).await?;
    ensure(i18n::locale() == "it", "language did not change")?;
    ensure(
        before == diff.read_with(cx, state),
        "language change moved the diff or changed its selection",
    )?;
    pick(window, &diff, View, &[tr("controls-word-wrap")], cx).await?;
    pick(
        window,
        &diff,
        Session,
        &[tr("shell-home-and-recent-sessions")],
        cx,
    )
    .await?;
    let old = diff.downgrade();
    drop(diff);
    repaint(cx).await;
    ensure(old.upgrade().is_none(), "home retained the previous diff")?;
    // The launcher cards use GPUI's keyboard clicks, dispatched on key release.
    for index in 0..5 {
        for _ in 0..=index {
            key(window, "tab", cx).await?;
        }
        window
            .update(cx, |_, w, cx| {
                let keystroke = Keystroke::parse("enter").unwrap();
                w.dispatch_keystroke(keystroke.clone(), cx);
                w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            })
            .map_err(|e| e.to_string())?;
        repaint(cx).await;
        let correct = owner.read_with(cx, |v, _| {
            matches!(
                (index, &v.screen),
                (0, Screen::Diff(_))
                    | (1, Screen::Merge(_))
                    | (2, Screen::Folders(_))
                    | (3, Screen::Table(_))
                    | (4, Screen::Hex(_))
            )
        });
        if !correct {
            return Err(format!("Home Tab stopped on the wrong launcher {index}"));
        }
        owner.update(cx, |v, cx| v.show(Start::Home, cx));
        repaint(cx).await;
    }
    settings_round_trip(window, &owner, cx).await?;
    key(window, "ctrl-l", cx).await?;
    choose_language(window, "pl-PL", cx).await?;
    key(window, "ctrl-l", cx).await?;
    choose_language(window, "it", cx).await?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut request = MergeRequest::files(
        dir.join("m09-base.txt"),
        dir.join("m09-left.txt"),
        dir.join("m09-right.txt"),
    );
    let dest = output.with_file_name("mouse-result.txt");
    request.output = Some(dest.clone());
    let merge = handle
        .update(cx, |v, _, cx| {
            v.show(Start::Merge(request), cx);
            let Screen::Merge(m) = &v.screen else {
                unreachable!()
            };
            m.clone()
        })
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    audit(window, &merge, cx).await?;
    pick(window, &merge, Settings, &[tr("controls-text-grammar")], cx).await?;
    ensure(
        merge.read_with(cx, |v, _| !v.blocked()),
        "grammar jumped to the merge footer",
    )?;
    hit(window, &merge, "Rust", false, cx).await?;
    ensure(
        merge.read_with(cx, |v, _| v.blocked()),
        "grammar discarded a pending merge",
    )?;
    key(window, "escape", cx).await?;
    pick(
        window,
        &merge,
        File,
        &[tr("merge-output-encoding"), "UTF-8 BOM"],
        cx,
    )
    .await?;
    ensure(
        merge
            .read_with(cx, |v, _| v.children(File, Branch::Encoding))
            .iter()
            .any(|e| e.name.as_ref() == "UTF-8 BOM" && e.checked),
        "encoding did not change",
    )?;
    pick(
        window,
        &merge,
        File,
        &[tr("merge-output-encoding"), "UTF-8"],
        cx,
    )
    .await?;
    pick(
        window,
        &merge,
        View,
        &[tr("merge-result"), tr("shell-link-result-scrolling")],
        cx,
    )
    .await?;
    pick(
        window,
        &merge,
        View,
        &[tr("merge-result"), tr("shell-result-connections")],
        cx,
    )
    .await?;
    ensure(
        settings::link_result_scroll() && settings::result_connected(),
        "linked result options not enabled",
    )?;
    pick(window, &merge, Task, &[tr("controls-left")], cx).await?;
    pick(window, &merge, Edit, &[tr("controls-undo")], cx).await?;
    pick(window, &merge, Task, &[tr("controls-right")], cx).await?;
    pick(window, &merge, File, &[tr("merge-save")], cx).await?;
    ensure(
        std::fs::read(&dest).map_err(|e| e.to_string())? == b"a\nX\nW\nc\n",
        "mouse save has unexpected bytes",
    )?;
    pick(
        window,
        &merge,
        Session,
        &[tr("shell-home-and-recent-sessions")],
        cx,
    )
    .await?;
    let old = merge.downgrade();
    drop(merge);
    repaint(cx).await;
    ensure(old.upgrade().is_none(), "home retained the previous merge")?;
    crate::merge_view::smoke::retry_after_limit(window, &owner, output, cx).await?;
    // Leave while each comparison is still running. Jobs::drop cancels the generation.
    for _ in 0..4 {
        let old = window
            .update(cx, |_, _, cx| {
                owner.update(cx, |v, cx| {
                    let req = Request::files(
                        output.with_file_name("before.txt"),
                        output.with_file_name("after.txt"),
                    );
                    v.show(Start::Diff(req), cx);
                    let d = v.diff().downgrade();
                    v.show(Start::Home, cx);
                    d
                })
            })
            .map_err(|e| e.to_string())?;
        repaint(cx).await;
        ensure(
            old.upgrade().is_none(),
            "closed comparison retained a running job",
        )?;
    }
    settings::CURRENT.set(initial);
    Ok(())
}

/// Change only the test window's GPUI scale. Account for the logical space
/// of a 1620 × 900 client area and exercise the real menu and tooltip timers.
#[cfg(feature = "dpi-tests")]
async fn audit_scaling(
    window: AnyWindowHandle,
    diff: &Entity<DiffView>,
    owner: &Entity<Workspace>,
    cx: &mut AsyncApp,
) -> Outcome {
    let (native, original) = window
        .update(cx, |_, w, _| (w.scale_factor(), w.viewport_size()))
        .map_err(|e| e.to_string())?;
    for scale in [1., 1.25, 1.5, 2.] {
        window
            .update(cx, |_, w, _| {
                w.resize(size(px(1620. / scale), px(900. / scale)))
            })
            .map_err(|e| e.to_string())?;
        repaint(cx).await;
        window
            .update(cx, |_, w, _| w.set_scale_factor(scale))
            .map_err(|e| e.to_string())?;
        repaint(cx).await;
        pick(window, diff, Group::Settings, &[tr("settings-all")], cx).await?;
        ensure(
            owner.read_with(cx, |v, _| v.settings_section()) == Some(shell::Section::Appearance),
            "settings did not open at the requested scale",
        )?;
        key(window, "end", cx).await?;
        controls::LAST_TOOLTIP.take();
        window
            .update(cx, |_, w, cx| {
                ensure(
                    (w.scale_factor() - scale).abs() < 0.01,
                    "window scale changed unexpectedly",
                )?;
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: point(px(48.), px(27.)),
                        ..Default::default()
                    }),
                    cx,
                );
                Ok::<_, String>(())
            })
            .map_err(|e| e.to_string())??;
        cx.background_executor()
            .timer(Duration::from_millis(750))
            .await;
        if controls::LAST_TOOLTIP.take().as_deref() != Some("Esc") {
            return Err(format!("missing back tooltip at scale {scale}"));
        }
        window
            .update(cx, |_, w, cx| {
                let width = w.viewport_size().width;
                click(w, cx, point(width - px(50.), px(27.)));
            })
            .map_err(|e| e.to_string())?;
        repaint(cx).await;
        ensure(
            owner.read_with(cx, |v, _| v.settings_section()) == Some(shell::Section::About),
            "settings tabs do not match scaled hit targets",
        )?;
        key(window, "escape", cx).await?;
        ensure(
            owner.read_with(cx, |v, _| {
                v.settings_section().is_none() && v.diff() == *diff
            }),
            "lost the comparison after changing scale",
        )?;
        eprintln!("GPUI scale {scale} · menu, settings, tooltip, click and focus OK");
    }
    window
        .update(cx, |_, w, _| {
            w.set_scale_factor(native);
            w.resize(original);
        })
        .map_err(|e| e.to_string())?;
    repaint(cx).await;
    Ok(())
}
