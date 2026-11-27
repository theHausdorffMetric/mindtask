//! Input and file boundaries (findings F8, F9, F14 of the 0.14.0 review):
//! due dates with offsets mean the instant they name, contradictions and
//! unknown zones are refused, and a file with an unknown project zone or a
//! stale stored offset can be repaired through the CLI.

mod common;

use common::*;

fn due_of(dir: &std::path::Path) -> String {
    json(dir)["tasks"][0]["due"].as_str().unwrap().to_string()
}

#[test]
fn a_due_date_with_an_offset_or_z_is_that_instant() {
    let dir = empty_project(); // Europe/Zurich
    let d = dir.path();
    ok(d, &["task", "add", "T"]);
    ok(d, &["task", "due", "1", "2026-12-01T10:00+05:00"]);
    assert_eq!(due_of(d), "2026-12-01T06:00:00+01:00[Europe/Zurich]");
    ok(d, &["task", "due", "1", "2026-12-01T10:00Z"]);
    assert_eq!(due_of(d), "2026-12-01T11:00:00+01:00[Europe/Zurich]");
    ok(d, &["task", "add", "U", "--due", "2026-07-01T09:00-04:00"]);
    assert_eq!(
        json(d)["tasks"][1]["due"],
        "2026-07-01T15:00:00+02:00[Europe/Zurich]"
    );
}

#[test]
fn unknown_zones_and_contradictions_are_refused_unchanged() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "T", "--due", "2026-12-01"]);
    let before = file(d);
    for bad in [
        "2026-12-01T10:00[Europe/Zurch]",
        "2026-12-01T10:00+05:00[Europe/Zurich]",
    ] {
        let err = fails(d, &["task", "due", "1", bad], 1);
        assert!(err.contains("invalid due date"), "{bad}: {err}");
        assert_eq!(file(d), before, "{bad} changed the file");
    }
}

#[test]
fn an_unknown_project_zone_is_repaired_with_config_timezone() {
    let dir = project_with(
        r#"{"version":2,"timezone":"Europe/Zurch","concepts":[],"tasks":[{"id":1,"name":"T"}]}"#,
    );
    let d = dir.path();
    let err = fails(d, &["task", "ls"], 1);
    assert!(err.contains("mindtask config timezone"), "no hint: {err}");
    fails(d, &["validate"], 3);
    ok(d, &["config", "timezone", "Europe/Zurich"]);
    ok(d, &["validate"]);
    ok(d, &["task", "ls"]);
}

#[test]
fn config_timezone_still_refuses_a_structurally_broken_file() {
    let dir = project_with(
        r#"{"version":2,"timezone":"Europe/Zurch","concepts":[],"tasks":[{"id":1,"name":"T","depends_on":[9]}]}"#,
    );
    let err = fails(dir.path(), &["config", "timezone", "Europe/Zurich"], 1);
    assert!(err.contains("is invalid"), "{err}");
}

const STALE: &str = r#"{"version":2,"timezone":"Europe/Zurich","concepts":[],"tasks":[{"id":1,"name":"T","due":"2026-12-01T10:00:00+05:00[Europe/Zurich]"},{"id":2,"name":"U"}]}"#;

#[test]
fn a_stale_offset_loads_by_local_time_and_validate_shows_the_repair() {
    let dir = project_with(STALE);
    let d = dir.path();
    // Operational commands work: the date reads as 10:00 local.
    let shown = ok(d, &["task", "show", "1"]);
    assert!(shown.contains("2026-12-01T10:00:00+01:00"), "{shown}");

    let out = run(d, &["validate"]);
    assert_eq!(out.status.code(), Some(3));
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(report.contains("1 due date(s)"), "{report}");
    assert!(report.contains("task 1: 2026-12-01T10:00:00+05:00[Europe/Zurich]"));
    let repair = report
        .lines()
        .find_map(|l| l.trim().strip_prefix("mindtask "))
        .expect("a repair command");
    // Run the printed repair, a `&&` of two mindtask commands.
    for cmd in repair.split(" && mindtask ") {
        let args: Vec<String> = cmd
            .split_whitespace()
            .map(|a| a.trim_matches('\'').to_string())
            .collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        ok(d, &args);
    }
    ok(d, &["validate"]);
    assert_eq!(due_of(d), "2026-12-01T10:00:00+01:00[Europe/Zurich]");
}

#[test]
fn any_real_change_rewrites_a_stale_offset() {
    let dir = project_with(STALE);
    let d = dir.path();
    ok(d, &["task", "state", "2", "done"]);
    assert_eq!(due_of(d), "2026-12-01T10:00:00+01:00[Europe/Zurich]");
    ok(d, &["validate"]);
}

#[test]
fn durations_are_capped_at_a_hundred_years() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "Long", "--duration", "36500"]);
    let err = fails(d, &["task", "add", "Too long", "--duration", "36501"], 2);
    assert!(err.contains("from 0 to 36500"), "{err}");
    fails(d, &["task", "edit", "1", "--duration", "1e9"], 2);
}
