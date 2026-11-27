//! Helpers shared by the binary-level tests that need them.
#![allow(dead_code)] // each test crate uses a different subset

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

pub const BIN: &str = env!("CARGO_BIN_EXE_mindtask");

/// A temp directory holding `.mindtask.json` with `contents`.
pub fn project_with(contents: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join(".mindtask.json"), contents).unwrap();
    dir
}

/// An empty version-2 project in a temp directory.
pub fn empty_project() -> TempDir {
    project_with(r#"{"version":2,"timezone":"Europe/Zurich","concepts":[],"tasks":[]}"#)
}

/// A copy of a fixture under `tests/fixtures/` as `.mindtask.json` in a temp dir.
pub fn fixture_project(name: &str) -> TempDir {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    project_with(&std::fs::read_to_string(src).unwrap())
}

pub fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(dir)
        .output()
        .expect("failed to spawn mindtask")
}

/// Run, assert exit 0, return stdout.
pub fn ok(dir: &Path, args: &[&str]) -> String {
    let out = run(dir, args);
    assert!(
        out.status.success(),
        "{args:?} exited {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Run, assert the given exit code, return stderr.
pub fn fails(dir: &Path, args: &[&str], code: i32) -> String {
    let out = run(dir, args);
    assert_eq!(
        out.status.code(),
        Some(code),
        "{args:?}: stdout {} stderr {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stderr).unwrap()
}

pub fn file_path(dir: &Path) -> PathBuf {
    dir.join(".mindtask.json")
}

pub fn file(dir: &Path) -> String {
    std::fs::read_to_string(file_path(dir)).unwrap()
}

/// The project file as JSON.
pub fn json(dir: &Path) -> serde_json::Value {
    serde_json::from_str(&file(dir)).unwrap()
}

/// stdout of a `--format json` command, parsed.
pub fn ok_json(dir: &Path, args: &[&str]) -> serde_json::Value {
    serde_json::from_str(&ok(dir, args)).unwrap()
}
