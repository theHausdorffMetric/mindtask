//! Refs that cite real files (0.16.0, F17): percent-encoded names resolve,
//! `ref mv --prefix` follows a moved directory, and a target that cannot be
//! checked is not called missing.

mod common;

use common::*;

#[test]
fn a_percent_encoded_ref_finds_its_file() {
    let dir = empty_project();
    let d = dir.path();
    std::fs::write(d.join("My Notes.md"), "").unwrap();
    ok(d, &["task", "add", "T", "--ref", "My%20Notes.md#intro"]);
    assert_eq!(ok(d, &["validate"]), "Project is valid.\n");
    let ls = ok(d, &["ref", "ls"]);
    assert!(
        ls.contains("My%20Notes.md#intro") && ls.contains("ok"),
        "{ls}"
    );
}

#[test]
fn ref_mv_prefix_follows_a_moved_directory() {
    let dir = empty_project();
    let d = dir.path();
    ok(
        d,
        &[
            "task",
            "add",
            "T",
            "--ref",
            "wiki/a.md",
            "--ref",
            "wiki/sub/b.md#h",
        ],
    );
    ok(
        d,
        &[
            "concept",
            "add",
            "C",
            "--ref",
            "wikis/c.md",
            "--ref",
            "wiki",
        ],
    );

    let dry = ok(
        d,
        &["ref", "mv", "--prefix", "wiki", "docs/kb", "--dry-run"],
    );
    assert!(dry.starts_with("Would rewrite 3 ref(s)"), "{dry}");
    assert!(
        dry.contains("wiki/sub/b.md#h -> docs/kb/sub/b.md#h"),
        "{dry}"
    );
    assert_eq!(json(d)["tasks"][0]["refs"][0], "wiki/a.md");

    ok(d, &["ref", "mv", "--prefix", "wiki/", "docs/kb/"]);
    let file = json(d);
    assert_eq!(
        file["tasks"][0]["refs"],
        serde_json::json!(["docs/kb/a.md", "docs/kb/sub/b.md#h"])
    );
    // Whole segments only: wikis/ is another directory.
    assert_eq!(
        file["concepts"][0]["refs"],
        serde_json::json!(["wikis/c.md", "docs/kb"])
    );

    // Without --prefix only the exact path moves.
    let out = ok(d, &["ref", "mv", "docs/kb", "kb"]);
    assert!(out.starts_with("Rewrote 1 ref(s)"), "{out}");
}

#[test]
fn a_prefix_rewrite_that_would_store_a_bad_ref_changes_nothing() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "T", "--ref", "wiki/a.md"]);
    let before = file(d);
    let err = fails(d, &["ref", "mv", "--prefix", "wiki", "/abs"], 1);
    assert!(err.contains("absolute"), "{err}");
    assert_eq!(file(d), before);
}

#[cfg(unix)]
#[test]
fn a_target_that_cannot_be_checked_is_not_called_missing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = empty_project();
    let d = dir.path();
    std::fs::create_dir(d.join("locked")).unwrap();
    std::fs::write(d.join("locked/page.md"), "").unwrap();
    ok(d, &["task", "add", "T", "--ref", "locked/page.md"]);
    std::fs::set_permissions(d.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let searchable = std::fs::metadata(d.join("locked/page.md")).is_ok();
    let out = run(d, &["validate"]);
    let ls = run(d, &["ref", "ls", "--broken"]);
    std::fs::set_permissions(d.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
    if searchable {
        return; // running as root: nothing is denied
    }
    assert_eq!(out.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("1 ref(s) could not be checked"), "{stdout}");
    assert!(stdout.contains("(permission denied)"), "{stdout}");
    assert!(!stdout.contains("broken ref"), "{stdout}");
    let ls = String::from_utf8_lossy(&ls.stdout);
    assert!(ls.contains("permission denied"), "{ls}");
}
