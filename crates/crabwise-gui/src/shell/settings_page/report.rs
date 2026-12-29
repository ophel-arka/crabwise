//! Explicit local export. Never serialize a request, raw preferences, errors or file metadata.
use super::*;
use crate::inspect::Inspect;
use serde_json::{Value, json};
use std::io::{self, Write};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Idle,
    Saving,
    Saved,
    Exists,
    Failed,
}

fn snapshot(screen: &Screen, scale: f32, cx: &App) -> Value {
    let (kind, algorithm, busy, git_merge) = match screen {
        Screen::Home => ("home", None, false, false),
        Screen::Hex(v) => ("hex", None, v.read(cx).busy(), false),
        Screen::Table(v) => ("table", None, v.read(cx).busy(), false),
        Screen::Folders(v) => ("folders", None, v.read(cx).busy(), false),
        Screen::Diff(v) => {
            let v = v.read(cx);
            (
                "diff",
                Some(v.request.alignment.algorithm),
                v.jobs.busy(),
                false,
            )
        }
        Screen::Merge(v) => {
            let (algorithm, busy, git) = v.read(cx).diagnostic_state();
            ("merge", Some(algorithm), busy, git)
        }
    };
    let prefs = settings::CURRENT.get();
    json!({
        "schema_version": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "target": env!("CRABWISE_TARGET"),
        "scale_percent": (scale * 100.).round() as u32,
        "language": prefs.language,
        "dark": prefs.dark,
        "font_px": prefs.font_size,
        "word_wrap": prefs.word_wrap,
        "diff_view": match prefs.view {
            ViewMode::Unified => "unified",
            ViewMode::Connected => "connected",
            ViewMode::SideBySide => "side_by_side",
        },
        "merge_connected": prefs.merge_connected,
        "result_connected": prefs.result_connected,
        "link_result_scroll": prefs.link_result_scroll,
        "session": kind,
        "algorithm": algorithm,
        "busy": busy,
        "git_mergetool": git_merge,
    })
}

fn save(path: PathBuf, data: Value) -> io::Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().unwrap_or(std::path::Path::new(".")))?;
    writeln!(temp, "{data:#}")?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

impl Workspace {
    pub(super) fn save_report(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(page) = &mut self.settings_page else {
            return;
        };
        if page.report == Status::Saving {
            return;
        }
        let data = snapshot(&self.screen, w.scale_factor(), cx);
        let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let prompt = cx.prompt_for_new_path(&home, Some("crabwise-diagnostics.json"));
        page.report = Status::Saving;
        let focus = page.focus.clone();
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let status = match prompt.await {
                Ok(Ok(Some(path))) => {
                    match cx.background_spawn(async move { save(path, data) }).await {
                        Ok(()) => Status::Saved,
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Status::Exists,
                        Err(_) => Status::Failed,
                    }
                }
                Ok(Err(_)) => Status::Failed,
                _ => Status::Idle,
            };
            let _ = entity.update(cx, |v, cx| {
                if let Some(page) = &mut v.settings_page
                    && page.focus == focus
                {
                    page.report = status;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

pub(super) fn controls(page: &Page, cx: &mut Context<Workspace>) -> Div {
    let p = palette();
    let message = match page.report {
        Status::Idle => None,
        Status::Saving => Some(tr("settings-report-busy")),
        Status::Saved => Some(tr("settings-report-saved")),
        Status::Exists => Some(tr("settings-report-exists")),
        Status::Failed => Some(tr("settings-report-failed")),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .border_t_1()
        .border_color(rgb(p.border))
        .pt(px(12.))
        .child(
            div()
                .text_color(rgb(p.muted))
                .child(tr("settings-report-hint")),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    panel_button("save-report", tr("settings-report"), Some(Icon::Save))
                        .map(page.highlight(page.report_index()))
                        .on_click(cx.listener(|v, _, w, cx| v.save_report(w, cx))),
                )
                .children(message.map(|s| div().flex_1().text_color(rgb(p.muted)).child(s))),
        )
}

// Exercise the actual session data while the native test has paths,
// a working document and potentially unsaved edits in memory.
#[cfg(test)]
impl Workspace {
    pub(crate) fn check_report(&self, cx: &App) -> bool {
        let data = snapshot(&self.screen, 1.25, cx);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("diagnostics №1.json");
        save(file.clone(), data.clone()).unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let Some(fields) = saved.as_object() else {
            return false;
        };
        saved == data
            && fields.len() == 16
            && fields.iter().all(|(key, value)| match key.as_str() {
                "schema_version" => value == 1,
                "version" => value == env!("CARGO_PKG_VERSION"),
                "target" => value == env!("CRABWISE_TARGET"),
                "language" => value == settings::CURRENT.get().language,
                "scale_percent" => value == 125,
                "font_px" => value.is_u64(),
                "session" => matches!(
                    value.as_str(),
                    Some("home" | "diff" | "merge" | "hex" | "table" | "folders")
                ),
                "algorithm" => {
                    value.is_null()
                        || matches!(
                            value.as_str(),
                            Some("standard" | "myers" | "position" | "patience")
                        )
                }
                "diff_view" => matches!(
                    value.as_str(),
                    Some("unified" | "connected" | "side_by_side")
                ),
                "dark" | "word_wrap" | "merge_connected" | "result_connected"
                | "link_result_scroll" | "busy" | "git_mergetool" => value.is_boolean(),
                _ => false,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Value, io, json, save};

    #[test]
    fn report_publication_never_replaces_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.json");
        let info = json!({"session": "diff"});
        save(file.clone(), info.clone()).unwrap();
        assert_eq!(
            save(file.clone(), Value::Null).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(file).unwrap()).unwrap(),
            info
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
