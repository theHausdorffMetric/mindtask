//! Refs on the filesystem: where a relative ref points, and whether it exists.
//!
//! The pure side (classification, fragments) is [`crate::model::reference`];
//! this module is the only place a ref meets the filesystem. It never reads a
//! target — a ref is a citation, and the one question asked is whether the
//! cited file (or directory) is there. Absolute refs (those with a scheme) are
//! never fetched.
//!
//! A relative ref is a URI reference, so a space or a non-ASCII character in
//! a file name is written percent-encoded (`My%20Notes.md`). The path part is
//! decoded before it is looked up; a path that is not valid percent-encoding
//! (`100%.md`), or a file whose name really contains the `%` sequence, is
//! looked up as written.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::model::project::Project;
use crate::model::reference::{RefKind, RefOwner, classify};

/// The directory relative refs resolve against: the project file's own
/// directory, so resolution never depends on the working directory and `-f`
/// from elsewhere still works. A bare filename has an empty parent, which
/// means the current directory.
///
/// The store uses the same directory for its atomic-save temp file, since
/// `rename` is only atomic within a single filesystem.
pub fn base_dir(project_file: &Path) -> &Path {
    match project_file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// The path part with its percent-escapes decoded, or `None` when it has
/// none or one is not `%` followed by two hex digits.
pub fn percent_decode(path: &str) -> Option<Vec<u8>> {
    if !path.contains('%') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

/// The decoded path as a filesystem path, where the platform can hold it.
fn decoded_path(path: &str) -> Option<PathBuf> {
    let bytes = percent_decode(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(bytes).ok().map(PathBuf::from)
    }
}

/// Where a relative ref's path part points: `base.join(path)` with the path
/// percent-decoded, left uncanonicalised so the result reads like the ref
/// did. See [`status`] for which candidate is checked.
pub fn resolve(base: &Path, path: &str) -> PathBuf {
    match decoded_path(path) {
        Some(decoded) => base.join(decoded),
        None => base.join(path),
    }
}

/// What checking one ref found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefStatus {
    /// Relative, and the path part exists under the base directory.
    Ok,
    /// Relative, and the path part does not exist under the base directory.
    Missing,
    /// Relative, and whether it exists cannot be told — a directory on the
    /// way is not searchable (permission denied), or another I/O error.
    Unreadable(ErrorKind),
    /// Absolute (has a scheme); not checked.
    External,
}

impl std::fmt::Display for RefStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Via `f.pad` so width flags are honored in tables.
        f.pad(match self {
            Self::Ok => "ok",
            Self::Missing => "missing",
            Self::Unreadable(ErrorKind::PermissionDenied) => "permission denied",
            Self::Unreadable(_) => "unreadable",
            Self::External => "external",
        })
    }
}

/// Look up one relative path part: the decoded path, then (if that is not
/// there and differs) the path as written. Returns what was found and the
/// path to report.
fn lookup(base: &Path, path: &str) -> (RefStatus, PathBuf) {
    let first = resolve(base, path);
    let probe = |p: &Path| match p.try_exists() {
        Ok(true) => RefStatus::Ok,
        Ok(false) => RefStatus::Missing,
        Err(e) if e.kind() == ErrorKind::NotFound => RefStatus::Missing,
        Err(e) => RefStatus::Unreadable(e.kind()),
    };
    let found = probe(&first);
    if found == RefStatus::Missing {
        let raw = base.join(path);
        if raw != first && probe(&raw) == RefStatus::Ok {
            return (RefStatus::Ok, raw);
        }
    }
    (found, first)
}

/// Check one ref against `base`. A fragment is ignored; a directory counts as
/// existing (an OKF bundle root is a legitimate citation); symlinks are
/// followed.
pub fn status(base: &Path, uri: &str) -> RefStatus {
    match classify(uri) {
        RefKind::Absolute { .. } => RefStatus::External,
        RefKind::Relative { path, .. } => lookup(base, path).0,
    }
}

/// A relative ref whose target is missing, or could not be checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenRef {
    /// The task or concept holding the ref.
    pub owner: RefOwner,
    /// The ref as stored.
    pub uri: String,
    /// Where it was looked for.
    pub resolved: PathBuf,
    /// [`RefStatus::Missing`] or [`RefStatus::Unreadable`].
    pub status: RefStatus,
}

