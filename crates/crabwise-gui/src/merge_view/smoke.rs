//! Exercise the real key routing and native text handler in the same event
//! loop as the diff smoke test. All writes are confined to its temp directory.
use super::*;
use std::time::Instant;

const MARKED: &[u8] = b"a\nX\n<<<<<<< m09-left.txt\nZ\n=======\nW\n>>>>>>> m09-right.txt\nc\n";
const FINAL: &str = "a\nX\nCafé 🦀 Z\nW\nc\n";

fn check(condition: bool, message: &str) -> Result<(), String> {
    condition.then_some(()).ok_or_else(|| message.to_string())
}

fn link_point(v: &MergeView, w: &Window, band: usize, dx: f32) -> Result<Point<Pixels>, String> {
    let review = v.review.as_ref().unwrap();
    let b = &review.blocks()[v.active];
    let section = review.sections()[b.sections.clone()]
        .iter()
        .find(|s| connected::source_changed(s.origin, band + 1))
        .ok_or("missing link on the active block")?;
    let widths = source_widths(w);
    let bounds = v.source.0.borrow().base_handle.bounds();
    let (top, visible) = crate::connected::viewport(&v.source);
    let layout = &v.connected.layout;
    let tops = layout.tops(top, visible);
    let mut y = 0.;
    for s in [ORDER[band], ORDER[band + 1]] {
        for row in [section.rows.start, section.rows.end] {
            y += layout.compact(s, v.sources.first(row)) as f64 - tops[s];
        }
    }
    let h = settings::row_height();
    let offset = (y as f32 * h / 4.).clamp(h / 2., f32::from(bounds.size.height) - h / 2.);
    let x = widths[..=band].iter().sum::<f32>() + (band as f32 + 0.5) * connected::width();
    Ok(bounds.origin + point(px(x + dx), px(offset)))
}

