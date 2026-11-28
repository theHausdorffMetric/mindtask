//! The 0.17.0 exit test: with `--now` fixed, eight everyday questions are
//! each answered by one command (F22), and the answers are the same on every
//! run.

mod common;

use common::*;
use serde_json::{Value, json};

const NOW: &str = "--now=2026-11-28T10:00";

/// Product {1} ─┬─ API {2}     Ops {4}
///              └─ Docs {3}
///
/// 1 Design (done) ─▶ 2 Build (due 11-30, 3 d) ─▶ 3 Test (1 d) ─┐
/// 4 Write docs (due 11-27) ────────────────────────────────────┴─▶ 5 Deploy
/// 6 Monitor (in progress)
fn board() -> tempfile::TempDir {
    let dir = empty_project();
    let d = dir.path();
    for args in [
        &["concept", "add", "Product"][..],
        &["concept", "add", "API", "--parent", "1"],
        &["concept", "add", "Docs", "--parent", "1"],
        &["concept", "add", "Ops"],
        &["task", "add", "Design", "--concept", "2"],
        &[
            "task",
            "add",
            "Build",
            "--concept",
            "2",
            "--due",
            "2026-11-30",
            "--duration",
            "3",
        ],
        &["task", "add", "Test", "--concept", "2", "--duration", "1"],
        &[
            "task",
            "add",
            "Write docs",
            "--concept",
            "3",
            "--due",
            "2026-11-27T17:00",
        ],
        &["task", "add", "Deploy", "--concept", "4"],
        &["task", "add", "Monitor", "--concept", "4"],
        &["task", "state", "1", "done"],
        &["task", "state", "6", "in_progress"],
        &["depend", "add", "2", "1"],
        &["depend", "add", "3", "2"],
        &["depend", "add", "5", "3"],
        &["depend", "add", "5", "4"],
    ] {
        ok(d, args);
    }
    dir
}

fn ids(rows: &Value) -> Vec<u64> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_u64().unwrap())
        .collect()
}

#[test]
fn q1_what_can_i_start_now() {
    let dir = board();
    let v = ok_json(
        dir.path(),
        &[NOW, "task", "ls", "--ready", "--format", "json"],
    );
    assert_eq!(ids(&v["tasks"]), [2, 4, 6]);
}

#[test]
fn q2_what_is_blocked_and_by_what() {
    let dir = board();
    let v = ok_json(
        dir.path(),
        &[NOW, "task", "ls", "--blocked", "--format", "json"],
    );
    assert_eq!(ids(&v["tasks"]), [3, 5]);
    assert_eq!(v["tasks"][0]["blocked_by"], json!([2]));
    assert_eq!(v["tasks"][1]["blocked_by"], json!([3, 4]));
    let text = ok(dir.path(), &[NOW, "task", "ls", "--blocked"]);
    assert!(
        text.lines().next().unwrap().contains("BLOCKED BY"),
        "{text}"
    );
}

#[test]
fn q3_what_is_overdue() {
    let dir = board();
    // Due 27 Nov at 17:00: overdue on the 28th whatever the hour.
    let v = ok_json(
        dir.path(),
        &[NOW, "task", "ls", "--overdue", "--format", "json"],
    );
    assert_eq!(ids(&v["tasks"]), [4]);
    // Still due today — not overdue — late on the day it is due.
    let late = ok_json(
        dir.path(),
        &[
            "--now=2026-11-27T23:59",
            "task",
            "ls",
            "--overdue",
            "--format",
            "json",
        ],
    );
    assert_eq!(ids(&late["tasks"]), Vec::<u64>::new());
}

#[test]
fn q4_what_is_due_this_week() {
    let dir = board();
    let v = ok_json(
        dir.path(),
        &[
            NOW,
            "task",
            "ls",
            "--due-within",
            "7",
            "--sort",
            "due",
            "--format",
            "json",
        ],
    );
    assert_eq!(ids(&v["tasks"]), [4, 2]);
    assert_eq!(v["today"], "2026-11-28");
}

#[test]
fn q5_how_much_is_left_under_a_concept() {
    let dir = board();
    let v = ok_json(dir.path(), &[NOW, "status", "1", "--format", "json"]);
    assert_eq!(v["schema"], "mindtask.status.v1");
    assert_eq!(v["total"]["tasks"], 4);
    assert_eq!(v["total"]["open"], 3);
    assert_eq!(v["total"]["overdue"], 1);
    let rows: Vec<(&str, u64)> = v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["name"].as_str().unwrap(), r["tasks"].as_u64().unwrap()))
        .collect();
    assert_eq!(rows, [("API", 3), ("Docs", 1)]);
}

