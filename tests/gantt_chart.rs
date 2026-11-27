//! `export plantuml gantt` (0.16.0 exit test): no chart has a bar for a
//! task without a duration, the mode follows the data unless `--by` says
//! otherwise, and what the chart leaves out is counted on stderr.

mod common;

use std::collections::HashSet;

use common::*;

/// IDs of the tasks drawn as bars (`[…] as [tN] lasts …`).
fn bars(chart: &str) -> Vec<u64> {
    chart
        .lines()
        .filter(|l| l.contains("] lasts "))
        .map(|l| {
            let alias = l.split(" as [t").nth(1).unwrap();
            alias.split(']').next().unwrap().parse().unwrap()
        })
        .collect()
}

/// IDs of the tasks in the project file that carry a positive duration.
fn estimated(dir: &std::path::Path) -> HashSet<u64> {
    json(dir)["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["duration"].as_f64().is_some_and(|d| d > 0.0))
        .map(|t| t["id"].as_u64().unwrap())
        .collect()
}

#[test]
fn no_bar_for_an_unestimated_task_on_either_board() {
    for fixture in ["board-tracker.json", "board-small.json"] {
        let dir = fixture_project(fixture);
        let d = dir.path();
        let estimated = estimated(d);
        for by in [&[][..], &["--by", "schedule"], &["--by", "due"]] {
            let mut args = vec!["export", "plantuml", "gantt"];
            args.extend_from_slice(by);
            let out = run(d, &args);
            if !out.status.success() {
                // Only a basis the board has no data for may fail.
                let err = String::from_utf8_lossy(&out.stderr);
                assert!(err.contains("nothing to chart"), "{fixture} {by:?}: {err}");
                continue;
            }
            let chart = String::from_utf8(out.stdout).unwrap();
            for id in bars(&chart) {
                assert!(
                    estimated.contains(&id),
                    "{fixture} {by:?}: task {id} has no duration but is a bar\n{chart}"
                );
            }
            let note = String::from_utf8_lossy(&out.stderr);
            assert!(
                note.contains("not on the chart"),
                "{fixture} {by:?}: {note}"
            );
        }
    }
}

#[test]
fn the_mode_follows_the_data_and_by_overrides_it() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "Plain"]);
    let err = fails(d, &["export", "plantuml", "gantt"], 1);
    assert!(err.contains("nothing to chart"), "{err}");

    ok(d, &["task", "add", "Due", "--due", "2026-03-10"]);
    let chart = ok(d, &["export", "plantuml", "gantt"]);
    assert!(
        chart.contains("[Due] as [t2] happens 2026-03-10"),
        "{chart}"
    );

    ok(
        d,
        &[
            "task",
            "add",
            "Work",
            "--duration",
            "1.5",
            "--due",
            "2026-03-12",
        ],
    );
    let chart = ok(d, &["export", "plantuml", "gantt"]);
    assert!(
        chart.contains("[Work] as [t3] lasts 1 day and 12 hours\n"),
        "{chart}"
    );
    assert!(!chart.contains("[Due]"), "{chart}");
    let by_due = ok(d, &["export", "plantuml", "gantt", "--by", "due"]);
    assert!(
        by_due.contains("[Work] as [t3] lasts 1 day and 12 hours and ends 2026-03-12"),
        "{by_due}"
    );

    let err = fails(d, &["export", "plantuml", "tree", "--by", "due"], 1);
    assert!(err.contains("--by applies to gantt only"), "{err}");
    let err = fails(d, &["export", "plantuml", "gantt", "1"], 1);
    assert!(err.contains("do not take a root"), "{err}");
    let err = fails(d, &["export", "plantuml", "gantt", "--by", "soon"], 2);
    assert!(err.contains("schedule") && err.contains("due"), "{err}");
}

#[test]
fn stdout_stays_a_clean_diagram_when_there_are_notes() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "A", "--duration", "0.1"]);
    ok(d, &["task", "add", "B"]);
    let out = run(d, &["export", "plantuml", "gantt"]);
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stdout.starts_with("@startgantt\n"), "{stdout}");
    assert!(stdout.ends_with("@endgantt\n"), "{stdout}");
    assert_eq!(
        stderr,
        "note: 1 task without a duration is not on the chart\n\
         note: rounded to the hour: the duration of task 1\n"
    );
}
