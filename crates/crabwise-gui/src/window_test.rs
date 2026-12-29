//! Opt-in desktop test. This uses the real renderer and event loop, with no
//! synthesized operating system input, external applications or clipboard I/O.
use super::{
    Cmd, DiffDialog, Leave, Menu, Request, Selection, Toggle, ViewMode, Workspace, palette,
    settings,
};
use gpui::{
    AnyWindowHandle, AppContext, AsyncApp, Bounds, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollStrategy, TitlebarOptions,
    UniformListScrollHandle, WindowBounds, WindowHandle, WindowOptions, point, px, size,
};
use gpui::{App, EntityInputHandler, ExternalPaths, FileDropEvent, Pixels, Point, Window};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;
use std::{rc::Rc, time::Duration};

type Outcome = Result<(), String>;
const N: usize = 120_000;

#[test]
#[ignore = "opens a native GPUI window on a graphical desktop"]
fn large_session() {
    let dir = tempfile::tempdir().unwrap();
    let library = crabwise_io::grammars::Library::at(dir.path().join("config"));
    let left = dir.path().join("before.txt");
    let right = dir.path().join("after.txt");
    let output = dir.path().join("result.txt");
    {
        let mut a = BufWriter::new(std::fs::File::create(&left).unwrap());
        let mut b = BufWriter::new(std::fs::File::create(&right).unwrap());
        for i in 0..N {
            if i == 40_000 {
                writeln!(b, "inserted\nCafé 👩‍💻\t{}\nthird", "雪".repeat(300)).unwrap();
            }
            writeln!(a, "line {i:06}").unwrap();
            if i != 100_000 {
                writeln!(b, "line {i:06}").unwrap();
            }
        }
        a.flush().unwrap();
        b.flush().unwrap();
    }
    let outcome = Rc::new(std::cell::RefCell::new(Err(
        "closed before completion".to_owned()
    )));
    let result = outcome.clone();
    gpui_platform::application().run(move |cx| {
        let bounds = Bounds::centered(None, size(px(1080.), px(670.)), cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Crabwise · test U02–U06".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    Workspace::new(
                        super::Start::Diff(Request::files(left, right)),
                        None,
                        library.session(),
                        window,
                        cx,
                    )
                })
            },
        );
        cx.spawn(async move |cx| {
            let status = match opening.await {
                Ok(window) => {
                    let result = async {
                        exercise(window, cx).await?;
                        exercise_diff_bar(window, cx).await?;
                        exercise_transfers(window, cx).await?;
                        super::merge_view::smoke::exercise(window, cx, &output).await?;
                        exercise_files(window, cx, &output).await?;
                        super::commands::smoke::exercise(window, cx, &output).await?;
                        super::folders::smoke::exercise(window, cx, &output).await?;
                        super::hex_view::smoke::exercise(window, cx, &output).await?;
                        super::table_view::smoke::exercise(window, cx, &output).await
                    }
                    .await;
                    let _ = window.update(cx, |_, window, _| window.remove_window());
                    result
                }
                Err(err) => Err(err.to_string()),
            };
            *result.borrow_mut() = status;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    let outcome = outcome.borrow();
    eprintln!("Native window scenario: {outcome:?}");
    assert!(outcome.is_ok(), "{outcome:?}");
}

async fn exercise(handle: WindowHandle<Workspace>, cx: &mut AsyncApp) -> Outcome {
    let start = Instant::now();
    let mut step = 0;
    while start.elapsed() < Duration::from_secs(60) {
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
        let next = {
            let advance = |view: &mut super::DiffView,
                           window: &mut Window,
                           cx: &mut gpui::Context<super::DiffView>|
             -> Result<usize, String> {
                match step {
                    0 => {
                        // The first draw can outlive the background job on a software
                        // renderer. Start a new job if needed and exercise replacement
                        // and cancellation in one turn, before either can publish.
                        if !view.jobs.busy() {
                            view.command(Cmd::Reload, cx);
                        }
                        if !view.jobs.busy() {
                            return Err("diff did not start".into());
                        }
                        view.command(Cmd::Toggle(Toggle::Case), cx);
                        if !view.jobs.busy() {
                            return Err("changing rules did not start a new diff".into());
                        }
                        view.command(Cmd::Cancel, cx);
                        if view.jobs.busy() || view.model.is_some() {
                            return Err("cancelled job still visible".into());
                        }
                        view.command(Cmd::Reload, cx);
                        Ok(2)
                    }
                    2 | 3 => {
                        if view.jobs.busy() {
                            return Ok(step);
                        }
                        let m = view.model.as_ref().ok_or_else(|| view.message.clone())?;
                        if m.shown.len() != N + 3 || m.starts != [40_000, 100_003] {
                            return Err(format!(
                                "wrong projection: {} rows, {} groups",
                                m.shown.len(),
                                m.starts.len()
                            ));
                        }
                        let top = (-f32::from(view.scroll.0.borrow().base_handle.offset().y)
                            / view.row_height()) as usize;
                        let viewport = view.scroll.0.borrow().base_handle.bounds().size.height;
                        if viewport == px(0.)
                            || top > view.active
                            || view.active - top
                                > (f32::from(viewport) / view.row_height()) as usize
                        {
                            return Ok(step); // Wait for layout and deferred scrolling.
                        }
                        let row = m.row(view.active);
                        if step == 2 {
                            if row.line(0).is_some()
                                || row.line(1) != Some(40_000)
                                || view.side != 1
                            {
                                return Err("wrong insertion coordinates".into());
                            }
                            let text = m.text(1, 40_001);
                            if !text.starts_with("Café 👩‍💻\t") || m.max_columns < 600 {
                                return Err("unexpected Unicode line".into());
                            }
                            view.pan(180);
                            if view.column != 180 {
                                return Err("unexpected horizontal scroll".into());
                            }
                            window.resize(size(px(840.), px(528.)));
                            view.command(Cmd::Navigate(true), cx);
                            Ok(3)
                        } else {
                            if row.line(0) != Some(100_000)
                                || row.line(1).is_some()
                                || view.side != 0
                            {
                                return Err("wrong deletion coordinates".into());
                            }
                            if view.column != 180 {
                                return Err("resize lost the shared horizontal position".into());
                            }
                            if window.viewport_size().width > px(900.) {
                                return Ok(step);
                            }
                            // The gutter arrow can be used after scrolling away from
                            // the active change. The next one is 60,000 lines away.
                            view.scroll
                                .scroll_to_item_strict(39_996, ScrollStrategy::Top);
                            cx.notify();
                            Ok(4)
                        }
                    }
                    4 => {
                        let base = view.scroll.0.borrow().base_handle.clone();
                        if base.offset().y != px(-39_996. * view.row_height()) {
                            if start.elapsed() > Duration::from_secs(10) {
                                return Err(format!(
                                    "offset {:?} after {:?} reposition",
                                    base.offset().y,
                                    settings::mode()
                                ));
                            }
                            return Ok(step);
                        }
                        if settings::mode() != ViewMode::SideBySide {
                            view.pan(180);
                        }
                        // A wheel scroll need not line up exactly with a row.
                        let mut offset = base.offset();
                        offset.y -= px(7.);
                        base.set_offset(offset);
                        view.command(Cmd::Transfer(0, 1), cx);
                        Ok(5)
                    }
                    5 => {
                        if view.jobs.busy()
                            || view.scroll.0.borrow().deferred_scroll_to_item.is_some()
                        {
                            return Ok(step);
                        }
                        let m = view.model.as_ref().ok_or_else(|| view.message.clone())?;
                        let y = view.scroll.0.borrow().base_handle.offset().y;
                        if y != px(-39_996. * view.row_height() - 7.) || view.column != 180 {
                            return Err(format!(
                                "{:?} transfer moved the viewport to {y:?}, column {}",
                                settings::mode(),
                                view.column
                            ));
                        }
                        if m.starts != [100_003]
                            || view.active != 40_000
                            || view.side != 0
                            || m.text(0, 40_000) != "inserted"
                        {
                            return Err("transfer lost the copied line".into());
                        }
                        view.command(Cmd::Undo, cx);
                        Ok(6)
                    }
                    6 => {
                        if view.jobs.busy() {
                            return Ok(step);
                        }
                        if view.dirty(0) {
                            return Err("undo after gutter transfer failed".into());
                        }
                        if settings::mode() != ViewMode::Connected {
                            let next = settings::mode().other();
                            view.command(Cmd::Layout(next), cx);
                            if next == ViewMode::Connected {
                                view.connected.pin(40_000, 1, 0, 4.);
                            } else {
                                view.scroll
                                    .scroll_to_item_strict(39_996, ScrollStrategy::Top);
                            }
                            return Ok(4);
                        }
                        view.command(Cmd::Layout(ViewMode::Unified), cx);
                        view.command(Cmd::WordWrap, cx);
                        Ok(9)
                    }
                    9 | 10 | 12 => {
                        let m = view.model.as_ref().unwrap();
                        let projection = m.view(settings::mode());
                        let slot = projection.list_index(projection.index(40_001, 1));
                        if view.flow.first(slot + 1) <= view.flow.first(slot) + 1
                            || view.flow.extent.needed()
                            || view.column != 0
                        {
                            return Err(format!(
                                "long Unicode line did not wrap in {:?}",
                                settings::mode()
                            ));
                        }
                        if step == 9 {
                            view.command(Cmd::Layout(ViewMode::Connected), cx);
                            Ok(12)
                        } else if step == 12 {
                            let layout = &view.connected.layout;
                            if layout.height(0) != N
                                || layout.height(1) <= N + 2
                                || layout.count() != layout.height(1) + 1
                            {
                                return Err("Connected padded a shorter wrapped source".into());
                            }
                            view.activate(39_999, 0);
                            view.connected_step(true);
                            if (view.active, view.side) != (40_003, 0) {
                                return Err("Connected entered a gap on arrow down".into());
                            }
                            view.connected_step(false);
                            if (view.active, view.side) != (39_999, 0) {
                                return Err("Connected entered a gap on arrow up".into());
                            }
                            view.activate(40_003, 1);
                            view.connected.pin(40_003, 1, 0, 4.);
                            cx.notify();
                            Ok(13)
                        } else {
                            let offset = f32::from(view.scroll.0.borrow().base_handle.offset().y);
                            let screen =
                                view.flow.first(40_003) as f32 + offset / view.row_height();
                            if (screen - 4.).abs() > 0.1 {
                                return Err(format!(
                                    "leaving Connected lost the line after a wrap: {screen}"
                                ));
                            }
                            view.command(Cmd::WordWrap, cx);
                            Ok(11)
                        }
                    }
                    13 => {
                        let y = view
                            .connected
                            .screen_y(&view.scroll, 1, view.flow.first(40_003));
                        if (y - 4.).abs() > 0.1 {
                            return Err(format!("pinning after a wrapped insertion failed: {y}"));
                        }
                        view.command(Cmd::Layout(ViewMode::SideBySide), cx);
                        Ok(10)
                    }
                    11 => {
                        if !view.flow.extent.needed() || view.flow.count(N + 3) != N + 3 {
                            return Err("unwrapping lost the shared scrollbar".into());
                        }
                        view.command(Cmd::Reload, cx);
                        view.open_files(crate::orders::pair().paths.into(), None, cx);
                        Ok(7)
                    }
                    7 => {
                        if view.jobs.busy() {
                            return Ok(step);
                        }
                        if !view
                            .model
                            .as_ref()
                            .is_some_and(|m| m.profile == "python" && m.docs[0].line_count() == 44)
                        {
                            return Err("stale comparison after file change".into());
                        }
                        Ok(8)
                    }
                    _ => unreachable!(),
                }
            };
            handle
                .update(cx, |owner, window, cx| {
                    owner
                        .diff()
                        .update(cx, |view, cx| advance(view, window, cx))
                })
                .map_err(|e| e.to_string())??
        };
        if next == 8 {
            return Ok(());
        }
        if step != next && matches!(next, 9..=13) {
            // These steps inspect the wrap map and scroll anchors built at paint
            // time. A timer alone can fire before X11 has presented the new view.
            let painted = Rc::new(std::cell::Cell::new(false));
            let signal = painted.clone();
            handle
                .update(cx, |_, w, _| {
                    w.on_next_frame(move |w, _| {
                        w.on_next_frame(move |_, _| signal.set(true));
                    });
                })
                .map_err(|e| e.to_string())?;
            while !painted.get() && start.elapsed() < Duration::from_secs(60) {
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
        }
        step = next;
    }
    Err(format!("native test deadline at step {step}"))
}

/// Dispatch through the real GPUI hitboxes without touching the system mouse.
/// Grab away from the thumb center, move over text and release outside the rail.
pub(crate) async fn exercise_bar(
    window: AnyWindowHandle,
    list: &UniformListScrollHandle,
    cx: &mut AsyncApp,
) -> Outcome {
    let base = list.0.borrow().base_handle.clone();
    let bounds = base.bounds();
    let h = f32::from(bounds.size.height);
    let max = f32::from(base.max_offset().y);
    if max <= 0. || h < 40. {
        return Err(format!("missing vertical range: {max}, viewport {h}"));
    }
    let top = bounds.top();
    let x = bounds.right() + px(6.);
    let thumb = (h * h / (h + max)).max(14.);
    let travel = h - thumb;
    let offset = || -f32::from(base.offset().y);
    let initial = offset();
    let direction = if initial < max / 2. { 1. } else { -1. };
    let y = top + px(travel * initial / max + thumb * 0.25);
    let press = |position| {
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        })
    };
    let release = |position| {
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        })
    };
    let move_to = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        })
    };
    let outside = |n: f32| point(x - px(180.), y + px(n * direction));
    let target = if direction > 0. { 0.8 } else { 0.2 };
    let track = point(x, top + px(travel * target + thumb / 2.));
    let moved = |n: f32| initial + direction * n * max / travel;
    for (event, expected, label) in [
        (press(point(x, y)), initial, "thumb grab"),
        (move_to(outside(1.)), moved(1.), "one pixel drag over text"),
        (
            move_to(point(px(-35.), outside(5.).y)),
            moved(5.),
            "continued drag outside window",
        ),
        (
            release(point(px(-35.), outside(7.).y)),
            moved(7.),
            "release outside window",
        ),
        (press(track), target * max, "track click"),
        (release(track), target * max, "track release"),
    ] {
        window
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(55))
            .await;
        if (offset() - expected).abs() > 0.1 || list.0.borrow().deferred_scroll_to_item.is_some() {
            return Err(format!(
                "{label}: expected {expected}, got {} of {max}",
                offset()
            ));
        }
    }
    // A quick click latches even if motion precedes mouse-up. A drag stops on release.
    let origin = point(
        bounds.left() + px(90.),
        bounds.top() + bounds.size.height * 0.5,
    );
    let at = point(origin.x, origin.y - px(80. * direction));
    let middle_down = || {
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Middle,
            position: origin,
            click_count: 1,
            ..Default::default()
        })
    };
    let middle_up = |position| {
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Middle,
            position,
            click_count: 1,
            ..Default::default()
        })
    };
    for (hold, escape) in [(false, false), (false, true), (true, false)] {
        let initial = offset();
        window
            .update(cx, |_, w, cx| {
                w.dispatch_event(middle_down(), cx);
            })
            .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(55))
            .await;
        window
            .update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        pressed_button: Some(MouseButton::Middle),
                        ..Default::default()
                    }),
                    cx,
                );
                if !hold {
                    w.dispatch_event(middle_up(at), cx);
                }
            })
            .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(if hold { 200 } else { 100 }))
            .await;
        if (initial - offset()) * direction < 1. {
            return Err(format!(
                "middle scroll did not move (held={hold}, before={initial}, after={})",
                offset()
            ));
        }
        window
            .update(cx, |_, w, cx| {
                if hold {
                    w.dispatch_event(middle_up(at), cx);
                } else if escape {
                    w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                } else {
                    w.dispatch_event(press(at), cx);
                    w.dispatch_event(release(at), cx);
                }
            })
            .map_err(|e| e.to_string())?;
        let stopped = offset();
        cx.background_executor()
            .timer(Duration::from_millis(70))
            .await;
        if offset() != stopped {
            return Err(format!(
                "middle scrolling did not stop (held={hold}, escape={escape})"
            ));
        }
    }
    // The overlay must release the list so a normal wheel notch still works.
    let before = offset();
    window
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Scroll(gpui::ScrollEvent {
                    position: origin,
                    delta: gpui::ScrollDelta::Lines(point(0., direction)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .map_err(|e| e.to_string())?;
    cx.background_executor()
        .timer(Duration::from_millis(75))
        .await;
    if (before - offset()) * direction < 1. {
        return Err("normal wheel did not scroll after middle click".into());
    }
    Ok(())
}

async fn exercise_diff_bar(handle: WindowHandle<Workspace>, cx: &mut AsyncApp) -> Outcome {
    let (list, active, side, selection) = handle
        .update(cx, |owner, _, cx| {
            owner.diff().update(cx, |v, cx| {
                let m = v.model.as_ref().unwrap();
                v.selection = Selection::line(m, v.active, v.side);
                cx.notify();
                (v.scroll.clone(), v.active, v.side, v.selection)
            })
        })
        .map_err(|e| e.to_string())?;
    cx.background_executor()
        .timer(Duration::from_millis(60))
        .await;
    exercise_bar(handle.into(), &list, cx).await?;
    handle
        .update(cx, |owner, _, cx| {
            owner.diff().update(cx, |v, cx| {
                if selection.is_none()
                    || (v.active, v.side, v.selection) != (active, side, selection)
                    || v.panning.is_some()
                {
                    return Err(
                        "vertical scrolling changed the active diff or text selection".into(),
                    );
                }
                v.selection = None;
                v.select(active, ScrollStrategy::Center);
                cx.notify();
                Ok(())
            })
        })
        .map_err(|e| e.to_string())?
}

pub(crate) fn drop_file(w: &mut Window, cx: &mut App, position: Point<Pixels>, file: &Path) {
    let paths = ExternalPaths(vec![file.to_owned()].into());
    w.dispatch_event(
        PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }),
        cx,
    );
    // Windows delivers the drag entry and the drop in separate callbacks.
    w.defer(cx, move |w, cx| {
        for event in [
            FileDropEvent::Pending { position },
            FileDropEvent::Submit { position },
            FileDropEvent::Ended,
        ] {
            w.dispatch_event(PlatformInput::FileDrop(event), cx);
        }
    });
}

