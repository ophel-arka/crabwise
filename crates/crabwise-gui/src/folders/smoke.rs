//! Drive the real workspace without sending operating system input.
use super::*;
use std::fs;
use std::path::Path;

async fn ready(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
) -> Result<Entity<FolderView>, String> {
    for _ in 0..100 {
        cx.background_executor()
            .timer(Duration::from_millis(55))
            .await;
        if let Some(view) = handle
            .update(cx, |v, _, cx| {
                if let Screen::Folders(view) = &v.screen
                    && !view.read(cx).jobs.busy()
                {
                    return Some(view.clone());
                }
                None
            })
            .map_err(|e| e.to_string())?
        {
            return Ok(view);
        }
    }
    Err("folder view did not settle".into())
}

pub(crate) async fn exercise(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
    output: &Path,
) -> Result<(), String> {
    let a = output.with_file_name("folders-left");
    let b = output.with_file_name("folders-right");
    for dir in [&a, &b] {
        fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
        fs::write(dir.join("src/file.txt"), b"before\n").map_err(|e| e.to_string())?;
    }
    fs::write(b.join("src/file.txt"), b"after\n").map_err(|e| e.to_string())?;
    // Keep the pair at the top and make the folder list scrollable.
    for i in 0..100 {
        fs::write(a.join(format!("z-{i:03}.txt")), b"").map_err(|e| e.to_string())?;
    }
    handle
        .update(cx, |v, _, cx| {
            v.show(
                Start::Folders(Box::new(Config::new(a, b.clone())), Filter::All),
                cx,
            )
        })
        .map_err(|e| e.to_string())?;
    let tree = ready(handle, cx).await?;
    commands::smoke::audit_inspector(handle.into(), &tree, cx).await?;
    if !tree.read_with(cx, |v, _| {
        v.tree.report.counts.different == 1 && v.tree.visible.len() == 102
    }) {
        return Err("wrong initial folder result".into());
    }
    let scroll = tree.read_with(cx, |v, _| v.panel.scroll.clone());
    crate::window_test::exercise_bar(handle.into(), &scroll, cx)
        .await
        .map_err(|e| format!("folders: {e}"))?;
    if !tree.read_with(cx, |v, _| {
        v.tree.selected == 0 && !v.tree.has_collapsed() && v.panel.autoscroll.is_none()
    }) {
        return Err("scrolling changed the selected folder or collapsed a branch".into());
    }
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("down").unwrap(), cx)
        })
        .map_err(|e| e.to_string())?;
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx)
        })
        .map_err(|e| e.to_string())?;
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    if !handle.update(cx,|v,_,cx| matches!(&v.screen,Screen::Diff(d) if d.read(cx).from_folders && d.read(cx).model.is_some())).map_err(|e|e.to_string())?{
        return Err("folder pair did not open a diff".into());
    }
    fs::write(b.join("src/file.txt"), b"before\n").map_err(|e| e.to_string())?;
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("alt-up").unwrap(), cx)
        })
        .map_err(|e| e.to_string())?;
    let returned = ready(handle, cx).await?;
    if returned != tree
        || !tree.read_with(cx, |v, _| {
            v.tree.selected == 1
                && v.tree.report.counts.identical == 1
                && v.tree.entry(0).unwrap().descendants.unwrap().identical == 1
        })
    {
        return Err("lost folder selection or stale totals".into());
    }
    fs::write(b.join("src/file.txt"), b"external edit").map_err(|e| e.to_string())?;
    for _ in 0..70 {
        cx.background_executor()
            .timer(Duration::from_millis(90))
            .await;
        if tree.read_with(cx, |v, _| v.tree.report.counts.different == 1) {
            break;
        }
    }
    if !tree.read_with(cx, |v, _| {
        v.tree.report.counts.different == 1 && v.tree.selected == 1
    }) {
        return Err("external edit not reflected in the folder view".into());
    }
    // The byte comparison mode must offer explicit hex inspection even
    // when no decoding was attempted during inventory.
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("ctrl-enter").unwrap(), cx)
        })
        .map_err(|e| e.to_string())?;
    crate::hex_view::smoke::from_folder(handle, cx).await?;
    if ready(handle, cx).await? != tree || !tree.read_with(cx, |v, _| v.tree.selected == 1) {
        return Err("lost folder selection after hex view".into());
    }
    handle
        .update(cx, |v, _, cx| v.show(Start::Home, cx))
        .map_err(|e| e.to_string())?;
    Ok(())
}
