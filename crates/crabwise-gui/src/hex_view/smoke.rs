//! Test the native keyboard route and completion of asynchronous hex sessions.
use super::*;
use std::{fs, path::Path};

fn key(handle: WindowHandle<Workspace>, cx: &mut AsyncApp, k: &'static str) -> Result<(), String> {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
        })
        .map_err(|e| e.to_string())
}

async fn ready(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
) -> Result<Entity<HexView>, String> {
    for _ in 0..80 {
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
        if let Some(view) = handle
            .update(cx, |owner, _, cx| {
                if let Screen::Hex(view) = &owner.screen
                    && view.read(cx).model.is_some()
                {
                    Some(view.clone())
                } else {
                    None
                }
            })
            .map_err(|e| e.to_string())?
        {
            return Ok(view);
        }
    }
    Err("hex window did not settle".into())
}

pub(crate) async fn from_folder(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let view = ready(handle, cx).await?;
    if !view.read_with(cx, |v, _| v.panel.from_folders && v.selected().is_some()) {
        return Err("folder pair has no hex selection".into());
    }
    key(handle, cx, "alt-up")
}

pub(crate) async fn exercise(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
    output: &Path,
) -> Result<(), String> {
    let paths = ["hex-a.bin", "hex-b.bin"].map(|s| output.with_file_name(s));
    let a = (0..68000).map(|i| i as u8).collect::<Vec<_>>();
    let mut b = a.clone();
    b[65536] = 0x42;
    b.insert(42, 0);
    for (path, data) in paths.iter().zip([&a, &b]) {
        fs::write(path, data).map_err(|e| e.to_string())?;
    }
    handle
        .update(cx, |owner, _, cx| {
            owner.show(Start::Hex(paths.clone(), Alignment::Auto), cx)
        })
        .map_err(|e| e.to_string())?;
    let view = ready(handle, cx).await?;
    commands::smoke::audit_inspector(handle.into(), &view, cx).await?;
    if !view.read_with(cx, |v, _| v.selected() == Some((1, 42))) {
        return Err("hex viewer did not select inserted byte".into());
    }
    let scroll = view.read_with(cx, |v, _| v.panel.scroll.clone());
    crate::window_test::exercise_bar(handle.into(), &scroll, cx)
        .await
        .map_err(|e| format!("hex: {e}"))?;
    if !view.read_with(cx, |v, _| {
        v.selected() == Some((1, 42)) && v.panel.autoscroll.is_none()
    }) {
        return Err("scrolling changed the selected byte or stayed active".into());
    }
    key(handle, cx, "f7")?;
    cx.background_executor()
        .timer(Duration::from_millis(120))
        .await;
    if !view.read_with(cx, |v, _| {
        v.selected() == Some((1, 65537))
            && v.panel.scroll.0.borrow().base_handle.offset().y < px(-100.)
    }) {
        return Err("next hex change not visible".into());
    }
    key(handle, cx, "ctrl-g")?;
    cx.background_executor()
        .timer(Duration::from_millis(70))
        .await;
    view.update(cx, |v, cx| {
        v.address.update(cx, |f, _| f.text = "0000002F".into())
    });
    key(handle, cx, "enter")?;
    if !view.read_with(cx, |v, _| {
        v.jumping.is_none() && v.selected() == Some((1, 47))
    }) {
        return Err("hex address not accepted".into());
    }
    view.update(cx, |v, cx| v.toggle(cx));
    let view = ready(handle, cx).await?;
    if !view.read_with(cx, |v, _| {
        v.selected() == Some((1, 47)) && v.model.as_ref().unwrap().column == 47
    }) {
        return Err("switching alignment lost address".into());
    }
    for (path, data) in paths.iter().zip([&a, &b]) {
        if fs::read(path).map_err(|e| e.to_string())? != *data {
            return Err("hex view changed its input".into());
        }
    }
    handle
        .update(cx, |owner, _, cx| owner.show(Start::Home, cx))
        .map_err(|e| e.to_string())
}
