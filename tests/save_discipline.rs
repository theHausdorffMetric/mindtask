//! One load site, one save site: the project is saved if and only if the
//! command changed it, and the exit status tells the kind of failure.
//!
//! A save replaces the file by rename, so an unchanged inode proves that a
//! command did not write.

mod common;

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use common::*;

fn inode(dir: &Path) -> u64 {
    std::fs::metadata(file_path(dir)).unwrap().ino()
}

/// A project with a little of everything, saved once by the binary.
fn populated() -> tempfile::TempDir {
    let dir = empty_project();
    let d = dir.path();
    std::fs::write(d.join("page.md"), "# page\n").unwrap();
    ok(d, &["concept", "add", "Area", "--description", "about"]);
    ok(d, &["concept", "add", "Sub", "--parent", "1"]);
    ok(
        d,
        &["task", "add", "One", "--concept", "1", "--ref", "page.md"],
    );
    ok(d, &["task", "add", "Two", "--duration", "2"]);
    ok(d, &["depend", "add", "2", "1"]);
    ok(d, &["task", "state", "1", "in_progress"]);
    dir
}

#[test]
fn reads_never_write() {
    let dir = populated();
    let d = dir.path();
    let ino = inode(d);
    for args in [
        &["report"][..],
        &["schedule"],
        &["validate"],
        &["search", "One"],
        &["concept", "ls"],
        &["concept", "tree"],
        &["concept", "show", "1"],
        &["concept", "report", "1"],
        &["task", "ls"],
        &["task", "show", "1"],
        &["ref", "ls"],
        &["export", "dot", "dag"],
        &["config", "timezone"],
        &["config", "wrap-width", "--show"],
    ] {
        ok(d, args);
        assert_eq!(inode(d), ino, "{args:?} rewrote the file");
    }
}

#[test]
fn a_no_op_write_does_not_rewrite_the_file() {
    let dir = populated();
    let d = dir.path();
    let ino = inode(d);
    for args in [
        &["task", "state", "1", "in_progress"][..],
        &["config", "timezone", "Europe/Zurich"],
        &["config", "wrap-width", "--clear"],
        &["link", "1", "1"],
        &["concept", "edit", "1", "--name", "Area"],
        &["task", "edit", "2", "--duration", "2"],
        &["ref", "mv", "absent.md", "other.md"],
    ] {
        ok(d, args);
        assert_eq!(inode(d), ino, "{args:?} rewrote the file");
    }
}

#[test]
fn dry_runs_do_not_write() {
    let dir = populated();
    let d = dir.path();
    ok(d, &["concept", "mv", "2", "--parent", "root"]);
    ok(d, &["concept", "mv", "2", "--before", "1"]);
    let graph = d.join("g.jsonl");
    std::fs::write(
        &graph,
        "{\"type\":\"node\",\"id\":\"N\",\"docs\":2,\"category\":\"c\"}\n\
         {\"type\":\"node\",\"id\":\"M\",\"docs\":2,\"category\":\"c\"}\n\
         {\"type\":\"edge\",\"kind\":\"typed\",\"from\":\"N\",\"to\":\"M\",\"rel\":\"is-a\",\"weight\":1}\n",
    )
    .unwrap();
    let before = file(d);
    let ino = inode(d);
    for args in [
        &["ref", "mv", "page.md", "moved.md", "--dry-run"][..],
        &["concept", "normalize", "--dry-run"],
        &[
            "import",
            graph.to_str().unwrap(),
            "--under",
            "1",
            "--dry-run",
        ],
    ] {
        let out = ok(d, args);
        assert!(!out.is_empty(), "{args:?} reported nothing");
        assert_eq!(inode(d), ino, "{args:?} rewrote the file");
    }
    assert_eq!(file(d), before);

    // The same commands without --dry-run do write.
    ok(d, &["ref", "mv", "page.md", "moved.md"]);
    assert_ne!(inode(d), ino);
    assert!(file(d).contains("moved.md"));
}

#[test]
fn a_real_change_is_saved() {
    let dir = populated();
    let d = dir.path();
    let ino = inode(d);
    ok(d, &["config", "wrap-width", "72"]);
    assert_ne!(inode(d), ino);
    assert_eq!(json(d)["wrap_width"], 72);
}

#[test]
fn a_version_1_file_is_not_restamped_by_a_read() {
    let dir = project_with(r#"{"version":1,"concepts":[],"tasks":[{"id":1,"name":"T"}]}"#);
    let d = dir.path();
    ok(d, &["task", "ls"]);
    ok(d, &["task", "state", "1", "todo"]);
    assert_eq!(
        json(d)["version"],
        1,
        "a no-op must not re-stamp the version"
    );
    ok(d, &["task", "state", "1", "done"]);
    assert_eq!(json(d)["version"], 2, "a real write marks the file current");
}

#[test]
fn exit_status_tells_usage_runtime_and_check_failures_apart() {
    let dir = populated();
    let d = dir.path();
    // 2: usage, from clap.
    fails(d, &["task", "state", "1", "finished"], 2);
    // 1: runtime.
    fails(d, &["task", "show", "99"], 1);
    fails(d, &["depend", "add", "1", "2"], 1);
    // 3: a check failed — a broken ref…
    std::fs::remove_file(d.join("page.md")).unwrap();
    let err = fails(d, &["validate"], 3);
    assert!(err.contains("1 broken ref(s)"), "{err}");
    // …or an invalid structure.
    let bad = project_with(
        r#"{"version":2,"concepts":[],"tasks":[{"id":1,"name":"A","depends_on":[7]}]}"#,
    );
    fails(bad.path(), &["validate"], 3);
    // Operational commands on that file are runtime errors.
    fails(bad.path(), &["task", "ls"], 1);
}
