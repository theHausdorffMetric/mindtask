//! `mindtask skill`: the binary prints, installs, and checks the skill that
//! documents it, and detects a stale installed copy (0.15.0 exit test).

mod common;

use std::process::Command;

use common::*;

fn skill_md() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/claude_skill/SKILL.md"
    ))
    .unwrap()
}

#[test]
fn print_is_the_skill_in_the_repository() {
    let dir = tempfile::TempDir::new().unwrap();
    assert_eq!(ok(dir.path(), &["skill", "print"]), skill_md());
}

#[test]
fn install_then_check_and_a_stale_copy_is_detected() {
    let skills = tempfile::TempDir::new().unwrap();
    let dir = skills.path().to_str().unwrap();
    let cwd = skills.path();
    let installed = skills.path().join("mindtask/SKILL.md");

    let err = fails(cwd, &["skill", "check", "--dir", dir], 3);
    assert!(err.contains("no mindtask skill"), "{err}");

    ok(cwd, &["skill", "install", "--dir", dir]);
    assert_eq!(std::fs::read_to_string(&installed).unwrap(), skill_md());
    ok(cwd, &["skill", "check", "--dir", dir]);
    assert!(ok(cwd, &["skill", "install", "--dir", dir]).contains("up to date"));

    let old = skill_md().replacen(
        &format!("documents-version: \"{}\"", env!("CARGO_PKG_VERSION")),
        "documents-version: \"0.8.0\"",
        1,
    );
    std::fs::write(&installed, old).unwrap();
    let err = fails(cwd, &["skill", "check", "--dir", dir], 3);
    assert!(err.contains("stale: it documents 0.8.0"), "{err}");
    assert!(ok(cwd, &["skill", "install", "--dir", dir]).contains("0.8.0 →"));
    ok(cwd, &["skill", "check", "--dir", dir]);
}

#[test]
fn the_default_directory_is_under_home_and_no_project_is_needed() {
    let home = tempfile::TempDir::new().unwrap();
    let out = Command::new(BIN)
        .args(["skill", "install"])
        .current_dir(home.path())
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        home.path()
            .join(".claude/skills/mindtask/SKILL.md")
            .exists()
    );
}
