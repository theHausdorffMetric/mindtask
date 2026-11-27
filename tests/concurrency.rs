//! Concurrent writers queue on the write lock instead of losing updates
//! (finding F1 of the 0.14.0 review). The exit test of 0.15.0: 50 parallel
//! `task add` calls leave 50 tasks with 50 distinct IDs.

mod common;

use std::collections::BTreeSet;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::*;

fn spawn(dir: &std::path::Path, args: &[&str]) -> std::process::Child {
    Command::new(BIN)
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn task_ids(dir: &std::path::Path) -> Vec<u64> {
    json(dir)["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_u64().unwrap())
        .collect()
}

#[test]
fn fifty_parallel_adds_keep_fifty_tasks_with_distinct_ids() {
    let dir = empty_project();
    let d = dir.path();
    let names: Vec<String> = (0..50).map(|i| format!("Parallel {i}")).collect();
    let children: Vec<_> = names
        .iter()
        .map(|n| spawn(d, &["task", "add", n]))
        .collect();
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let ids = task_ids(d);
    assert_eq!(ids.len(), 50, "lost updates");
    assert_eq!(
        ids.iter().collect::<BTreeSet<_>>().len(),
        50,
        "duplicate IDs"
    );
    assert_eq!(ids.iter().max(), Some(&50));
    let stored: BTreeSet<String> = json(d)["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(stored, names.into_iter().collect());
    ok(d, &["validate"]);
}

#[test]
fn parallel_writers_of_different_kinds_all_land() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["concept", "add", "Root"]);
    for i in 0..10 {
        ok(d, &["task", "add", &format!("T{i}")]);
    }
    let mut children = Vec::new();
    for i in 1..=10 {
        let id = i.to_string();
        children.push(spawn(d, &["task", "state", &id, "done"]));
        children.push(spawn(d, &["link", &id, "1"]));
        children.push(spawn(
            d,
            &["concept", "add", &format!("C{i}"), "--parent", "1"],
        ));
    }
    for child in children {
        assert!(child.wait_with_output().unwrap().status.success());
    }
    let p = json(d);
    let tasks = p["tasks"].as_array().unwrap();
    assert!(tasks.iter().all(|t| t["state"] == "done"));
    assert!(
        tasks
            .iter()
            .all(|t| t["concepts"] == serde_json::json!([1]))
    );
    assert_eq!(p["concepts"].as_array().unwrap().len(), 11);
}

/// Hold the write lock from the test process, as another writer would.
fn hold_lock(dir: &std::path::Path) -> std::fs::File {
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".mindtask.json.lock"))
        .unwrap();
    lock.lock().unwrap();
    lock
}

#[test]
fn a_writer_waits_for_the_lock_and_then_proceeds() {
    let dir = empty_project();
    let d = dir.path();
    let lock = hold_lock(d);
    let mut child = spawn(d, &["task", "add", "Patient"]);
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        child.try_wait().unwrap().is_none(),
        "did not wait for the lock"
    );
    assert!(task_ids(d).is_empty());
    drop(lock);
    assert!(child.wait().unwrap().success());
    assert_eq!(task_ids(d), [1]);
}

#[test]
fn a_writer_gives_up_after_the_wait_and_changes_nothing() {
    let dir = empty_project();
    let d = dir.path();
    let before = file(d);
    let _lock = hold_lock(d);
    let started = Instant::now();
    let out = Command::new(BIN)
        .args(["task", "add", "Impatient"])
        .current_dir(d)
        .env("MINDTASK_LOCK_WAIT_MS", "200")
        .output()
        .unwrap();
    assert!(started.elapsed() >= Duration::from_millis(200));
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("another mindtask command is writing"), "{err}");
    assert!(out.stdout.is_empty());
    assert_eq!(file(d), before);
}

#[test]
fn readers_do_not_wait_for_a_writer() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "T"]);
    let _lock = hold_lock(d);
    let started = Instant::now();
    ok(d, &["task", "ls"]);
    ok(d, &["report"]);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn reads_work_in_a_read_only_checkout() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "T"]);
    std::fs::remove_file(d.join(".mindtask.json.lock")).unwrap();
    let mut perms = std::fs::metadata(d).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o500);
    std::fs::set_permissions(d, perms.clone()).unwrap();
    let read = run(d, &["task", "ls"]);
    let write = run(d, &["task", "add", "U"]);
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o700);
    std::fs::set_permissions(d, perms).unwrap();
    assert!(
        read.status.success(),
        "{}",
        String::from_utf8_lossy(&read.stderr)
    );
    if !write.status.success() {
        // Not root: the write is refused, at the lock, with a clear message.
        let err = String::from_utf8_lossy(&write.stderr);
        assert!(err.contains("cannot take the write lock"), "{err}");
    }
}