/// Every relative ref in the project whose target is missing or cannot be
/// checked under `base`, in project order (concepts first, then tasks).
pub fn check(project: &Project, base: &Path) -> Vec<BrokenRef> {
    project
        .refs()
        .filter_map(|(owner, uri)| match classify(uri) {
            RefKind::Absolute { .. } => None,
            RefKind::Relative { path, .. } => {
                let (status, resolved) = lookup(base, path);
                (status != RefStatus::Ok).then(|| BrokenRef {
                    owner,
                    uri: uri.to_string(),
                    resolved,
                    status,
                })
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::id::{ConceptId, TaskId};

    #[test]
    fn base_dir_handles_bare_and_nested_paths() {
        // A bare filename must resolve to the current directory, not `/`.
        assert_eq!(base_dir(Path::new("project.json")), Path::new("."));
        assert_eq!(base_dir(Path::new("a/b/project.json")), Path::new("a/b"));
        assert_eq!(base_dir(Path::new("/tmp/project.json")), Path::new("/tmp"));
    }

    fn bundle() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("wiki/sub")).unwrap();
        std::fs::write(dir.path().join("wiki/page.md"), "# page\n").unwrap();
        dir
    }

    #[test]
    fn status_of_each_kind() {
        let dir = bundle();
        let base = dir.path();
        assert_eq!(status(base, "wiki/page.md"), RefStatus::Ok);
        assert_eq!(status(base, "wiki/page.md#heading"), RefStatus::Ok);
        assert_eq!(status(base, "wiki/sub"), RefStatus::Ok);
        assert_eq!(status(base, "wiki/missing.md"), RefStatus::Missing);
        assert_eq!(status(base, "https://example.org/x"), RefStatus::External);
    }

    #[test]
    fn check_lists_only_missing_relative_refs_in_project_order() {
        let dir = bundle();
        let mut p = Project::new();
        let cid = p.add_concept("C".into(), None, None).unwrap();
        let tid = p.add_task("T".into(), None, None, None).unwrap();
        p.add_ref(RefOwner::Task(tid), "wiki/page.md").unwrap();
        p.add_ref(RefOwner::Task(tid), "wiki/gone.md#sec").unwrap();
        p.add_ref(RefOwner::Concept(cid), "https://example.org/")
            .unwrap();
        p.add_ref(RefOwner::Concept(cid), "nowhere.md").unwrap();

        let broken = check(&p, dir.path());
        assert_eq!(
            broken,
            vec![
                BrokenRef {
                    owner: RefOwner::Concept(ConceptId(1)),
                    uri: "nowhere.md".into(),
                    resolved: dir.path().join("nowhere.md"),
                    status: RefStatus::Missing,
                },
                BrokenRef {
                    owner: RefOwner::Task(TaskId(1)),
                    uri: "wiki/gone.md#sec".into(),
                    resolved: dir.path().join("wiki/gone.md"),
                    status: RefStatus::Missing,
                },
            ]
        );
    }

    #[test]
    fn check_is_empty_for_a_project_without_refs() {
        let dir = bundle();
        let mut p = Project::new();
        p.add_task("T".into(), None, None, None).unwrap();
        assert!(check(&p, dir.path()).is_empty());
    }
}

#[cfg(test)]
mod decoding_and_errors {
    use super::*;

    #[test]
    fn percent_decoding_is_all_or_nothing() {
        assert_eq!(percent_decode("a.md"), None);
        assert_eq!(percent_decode("My%20Notes.md").unwrap(), b"My Notes.md");
        assert_eq!(percent_decode("%C3%BC.md").unwrap(), "ü.md".as_bytes());
        assert_eq!(percent_decode("100%.md"), None);
        assert_eq!(percent_decode("a%2"), None);
        assert_eq!(percent_decode("a%zz"), None);
    }

    #[test]
    fn an_encoded_name_finds_its_file_and_a_literal_percent_still_works() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        std::fs::write(base.join("My Notes.md"), "").unwrap();
        std::fs::write(base.join("ü.md"), "").unwrap();
        std::fs::write(base.join("100%.md"), "").unwrap();
        std::fs::write(base.join("a%20b.md"), "").unwrap();
        assert_eq!(status(base, "My%20Notes.md#top"), RefStatus::Ok);
        assert_eq!(status(base, "%C3%BC.md"), RefStatus::Ok);
        assert_eq!(status(base, "100%.md"), RefStatus::Ok);
        // A file whose name really holds the escape is found as written.
        assert_eq!(status(base, "a%20b.md"), RefStatus::Ok);
        assert_eq!(status(base, "My%20Other.md"), RefStatus::Missing);
        assert_eq!(resolve(base, "My%20Other.md"), base.join("My Other.md"));
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_that_cannot_be_searched_is_not_reported_as_missing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("page.md"), "").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root can search it anyway; then there is nothing to test.
        let searchable = std::fs::metadata(locked.join("page.md")).is_ok();
        let got = status(dir.path(), "locked/page.md");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        if !searchable {
            assert_eq!(got, RefStatus::Unreadable(ErrorKind::PermissionDenied));
            assert_eq!(got.to_string(), "permission denied");
        }
    }
}
