//! The write lock: one writer at a time per project file.
//!
//! A write command holds an advisory lock from the moment it loads the
//! project until its save has renamed the new file into place, so writers
//! queue instead of overwriting each other. The lock is taken on a sidecar
//! file, `<project file>.lock`, not on the project file itself: a save
//! replaces the project file by rename, and a lock on the old inode would
//! guard nothing.
//!
//! The sidecar is created with the project file's mode and group, so every
//! account that may write the project may also take the lock, and it is never
//! deleted — removing it while another process waits on it would let two
//! writers in. Readers do not lock: a save is an atomic rename, so a reader
//! always sees one whole version of the file.
//!
//! On a filesystem without advisory locks the lock is skipped, and the
//! staleness check in [`save_if_unchanged`](super::json::save_if_unchanged)
//! is the only guard.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::json::{StoreError, save_target, sweep_temp_files};

/// How often a waiting writer retries.
const POLL: Duration = Duration::from_millis(20);

/// A held write lock; released when dropped.
#[derive(Debug)]
pub struct WriteLock {
    // `None` when the filesystem does not support advisory locks.
    _file: Option<File>,
}

impl WriteLock {
    /// Whether a lock is actually held (`false` on a filesystem without
    /// advisory locks).
    pub fn is_held(&self) -> bool {
        self._file.is_some()
    }
}

/// The sidecar lock file for `project`: the same path with `.lock` appended.
pub fn lock_path(project: &Path) -> PathBuf {
    let mut name = project
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".lock");
    project.with_file_name(name)
}

/// Take the write lock for `project`, waiting up to `wait` for another
/// writer to finish.
///
/// The lock belongs to the file a save replaces ([`save_target`]), so a
/// writer that reaches the project through a symlink queues with one that
/// names it directly. Once the lock is held, temp files left by killed saves
/// are removed.
pub fn acquire(project: &Path, wait: Duration) -> Result<WriteLock, StoreError> {
    let project = &save_target(project);
    let path = lock_path(project);
    let file = open_sidecar(project, &path).map_err(|e| StoreError::LockError {
        path: path.display().to_string(),
        source: e,
    })?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => {
                sweep_temp_files(project);
                return Ok(WriteLock { _file: Some(file) });
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                let now = Instant::now();
                if now >= deadline {
                    return Err(StoreError::Locked {
                        path: project.display().to_string(),
                        waited: wait,
                    });
                }
                std::thread::sleep(POLL.min(deadline - now));
            }
            Err(std::fs::TryLockError::Error(e)) if e.kind() == io::ErrorKind::Unsupported => {
                return Ok(WriteLock { _file: None });
            }
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(StoreError::LockError {
                    path: path.display().to_string(),
                    source: e,
                });
            }
        }
    }
}

/// Open the sidecar, creating it with the project file's mode and group on
/// first use. An existing sidecar this account may not write is opened
/// read-only: an advisory lock needs no write access.
fn open_sidecar(project: &Path, path: &Path) -> io::Result<File> {
    match OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => {
            adopt_mode_and_group(project, &file);
            Ok(file)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            match OpenOptions::new().read(true).write(true).open(path) {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => File::open(path),
                other => other,
            }
        }
        Err(e) => Err(e),
    }
}

/// Give a new sidecar the project file's permission bits (without execute)
/// and group. Best effort: a failure only means the sidecar keeps the
/// defaults, which still serves this account.
#[cfg(unix)]
fn adopt_mode_and_group(project: &Path, file: &File) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    if let Ok(meta) = std::fs::metadata(project) {
        let _ = std::os::unix::fs::fchown(file, None, Some(meta.gid()));
        let mode = meta.permissions().mode() & 0o666;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(mode));
    }
}

#[cfg(not(unix))]
fn adopt_mode_and_group(_project: &Path, _file: &File) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_path_appends_lock() {
        assert_eq!(
            lock_path(Path::new("/a/.mindtask.json")),
            PathBuf::from("/a/.mindtask.json.lock")
        );
        assert_eq!(lock_path(Path::new("b.json")), PathBuf::from("b.json.lock"));
    }

    #[test]
    fn a_second_writer_waits_then_times_out() {
        let dir = tempfile::TempDir::new().unwrap();
        let project = dir.path().join("p.json");
        std::fs::write(&project, "{}").unwrap();
        let first = acquire(&project, Duration::ZERO).unwrap();
        assert!(first.is_held());
        let started = Instant::now();
        match acquire(&project, Duration::from_millis(100)) {
            Err(StoreError::Locked { .. }) => {}
            other => panic!("expected Locked, got {other:?}"),
        }
        assert!(started.elapsed() >= Duration::from_millis(100));
        drop(first);
        acquire(&project, Duration::ZERO).unwrap();
        assert!(lock_path(&project).exists(), "the sidecar is never deleted");
    }

    #[cfg(unix)]
    #[test]
    fn the_sidecar_takes_the_project_files_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::TempDir::new().unwrap();
        let project = dir.path().join("p.json");
        std::fs::write(&project, "{}").unwrap();
        std::fs::set_permissions(&project, std::fs::Permissions::from_mode(0o660)).unwrap();
        drop(acquire(&project, Duration::ZERO).unwrap());
        let mode = std::fs::metadata(lock_path(&project))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o660);
    }
}
