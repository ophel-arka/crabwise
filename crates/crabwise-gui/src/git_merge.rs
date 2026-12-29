//! A launch with --git-mergetool owns exactly one Git destination. A clean
//! in-memory review alone (including an automatic merge) is not a publication.
use crate::files::full_path;
use crabwise_gui::review::{Snapshot, operation};
use std::{
    cell::Cell,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::ExitCode,
    rc::Rc,
};

#[derive(Default)]
pub(super) enum Outcome {
    // Includes failure to create the native window.
    #[default]
    Failed,
    Abandoned,
    Published(PathBuf, Box<Snapshot>),
}

impl Outcome {
    pub(super) fn code(self) -> ExitCode {
        match self {
            Self::Abandoned => ExitCode::from(1),
            Self::Failed => ExitCode::from(2),
            Self::Published(path, snapshot) => match verify(&path, &snapshot) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}: {e}", path.display());
                    ExitCode::from(2)
                }
            },
        }
    }
}

// Git stages the working file after the *process* exits. Check that the last
// published version is still there after the window closes, off the UI loop.
fn verify(path: &Path, snapshot: &Snapshot) -> io::Result<()> {
    let changed = || io::Error::other("Git merge result changed after saving");
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(changed());
    }
    let mut file = File::open(path)?;
    let bytes = snapshot.bytes(&operation()).map_err(io::Error::other)?;
    let mut buffer = [0; 65536];
    for expected in bytes.chunks(buffer.len()) {
        let block = &mut buffer[..expected.len()];
        file.read_exact(block)?;
        if block != expected {
            return Err(changed());
        }
    }
    if file.read(&mut buffer[..1])? != 0 {
        return Err(changed());
    }
    Ok(())
}

pub(super) struct Session {
    destination: PathBuf,
    saved: Option<Box<Snapshot>>,
    outcome: Rc<Cell<Outcome>>,
}

impl Session {
    pub(super) fn new(destination: PathBuf) -> Self {
        Self {
            destination: full_path(&destination),
            saved: None,
            outcome: Rc::default(),
        }
    }

    pub(super) fn outcome(&self) -> Rc<Cell<Outcome>> {
        self.outcome.clone()
    }

    pub(super) fn is_destination(&self, path: &Path) -> bool {
        full_path(path) == self.destination
    }

    pub(super) fn pending(&self) -> bool {
        self.saved.is_none()
    }

    pub(super) fn reset(&mut self) {
        self.saved = None;
        self.outcome.set(Outcome::Abandoned);
    }

    pub(super) fn fail(&mut self) {
        self.saved = None;
        self.outcome.set(Outcome::Failed);
    }

    pub(super) fn published(&mut self, snapshot: Snapshot) {
        self.saved = Some(Box::new(snapshot));
        self.outcome.set(Outcome::Abandoned);
    }

    /// Called only on a normal close with no uncommitted edits or conflicts.
    pub(super) fn close(&mut self) {
        if let Some(snapshot) = self.saved.take() {
            self.outcome
                .set(Outcome::Published(self.destination.clone(), snapshot));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabwise_gui::review::{MergeRequest, Review};

    fn snapshot(root: &Path) -> Snapshot {
        let paths = ["base", "left", "right"].map(|name| root.join(name));
        for path in &paths {
            fs::write(path, b"example\n").unwrap();
        }
        let [base, left, right] = paths;
        Review::compute(&MergeRequest::files(base, left, right), &operation())
            .unwrap()
            .snapshot(false)
            .unwrap()
    }

    #[test]
    fn only_a_normal_close_after_publication_can_succeed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("merged");
        fs::write(&path, b"example\n").unwrap();
        let mut session = Session::new(path);
        let report = session.outcome();
        assert_eq!(report.take().code(), ExitCode::from(2));
        session.reset();
        session.close();
        assert_eq!(report.take().code(), ExitCode::from(1));
        session.published(snapshot(dir.path()));
        assert_eq!(report.take().code(), ExitCode::from(1));
        session.fail();
        session.close();
        assert_eq!(report.take().code(), ExitCode::from(2));
        session.published(snapshot(dir.path()));
        session.close();
        assert_eq!(report.take().code(), ExitCode::SUCCESS);
    }

    #[test]
    fn verify_rejects_missing_truncated_replaced_and_extended_results() {
        let dir = tempfile::tempdir().unwrap();
        let expected = snapshot(dir.path());
        let path = dir.path().join("merged");
        assert!(verify(&path, &expected).is_err());
        for contents in ["example", "Example\n", "example\nextra"] {
            fs::write(&path, contents).unwrap();
            assert!(verify(&path, &expected).is_err());
        }
    }
}