pub(crate) fn click(w: &mut Window, cx: &mut App, position: Point<Pixels>) {
    w.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    w.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
}

async fn exercise_files(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
    output: &Path,
) -> Outcome {
    let entity = handle
        .update(cx, |owner, _, cx| {
            let pair = crate::cart::inputs().diff.paths;
            assert_eq!(
                owner.diff().read(cx).request.paths,
                pair,
                "merge lost its sides"
            );
            owner.show(super::Start::blank(false), cx);
            owner.diff()
        })
        .map_err(|e| e.to_string())?;
    let window = AnyWindowHandle::from(handle);
    let a = output.with_file_name("file a.txt");
    let b = output.with_file_name("file b.txt");
    let c = output.with_file_name("sauté 🦀.txt");
    for (path, text) in [(&a, "left"), (&b, "right"), (&c, "new")] {
        std::fs::write(path, text).map_err(|e| e.to_string())?;
    }
    let mut step = 0;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        cx.background_executor()
            .timer(Duration::from_millis(65))
            .await;
        let mut advance = |w: &mut Window, cx: &mut App| -> Result<bool, String> {
            let v = entity.read(cx);
            if v.jobs.busy() {
                return Ok(false);
            }
            let source = v.scroll.0.borrow().base_handle.bounds();
            let key = |s: &'static str, w: &mut Window, cx: &mut App| {
                w.dispatch_keystroke(Keystroke::parse(s).unwrap(), cx)
            };
            let width = w.viewport_size().width;
            match step {
                0 => {
                    entity.update(cx, |v, cx| v.command(Cmd::Layout(ViewMode::Unified), cx));
                }
                1 => {
                    drop_file(w, cx, point(width - px(75.), px(212.)), &b);
                }
                2 => {
                    if v.request.paths[1] != b || !v.request.paths[0].as_os_str().is_empty() {
                        return Err("unified right drop did not fill just the right file".into());
                    }
                    drop_file(w, cx, point(px(65.), px(212.)), &a);
                }
                3 => {
                    if v.model.is_none() || v.request.paths != [a.clone(), b.clone()] {
                        return Err("drop on empty left pane failed".into());
                    }
                    entity.update(cx, |v, cx| v.command(Cmd::Layout(ViewMode::SideBySide), cx));
                }
                4 => drop_file(w, cx, point(width - px(90.), source.top() + px(20.)), &c),
                5 => {
                    if v.request.paths != [a.clone(), c.clone()] {
                        return Err("split right drop replaced the wrong file".into());
                    }
                    let left =
                        super::panes::sizes().diff_widths(f32::from(width) - super::grid::RAIL)[0];
                    click(w, cx, point(px(left - 29.), source.top() - px(31.)));
                }
                6 => {
                    let Some(DiffDialog::Path(editor)) = &v.dialog else {
                        return Err("header edit button did not open the path editor".into());
                    };
                    let field = editor.field.read(cx);
                    if !field.focus.is_focused(w) || Path::new(&field.text) != a {
                        return Err("path editor lost initial path or focus".into());
                    }
                    key("z", w, cx);
                }
                7 => {
                    key("enter", w, cx);
                }
                8 => {
                    let Some(DiffDialog::Path(editor)) = &v.dialog else {
                        return Err("invalid path replaced an open file".into());
                    };
                    if editor.field.read(cx).text != "z" || v.request.paths[0] != a {
                        return Err("invalid edit lost the current comparison".into());
                    }
                    let field = editor.field.clone();
                    field.update(cx, |f, cx| {
                        f.select_all(w, cx);
                        f.replace_text_in_range(None, &format!("\"{}\"", b.display()), w, cx);
                    });
                }
                9 => {
                    key("enter", w, cx);
                }
                10 => {
                    if v.model.is_none()
                        || v.request.paths != [b.clone(), c.clone()]
                        || !v.focus.is_focused(w)
                    {
                        return Err("manual path did not replace just the left file".into());
                    }
                    entity.update(cx, |v, cx| v.command(Cmd::Transfer(0, 0), cx));
                }
                11 => drop_file(w, cx, point(px(75.), source.top() + px(28.)), &a),
                12 => {
                    if !v.dirty(1)
                        || !matches!(v.dialog, Some(DiffDialog::Leave(Leave::Open(_, Some(0)))))
                    {
                        return Err("file drop bypassed unsaved file confirmation".into());
                    }
                    key("escape", w, cx);
                }
                13 => {
                    if !v.dirty(1) || v.request.paths[0] != b {
                        return Err("cancelled drop lost changes".into());
                    }
                    key("ctrl-z", w, cx);
                }
                14 => {
                    // Start with an undecodable file to exercise the header
                    // even when there is no comparison grid.
                    std::fs::write(&a, b"price \x80").map_err(|e| e.to_string())?;
                    entity.update(cx, |v, cx| {
                        v.open_files(vec![a.clone(), b.clone()], None, cx)
                    });
                }
                15 | 17 => {
                    if step == 15 && (v.model.is_some() || !v.message.contains("UTF-8")) {
                        return Err("invalid UTF-8 did not offer recovery".into());
                    }
                    if step == 17
                        && v.model
                            .as_ref()
                            .is_none_or(|m| m.docs[0].as_str() != "price €")
                    {
                        return Err(format!(
                            "Windows-1252 selection did not reopen left input: {}",
                            v.message
                        ));
                    }
                    let left =
                        super::panes::sizes().diff_widths(f32::from(width) - super::grid::RAIL)[0];
                    let y = super::commands::HEIGHT
                        + super::controls::TOOLBAR_HEIGHT
                        + super::controls::SOURCE_HEIGHT / 2.;
                    click(w, cx, point(px(left - 132.), px(y)));
                }
                16 | 18 => {
                    let Some(DiffDialog::Encoding(picker)) = &v.dialog else {
                        return Err("header encoding button did not open its selector".into());
                    };
                    if picker.side != 0 || picker.output {
                        return Err("unexpected encoding target".into());
                    }
                    let name = if step == 16 {
                        "Windows-1252"
                    } else {
                        super::tr("controls-save-with-encoding")
                    };
                    click(w, cx, super::codec_picker::option_point(name)?);
                }
                19 => {
                    if !matches!(&v.dialog,Some(DiffDialog::Encoding(p)) if p.output) {
                        return Err("encoding picker did not switch to output".into());
                    }
                    click(w, cx, super::codec_picker::option_point("UTF-8 BOM")?);
                }
                20 => {
                    if !v.dirty(0)
                        || v.model.as_ref().is_none_or(|m| {
                            m.docs[0].encoding() != crabwise_core::Encoding::Utf8Bom
                        })
                    {
                        return Err("conversion failed to stage a UTF-8 BOM".into());
                    }
                    entity.update(cx, |v, cx| v.choose_encoding(0, cx));
                }
                21 => click(
                    w,
                    cx,
                    super::codec_picker::option_point(super::tr("controls-automatic"))?,
                ),
                22 => {
                    if !matches!(v.dialog, Some(DiffDialog::Leave(Leave::Reopen(0, None)))) {
                        return Err("reopen did not protect the converted text".into());
                    }
                    key("escape", w, cx);
                }
                23 => {
                    if !v.dirty(0) {
                        return Err("cancel discarded the conversion".into());
                    }
                    key("ctrl-z", w, cx);
                }
                24 => {
                    if v.dialog.is_some()
                        || v.dirty(0)
                        || v.model
                            .as_ref()
                            .is_none_or(|m| m.docs[0].as_str() != "price €")
                    {
                        return Err("undo failed to restore the initial encoding".into());
                    }
                    return Ok(true);
                }
                _ => unreachable!(),
            }
            step += 1;
            Ok(false)
        };
        let done = window
            .update(cx, |_, w, cx| advance(w, cx))
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("file step {step}: {e}"))?;
        if done {
            return Ok(());
        }
    }
    Err(format!("file test deadline at step {step}"))
}

