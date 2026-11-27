//! Every read command, in every format, on the two synthetic boards shaped like
//! the real project files (`tests/fixtures/generate-boards.sh`).

mod common;

use common::*;

const BOARDS: &[&str] = &["board-tracker.json", "board-small.json"];

#[test]
fn every_listing_succeeds_in_every_format() {
    for board in BOARDS {
        let dir = fixture_project(board);
        let d = dir.path();
        ok(d, &["validate"]);
        for cmd in [
            &["report"][..],
            &["report", "--state", "all", "-d=short"],
            &["task", "ls", "--state", "all", "-d"],
            &["concept", "tree", "-d"],
        ] {
            for format in ["text", "md", "json"] {
                let mut args = cmd.to_vec();
                args.extend(["--format", format]);
                let out = ok(d, &args);
                assert!(!out.is_empty(), "{board} {args:?}");
                if format == "json" {
                    serde_json::from_str::<serde_json::Value>(&out)
                        .unwrap_or_else(|e| panic!("{board} {args:?}: {e}"));
                }
            }
        }
        for args in [
            &["concept", "ls"][..],
            &["concept", "show", "1"],
            &["concept", "report", "1", "--state", "all"],
            &["task", "show", "1"],
            &["search", "step", "-d"],
            &["ref", "ls"],
            &["export", "plantuml", "tree"],
            &["export", "plantuml", "wbs"],
            &["export", "plantuml", "dag"],
            &["export", "dot", "tree"],
            &["export", "dot", "dag"],
        ] {
            ok(d, args);
        }
    }
}

#[test]
fn schedule_on_the_boards() {
    // The tracker has no estimates: nothing to schedule, said plainly.
    let dir = fixture_project("board-tracker.json");
    let out = ok(dir.path(), &["schedule"]);
    assert!(out.contains("nothing to schedule"), "{out}");

    // The small board has one estimate among 34 tasks.
    let dir = fixture_project("board-small.json");
    let view = ok_json(dir.path(), &["schedule", "--format", "json"]);
    assert_eq!(view["duration"], 3.0);
    ok(dir.path(), &["schedule", "--format", "md"]);
}

#[test]
fn a_write_that_changes_nothing_keeps_the_bytes() {
    for board in BOARDS {
        let dir = fixture_project(board);
        let d = dir.path();
        // Normalise the fixture through one save first (key order, newline).
        ok(d, &["task", "state", "1", "todo"]);
        let before = file(d);
        ok(d, &["task", "state", "1", "todo"]);
        assert_eq!(file(d), before, "{board}");
    }
}
