//! JSON file storage for projects.
//!
//! Projects are stored as pretty-printed JSON. On load, ID counters are
//! recomputed from the stored data so they don't need to be persisted.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::model::project::{FORMAT_VERSION, Project};
use crate::refs::base_dir;

/// Errors that can occur during project load or save.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The project file does not exist at the given path.
    #[error("project file not found: {0}")]
    NotFound(String),
    /// An I/O error occurred while reading.
    #[error("failed to read project file: {0}")]
    ReadError(#[from] std::io::Error),
    /// An I/O error occurred while writing.
    ///
    /// Separate from [`StoreError::ReadError`] so a failed save doesn't report
    /// itself as a read failure — the atomic-save path has several distinct
    /// write steps (temp file, flush, rename) and a full disk must not surface
    /// as "failed to read project file".
    #[error("failed to write project file: {0}")]
    WriteError(std::io::Error),
    /// The file contents are not valid JSON or don't match the schema. This
    /// includes a field this build does not know, which most likely means the
    /// file was written by a newer mindtask.
    #[error("failed to parse project file: {0}")]
    ParseError(#[from] serde_json::Error),
    /// The file declares a format version newer than this build understands.
    #[error(
        "project file is format version {found}, newer than this mindtask \
         supports ({supported}); upgrade mindtask"
    )]
    UnsupportedVersion {
        /// The version the file declares.
        found: u32,
        /// [`FORMAT_VERSION`] of this build.
        supported: u32,
    },
    /// Another writer holds the project's write lock and did not release it
    /// within the wait (see [`lock`](super::lock)).
    #[error(
        "another mindtask command is writing {path} (waited {} s); nothing was \
         changed — run the command again",
        waited.as_secs_f32()
    )]
    Locked {
        /// The project file.
        path: String,
        /// How long this command waited.
        waited: std::time::Duration,
    },
    /// The sidecar lock file could not be opened or locked.
    #[error("cannot take the write lock {path}: {source}")]
    LockError {
        /// The sidecar lock file.
        path: String,
        /// The underlying I/O error.
        source: std::io::Error,
    },
    /// The file changed between this command's load and its save — a writer
    /// that does not take the lock (an older mindtask, an editor, `git`).
    /// Saving would have overwritten that change, so nothing was saved.
    #[error(
        "{0} changed since this command read it (another writer, an editor, \
         or git); nothing was saved — run the command again"
    )]
    Changed(String),
}

/// Convenience alias for store results.
pub type Result<T> = std::result::Result<T, StoreError>;

/// Load a project from a JSON file, recomputing ID counters.
///
/// A file whose `version` is newer than [`FORMAT_VERSION`] is refused: reading
/// it would drop whatever the newer format added, silently, on the next save.
/// An older file loads as-is and is marked with the current version, so the
/// next save records that a current binary has written it.
pub fn load(path: &Path) -> Result<Project> {
    load_with_snapshot(path).map(|(project, _)| project)
}

/// The contents of a project file as a command loaded it, so its save can
/// tell whether anyone else wrote the file in between (see
/// [`save_if_unchanged`]).
#[derive(Debug, Clone)]
pub struct Snapshot {
    contents: String,
}

/// [`load`], also returning the [`Snapshot`] the project was parsed from.
pub fn load_with_snapshot(path: &Path) -> Result<(Project, Snapshot)> {
    if !path.exists() {
        return Err(StoreError::NotFound(path.display().to_string()));
    }
    let contents = std::fs::read_to_string(path)?;
    let project = parse(&contents)?;
    Ok((project, Snapshot { contents }))
}

/// A project from the text of a project file, as [`load`] reads it: the
/// version checked, the ID counters recomputed. Nothing is validated.
pub fn parse(contents: &str) -> Result<Project> {
    check_version(contents)?;
    let mut project: Project = serde_json::from_str(contents)?;
    project.version = FORMAT_VERSION;
    project.recompute_next_ids();
    Ok(project)
}