/// The test file has a 500-line insertion on the left. It is already
/// present in the automatic result, giving the two tracks equal midpoints.
async fn linked_scroll(
    window: AnyWindowHandle,
    view: &Entity<MergeView>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let (source, result, active) = window
        .update(cx, |_, _, cx| {
            let v = view.read(cx);
            (v.source.clone(), v.result.clone(), v.active)
        })
        .map_err(|e| e.to_string())?;
    let center = |list| {
        let (top, visible) = crate::connected::viewport(list);
        top + visible / 2.
    };
    let press = |key: &'static str, cx: &mut AsyncApp| -> Result<(), String> {
        check(
            window
                .update(cx, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx)
                })
                .map_err(|e| e.to_string())?,
            key,
        )
    };
    let settle = |cx: &AsyncApp| cx.background_executor().timer(Duration::from_millis(100));
    press("ctrl-shift-u", cx)?;
    settle(cx).await;
    check(
        settings::result_connected() && !connected::enabled() && !settings::link_result_scroll(),
        "result display and scrolling were not independent",
    )?;
    press("ctrl-shift-l", cx)?;
    settle(cx).await;
    for compact in [false, true] {
        if compact {
            press("ctrl-u", cx)?;
            settle(cx).await;
        }
        check(
            settings::link_result_scroll()
                && settings::result_connected()
                && connected::enabled() == compact,
            "lost result options",
        )?;
        window
            .update(cx, |_, _, cx| {
                view.update(cx, |v, cx| {
                    v.source.scroll_to_item_strict(260, ScrollStrategy::Center);
                    cx.notify();
                })
            })
            .map_err(|e| e.to_string())?;
        settle(cx).await;
        for list in [&source, &result] {
            let before = center(list);
            let position = list.0.borrow().base_handle.bounds().center();
            window
                .update(cx, |_, w, cx| {
                    w.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position,
                            delta: ScrollDelta::Pixels(point(px(0.), px(-75.5))),
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .map_err(|e| e.to_string())?;
            settle(cx).await;
            let (s, r) = (center(&source), center(&result));
            check(
                center(list) > before && (s - r).abs() < 0.05,
                &format!("linked wheel, compact={compact}, before={before} sources={s} result={r}"),
            )?;
        }
        let driver = if compact { &result } else { &source };
        crate::window_test::exercise_bar(window, driver, cx).await?;
        let (s, r) = (center(&source), center(&result));
        check(
            (s - r).abs() < 0.05,
            &format!("linked thumb and middle button at {s} and {r}"),
        )?;
    }
    press("ctrl-shift-l", cx)?;
    press("ctrl-u", cx)?;
    press("ctrl-shift-u", cx)?;
    settle(cx).await;
    check(
        window
            .update(cx, |_, _, cx| {
                let v = view.read(cx);
                v.active == active && !v.review.as_ref().unwrap().dirty() && !v.editing
            })
            .map_err(|e| e.to_string())?,
        "linked scroll changed selection or text",
    )
}

async fn empty_merge(window: WindowHandle<Workspace>, cx: &mut AsyncApp) -> Result<(), String> {
    let before = crate::recent::list();
    let view = window
        .update(cx, |owner, _, cx| {
            owner.show(Start::parse(["crabwise", "--merge"].into_iter()), cx);
            let Screen::Merge(view) = &owner.screen else {
                unreachable!()
            };
            view.clone()
        })
        .map_err(|e| e.to_string())?;
    let inputs = crate::cart::inputs();
    let mut expected = [PathBuf::new(), PathBuf::new(), PathBuf::new()];
    let handle = AnyWindowHandle::from(window);
    for column in [2, 0, 1] {
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        let side = ORDER[column];
        let file = inputs.paths()[side].to_owned();
        handle
            .update(cx, |_, w, cx| {
                let v = view.read(cx);
                check(
                    v.review.is_none()
                        && !v.jobs.busy()
                        && v.req.paths() == expected.each_ref().map(|p| p.as_path()),
                    "empty merge opened unsolicited files or replaced the wrong input",
                )?;
                check(
                    crate::recent::list() == before,
                    "incomplete merge changed recent sessions",
                )?;
                let x = w.viewport_size().width * ((column as f32 + 0.5) / 3.);
                crate::window_test::drop_file(w, cx, point(x, px(218.)), &file);
                Ok::<_, String>(())
            })
            .map_err(|e| e.to_string())??;
        expected[side] = file;
    }
    for _ in 0..100 {
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        if view.read_with(cx, |v, _| !v.jobs.busy()) {
            return check(
                view.read_with(cx, |v, _| {
                    v.req.paths() == inputs.paths()
                        && v.review.as_ref().is_some_and(|m| m.unresolved() == 3)
                }),
                "dropped files did not start the expected merge",
            );
        }
    }
    Err("merge drop did not finish".into())
}

pub(crate) async fn exercise(
    window: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
    output: &Path,
) -> Result<(), String> {
    empty_merge(window, cx).await?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut request = MergeRequest::files(
        dir.join("m09-base.txt"),
        dir.join("m09-left.txt"),
        dir.join("m09-right.txt"),
    );
    request.output = Some(output.to_path_buf());
    let view = window
        .update(cx, |owner, _, cx| {
            owner.show(Start::Merge(request), cx);
            let Screen::Merge(view) = &owner.screen else {
                unreachable!()
            };
            view.clone()
        })
        .map_err(|e| e.to_string())?;
    // Key dispatch can re-enter the workspace through the window. Release its
    // entity before dispatching events, just like the normal platform loop.
    let window = AnyWindowHandle::from(window);
    let start = Instant::now();
    let mut step = 0;
    while start.elapsed() < Duration::from_secs(30) {
        cx.background_executor()
            .timer(Duration::from_millis(55))
            .await;
        if step == 12 || step == 13 {
            crate::commands::smoke::choose_language(
                window,
                if step == 12 { "it" } else { "en" },
                cx,
            )
            .await?;
        }
        if step == 13 {
            let owner = view
                .read_with(cx, |v, _| v.owner.upgrade())
                .ok_or("missing merge owner")?;
            crate::commands::smoke::settings_round_trip(window, &owner, cx).await?;
        }
        if step == 70 {
            linked_scroll(window, &view, cx).await?;
        }
        if step == 24 {
            let Some((source, result, active)) = window
                .update(cx, |_, _, cx| {
                    let v = view.read(cx);
                    (!v.jobs.busy() && !v.focus_next)
                        .then(|| (v.source.clone(), v.result.clone(), v.active))
                })
                .map_err(|e| e.to_string())?
            else {
                continue;
            };
            let origin = result.0.borrow().base_handle.offset();
            crate::window_test::exercise_bar(window, &source, cx)
                .await
                .map_err(|e| format!("merge sources: {e}"))?;
            check(
                result.0.borrow().base_handle.offset() == origin,
                "sources also scrolled result",
            )?;
            let held = source.0.borrow().base_handle.offset();
            crate::window_test::exercise_bar(window, &result, cx)
                .await
                .map_err(|e| format!("merge result: {e}"))?;
            check(
                source.0.borrow().base_handle.offset() == held,
                "result also scrolled sources",
            )?;
            check(
                window
                    .update(cx, |_, _, cx| {
                        let v = view.read(cx);
                        v.active == active && v.panning.is_none() && !v.editing
                    })
                    .map_err(|e| e.to_string())?,
                "scrollbar changed block or editing state",
            )?;
        }
        let done = window
            .update(cx, |_, w, cx| -> Result<bool, String> {
                let v = view.read(cx);
                if v.saving || v.jobs.busy() || v.highlight_jobs.busy() || v.focus_next {
                    return Ok(false);
                }
                check(!v.status.is_error(), &v.status.text().unwrap_or_default())?;
                let m = v.review.as_ref().ok_or("missing review")?;
                let dispatch = |key| Keystroke::parse(key).unwrap();
                let read = || std::fs::read(output).map_err(|e| e.to_string());
                let key = match step {
                    0 => {
                        check(
                            m.unresolved() == 1 && !output.exists(),
                            "unexpected initial state",
                        )?;
                        check(
                            !view.update(cx, |v, cx| v.can_close(cx)),
                            "unprotected close",
                        )?;
                        None
                    }
                    1 => {
                        check(
                            matches!(v.dialog, Some(Dialog::Leave(Leave::Close))),
                            "missing close guard",
                        )?;
                        Some("escape")
                    }
                    2 => Some("ctrl-s"),
                    3 => {
                        check(
                            matches!(v.dialog, Some(Dialog::Markers(false))) && !output.exists(),
                            "implicit export",
                        )?;
                        view.update(cx, |v, cx| v.act(MergeCmd::Confirm, w, cx));
                        None
                    }
                    4 => {
                        check(
                            read()? == MARKED && m.unresolved() == 1,
                            "wrong marker export",
                        )?;
                        Some("4")
                    }
                    5 => {
                        check(
                            m.bytes(false, &operation())? == b"a\nX\nZ\nW\nc\n",
                            "wrong preview",
                        )?;
                        Some("ctrl-z")
                    }
                    6 => {
                        check(m.unresolved() == 1, "failed to undo")?;
                        Some("ctrl-y")
                    }
                    7 => {
                        check(m.unresolved() == 0, "failed to redo")?;
                        Some("f2")
                    }
                    8 => {
                        check(v.editing, "F2 did not focus the inline result")?;
                        view.update(cx, |v, cx| v.replace_text_in_range(None, "Café 🦀 ", w, cx));
                        Some("x")
                    }
                    9 => {
                        check(
                            v.editor.text == "a\nX\nCafé 🦀 xZ\nW\nc\n",
                            "inline editor input lost",
                        )?;
                        Some("ctrl-z")
                    }
                    10 => {
                        check(
                            palette().ink > palette().paper && v.editing,
                            "theme lost on merge",
                        )?;
                        Some("ctrl-shift-t")
                    }
                    11 => {
                        check(
                            palette().ink < palette().paper,
                            "theme not changed while editing",
                        )?;
                        check(
                            m.bytes(false, &operation())? == FINAL.as_bytes() && v.editing,
                            "not a live edit",
                        )?;
                        Some("ctrl-l")
                    }
                    12 => {
                        check(
                            crate::i18n::locale() == "it" && v.editing && v.editor.text == FINAL,
                            "locale lost edited result",
                        )?;
                        Some("ctrl-l")
                    }
                    13 => {
                        check(
                            crate::i18n::locale() == "en"
                                && v.editing
                                && v.editor.text == FINAL
                                && m.dirty(),
                            "settings lost the language or unsaved result",
                        )?;
                        Some("ctrl-=")
                    }
                    14 => {
                        check(
                            crate::settings::font_size() == 16.
                                && v.editing
                                && v.editor.text == FINAL,
                            "zoom changed the merge result or moved focus",
                        )?;
                        Some("ctrl-0")
                    }
                    15 => {
                        check(
                            crate::settings::font_size() == 15.
                                && v.editing
                                && v.editor.text == FINAL,
                            "resetting merge zoom lost the edit",
                        )?;
                        Some("escape")
                    }
                    16 => {
                        check(
                            m.bytes(false, &operation())? == FINAL.as_bytes() && m.dirty(),
                            "edit was not applied",
                        )?;
                        check(
                            !view.update(cx, |v, cx| v.can_close(cx)),
                            "unprotected unsaved changes",
                        )?;
                        None
                    }
                    17 => Some("escape"),
                    18 => Some("ctrl-s"),
                    19 => {
                        check(
                            matches!(v.dialog, Some(Dialog::Overwrite(_))) && read()? == MARKED,
                            "unconfirmed overwrite",
                        )?;
                        view.update(cx, |v, cx| v.act(MergeCmd::Confirm, w, cx));
                        None
                    }
                    20 => {
                        let doc =
                            crabwise_core::Document::decode(read()?).map_err(|e| e.to_string())?;
                        check(
                            doc.as_str() == FINAL && !m.needs_confirmation(),
                            "saved content differs",
                        )?;
                        check(
                            view.update(cx, |v, cx| v.can_close(cx)),
                            "clean close blocked",
                        )?;
                        let empty = output.with_file_name("empty.txt");
                        std::fs::write(&empty, []).map_err(|e| e.to_string())?;
                        view.update(cx, |v, cx| {
                            v.act(MergeCmd::Layout(ViewMode::Connected), w, cx);
                            v.change_paths(0, &[empty.clone(), empty.clone(), empty], cx);
                        });
                        None
                    }
                    21 => {
                        check(
                            m.input_rows() == 0
                                && m.output_rows() == 1
                                && connected::enabled()
                                && v.connected.layout.count() == 0,
                            "empty pane missing",
                        )?;
                        check(v.req.output.is_none(), "previous destination retained")?;
                        Some("f2")
                    }
                    22 => Some("escape"),
                    23 => {
                        check(!v.editing, "unchanged empty edit blocked")?;
                        let text = output.with_file_name("code.txt");
                        let code = format!(
                            "# {} end\n{}",
                            "abcdef".repeat(200),
                            "total = 42 # unit cost\n".repeat(899)
                        );
                        std::fs::write(&text, code).map_err(|e| e.to_string())?;
                        view.update(cx, |v, cx| {
                            v.change_paths(0, &[text.clone(), text.clone(), text], cx);
                        });
                        None
                    }
                    24 => {
                        check(
                            m.profile() == "plain" && v.editor.syntax(0).is_empty(),
                            "unexpected grammar for txt",
                        )?;
                        view.update(cx, |v, cx| v.act(MergeCmd::Grammar, w, cx));
                        None
                    }
                    25 => {
                        check(
                            matches!(v.dialog, Some(Dialog::Grammar)),
                            "missing grammar picker",
                        )?;
                        view.update(cx, |v, cx| v.set_profile("python", w, cx));
                        None
                    }
                    26 => {
                        let spans = v.editor.syntax(899);
                        check(
                            m.profile() == "python"
                                && spans
                                    .iter()
                                    .any(|s| s.element == crabwise_core::Element::Comment)
                                && (0..3).all(|side| m.input_spans(side, 899) == spans),
                            "grammar change or background highlighting failed",
                        )?;
                        check(
                            v.sources.extent.needed() && v.output.extent.needed(),
                            "missing horizontal scrollbars",
                        )?;
                        view.update(cx, |v, _| {
                            v.pan(false, isize::MAX);
                            v.pan(true, 5);
                        });
                        Some("ctrl-shift-w")
                    }
                    27 => {
                        check(
                            settings::word_wrap()
                                && v.sources.first(1) > v.output.first(1)
                                && v.output.first(1) > 1
                                && v.column == 0
                                && v.result_column == 0,
                            "wrapped layout did not use both pane widths",
                        )?;
                        check(
                            !v.sources.extent.needed() && !v.output.extent.needed(),
                            "wrapped scrollbar",
                        )?;
                        Some("f2")
                    }
                    28 => Some("end"),
                    29 => {
                        check(
                            v.editing && v.editor.text.starts_with("# abcdef"),
                            "wrapped edit failed",
                        )?;
                        Some("up")
                    }
                    30 => {
                        let sel = view
                            .update(cx, |v, cx| v.selected_text_range(false, w, cx))
                            .ok_or("missing caret")?;
                        check(
                            (1..1206).contains(&sel.range.start),
                            "up skipped wrapped segment",
                        )?;
                        Some("x")
                    }
                    31 => {
                        check(
                            m.dirty() && v.editor.text.lines().next().unwrap().contains('x'),
                            "edit on continuation not applied",
                        )?;
                        Some("ctrl-z")
                    }
                    32 => {
                        check(
                            !m.dirty() && m.bytes(false, &operation())? == v.editor.text.as_bytes(),
                            "word wrap changed the merge output",
                        )?;
                        Some("alt-z")
                    }
                    33 => Some("end"),
                    34 => {
                        check(
                            v.result_column > 0 && v.column == 0 && v.output.extent.needed(),
                            "result caret lost at line end",
                        )?;
                        Some("escape")
                    }
                    35 => Some("f2"),
                    36 => Some("ctrl-f"),
                    37 => {
                        check(
                            v.find.focused(w, cx) && v.find.side == find::RESULT,
                            "result search focus",
                        )?;
                        Some("e")
                    }
                    38 => Some("n"),
                    39 => Some("d"),
                    40 => {
                        check(
                            v.find.status() == ("end", 0, 1) && v.result_column > 0 && !m.dirty(),
                            "result search changed text or did not reveal a long line",
                        )?;
                        Some("ctrl-a")
                    }
                    41 => Some("4"),
                    42 => {
                        check(
                            v.find.status() == ("4", 0, 899) && !m.dirty(),
                            "search key reached editor or merge actions",
                        )?;
                        Some("escape")
                    }
                    43 => {
                        check(
                            !v.find.open && v.editing && !m.dirty(),
                            "search lost editor state",
                        )?;
                        let bounds = v.source.0.borrow().base_handle.bounds();
                        let widths = source_widths(w);
                        let position = point(
                            px(widths[0] + connected::width() + widths[1] * 0.5),
                            bounds.top() + px(38.),
                        );
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        w.dispatch_event(
                            PlatformInput::MouseUp(MouseUpEvent {
                                position,
                                button: MouseButton::Left,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        None
                    }
                    44 => Some("ctrl-f"),
                    45 => {
                        check(
                            v.find.side == 0 && v.find.focused(w, cx),
                            "could not target the base input",
                        )?;
                        Some("e")
                    }
                    46 => Some("n"),
                    47 => Some("d"),
                    48 => {
                        check(
                            v.find.status() == ("end", 0, 1) && v.column > 0 && !m.dirty(),
                            "source search failed",
                        )?;
                        Some("escape")
                    }
                    49..=51 => {
                        let col = step - 49;
                        if col > 0
                            && v.req.paths()[ORDER[col - 1]]
                                != output.with_file_name(format!("input {}.txt", col - 1))
                        {
                            return Err(format!(
                                "wrong merge drop: {:?}, status {:?}, dialog={}, keyboard={}",
                                v.req.paths(),
                                v.status,
                                v.dialog.is_some(),
                                w.last_input_was_keyboard()
                            ));
                        }
                        let widths = source_widths(w);
                        let x = widths[..col].iter().sum::<f32>()
                            + col as f32 * connected::width()
                            + widths[col] * 0.5;
                        let name = output.with_file_name(format!("input {col}.txt"));
                        std::fs::copy(output.with_file_name("code.txt"), &name)
                            .map_err(|e| e.to_string())?;
                        let pos = point(
                            px(x),
                            v.source.0.borrow().base_handle.bounds().top() + px(34.),
                        );
                        crate::window_test::drop_file(w, cx, pos, &name);
                        None
                    }
                    52 => {
                        for (col, side) in ORDER.iter().enumerate() {
                            check(
                                v.req.paths()[*side]
                                    == output.with_file_name(format!("input {col}.txt")),
                                "a later drop changed another input",
                            )?;
                        }
                        let pos = point(
                            px(140.),
                            v.result.0.borrow().base_handle.bounds().top() + px(20.),
                        );
                        crate::window_test::drop_file(w, cx, pos, output);
                        None
                    }
                    53 => {
                        check(
                            matches!(v.dialog, Some(Dialog::Path(_)))
                                && v.req.output.is_none()
                                && !m.dirty(),
                            "result drop should only propose the destination",
                        )?;
                        Some("enter")
                    }
                    54 => {
                        check(
                            v.req.output.as_deref() == Some(output)
                                && !m.dirty()
                                && read()? == FINAL.as_bytes()
                                && v.editor.text.starts_with("# abcdef"),
                            "setting the destination wrote a file or changed the result",
                        )?;
                        let pos = point(
                            px(115.),
                            v.source.0.borrow().base_handle.bounds().top() + px(11.),
                        );
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position: pos,
                                button: MouseButton::Right,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        None
                    }
                    55 => {
                        check(v.menu.is_some(), "missing merge context menu")?;
                        let pos = point(
                            px(180.),
                            v.result.0.borrow().base_handle.bounds().top() + px(24.),
                        );
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position: pos,
                                button: MouseButton::Right,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        check(
                            view.read(cx).menu == Some(pos),
                            "second right click did not move merge context menu",
                        )?;
                        Some("escape")
                    }
                    56 => {
                        let head = "before\n".repeat(20);
                        let tail = "after\n".repeat(20);
                        let small = output.with_file_name("short.py");
                        let large = output.with_file_name("long.py");
                        std::fs::write(&small, format!("{head}{tail}"))
                            .map_err(|e| e.to_string())?;
                        std::fs::write(
                            &large,
                            format!(
                                "{head}{}q\n{}{tail}",
                                "extra\n".repeat(380),
                                "extra\n".repeat(119)
                            ),
                        )
                        .map_err(|e| e.to_string())?;
                        view.update(cx, |v, cx| {
                            v.act(MergeCmd::Layout(ViewMode::SideBySide), w, cx);
                            v.change_paths(0, &[large, small.clone(), small], cx);
                        });
                        None
                    }
                    57 => {
                        check(
                            m.input_rows() == 540 && m.automatic_origin(v.active).is_some(),
                            "missing long automatic insertion",
                        )?;
                        view.update(cx, |v, cx| {
                            v.source.scroll_to_item_strict(260, ScrollStrategy::Top);
                            cx.notify();
                        });
                        None
                    }
                    58 => Some("ctrl-u"),
                    59 => {
                        let (top, visible) = crate::connected::viewport(&v.source);
                        let layout = &v.connected.layout;
                        check(
                            (top - 260.).abs() < 0.1
                                && layout.height(0) == 40
                                && layout.height(1) == 540
                                && layout.height(2) == 40,
                            "switching views jumped during the long insertion",
                        )?;
                        let before = layout.tops(top, visible);
                        let after = layout.tops(top + 50., visible);
                        check(
                            before[0] == after[0]
                                && before[2] == after[2]
                                && after[1] == before[1] + 50.,
                            "a single-sided insertion moved the stationary panes",
                        )?;
                        let bounds = v.source.0.borrow().base_handle.bounds();
                        let x = source_widths(w)[0] + connected::width() / 2. + 14.5;
                        crate::window_test::click(
                            w,
                            cx,
                            point(bounds.left() + px(x), bounds.center().y),
                        );
                        None
                    }
                    60 => {
                        let b = &m.blocks()[v.active];
                        let (top, _) = crate::connected::viewport(&v.source);
                        check(
                            b.choice() == Choice::Pick(Resolution::Base)
                                && b.text().is_empty()
                                && (top - 260.).abs() < 0.1,
                            "empty Base action moved sources or retained the insertion",
                        )?;
                        Some("ctrl-z")
                    }
                    61 => {
                        check(!m.dirty(), "undo of automatic override failed")?;
                        let bounds = v.source.0.borrow().base_handle.bounds();
                        crate::window_test::click(w, cx, point(px(95.), bounds.center().y));
                        Some("ctrl-f")
                    }
                    62 => {
                        check(
                            v.find.side == 1 && v.find.focused(w, cx),
                            "Connected search did not target Left",
                        )?;
                        Some("q")
                    }
                    63 => {
                        let (top, visible) = crate::connected::viewport(&v.source);
                        check(
                            v.find.status() == ("q", 0, 1)
                                && (top..top + visible).contains(&400.)
                                && !m.dirty(),
                            "Connected search did not reveal the inserted line",
                        )?;
                        Some("escape")
                    }
                    64 => {
                        let bounds = v.source.0.borrow().base_handle.bounds();
                        let position = point(
                            px(source_widths(w)[0] + connected::width() + 65.),
                            bounds.top() + px(12.),
                        );
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                button: MouseButton::Right,
                                position,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        None
                    }
                    65 => {
                        check(
                            v.menu.is_some() && m.automatic_origin(v.active).is_none(),
                            "right click on stationary Base chose the moving Left row",
                        )?;
                        Some("escape")
                    }
                    66 => Some("f8"),
                    67 => {
                        check(
                            m.automatic_origin(v.active).is_some() && !m.dirty(),
                            "F8 lost the restored change",
                        )?;
                        let bounds = v.source.0.borrow().base_handle.bounds();
                        let x = source_widths(w)[0] + connected::width() + 70.;
                        crate::window_test::click(
                            w,
                            cx,
                            point(bounds.left() + px(x), bounds.top() + px(12.)),
                        );
                        None
                    }
                    68 => {
                        check(
                            m.automatic_origin(v.active).is_none(),
                            "Base click did not select context",
                        )?;
                        let bounds = v.source.0.borrow().base_handle.bounds();
                        let x = source_widths(w)[0] + connected::width() / 2.;
                        crate::window_test::click(
                            w,
                            cx,
                            point(bounds.left() + px(x), bounds.bottom() - px(14.)),
                        );
                        None
                    }
                    69 => {
                        check(
                            m.automatic_origin(v.active).is_some() && !m.dirty(),
                            "ribbon click failed to select the change",
                        )?;
                        Some("ctrl-u")
                    }
                    70 => {
                        w.resize(size(px(1320.), px(840.)));
                        view.update(cx, |v, cx| {
                            v.act(MergeCmd::ToggleTheme, w, cx);
                            let inputs = crate::cart::inputs();
                            let [left, right] = inputs.diff.paths;
                            v.change_paths(1, &[left, inputs.base, right], cx);
                        });
                        None
                    }
                    71 => Some("ctrl-u"),
                    72 | 74 | 78 => {
                        check(
                            connected::enabled()
                                && settings::mode() == ViewMode::SideBySide
                                && m.unresolved() > 0
                                && !m.dirty(),
                            "merge view changed the diff preference or merge state",
                        )?;
                        for s in 0..3 {
                            check(
                                v.connected.layout.height(s) == m.docs()[s].line_count(),
                                "Connected displayed padded lines",
                            )?;
                        }
                        let point = link_point(
                            v,
                            w,
                            usize::from(step == 74),
                            if step == 72 { -14.5 } else { 14.5 },
                        )?;
                        crate::window_test::click(w, cx, point);
                        None
                    }
                    73 | 75 | 79 => {
                        let choice = match step {
                            73 => Resolution::Left,
                            75 => Resolution::Right,
                            _ => Resolution::Base,
                        };
                        let b = &m.blocks()[v.active];
                        check(
                            b.choice() == Choice::Pick(choice) && m.dirty(),
                            "a Connected button applied the wrong source",
                        )?;
                        let ranges =
                            &m.conflicts()[b.conflict.ok_or("lost active conflict")? - 1].ranges;
                        let (s, range) = match step {
                            73 => (1, &ranges.left),
                            75 => (2, &ranges.right),
                            _ => (0, &ranges.base),
                        };
                        check(
                            b.text() == m.docs()[s].slice(range.clone()),
                            "wrong Connected result text",
                        )?;
                        Some(if step == 75 { "ctrl-u" } else { "ctrl-z" })
                    }
                    76 => {
                        check(
                            !connected::enabled()
                                && m.blocks()[v.active].choice() == Choice::Pick(Resolution::Right),
                            "lost the decision in the aligned view",
                        )?;
                        Some("ctrl-u")
                    }
                    77 => Some("ctrl-z"),
                    80 => {
                        let position = link_point(v, w, 1, 0.)?;
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                button: MouseButton::Right,
                                position,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        None
                    }
                    81 => {
                        check(
                            v.menu.is_some() && m.blocks()[v.active].choice() == Choice::Pending,
                            "ribbon context menu points at the wrong block",
                        )?;
                        Some("escape")
                    }
                    82 => Some("f8"),
                    83 => {
                        check(
                            m.automatic_origin(v.active).is_some(),
                            "Connected F8 missed an automatic resolution",
                        )?;
                        view.update(cx, |v, cx| {
                            v.act(MergeCmd::ResultLayout, w, cx);
                            v.act(MergeCmd::LinkScroll, w, cx);
                        });
                        Some("ctrl-shift-w")
                    }
                    84 => {
                        check(
                            settings::word_wrap() && !v.sources.extent.needed(),
                            "Connected wrap kept a scrollbar",
                        )?;
                        Some("f7")
                    }
                    85 => {
                        check(
                            m.blocks()[v.active].conflict.is_some(),
                            "Connected F7 missed a conflict",
                        )?;
                        Some("f2")
                    }
                    86 => Some("x"),
                    87 => {
                        check(v.editing && m.dirty(), "manual edit failed in Connected")?;
                        check(
                            settings::link_result_scroll() && settings::result_connected(),
                            "editing lost the linked result view",
                        )?;
                        Some("ctrl-u")
                    }
                    88 => {
                        check(
                            v.editing
                                && !connected::enabled()
                                && settings::result_connected()
                                && m.dirty()
                                && v.editor.text.contains('x'),
                            "switching layouts lost the editor",
                        )?;
                        view.update(cx, |v, cx| {
                            v.act(MergeCmd::ResultLayout, w, cx);
                            v.act(MergeCmd::LinkScroll, w, cx);
                        });
                        Some("ctrl-z")
                    }
                    89 => {
                        check(!m.dirty(), "manual edit did not undo across layouts")?;
                        Some("ctrl-shift-w")
                    }
                    90 => {
                        view.update(cx, |v, cx| v.act(MergeCmd::Diff, w, cx));
                        None
                    }
                    91 => {
                        check(
                            matches!(v.dialog, Some(Dialog::Leave(Leave::Diff))),
                            "unresolved merge was not protected",
                        )?;
                        w.resize(size(px(840.), px(528.)));
                        let owner = v.owner.upgrade().ok_or("lost workspace")?;
                        view.update(cx, |v, cx| v.act(MergeCmd::Confirm, w, cx));
                        check(
                            matches!(owner.read(cx).screen, Screen::Diff(_)),
                            "did not return to diff",
                        )?;
                        return Ok(true);
                    }
                    _ => unreachable!(),
                };
                if let Some(key) = key {
                    check(
                        w.dispatch_keystroke(dispatch(key), cx),
                        &format!("unhandled key {key}"),
                    )?;
                }
                step += 1;
                Ok(false)
            })
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("merge step {step}: {e}"))?;
        if done {
            return Ok(());
        }
    }
    Err(format!("merge window deadline at step {step}"))
}

/// The default work budget stops this pattern on the second alignment.
/// Retry through the menu and verify that no file is published on either path.
pub(crate) async fn retry_after_limit(
    window: AnyWindowHandle,
    owner: &Entity<Workspace>,
    output: &Path,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let [base, left, right] =
        ["base", "left", "right"].map(|s| output.with_file_name(format!("dense-{s}.txt")));
    for (path, name) in [(&base, "base"), (&left, "left"), (&right, "right")] {
        let data = (0..5000)
            .map(|i| format!("{name}-{i}\nkeep-{i}-a\nkeep-{i}-b\n"))
            .collect::<String>();
        std::fs::write(path, data).map_err(|e| e.to_string())?;
    }
    let dest = output.with_file_name("dense-output.txt");
    std::fs::write(&dest, b"preserve").map_err(|e| e.to_string())?;
    let mut request = MergeRequest::files(base, left, right);
    request.output = Some(dest.clone());
    let view = owner.update(cx, |v, cx| {
        v.show(Start::Merge(request), cx);
        let Screen::Merge(view) = &v.screen else {
            unreachable!()
        };
        view.clone()
    });
    for retry in [false, true] {
        let start = Instant::now();
        while view.read_with(cx, |v, _| v.jobs.busy()) {
            check(
                start.elapsed() < Duration::from_secs(15),
                "dense merge timed out",
            )?;
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }
        check(
            std::fs::read(&dest).map_err(|e| e.to_string())? == b"preserve",
            "retry published a result",
        )?;
        if !retry {
            check(
                view.read_with(cx, |v, _| v.can_retry_patience()),
                "missing alignment retry",
            )?;
            commands::smoke::pick(
                window,
                &view,
                commands::Group::Task,
                &[tr("merge-retry-patience")],
                cx,
            )
            .await?;
        } else {
            check(
                view.read_with(cx, |v, _| {
                    v.req.diff.alignment.algorithm == Algorithm::Patience
                        && !v.can_retry_patience()
                        && v.req.output.as_ref() == Some(&dest)
                        && v.review.as_ref().map(Review::unresolved) == Some(5000)
                }),
                "retry lost conflicts or destination",
            )?;
        }
    }
    owner.update(cx, |v, cx| v.show(Start::Home, cx));
    Ok(())
}
