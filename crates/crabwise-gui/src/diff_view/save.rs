//! Validate, confirm and publish one side of a diff without overwriting the opposite input.
use super::*;
use crabwise_io::{Destination, matches_bytes};
use std::path::Path;

pub(crate) struct PendingSave {
    target: Destination,
    side: usize,
    pub(super) path: PathBuf,
    bytes: Arc<[u8]>,
}

#[derive(Debug)]
enum PrepareError {
    ChangedOnDisk,
    Failed(String),
}

fn prepare_destination(
    path: &Path,
    own: &Path,
    other: &Path,
    expected: &[u8],
    op: &Operation,
) -> Result<Destination, PrepareError> {
    let original = path == own;
    let target = if original {
        Destination::prepare(path, [other], true, op)
    } else {
        Destination::prepare(path, [other, own], true, op)
    }
    .map_err(|e| PrepareError::Failed(e.to_string()))?;
    // Fingerprint the destination before checking the bytes originally read.
    // Publication checks the fingerprint once more after user confirmation.
    if original
        && (!target.exists() || !matches_bytes(path, expected, op).map_err(PrepareError::Failed)?)
    {
        return Err(PrepareError::ChangedOnDisk);
    }
    Ok(target)
}

impl DiffView {
    pub(super) fn begin_save(&mut self, side: usize, save_as: bool, cx: &mut Context<Self>) {
        if !self.dirty(side) || self.saving || self.jobs.busy() {
            return;
        }
        if !save_as {
            self.prepare_save(side, self.request.paths[side].clone(), cx);
            return;
        }
        let path = &self.request.paths[side];
        let directory = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = path.file_name().and_then(|n| n.to_str());
        let directory = std::path::absolute(directory).unwrap_or_else(|_| directory.into());
        let response = cx.prompt_for_new_path(&directory, name);
        self.saving = true;
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = response.await;
            let _ = entity.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(Ok(Some(path))) => this.prepare_save(side, path, cx),
                    Ok(Err(err)) => this.set_message("diff-save-failed", err.to_string()),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn prepare_save(&mut self, side: usize, path: PathBuf, cx: &mut Context<Self>) {
        let Some(changes) = &self.changes else {
            return;
        };
        let bytes = changes.bytes()[side].clone();
        let expected = changes.saved(side);
        let other = self.request.paths[1 - side].clone();
        let own = self.request.paths[side].clone();
        self.saving = true;
        cx.notify();
        let job = cx.background_spawn(async move {
            let op = Operation::bounded();
            let target = prepare_destination(&path, &own, &other, &expected, &op)?;
            Ok::<_, PrepareError>(PendingSave {
                target,
                side,
                path,
                bytes,
            })
        });
        cx.spawn(async move |entity, cx| {
            let result = job.await;
            let _ = entity.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(save) if save.target.exists() => {
                        this.dialog = Some(DiffDialog::Overwrite(Box::new(save)));
                    }
                    Ok(save) => this.publish(save, cx),
                    Err(PrepareError::ChangedOnDisk) => {
                        this.set_message("diff-file-changed", String::new())
                    }
                    Err(PrepareError::Failed(err)) => this.set_message("diff-save-failed", err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn publish(&mut self, save: PendingSave, cx: &mut Context<Self>) {
        self.saving = true;
        cx.notify();
        let PendingSave {
            target,
            side,
            path,
            bytes,
        } = save;
        let task = cx.background_spawn(async move {
            target
                .save(&bytes, &Operation::bounded())
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        if let Some(changes) = &mut this.changes {
                            changes.mark_saved(side);
                            let enc = changes.encodings()[side];
                            if this.request.encodings[side].is_some()
                                || !enc.is_utf8() && enc.bom().is_empty()
                            {
                                this.request.encodings[side] = Some(enc);
                            }
                        }
                        if this.request.paths[side] != path {
                            this.request.paths[side] = path.clone();
                            this.recompute(Reposition::ChangeAtOrAfter(this.active), cx);
                        }
                        this.set_message("diff-saved", path.display().to_string());
                    }
                    Err(err) => this.set_message("diff-save-failed", err),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Operation, PrepareError, prepare_destination};

    #[test]
    fn original_save_compares_the_bytes_even_when_auto_decode_would_fail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("left");
        let other = dir.path().join("right");
        std::fs::write(&other, b"right").unwrap();
        let op = Operation::default();
        std::fs::write(&path, b"\x80").unwrap();
        let prepare = || prepare_destination(&path, &path, &other, b"\x80", &op);
        prepare().unwrap().save(b"\x81", &op).unwrap();
        assert!(matches!(prepare(), Err(PrepareError::ChangedOnDisk)));
        assert_eq!(std::fs::read(path).unwrap(), b"\x81");
    }

    #[test]
    fn original_save_requires_unchanged_bytes_and_guarded_publication() {
        let dir = tempfile::tempdir().unwrap();
        let left = dir.path().join("left");
        let right = dir.path().join("right");
        std::fs::write(&left, b"left").unwrap();
        std::fs::write(&right, b"right").unwrap();
        let op = Operation::default();
        let prepare = || prepare_destination(&left, &left, &right, b"left", &op);
        let approved = prepare().unwrap();
        std::fs::write(&left, b"external").unwrap();
        assert!(approved.save(b"transferred", &op).is_err());
        assert!(matches!(prepare(), Err(PrepareError::ChangedOnDisk)));
        assert_eq!(std::fs::read(&left).unwrap(), b"external");
        assert_eq!(std::fs::read(&right).unwrap(), b"right");
        assert!(prepare_destination(&right, &left, &right, b"left", &op).is_err());
        let new = dir.path().join("new");
        prepare_destination(&new, &left, &right, b"left", &op)
            .unwrap()
            .save(b"transferred", &op)
            .unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"transferred");
    }
}