/// [`save`], unless the file no longer holds what `snapshot` recorded.
///
/// The write lock keeps mindtask writers apart, but not a writer that does not
/// take it: an older mindtask, an editor, a `git checkout`. Their change would
/// be silently overwritten by this save, so the file is read once more and the
/// save refused with [`StoreError::Changed`] when it differs. The remaining
/// window — between this check and the rename — is a few microseconds.
pub fn save_if_unchanged(path: &Path, project: &Project, snapshot: &Snapshot) -> Result<()> {
    match std::fs::read_to_string(path) {
        Ok(now) if now == snapshot.contents => save(path, project),
        Ok(_) => Err(StoreError::Changed(path.display().to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(StoreError::Changed(path.display().to_string()))
        }
        Err(e) => Err(StoreError::ReadError(e)),
    }
}

/// Refuse a file whose `version` is newer than [`FORMAT_VERSION`], before the
/// strict parse.
///
/// A newer format usually adds fields, and the strict parse refuses unknown
/// fields, so checking the version afterwards would answer a newer file with
/// "unknown field" instead of "upgrade mindtask". This lenient probe reads only
/// `version`; a file it cannot read (not JSON, no or a non-integer `version`)
/// falls through to the strict parse, which reports the real problem.
fn check_version(contents: &str) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Probe {
        version: u32,
    }
    if let Ok(Probe { version }) = serde_json::from_str::<Probe>(contents)
        && version > FORMAT_VERSION
    {
        return Err(StoreError::UnsupportedVersion {
            found: version,
            supported: FORMAT_VERSION,
        });
    }
    Ok(())
}

