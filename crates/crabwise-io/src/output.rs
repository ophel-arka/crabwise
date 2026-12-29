//! Guarded publication of a complete file. Protected inputs are never opened for writing.
use crabwise_core::{Operation, Stage};
use same_file::Handle;
use std::{
    collections::hash_map::RandomState,
    fs::{self, File, Permissions},
    hash::{BuildHasher, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use tempfile::NamedTempFile;

#[derive(Debug, PartialEq, Eq)]
struct Version {
    #[cfg(not(windows))]
    handle: Handle,
    // Keeping a handle alive across confirmation prevents other windows
    // from replacing the file on Windows. Retain its identity by value.
    #[cfg(windows)]
    identity: (u64, u64),
    length: u64,
    modified: SystemTime,
    fingerprint: u64,
    permissions: Permissions,
}

fn version(
    path: &Path,
    inputs: &[PathBuf],
    hash: &RandomState,
    op: &Operation,
) -> io::Result<Option<Version>> {
    op.check().map_err(io::Error::other)?;
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.is_symlink() {
        return Err(io::Error::other(
            "output must be a regular file, not a link or directory",
        ));
    }
    let mut file = File::open(path)?;
    let handle = Handle::from_file(file.try_clone()?)?;
    for input in inputs {
        if handle == Handle::from_path(input)? {
            return Err(io::Error::other("merge output aliases an input"));
        }
    }
    let before = file.metadata()?;
    if before.permissions().readonly() {
        return Err(io::Error::other("read-only merge output"));
    }
    let mut content = hash.build_hasher();
    let mut buf = [0; 64 * 1024];
    loop {
        op.check().map_err(io::Error::other)?;
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        content.write(&buf[..n]);
    }
    let after = file.metadata()?;
    if before.len() != after.len() || before.modified()? != after.modified()? {
        return Err(io::Error::other("merge output changed while checking it"));
    }
    #[cfg(windows)]
    let info = winapi_util::file::information(&file)?;
    Ok(Some(Version {
        #[cfg(not(windows))]
        handle,
        #[cfg(windows)]
        identity: (info.volume_serial_number(), info.file_index()),
        length: before.len(),
        modified: before.modified()?,
        fingerprint: content.finish(),
        permissions: before.permissions(),
    }))
}

/// A checked destination that can be held while the user confirms publication.
pub struct Destination {
    path: PathBuf,
    parent: PathBuf,
    inputs: Box<[PathBuf]>,
    hash: RandomState,
    initial: Option<Version>,
}

impl Destination {
    /// Protect every supplied path against aliasing both now and at publication.
    /// Use an empty array when the payload has no file inputs.
    pub fn prepare<const N: usize>(
        path: &Path,
        inputs: [&Path; N],
        overwrite: bool,
        op: &Operation,
    ) -> io::Result<Self> {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("missing output file name"))?;
        #[cfg(windows)]
        if name.to_string_lossy().contains(':') || name.to_string_lossy().ends_with([' ', '.']) {
            return Err(io::Error::other("invalid output file name"));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let path = parent.canonicalize()?.join(name);
        let inputs: Box<[PathBuf]> = Box::new(inputs.map(Path::to_path_buf));
        let hash = RandomState::new();
        let initial = version(&path, &inputs, &hash, op)?;
        if initial.is_some() && !overwrite {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "output exists, use --overwrite",
            ));
        }
        Ok(Self {
            path,
            parent,
            inputs,
            hash,
            initial,
        })
    }

    /// Whether a regular file existed when this destination was prepared.
    pub fn exists(&self) -> bool {
        self.initial.is_some()
    }

    pub fn save(self, data: &[u8], op: &Operation) -> io::Result<()> {
        self.publish(
            |file| crate::Checked(op, file).write_all(data),
            || Ok(()),
            op,
        )
    }

    fn publish(
        self,
        write: impl FnOnce(&mut File) -> io::Result<()>,
        before_publish: impl FnOnce() -> io::Result<()>,
        op: &Operation,
    ) -> io::Result<()> {
        op.stage(Stage::Saving).map_err(io::Error::other)?;
        let dir = self.path.parent().unwrap();
        let mut tmp = NamedTempFile::new_in(dir)?;
        write(tmp.as_file_mut())?;
        tmp.as_file_mut().flush()?;
        if let Some(old) = &self.initial {
            tmp.as_file().set_permissions(old.permissions.clone())?;
        }
        tmp.as_file().sync_all()?;
        before_publish()?;
        if self.parent.canonicalize()? != dir
            || version(&self.path, &self.inputs, &self.hash, op)? != self.initial
        {
            return Err(io::Error::other(
                "merge output changed since the merge started",
            ));
        }
        let replace = self.initial.is_some();
        op.check().map_err(io::Error::other)?;
        if replace {
            tmp.persist(&self.path).map_err(|e| e.error)?;
        } else {
            tmp.persist_noclobber(&self.path).map_err(|e| e.error)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_protected_path_is_checked_again_after_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let [first, second, path] = ["first", "second", "output"].map(|name| dir.path().join(name));
        let op = Operation::bounded();
        for p in [&first, &second, &path] {
            fs::write(p, b"initial").unwrap();
        }
        let inputs = [first.as_path(), second.as_path()];
        for input in inputs {
            assert!(Destination::prepare(input, inputs, true, &op).is_err());
        }
        let approved = Destination::prepare(&path, inputs, true, &op).unwrap();
        fs::remove_file(&second).unwrap();
        fs::hard_link(&path, &second).unwrap();
        assert!(approved.save(b"replacement", &op).is_err());
        assert_eq!(fs::read(path).unwrap(), b"initial");
    }

    #[test]
    fn in_memory_inputs_allow_an_owned_destination_to_be_saved_on_another_thread() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result");
        let destination = Destination::prepare(&path, [], true, &Operation::default()).unwrap();
        assert!(!destination.exists());
        std::thread::spawn(move || destination.save(b"first", &Operation::default()))
            .join()
            .unwrap()
            .unwrap();
        let destination = Destination::prepare(&path, [], true, &Operation::default()).unwrap();
        assert!(destination.exists());
        destination.save(b"second", &Operation::default()).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"second");
    }

    #[test]
    #[cfg(unix)]
    fn unix_save_preserves_mode_and_rejects_read_only_files_and_links() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result №1.txt");
        let link = dir.path().join("alias");
        let op = Operation::default();
        let prepare = |p: &Path| Destination::prepare(p, [], true, &op);
        fs::write(&path, b"before").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o750)).unwrap();
        prepare(&path).unwrap().save(b"after", &op).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o750
        );
        symlink(&path, &link).unwrap();
        assert!(prepare(&link).is_err());
        let pending = prepare(&path).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o440)).unwrap();
        assert!(pending.save(b"unexpected", &op).is_err());
        assert!(prepare(&path).is_err());
        assert!(link.is_symlink());
        assert_eq!(fs::read(&link).unwrap(), b"after");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn cancellation_after_sync_leaves_the_existing_target_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result");
        let input = dir.path().join("source");
        fs::write(&path, "original").unwrap();
        fs::write(&input, "input").unwrap();
        let op = Operation::default();
        let token = op.cancellation();
        let destination = Destination::prepare(&path, [&input], true, &op).unwrap();
        let error = destination
            .publish(
                |file| file.write_all(b"new"),
                || {
                    token.cancel();
                    Ok(())
                },
                &op,
            )
            .unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert_eq!(fs::read(path).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
    #[test]
    fn two_windows_and_disk_full_leave_no_partial_publication() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result");
        fs::write(&path, b"first").unwrap();
        let op = Operation::default();
        let prepare = || Destination::prepare(&path, [], true, &op).unwrap();
        let stale = prepare();
        let winner = prepare();
        winner.save(b"other", &op).unwrap();
        assert!(stale.save(b"stale", &op).is_err());
        let err = prepare()
            .publish(
                |file| {
                    file.write_all(b"partial")?;
                    Err(io::ErrorKind::StorageFull.into())
                },
                || Ok(()),
                &op,
            )
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::StorageFull);
        assert_eq!(fs::read(&path).unwrap(), b"other");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn windows_sharing_violation_and_readonly_bit_preserve_contents() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result");
        fs::write(&path, b"original").unwrap();
        let op = Operation::default();
        let prepare = || Destination::prepare(&path, [], true, &op);
        let pending = prepare().unwrap();
        // Another process permits reading the file but denies replacement.
        let lock = File::options()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(pending.save(b"new", &op).is_err());
        drop(lock);
        let original = fs::metadata(&path).unwrap().permissions();
        let mut protected = original.clone();
        protected.set_readonly(true);
        fs::set_permissions(&path, protected).unwrap();
        assert!(prepare().is_err());
        fs::set_permissions(&path, original).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn s03_partial_failure_cancel_and_external_changes_never_publish() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result");
        let input = dir.path().join("input");
        fs::write(&input, b"source").unwrap();
        let op = Operation::default();
        let prepare = || Destination::prepare(&path, [input.as_path()], true, &op).unwrap();
        let pending = prepare();
        fs::write(&path, b"first").unwrap();
        assert!(pending.save(b"do not replace", &op).is_err());
        assert!(
            prepare()
                .publish(
                    |file| {
                        file.write_all(b"partial")?;
                        Err(io::Error::other("simulated write failure"))
                    },
                    || Ok(()),
                    &op,
                )
                .is_err()
        );
        assert!(
            prepare()
                .publish(
                    |file| file.write_all(b"merged"),
                    || Err(io::ErrorKind::Interrupted.into()),
                    &op,
                )
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"first");
        assert!(
            prepare()
                .publish(
                    |f| f.write_all(b"merged"),
                    || fs::write(&path, b"later"),
                    &op
                )
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"later");
        assert!(
            prepare()
                .publish(
                    |f| f.write_all(b"merged"),
                    || {
                        fs::remove_file(&path)?;
                        fs::hard_link(&input, &path)
                    },
                    &op,
                )
                .is_err()
        );
        assert_eq!(fs::read(&input).unwrap(), b"source");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