#[test]
fn q6_how_far_along_is_the_project() {
    let dir = board();
    let text = ok(dir.path(), &[NOW, "status"]);
    assert!(
        text.contains("Tasks: 6 — 1 done (16%), 1 in progress, 4 todo"),
        "{text}"
    );
    assert!(
        text.contains("Open: 5 — 3 ready, 2 blocked, 1 overdue, 0 due today"),
        "{text}"
    );
    assert!(
        text.contains("Next due: Write docs {4} on 2026-11-27 (overdue by 1 day)"),
        "{text}"
    );
    assert!(
        text.contains("Estimates: 2 of 5 open task(s) carry a duration"),
        "{text}"
    );
}

#[test]
fn q7_what_should_i_do_next() {
    let dir = board();
    let v = ok_json(dir.path(), &[NOW, "next", "--format", "json"]);
    assert_eq!(v["schema"], "mindtask.next.v1");
    // In progress first, then by due day.
    assert_eq!(ids(&v["tasks"]), [6, 4, 2]);
    assert_eq!(v["tasks"][1]["due_in_days"], -1);
    assert_eq!(v["tasks"][2]["unblocks"], json!([3]));
    // Durations exist, so estimated tasks carry their slack.
    assert_eq!(v["tasks"][2]["slack"], 0.0);
    assert!(
        v["tasks"][0].get("slack").is_none(),
        "Monitor has no duration"
    );
    assert_eq!(v["blocked"], 2);
}

#[test]
fn q8_what_changed() {
    let dir = board();
    let d = dir.path();
    let before = dir.path().join("before.json");
    std::fs::copy(file_path(d), &before).unwrap();
    ok(d, &["task", "state", "2", "in_progress"]);
    ok(d, &["task", "add", "Announce", "--concept", "4"]);
    let text = ok(d, &["diff", "before.json"]);
    assert_eq!(
        text,
        "Tasks: 1 added, 0 removed, 1 changed\n  \
         + task 7 \"Announce\"\n  \
         ~ task 2 \"Build\": state todo → in_progress\n"
    );
    let v = ok_json(d, &["diff", "before.json", "--format", "json"]);
    assert_eq!(v["schema"], "mindtask.diff.v1");
    assert_eq!(v["tasks"]["changed"][0]["changes"][0]["new"], "in_progress");
    assert_eq!(ok(d, &["diff", ".mindtask.json"]), "No differences.\n");
}

#[test]
fn a_fixed_clock_gives_the_same_answer_every_run() {
    let dir = board();
    for cmd in [
        &["next"][..],
        &["status"],
        &["task", "ls", "--group", "due"],
    ] {
        let args: Vec<&str> = std::iter::once(NOW).chain(cmd.iter().copied()).collect();
        assert_eq!(ok(dir.path(), &args), ok(dir.path(), &args));
    }
}

#[test]
fn grouping_by_due_titles_each_bucket() {
    let dir = board();
    let text = ok(dir.path(), &[NOW, "task", "ls", "--group", "due"]);
    let titles: Vec<&str> = text.lines().filter(|l| l.starts_with("── ")).collect();
    assert_eq!(
        titles,
        [
            "── Overdue (1)",
            "── Due in the next 7 days (1)",
            "── No due date (3)"
        ]
    );
}

#[test]
fn a_concept_filter_takes_the_subtree() {
    let dir = board();
    let v = ok_json(
        dir.path(),
        &[
            "task",
            "ls",
            "--concept",
            "1",
            "--state",
            "all",
            "--format",
            "json",
        ],
    );
    assert_eq!(ids(&v["tasks"]), [1, 2, 3, 4]);
    let err = fails(dir.path(), &["task", "ls", "--concept", "9"], 1);
    assert!(err.contains("concept 9 not found"), "{err}");
}

#[test]
fn task_show_says_where_the_due_date_stands() {
    let dir = board();
    let out = ok(dir.path(), &[NOW, "task", "show", "4"]);
    assert!(out.contains("(overdue by 1 day)"), "{out}");
    let out = ok(dir.path(), &[NOW, "task", "show", "2"]);
    assert!(out.contains("(due in 2 days)"), "{out}");
}

#[test]
fn a_bad_now_is_refused() {
    let dir = board();
    let err = fails(dir.path(), &["--now", "soon", "next"], 1);
    assert!(err.contains("invalid --now"), "{err}");
}