async fn exercise_transfers(handle: WindowHandle<Workspace>, cx: &mut AsyncApp) -> Outcome {
    let entity = handle
        .update(cx, |owner, _, _| owner.diff())
        .map_err(|e| e.to_string())?;
    let window = AnyWindowHandle::from(handle);
    let check = |ok: bool, message: &str| ok.then_some(()).ok_or_else(|| message.to_owned());
    let start = Instant::now();
    let mut step = 0;
    let mut original = None;
    let mut left_transfer = None;
    let mut revision = 0;
    let mut paired_row = 0;
    let mut unified_len = 0;
    while start.elapsed() < Duration::from_secs(30) {
        cx.background_executor()
            .timer(Duration::from_millis(55))
            .await;
        let done = window
            .update(cx, |_, w, cx| -> Result<bool, String> {
                let view = entity.read(cx);
                if view.jobs.busy() {
                    return Ok(false);
                }
                let model = view.model.as_ref().ok_or_else(|| view.message.clone())?;
                let bytes = view
                    .changes
                    .as_ref()
                    .ok_or("missing working documents")?
                    .bytes();
                let key = match step {
                    0 => {
                        check(
                            view.request.paths == crate::orders::pair().paths
                                && model.groups.len() >= 2,
                            "test input lacks transfer groups",
                        )?;
                        original = Some(bytes);
                        Some("alt-left")
                    }
                    1 => {
                        check(
                            view.dirty(0)
                                && !view.dirty(1)
                                && bytes[0] != original.as_ref().unwrap()[0],
                            "right-to-left transfer failed",
                        )?;
                        left_transfer = Some(bytes);
                        Some("ctrl-z")
                    }
                    2 => {
                        check(
                            !view.dirty(0)
                                && !view.dirty(1)
                                && &bytes == original.as_ref().unwrap(),
                            "transfer undo failed",
                        )?;
                        Some("ctrl-y")
                    }
                    3 => {
                        check(
                            view.dirty(0) && &bytes == left_transfer.as_ref().unwrap(),
                            "transfer redo failed",
                        )?;
                        check(
                            !entity.update(cx, |v, cx| v.can_close(cx)),
                            "close allowed with unsaved transfer",
                        )?;
                        None
                    }
                    4 => {
                        check(
                            matches!(view.dialog, Some(DiffDialog::Leave(Leave::Close))),
                            "missing close confirmation",
                        )?;
                        Some("escape")
                    }
                    5 => {
                        check(
                            view.dialog.is_none() && view.dirty(0),
                            "close cancellation discarded changes",
                        )?;
                        Some("alt-right")
                    }
                    6 => {
                        check(
                            view.dirty(0)
                                && view.dirty(1)
                                && bytes[1] != original.as_ref().unwrap()[1],
                            "left-to-right transfer failed",
                        )?;
                        Some("ctrl-shift-m")
                    }
                    7 => {
                        check(
                            matches!(view.dialog, Some(DiffDialog::Leave(Leave::Merge)))
                                && view.owner.upgrade().is_some_and(|o| {
                                    matches!(o.read(cx).screen, super::Screen::Diff(_))
                                }),
                            "merge opened with unsaved transfers",
                        )?;
                        Some("escape")
                    }
                    8 => Some("ctrl-r"),
                    9 => {
                        check(
                            matches!(view.dialog, Some(DiffDialog::Leave(Leave::Reload))),
                            "reload discarded unsaved transfers",
                        )?;
                        Some("escape")
                    }
                    10 => {
                        entity.update(cx, |v, cx| {
                            v.open(vec![crate::orders::pair().paths[1].clone()], Some(0), cx)
                        });
                        None
                    }
                    11 => {
                        check(
                            matches!(view.dialog, Some(DiffDialog::Leave(Leave::Open(..)))),
                            "file replacement discarded unsaved transfers",
                        )?;
                        Some("escape")
                    }
                    12 | 13 => Some("ctrl-z"),
                    14 => {
                        check(
                            !view.dirty(0)
                                && !view.dirty(1)
                                && &bytes == original.as_ref().unwrap(),
                            "undo did not restore both files",
                        )?;
                        let row = model
                            .groups
                            .iter()
                            .position(|g| g.len() > 1)
                            .map(|i| model.starts[i])
                            .ok_or("test input lacks multiline change")?;
                        check(
                            entity.update(cx, |v, cx| v.can_close(cx)),
                            "clean diff close blocked",
                        )?;
                        entity.update(cx, |v, cx| {
                            v.select(row, ScrollStrategy::Center);
                            cx.notify();
                        });
                        Some("alt-shift-left")
                    }
                    15 => {
                        check(
                            view.dirty(0) && !view.dirty(1),
                            "line shortcut did not transfer",
                        )?;
                        let text = std::str::from_utf8(&bytes[0]).map_err(|e| e.to_string())?;
                        check(
                            text.contains("0.22") && text.contains("FREE_SHIPPING = 80"),
                            "line shortcut changed the entire group",
                        )?;
                        check(
                            model
                                .row(view.active)
                                .line(1)
                                .is_some_and(|i| model.text(1, i).starts_with("TAX_RATE"))
                                && model.group(view.active).is_none(),
                            "detail selection moved to another change",
                        )?;
                        Some("ctrl-shift-t")
                    }
                    16 => {
                        check(
                            palette().ink > palette().paper && view.dirty(0),
                            "dark theme or changed file missing",
                        )?;
                        Some("ctrl-,")
                    }
                    17 => {
                        check(
                            view.commands.child == Some(crate::commands::Branch::Appearance)
                                && view.menu.is_none(),
                            "missing appearance menu",
                        )?;
                        Some("escape")
                    }
                    18 => Some("ctrl-z"),
                    19 => {
                        check(
                            !view.dirty(0) && &bytes == original.as_ref().unwrap(),
                            "line undo failed after a theme change",
                        )?;
                        revision = view.revision;
                        let group = model
                            .groups
                            .iter()
                            .position(|g| g.len() > 1)
                            .ok_or("no multiline group")?;
                        paired_row = model.starts[group];
                        entity.update(cx, |v, cx| {
                            v.side = 1;
                            v.select(paired_row, ScrollStrategy::Center);
                            v.selection = Selection::line(v.model.as_ref().unwrap(), paired_row, 1);
                            cx.notify();
                        });
                        Some("ctrl-u")
                    }
                    20 => {
                        let unified = model.view(ViewMode::Unified);
                        check(
                            settings::mode() == ViewMode::Unified
                                && view.revision == revision
                                && view.active == paired_row
                                && view.side == 1
                                && view
                                    .selection
                                    .is_some_and(|s| s.copy_in(unified).contains("0.22")),
                            "unified toggle lost the selected right line or recomputed the diff",
                        )?;
                        Some("up")
                    }
                    21 => {
                        check(
                            view.side == 0 && view.active == paired_row + 1,
                            "up from additions should reach the last removal",
                        )?;
                        Some("tab")
                    }
                    22 => {
                        check(
                            view.side == 1 && view.active == paired_row + 1,
                            "tab failed to select the corresponding addition",
                        )?;
                        Some("shift-f7")
                    }
                    23 => {
                        check(
                            view.active == model.starts[0] && view.side == 0,
                            "unified previous change selected the wrong source",
                        )?;
                        Some("f7")
                    }
                    24 => {
                        check(
                            view.active == paired_row
                                && view.side == 0
                                && view.revision == revision,
                            "unified next change did not land on the first removal",
                        )?;
                        view.scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(gpui::point(px(0.), px(-67.)));
                        Some("alt-shift-left")
                    }
                    25 => {
                        check(
                            view.dirty(0)
                                && !view.dirty(1)
                                && settings::mode() == ViewMode::Unified
                                && std::str::from_utf8(&bytes[0]).is_ok_and(|s| {
                                    s.contains("0.22") && s.contains("FREE_SHIPPING = 80")
                                }),
                            "unified line transfer did not preserve the neighbouring line",
                        )?;
                        check(
                            view.scroll.0.borrow().base_handle.offset().y == px(-67.),
                            "unified single-line transfer changed vertical scroll",
                        )?;
                        revision = view.revision;
                        Some("ctrl-u")
                    }
                    26 => {
                        check(
                            settings::mode() == ViewMode::Connected
                                && view.connected.layout.count() > 0
                                && view.revision == revision
                                && view.dirty(0)
                                && view.can_undo(),
                            "layout change lost edit history",
                        )?;
                        check(
                            w.dispatch_keystroke(Keystroke::parse("ctrl-u").unwrap(), cx),
                            "Connected did not cycle back to side by side",
                        )?;
                        Some("ctrl-z")
                    }
                    27 => {
                        check(
                            !view.dirty(0) && &bytes == original.as_ref().unwrap(),
                            "undo across layouts failed",
                        )?;
                        Some("ctrl-=")
                    }
                    28 => {
                        check(settings::font_size() == 16., "zoom failed")?;
                        Some("ctrl-0")
                    }
                    29 => {
                        check(settings::font_size() == 15., "zoom reset failed")?;
                        Some("ctrl-u")
                    }
                    30 => {
                        if view.scroll.0.borrow().deferred_scroll_to_item.is_some() {
                            return Ok(false);
                        }
                        let group = model.group(paired_row).ok_or("missing replacement group")?;
                        unified_len = model.view(ViewMode::Unified).len;
                        view.scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(gpui::point(px(0.), px(-67.)));
                        entity.update(cx, |v, cx| v.command(Cmd::Transfer(group, 0), cx));
                        None
                    }
                    31 => {
                        check(
                            model.view(ViewMode::Unified).len + 2 == unified_len
                                && view.active == paired_row
                                && view.side == 1
                                && view.scroll.0.borrow().base_handle.offset().y == px(-67.),
                            "collapsing a two-line replacement moved the preceding context",
                        )?;
                        Some("ctrl-z")
                    }
                    32 => {
                        entity.update(cx, |v, cx| v.command(Cmd::Layout(ViewMode::SideBySide), cx));
                        None
                    }
                    33 => {
                        check(
                            !view.dirty(1) && &bytes == original.as_ref().unwrap(),
                            "group undo failed after unified transfer",
                        )?;
                        let first = model.starts[0];
                        entity.update(cx, |v, _| v.select(first, ScrollStrategy::Top));
                        Some("ctrl-m")
                    }
                    34 => {
                        check(
                            view.request.changes_only && view.active == model.starts[0],
                            "folding switched the active group",
                        )?;
                        Some("down")
                    }
                    35 => {
                        check(
                            view.active == model.starts[1] && view.side == 0,
                            "down did not skip the first divider",
                        )?;
                        Some("ctrl-u")
                    }
                    36 => {
                        check(
                            view.active == model.starts[1] && settings::mode() == ViewMode::Unified,
                            "view switch lost the folded change",
                        )?;
                        Some("up")
                    }
                    37 => {
                        check(
                            view.active == model.starts[0],
                            "up did not skip the divider",
                        )?;
                        Some("f7")
                    }
                    38 => {
                        check(
                            view.active == model.starts[1],
                            "F7 counted a divider as a group",
                        )?;
                        Some("ctrl-m")
                    }
                    39 => {
                        check(
                            !view.request.changes_only && view.active == paired_row,
                            "unfolding lost the selected change",
                        )?;
                        Some("ctrl-u")
                    }
                    40 => {
                        check(
                            settings::mode() == ViewMode::Connected,
                            "expected Connected after Unified",
                        )?;
                        Some("ctrl-f")
                    }
                    41 => {
                        check(
                            view.find.focused(w, cx) && view.find.side == view.side,
                            "find did not focus the active file",
                        )?;
                        Some("t")
                    }
                    42 => Some("a"),
                    43 => Some("x"),
                    44 => {
                        let (query, current, count) = view.find.status();
                        check(
                            query == "tax"
                                && current == 0
                                && count >= 2
                                && view.active == paired_row,
                            &format!(
                                "connected search: {query:?} {current}/{count} at {}",
                                view.active
                            ),
                        )?;
                        Some("enter")
                    }
                    45 => {
                        check(view.find.status().1 == 1, "Enter did not find next")?;
                        Some("shift-f3")
                    }
                    46 => {
                        check(
                            view.find.status().1 == 0 && view.active == paired_row,
                            "Shift+F3 did not return to first match",
                        )?;
                        Some("escape")
                    }
                    47..=49 => {
                        check(
                            !view.find.open
                                && view.focus.is_focused(w)
                                && original.as_ref() == Some(&bytes),
                            "find changed documents or lost focus",
                        )?;
                        let m = model.view(settings::mode());
                        if step > 47 {
                            let expected_x = if step == 48 { 180 } else { 222 };
                            check(
                                matches!(view.menu,Some(Menu::Line(x,_)) if x==expected_x)
                                    && view.active == paired_row,
                                "second right click did not move the menu on the same row",
                            )?;
                        }
                        let slot = m.list_index(m.index(paired_row + usize::from(step == 49), 0));
                        let base = view.scroll.0.borrow().base_handle.clone();
                        let row_y = view
                            .connected
                            .screen_y(&view.scroll, 0, view.flow.first(slot));
                        let y = base.bounds().top() + px((row_y as f32 + 0.5) * view.row_height());
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                button: MouseButton::Right,
                                position: point(px([180., 222., 250.][step - 47]), y),
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        None
                    }
                    50 => {
                        check(
                            matches!(view.menu, Some(Menu::Line(250, _)))
                                && view.active == paired_row + 1,
                            "right click did not target the clicked line",
                        )?;
                        let Some(Menu::Line(x, y)) = view.menu else {
                            unreachable!()
                        };
                        let position = point(
                            px(x as f32 + 22.),
                            px((y as f32).min(f32::from(w.viewport_size().height) - 128.) + 55.),
                        );
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                button: MouseButton::Left,
                                position,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        w.dispatch_event(
                            PlatformInput::MouseUp(MouseUpEvent {
                                button: MouseButton::Left,
                                position,
                                click_count: 1,
                                ..Default::default()
                            }),
                            cx,
                        );
                        None
                    }
                    51 => {
                        check(
                            view.menu.is_none()
                                && view.dirty(1)
                                && !view.dirty(0)
                                && model.group(paired_row + 1).is_none()
                                && model.group(paired_row).is_some(),
                            "context action did not transfer just one line",
                        )?;
                        Some("ctrl-z")
                    }
                    52 => {
                        check(
                            original.as_ref() == Some(&bytes),
                            "context action did not undo",
                        )?;
                        let first = model.starts[0];
                        entity.update(cx, |v, cx| {
                            v.activate(first, 0);
                            v.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                            cx.notify();
                        });
                        None
                    }
                    53..=55 => {
                        let group = model.group(paired_row).ok_or("missing paired change")?;
                        let slot = model.view(ViewMode::Connected).list_index(paired_row);
                        let start = [0, 1].map(|s| {
                            view.connected
                                .screen_y(&view.scroll, s, view.flow.first(slot))
                        });
                        let y = (start[0] + start[1] + model.groups[group].len() as f64) / 2.;
                        let bounds = view.scroll.0.borrow().base_handle.bounds();
                        let center = point(
                            bounds.center().x,
                            bounds.top() + px(y as f32 * view.row_height()),
                        );
                        if step == 53 {
                            w.dispatch_event(
                                PlatformInput::MouseMove(MouseMoveEvent {
                                    position: center,
                                    ..Default::default()
                                }),
                                cx,
                            );
                        } else if step == 54 {
                            // The two buttons leave a small clickable gap in the middle.
                            click(w, cx, center);
                        } else {
                            check(
                                view.active == paired_row,
                                "clicking a ribbon did not select its change",
                            )?;
                            click(w, cx, center + point(px(13.), px(0.)));
                        }
                        None
                    }
                    56 => {
                        check(
                            view.dirty(1)
                                && !view.dirty(0)
                                && model.group(paired_row).is_none()
                                && model.group(paired_row + 1).is_none(),
                            "Connected arrow did not copy the full change",
                        )?;
                        Some("ctrl-z")
                    }
                    57 => {
                        check(
                            original.as_ref() == Some(&bytes),
                            "Connected transfer did not undo",
                        )?;
                        Some("ctrl-m")
                    }
                    58 => {
                        check(
                            view.request.changes_only
                                && view.connected.layout.count() > model.starts.len(),
                            "Connected lost its folded changes",
                        )?;
                        Some("home")
                    }
                    59 => {
                        check(
                            view.active == model.starts[0],
                            "Connected Home missed the first change",
                        )?;
                        Some("f7")
                    }
                    60 => {
                        check(
                            view.active == model.starts[1],
                            "Connected F7 missed the next change",
                        )?;
                        Some("end")
                    }
                    61 => {
                        check(
                            view.active + 1 == model.shown.len(),
                            "Connected End missed the final line",
                        )?;
                        Some("ctrl-m")
                    }
                    62 => {
                        check(
                            !view.request.changes_only && original.as_ref() == Some(&bytes),
                            "Connected filtering changed the source",
                        )?;
                        entity.update(cx, |v, cx| v.command(Cmd::Layout(ViewMode::SideBySide), cx));
                        return Ok(true);
                    }
                    _ => unreachable!(),
                };
                if let Some(key) = key {
                    check(
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx),
                        &format!("unhandled key {key}"),
                    )?;
                }
                step += 1;
                Ok(false)
            })
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("transfer step {step}: {e}"))?;
        if done {
            return Ok(());
        }
    }
    Err(format!("transfer window deadline at step {step}"))
}
