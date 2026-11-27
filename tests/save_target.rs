//! What a save leaves behind (finding F4 of the 0.14.0 review): a symlinked
//! project file stays a symlink and its target is updated, the file keeps its
//! group, and temp files of killed saves are swept.

mod common;

use std::os::unix::fs::MetadataExt;
use std::process::{Command, Stdio};

use common::*;

#[test]
fn a_save_through_a_symlink_updates_the_target_and_keeps_the_link() {
    let dir = empty_project();
    let d = dir.path();
    let real = file_path(d);
    let link_dir = tempfile::TempDir::new().unwrap();
    let link = link_dir.path().join(".mindtask.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    ok(link_dir.path(), &["task", "add", "Via link"]);
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(
        file(d).contains("Via link"),
        "the real file was not updated"
    );
    // The temp file went next to the real file, not next to the link.
    assert_eq!(std::fs::read_dir(link_dir.path()).unwrap().count(), 1);
}

#[test]
fn writers_through_a_link_and_the_real_path_share_one_lock() {
    let dir = empty_project();
    let d = dir.path();
    let link_dir = tempfile::TempDir::new().unwrap();
    std::os::unix::fs::symlink(file_path(d), link_dir.path().join(".mindtask.json")).unwrap();
    let children: Vec<_> = (0..30)
        .map(|i| {
            let cwd = if i % 2 == 0 { d } else { link_dir.path() };
            Command::new(BIN)
                .args(["task", "add", &format!("T{i}")])
                .current_dir(cwd)
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(json(d)["tasks"].as_array().unwrap().len(), 30);
    assert!(!link_dir.path().join(".mindtask.json.lock").exists());
}

/// A group of this account other than the one new files get, if any.
fn other_group(current: u32) -> Option<u32> {
    let out = Command::new("id").arg("-G").output().ok()?;
    String::from_utf8(out.stdout)
        .ok()?
        .split_whitespace()
        .filter_map(|g| g.parse().ok())
        .find(|&g| g != current)
}

#[test]
fn a_save_keeps_the_files_group() {
    let dir = empty_project();
    let d = dir.path();
    let path = file_path(d);
    let current = std::fs::metadata(&path).unwrap().gid();
    let Some(group) = other_group(current) else {
        eprintln!("skipped: this account is in one group only");
        return;
    };
    std::os::unix::fs::chown(&path, None, Some(group)).unwrap();
    ok(d, &["task", "add", "T"]);
    assert_eq!(std::fs::metadata(&path).unwrap().gid(), group);
}

#[test]
fn temp_files_of_killed_saves_are_swept_and_others_left_alone() {
    let dir = empty_project();
    let d = dir.path();
    let stale = d.join(".mindtask.json.a1B2c3.tmp");
    let unrelated = [
        d.join(".mindtask.json.notes.tmp"), // not six random characters
        d.join(".tmpXYZ123"),               // a 0.14 temp file: not ours to judge
        d.join("other.json.a1B2c3.tmp"),    // another project file's
    ];
    std::fs::write(&stale, "{").unwrap();
    for f in &unrelated {
        std::fs::write(f, "x").unwrap();
    }
    ok(d, &["task", "add", "T"]);
    assert!(!stale.exists(), "stale temp file kept");
    for f in &unrelated {
        assert!(f.exists(), "{} was removed", f.display());
    }
    // A normal save leaves no temp file of its own.
    let leftovers: Vec<_> = std::fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".mindtask.json.") && n.ends_with(".tmp") && n.len() == 25)
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}
