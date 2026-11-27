//! 0.14.1 safety fixes, at the binary level: output never stands between a
//! write command and its save, a closed pipe ends quietly, `import -` reads
//! its input before loading, blank descriptions, `init -f`, and the version
//! check ahead of the strict parse.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_mindtask");

fn project() -> TempDir {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join(".mindtask.json"),
        r#"{"version":2,"concepts":[{"id":1,"name":"Root"}],"tasks":[]}"#,
    )
    .unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let out = run(dir, args);
    assert!(
        out.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Run with stdout connected to a pipe whose read end is already closed, so
/// the first write fails with EPIPE.
fn run_into_closed_pipe(dir: &Path, args: &[&str]) -> Output {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    Command::new(BIN)
        .args(args)
        .current_dir(dir)
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()
        .unwrap()
}

fn file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(".mindtask.json")).unwrap()
}

#[test]
fn a_write_command_into_a_closed_pipe_still_saves() {
    let dir = project();
    let out = run_into_closed_pipe(dir.path(), &["task", "add", "Survives"]);
    assert!(
        out.status.success(),
        "exit {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(file(dir.path()).contains("Survives"));
}

#[test]
fn a_listing_into_a_closed_pipe_ends_quietly() {
    let dir = project();
    for i in 0..50 {
        ok(dir.path(), &["task", "add", &format!("Task {i}")]);
    }
    for args in [
        &["report"][..],
        &["task", "ls"],
        &["concept", "tree"],
        &["schedule", "--format", "json"],
        &["export", "dot", "dag"],
    ] {
        let out = run_into_closed_pipe(dir.path(), args);
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        assert!(out.stderr.is_empty(), "{args:?}: {:?}", out.stderr);
    }
}

#[test]
fn a_failed_save_does_not_print_success() {
    let dir = project();
    // One write first creates the lock sidecar, so the failure below is the
    // save's, not the lock's.
    ok(dir.path(), &["task", "add", "First"]);
    // A read-only directory, where the temp file would go, makes the save fail.
    let mut perms = std::fs::metadata(dir.path()).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o500);
    std::fs::set_permissions(dir.path(), perms.clone()).unwrap();
    let out = run(dir.path(), &["task", "add", "Lost"]);
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o700);
    std::fs::set_permissions(dir.path(), perms).unwrap();
    if out.status.success() {
        // Running as root: permissions do not bind, nothing to assert.
        return;
    }
    assert!(
        out.stdout.is_empty(),
        "{:?}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("failed to save"));
}

#[test]
fn import_from_stdin_reads_its_input_before_loading() {
    let dir = project();
    let mut import = Command::new(BIN)
        .args(["import", "-", "--under", "1"])
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // While the producer is still "running", another writer changes the file.
    ok(dir.path(), &["task", "add", "Concurrent"]);
    let mut stdin = import.stdin.take().unwrap();
    stdin
        .write_all(
            br#"{"type":"node","id":"Child","docs":3,"category":"c"}
{"type":"node","id":"Parent","docs":9,"category":"c"}
{"type":"edge","kind":"typed","from":"Child","to":"Parent","rel":"is-a","weight":2}
"#,
        )
        .unwrap();
    drop(stdin);
    let out = import.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let saved = file(dir.path());
    assert!(saved.contains("Concurrent"), "the concurrent add was lost");
    assert!(saved.contains("Child") && saved.contains("Parent"));
}

#[test]
fn a_blank_description_is_stored_as_none() {
    let dir = project();
    ok(dir.path(), &["task", "add", "T", "--description", ""]);
    ok(dir.path(), &["concept", "add", "C", "--description", "  "]);
    assert!(!file(dir.path()).contains("description"));
    assert!(!ok(dir.path(), &["task", "show", "1"]).contains("Description"));

    ok(dir.path(), &["task", "edit", "1", "--description", "real"]);
    ok(dir.path(), &["task", "edit", "1", "--description", " "]);
    assert!(!file(dir.path()).contains("description"));
}

#[test]
fn task_show_survives_a_blank_description_stored_by_an_older_binary() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join(".mindtask.json"),
        r#"{"version":2,"concepts":[],"tasks":[{"id":1,"name":"T","description":""}]}"#,
    )
    .unwrap();
    let shown = ok(dir.path(), &["task", "show", "1"]);
    assert!(shown.contains("Name:        T"), "{shown}");
}

#[test]
fn init_honours_the_file_flag() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("board.json");
    let target = target.to_str().unwrap();
    let out = ok(dir.path(), &["-f", target, "init"]);
    assert!(out.contains("board.json"), "{out}");
    assert!(!dir.path().join(".mindtask.json").exists());
    ok(dir.path(), &["-f", target, "task", "add", "T"]);

    let again = run(dir.path(), &["-f", target, "init"]);
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    assert!(std::fs::read_to_string(target).unwrap().contains("\"T\""));
}

#[test]
fn a_newer_file_with_new_fields_asks_for_an_upgrade() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join(".mindtask.json"),
        r#"{"version":3,"counters":{"task":4},"concepts":[],"tasks":[]}"#,
    )
    .unwrap();
    let out = run(dir.path(), &["task", "ls"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("upgrade mindtask"), "{stderr}");
}