/// The file a save replaces: `path`, with every symlink resolved. Saving
/// through a symlink then updates the file it points to and leaves the link
/// in place (renaming over the link would replace it with a regular file and
/// leave the real file stale). A path that does not exist yet is used as
/// given.
pub fn save_target(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Random characters in a temp file's name: `<file>.XXXXXX.tmp`.
const TEMP_RAND: usize = 6;

/// Whether `candidate` is the name of a temp file a save of the project file
/// named `file` creates (see [`save`]).
fn is_temp_of(file: &str, candidate: &str) -> bool {
    candidate.len() == file.len() + 1 + TEMP_RAND + 4
        && candidate.starts_with(file)
        && candidate[file.len()..].starts_with('.')
        && candidate.ends_with(".tmp")
}

/// Remove temp files left behind by saves that were killed between creating
/// and renaming them. Only safe while holding the write lock, when no other
/// save of this file can be in flight — [`lock::acquire`](super::lock::acquire)
/// calls it. Best effort: a file that cannot be removed is left.
pub(crate) fn sweep_temp_files(target: &Path) {
    let Some(file) = target.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(base_dir(target)) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|n| is_temp_of(file, n))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Save a project to a JSON file (pretty-printed), atomically.
///
/// The project file is the single source of truth, so it is never truncated in
/// place: the new contents are written to a temp file alongside it,
/// `<file>.XXXXXX.tmp`, flushed to disk, and only then renamed over the
/// target. An interrupted, failed, or out-of-space save therefore leaves the
/// previous file intact rather than truncated or half-written. The new file
/// keeps the old one's permission bits and, where this account may set it,
/// its group; a symlink at `path` is followed (see [`save_target`]).
pub fn save(path: &Path, project: &Project) -> Result<()> {
    let json = serde_json::to_string_pretty(project)?;
    let target = save_target(path);

    // The temp file must be a sibling of the target: `rename` is only atomic
    // within a single filesystem.
    let dir = base_dir(&target);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut tmp = tempfile::Builder::new()
        .prefix(&format!("{name}."))
        .suffix(".tmp")
        .rand_bytes(TEMP_RAND)
        .tempfile_in(dir)
        .map_err(StoreError::WriteError)?;
    tmp.write_all(json.as_bytes())
        .map_err(StoreError::WriteError)?;
    tmp.write_all(b"\n").map_err(StoreError::WriteError)?;

    // The temp file is created 0600 with this account's primary group. Carry
    // over the mode and group of the file being replaced, so a project shared
    // through a group stays shared outside setgid directories too. The group
    // is best effort: only a member of the group may set it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = std::fs::metadata(&target) {
            tmp.as_file()
                .set_permissions(meta.permissions())
                .map_err(StoreError::WriteError)?;
            let _ = std::os::unix::fs::fchown(tmp.as_file(), None, Some(meta.gid()));
        }
    }

    // Flush to disk *before* the rename, so a crash can never publish a temp
    // file whose contents never landed.
    tmp.as_file().sync_all().map_err(StoreError::WriteError)?;

    tmp.persist(&target)
        .map_err(|e| StoreError::WriteError(e.error))?;

    // Make the rename itself durable, so a power loss can't undo a save that
    // already reported success.
    #[cfg(unix)]
    {
        std::fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(StoreError::WriteError)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::id::ConceptId;
    use tempfile::NamedTempFile;

    #[test]
    fn save_and_load_roundtrip() {
        let mut project = Project::new();
        project.add_concept("Root".into(), None, None).unwrap();
        project
            .add_concept("Child".into(), Some(ConceptId(1)), Some("desc".into()))
            .unwrap();
        project
            .add_task("Do stuff".into(), Some("details".into()), Some(2.5), None)
            .unwrap();

        let file = NamedTempFile::new().unwrap();
        save(file.path(), &project).unwrap();
        let loaded = load(file.path()).unwrap();

        assert_eq!(loaded.version, FORMAT_VERSION);
        assert_eq!(loaded.concepts.len(), 2);
        assert_eq!(loaded.tasks.len(), 1);
        assert_eq!(loaded.next_concept_id, 3);
        assert_eq!(loaded.next_task_id, 2);
    }

    #[test]
    fn load_nonexistent_file() {
        let err = load(Path::new("/tmp/nonexistent_mindtask_test.json")).unwrap_err();
        assert!(matches!(err, StoreError::NotFound(_)));
    }

    #[test]
    fn an_older_format_version_loads_and_is_marked_current() {
        let file = NamedTempFile::new().unwrap();
        std::fs::write(
            file.path(),
            r#"{"version":1,"concepts":[{"id":1,"name":"A"}],"tasks":[]}"#,
        )
        .unwrap();
        let loaded = load(file.path()).unwrap();
        assert_eq!(loaded.version, FORMAT_VERSION);
        assert_eq!(loaded.concepts.len(), 1);
    }

    #[test]
    fn a_newer_format_version_is_refused() {
        let file = NamedTempFile::new().unwrap();
        let newer = FORMAT_VERSION + 1;
        std::fs::write(
            file.path(),
            format!(r#"{{"version":{newer},"concepts":[],"tasks":[]}}"#),
        )
        .unwrap();
        match load(file.path()) {
            Err(StoreError::UnsupportedVersion { found, supported }) => {
                assert_eq!(found, newer);
                assert_eq!(supported, FORMAT_VERSION);
            }
            other => panic!("expected UnsupportedVersion, got {other:?}"),
        }
    }

    #[test]
    fn a_newer_version_with_new_fields_asks_for_an_upgrade() {
        // A newer format adds fields; the version must be checked before the
        // strict parse would refuse them as unknown.
        let file = NamedTempFile::new().unwrap();
        let newer = FORMAT_VERSION + 1;
        std::fs::write(
            file.path(),
            format!(
                r#"{{"version":{newer},"counters":{{"task":9}},"concepts":[],
                    "tasks":[{{"id":1,"name":"T","created":"2027-01-01"}}]}}"#
            ),
        )
        .unwrap();
        match load(file.path()) {
            Err(e @ StoreError::UnsupportedVersion { .. }) => {
                assert!(e.to_string().contains("upgrade mindtask"), "{e}");
            }
            other => panic!("expected UnsupportedVersion, got {other:?}"),
        }
    }

    #[test]
    fn a_file_without_a_readable_version_reports_the_parse_error() {
        let file = NamedTempFile::new().unwrap();
        for bad in [
            "not json",
            r#"{"concepts":[],"tasks":[]}"#,
            r#"{"version":"3","concepts":[],"tasks":[]}"#,
        ] {
            std::fs::write(file.path(), bad).unwrap();
            assert!(
                matches!(load(file.path()), Err(StoreError::ParseError(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn save_if_unchanged_refuses_when_someone_else_wrote() {
        let file = NamedTempFile::new().unwrap();
        save(file.path(), &Project::new()).unwrap();
        let (mut project, snapshot) = load_with_snapshot(file.path()).unwrap();
        project.add_task("Mine".into(), None, None, None).unwrap();

        // Another writer that does not lock (an editor, an older binary).
        let mut theirs = load(file.path()).unwrap();
        theirs.add_task("Theirs".into(), None, None, None).unwrap();
        save(file.path(), &theirs).unwrap();

        match save_if_unchanged(file.path(), &project, &snapshot) {
            Err(e @ StoreError::Changed(_)) => {
                assert!(e.to_string().contains("nothing was saved"), "{e}");
            }
            other => panic!("expected Changed, got {other:?}"),
        }
        let kept = load(file.path()).unwrap();
        assert_eq!(kept.tasks[0].name, "Theirs", "their change survives");

        // Unchanged since the load: the save goes through.
        let (mut project, snapshot) = load_with_snapshot(file.path()).unwrap();
        project.add_task("Mine".into(), None, None, None).unwrap();
        save_if_unchanged(file.path(), &project, &snapshot).unwrap();
        assert_eq!(load(file.path()).unwrap().tasks.len(), 2);
    }

    #[test]
    fn an_unknown_field_is_a_parse_error_not_silent_loss() {
        let file = NamedTempFile::new().unwrap();
        std::fs::write(
            file.path(),
            r#"{"version":2,"concepts":[],"tasks":[{"id":1,"name":"T","future":true}]}"#,
        )
        .unwrap();
        match load(file.path()) {
            Err(StoreError::ParseError(e)) => {
                assert!(e.to_string().contains("unknown field `future`"), "{e}");
            }
            other => panic!("expected ParseError, got {other:?}"),
        }
    }

    #[test]
    fn refs_survive_a_save_load_roundtrip_and_are_absent_when_empty() {
        use crate::model::reference::RefOwner;
        let mut project = Project::new();
        let tid = project.add_task("T".into(), None, None, None).unwrap();
        project.add_task("U".into(), None, None, None).unwrap();
        project.add_ref(RefOwner::Task(tid), "wiki/a.md#x").unwrap();

        let file = NamedTempFile::new().unwrap();
        save(file.path(), &project).unwrap();
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert_eq!(text.matches("\"refs\"").count(), 1, "{text}");

        let loaded = load(file.path()).unwrap();
        assert_eq!(loaded.tasks[0].refs, vec!["wiki/a.md#x"]);
        assert!(loaded.tasks[1].refs.is_empty());
    }

    #[test]
    fn save_leaves_no_temp_files_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.json");
        let mut project = Project::new();
        project.add_concept("Root".into(), None, None).unwrap();

        save(&path, &project).unwrap();
        save(&path, &project).unwrap();

        let mut entries: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();
        assert_eq!(
            entries,
            vec!["project.json".to_string()],
            "stray temp files"
        );
    }

    #[test]
    fn save_replaces_previous_contents_completely() {
        // The failure mode of a non-truncating in-place write: a shorter save
        // leaving a tail of the longer previous file behind.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.json");

        let mut big = Project::new();
        for i in 0..50 {
            big.add_concept(format!("Concept number {i}"), None, None)
                .unwrap();
        }
        save(&path, &big).unwrap();
        let big_len = std::fs::metadata(&path).unwrap().len();

        save(&path, &Project::new()).unwrap();

        let small_len = std::fs::metadata(&path).unwrap().len();
        assert!(
            small_len < big_len,
            "file did not shrink: {small_len} vs {big_len}"
        );
        // And it is still valid JSON describing the *new* project.
        assert_eq!(load(&path).unwrap().concepts.len(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn save_preserves_the_replaced_file_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.json");
        let project = Project::new();

        save(&path, &project).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

        // The temp file is created 0600; replacing must not silently tighten
        // the mode of the file the user already had.
        save(&path, &project).unwrap();

        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644, "replace changed the mode to {mode:o}");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_leaves_the_previous_file_intact() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.json");

        let mut original = Project::new();
        original.add_concept("Original".into(), None, None).unwrap();
        save(&path, &original).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();

        // Make the directory unwritable so the temp file cannot be created.
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();

        let mut replacement = Project::new();
        replacement
            .add_concept("Replacement".into(), None, None)
            .unwrap();
        let result = save(&path, &replacement);

        // Root ignores the permission bits; restore them either way so the
        // TempDir can clean itself up.
        let bypassed_by_root = result.is_ok();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        if bypassed_by_root {
            return;
        }

        assert!(
            matches!(result, Err(StoreError::WriteError(_))),
            "expected a write error, got: {result:?}"
        );
        // The point of the exercise: the old file survives a failed save.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(before.contains("Original"));
        assert!(load(&path).is_ok(), "previous file left unreadable");
    }
}
