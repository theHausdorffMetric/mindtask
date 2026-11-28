//! Fewer invocations (0.17.0, F24): lists of IDs, dependencies at creation,
//! chains, estimates in one go, and `--append`. A command over several IDs
//! is all or nothing.

mod common;

use common::*;
use serde_json::json;

fn three_tasks() -> tempfile::TempDir {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["concept", "add", "Area"]);
    for name in ["A", "B", "C"] {
        ok(d, &["task", "add", name]);
    }
    dir
}

#[test]
fn one_command_sets_several_tasks() {
    let dir = three_tasks();
    let d = dir.path();
    let out = ok(d, &["task", "state", "1,3", "done"]);
    assert_eq!(out, "Set 1 state to done\nSet 3 state to done\n");
    ok(d, &["task", "due", "2,3", "2026-12-24"]);
    ok(d, &["link", "1,2,3", "1"]);
    let file = json(d);
    let tasks = file["tasks"].as_array().unwrap();
    assert_eq!(tasks[0]["state"], "done");
    assert_eq!(tasks[1]["state"], "todo");
    assert!(tasks[1]["due"].as_str().unwrap().starts_with("2026-12-24"));
    assert!(tasks.iter().all(|t| t["concepts"] == json!([1])));
    ok(d, &["unlink", "1,2", "1"]);
    assert_eq!(json(d)["tasks"][2]["concepts"], json!([1]));
}

#[test]
fn a_list_with_one_bad_id_changes_nothing_and_prints_only_the_error() {
    let dir = three_tasks();
    let d = dir.path();
    let before = file(d);
    for args in [
        &["task", "state", "1,9,2", "done"][..],
        &["task", "rm", "1,9"],
        &["task", "due", "1,9", "2026-12-01"],
        &["link", "1,9", "1"],
        &["depend", "add", "3", "1,9"],
    ] {
        let out = run(d, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?} printed {:?}", out.stdout);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("task 9 not found"),
            "{args:?}"
        );
        assert_eq!(file(d), before, "{args:?} changed the file");
    }
}

#[test]
fn dependencies_at_creation_and_in_chains() {
    let dir = three_tasks();
    let d = dir.path();
    let out = ok(
        d,
        &["task", "add", "D", "--depends-on", "1,2", "--concept", "1"],
    );
    assert_eq!(
        out,
        "Added task 4 \"D\" (linked to concept(s) 1; depends on 1, 2)\n"
    );
    ok(d, &["depend", "chain", "1", "2", "3"]);
    let file = json(d);
    assert_eq!(file["tasks"][1]["depends_on"], json!([1]));
    assert_eq!(file["tasks"][2]["depends_on"], json!([2]));
    assert_eq!(file["tasks"][3]["depends_on"], json!([1, 2]));

    // A chain that would close a cycle adds none of its links.
    let before = self::file(d);
    let err = fails(d, &["depend", "chain", "4", "3", "1"], 1);
    assert!(err.contains("cycle"), "{err}");
    assert_eq!(self::file(d), before);

    let err = fails(d, &["task", "add", "E", "--depends-on", "7"], 1);
    assert!(err.contains("task 7 not found"), "{err}");
    assert_eq!(self::file(d), before);
    fails(d, &["depend", "chain", "1"], 2);
}

#[test]
fn estimates_in_one_go() {
    let dir = three_tasks();
    let d = dir.path();
    ok(d, &["task", "estimate", "1=2", "2=0.5"]);
    let out = ok(d, &["task", "estimate", "1=-", "3=0"]);
    assert_eq!(out, "Cleared duration for 1\nSet 3 duration to 0 days\n");
    let file = json(d);
    assert!(file["tasks"][0].get("duration").is_none());
    assert_eq!(file["tasks"][1]["duration"], 0.5);
    assert_eq!(file["tasks"][2]["duration"], 0.0);

    let err = fails(d, &["task", "estimate", "2=1", "2=3"], 1);
    assert!(err.contains("estimated twice"), "{err}");
    fails(d, &["task", "estimate", "2"], 2);
    fails(d, &["task", "estimate", "2=-1"], 2);
}

#[test]
fn append_adds_a_paragraph_to_the_description() {
    let dir = three_tasks();
    let d = dir.path();
    ok(d, &["task", "edit", "1", "--append", "2026-11-28: started"]);
    ok(
        d,
        &["task", "edit", "1", "--append", "2026-11-29: half done"],
    );
    assert_eq!(
        json(d)["tasks"][0]["description"],
        "2026-11-28: started\n\n2026-11-29: half done"
    );
    fails(
        d,
        &["task", "edit", "1", "--append", "x", "--description", "y"],
        2,
    );
}

#[test]
fn task_show_takes_a_list() {
    let dir = three_tasks();
    let out = ok(dir.path(), &["task", "show", "1,3"]);
    assert!(out.contains("Name:        A\n"), "{out}");
    assert!(out.contains("\n\nID:          3\n"), "{out}");
    let out = run(dir.path(), &["task", "show", "1,9"]);
    assert!(out.stdout.is_empty());
}
