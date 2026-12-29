//! Keep the approved destination and the exact reviewed snapshot together until publication.
use super::*;
use crabwise_gui::review::Snapshot;
use crabwise_io::Destination;

pub(super) struct Save {
    target: Destination,
    snapshot: Snapshot,
    pub(super) path: PathBuf,
    markers: bool,
}

impl MergeView {
    pub(super) fn begin_save(&mut self, save_as: bool, markers: bool, cx: &mut Context<Self>) {
        let Some(m) = &self.review else {
            return;
        };
        if m.unresolved() > 0 && !markers {
            self.dialog = Some(Dialog::Markers(save_as));
            cx.notify();
            return;
        }
        // A marker export must never implicitly overwrite Git's working file.
        let export = save_as || (markers && self.git.is_some());
        if !export && let Some(path) = self.req.output.clone() {
            self.prepare_save(path, markers, cx);
            return;
        }
        let directory = self
            .req
            .output
            .as_deref()
            .unwrap_or(&self.req.base)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let dir = std::path::absolute(directory).unwrap_or_else(|_| directory.into());
        let ext = self
            .req
            .base
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("txt");
        let rx = cx.prompt_for_new_path(
            &dir,
            Some(&format!("{}.{ext}", tr("merge-result-file-name"))),
        );
        self.saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let response = rx.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match response {
                    Ok(Ok(Some(path))) => this.prepare_save(path, markers, cx),
                    Ok(Err(e)) => this.operation_failed(e.to_string(), cx),
                    _ => cx.notify(),
                }
            });
        })
        .detach();
    }

    pub(super) fn prepare_save(&mut self, path: PathBuf, markers: bool, cx: &mut Context<Self>) {
        if markers
            && self
                .git
                .as_ref()
                .is_some_and(|git| git.is_destination(&path))
        {
            self.fail(
                "Export conflicts to a different file. Git needs a resolved result.",
                cx,
            );
            return;
        }
        let Some(m) = &self.review else {
            return;
        };
        let snapshot = match m.snapshot(markers) {
            Ok(s) => s,
            Err(e) => {
                self.operation_failed(e, cx);
                return;
            }
        };
        self.saving = true;
        self.status = Feedback::default();
        cx.notify();
        let job = cx.background_spawn(async move {
            let target = snapshot.prepare(&path, &operation())?;
            Ok::<_, String>(Save {
                target,
                snapshot,
                path,
                markers,
            })
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(save) if save.target.exists() => {
                        this.dialog = Some(Dialog::Overwrite(Box::new(save)));
                        cx.notify();
                    }
                    Ok(save) => this.publish(save, cx),
                    Err(e) => this.operation_failed(e, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn publish(&mut self, save: Save, cx: &mut Context<Self>) {
        self.saving = true;
        cx.notify();
        let Save {
            snapshot,
            target,
            path,
            markers,
        } = save;
        let job = cx.background_spawn(async move {
            let op = operation();
            let bytes = snapshot.bytes(&op)?;
            target.save(&bytes, &op).map_err(|e| e.to_string())?;
            Ok::<_, String>((bytes.len(), snapshot))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Err(e) => this.operation_failed(e, cx),
                    Ok((len, snapshot)) => {
                        let copy = this
                            .git
                            .as_ref()
                            .is_some_and(|git| !git.is_destination(&path));
                        if !markers
                            && !copy
                            && let Some(m) = this.review.as_mut()
                        {
                            m.mark_saved();
                            if let Some(git) = &mut this.git {
                                git.published(snapshot);
                            }
                        }
                        let detail = format!("{} · {len} B", path.display());
                        this.status = if markers {
                            Feedback::Exported(detail)
                        } else if copy {
                            Feedback::CopySaved(detail)
                        } else {
                            Feedback::Saved(detail)
                        };
                        if this.git.is_none() {
                            this.req.output = Some(path);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
