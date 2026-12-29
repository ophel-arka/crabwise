//! Test the native keyboard and mouse routes, including asynchronous reloads.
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
) -> Result<Entity<TableView>, String> {
    for _ in 0..80 {
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
        if let Some(view) = handle
            .update(cx, |owner, _, cx| {
                if let Screen::Table(view) = &owner.screen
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
    Err("table window did not settle".into())
}

pub(crate) async fn exercise(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
    output: &Path,
) -> Result<(), String> {
    let paths = ["table-a.csv", "table-b.csv"].map(|s| output.with_file_name(s));
    for (s, path) in paths.iter().enumerate() {
        let mut data = "id,text,value\n".to_string();
        for i in 0..2500 {
            let id = if i == 50 && s == 1 { 49 } else { i };
            data.push_str(&format!(
                "{id},\"a,b\",{}\n",
                i + if i == 20 { s } else { 0 }
            ));
        }
        fs::write(path, data).map_err(|e| e.to_string())?;
    }
    handle
        .update(cx, |v, _, cx| {
            v.show(Start::Table(paths, Config::default()), cx)
        })
        .map_err(|e| e.to_string())?;
    let v = ready(handle, cx).await?;
    commands::smoke::audit_inspector(handle.into(), &v, cx).await?;
    if v.read_with(cx, |v, _| v.model.as_ref().unwrap().selected()) != Some(20) {
        return Err("table first change".into());
    }
    let scroll = v.read_with(cx, |v, _| v.panel.scroll.clone());
    crate::window_test::exercise_bar(handle.into(), &scroll, cx)
        .await
        .map_err(|e| format!("table: {e}"))?;
    key(handle, cx, "f7")?;
    key(handle, cx, "home")?;
    key(handle, cx, "ctrl-k")?;
    let v = ready(handle, cx).await?;
    if v.read_with(cx, |v, _| v.model.as_ref().unwrap().data.ambiguous_rows) != 3 {
        return Err("table duplicate keys".into());
    }
    // Click the first heading on either side. Both control the same logical key.
    for (right, expected) in [(false, 0), (true, 3)] {
        key(handle, cx, "home")?;
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| {
                let x = if right {
                    f32::from(w.viewport_size().width) / 2.
                } else {
                    0.
                };
                let top = v
                    .read(cx)
                    .panel
                    .scroll
                    .0
                    .borrow()
                    .base_handle
                    .bounds()
                    .top();
                let y = f32::from(top) - settings::row_height() / 2.;
                crate::window_test::click(w, cx, point(px(x + 122.), px(y)));
            })
            .map_err(|e| e.to_string())?;
        let changed = ready(handle, cx).await?;
        if changed.read_with(cx, |v, _| v.model.as_ref().unwrap().data.ambiguous_rows) != expected {
            return Err(format!("table key header click failed on right={right}"));
        }
    }
    key(handle, cx, "ctrl-m")?;
    commands::smoke::pick(
        handle.into(),
        &v,
        commands::Group::Task,
        &[tr("table-rows"), tr("controls-position")],
        cx,
    )
    .await?;
    let v = ready(handle, cx).await?;
    if !v.read_with(cx, |v, _| {
        v.model
            .as_ref()
            .is_some_and(|m| m.count() == 2 && m.data.alignment == Rows::Position)
    }) {
        return Err("table position/filter".into());
    }
    for (filtered, expected) in [(true, false), (false, true), (true, false)] {
        v.update(cx, |v, cx| {
            if v.filtered != filtered {
                v.filter(cx);
            }
        });
        check_rail(handle, &v, cx, expected).await?;
    }

    // Resize the same unfiltered comparison across the last visible row.
    for path in ["table-s.csv", "table-t.csv"] {
        let data = (0..15)
            .map(|id| format!("{id},{path}\n"))
            .collect::<String>();
        fs::write(output.with_file_name(path), data).map_err(|e| e.to_string())?;
    }
    v.update(cx, |v, cx| {
        v.filtered = false;
        v.set_paths(
            &["table-s.csv", "table-t.csv"].map(|p| output.with_file_name(p)),
            0,
            cx,
        );
    });
    let v = ready(handle, cx).await?;
    for (height, expected) in [(820., false), (440., true), (820., false)] {
        handle
            .update(cx, |_, w, _| w.resize(size(px(860.), px(height))))
            .map_err(|e| e.to_string())?;
        check_rail(handle, &v, cx, expected).await?;
    }
    key(handle, cx, "alt-up")
}

async fn check_rail(
    handle: WindowHandle<Workspace>,
    v: &Entity<TableView>,
    cx: &mut AsyncApp,
    expected: bool,
) -> Result<(), String> {
    for _ in 0..15 {
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
        let valid = handle
            .update(cx, |_, w, cx| {
                let list = &v.read(cx).panel.scroll;
                let gap = w.viewport_size().width - list.0.borrow().base_handle.bounds().size.width;
                list.is_scrollable() == expected
                    && (gap - px(if expected { grid::RAIL } else { 0. })).abs() < px(1.)
            })
            .map_err(|e| e.to_string())?;
        if valid {
            return Ok(());
        }
    }
    Err(format!(
        "table scrollbar visibility did not settle to {expected}"
    ))
}
