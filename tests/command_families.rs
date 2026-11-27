//! Binary-level tests for the command families that had none before 0.15.0:
//! `config`, `depend`, `link`/`unlink`, `task due`, `task rm`, plus the
//! thinly covered `concept rm/edit/show`, `export`, and `import`.

mod common;

use common::*;

#[test]
fn config_timezone_shows_sets_and_refuses_unknown_zones() {
    let dir = empty_project();
    let d = dir.path();
    assert_eq!(ok(d, &["config", "timezone"]), "Timezone: Europe/Zurich\n");
    ok(d, &["config", "timezone", "America/New_York"]);
    assert_eq!(json(d)["timezone"], "America/New_York");

    let before = file(d);
    let err = fails(d, &["config", "timezone", "Mars/Base"], 1);
    assert!(err.contains("invalid timezone 'Mars/Base'"), "{err}");
    assert_eq!(file(d), before, "a refused value must not touch the file");
}

#[test]
fn config_wrap_width_sets_shows_and_clears() {
    let dir = empty_project();
    let d = dir.path();
    assert!(ok(d, &["config", "wrap-width"]).contains("not set"));
    ok(d, &["config", "wrap-width", "60"]);
    assert_eq!(json(d)["wrap_width"], 60);
    assert_eq!(
        ok(d, &["config", "wrap-width", "--show"]),
        "Wrap width: 60\n"
    );
    ok(d, &["config", "wrap-width", "--clear"]);
    assert!(json(d).get("wrap_width").is_none());
}

#[test]
fn depend_add_and_rm_with_their_refusals() {
    let dir = empty_project();
    let d = dir.path();
    for n in ["A", "B", "C"] {
        ok(d, &["task", "add", n]);
    }
    ok(d, &["depend", "add", "2", "1"]);
    ok(d, &["depend", "add", "3", "2"]);
    assert_eq!(json(d)["tasks"][2]["depends_on"], serde_json::json!([2]));

    let before = file(d);
    for (args, why) in [
        (["depend", "add", "1", "3"], "would create a cycle"),
        (["depend", "add", "1", "1"], "cannot depend on itself"),
        (["depend", "add", "2", "1"], "duplicate dependency"),
        (["depend", "add", "2", "9"], "task 9 not found"),
        (["depend", "rm", "1", "2"], "does not depend on"),
    ] {
        let err = fails(d, &args, 1);
        assert!(err.contains(why), "{args:?}: {err}");
        assert_eq!(file(d), before, "{args:?} touched the file");
    }

    ok(d, &["depend", "rm", "3", "2"]);
    assert!(json(d)["tasks"][2].get("depends_on").is_none());
}

#[test]
fn link_and_unlink() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["concept", "add", "X"]);
    ok(d, &["concept", "add", "Y"]);
    ok(d, &["task", "add", "T"]);
    ok(d, &["link", "1", "1"]);
    ok(d, &["link", "1", "2"]);
    assert_eq!(json(d)["tasks"][0]["concepts"], serde_json::json!([1, 2]));

    assert!(fails(d, &["link", "1", "9"], 1).contains("concept 9 not found"));
    assert!(fails(d, &["link", "9", "1"], 1).contains("task 9 not found"));

    ok(d, &["unlink", "1", "1"]);
    assert_eq!(json(d)["tasks"][0]["concepts"], serde_json::json!([2]));
    assert!(fails(d, &["unlink", "1", "1"], 1).contains("not linked"));
}

#[test]
fn task_due_sets_clears_and_refuses_bad_dates() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["task", "add", "T"]);
    ok(d, &["task", "due", "1", "2026-12-01"]);
    assert_eq!(
        json(d)["tasks"][0]["due"],
        "2026-12-01T00:00:00+01:00[Europe/Zurich]"
    );
    ok(
        d,
        &["task", "due", "1", "2026-12-01T09:30[America/New_York]"],
    );
    assert_eq!(
        json(d)["tasks"][0]["due"],
        "2026-12-01T09:30:00-05:00[America/New_York]"
    );
    let err = fails(d, &["task", "due", "1", "next week"], 1);
    assert!(err.contains("invalid due date"), "{err}");
    ok(d, &["task", "due", "1", "--clear"]);
    assert!(json(d)["tasks"][0].get("due").is_none());
}

#[test]
fn task_rm_removes_the_task_and_every_dependency_on_it() {
    let dir = empty_project();
    let d = dir.path();
    for n in ["A", "B", "C"] {
        ok(d, &["task", "add", n]);
    }
    ok(d, &["depend", "add", "2", "1"]);
    ok(d, &["depend", "add", "3", "1"]);
    ok(d, &["task", "rm", "1"]);
    let p = json(d);
    assert_eq!(p["tasks"].as_array().unwrap().len(), 2);
    assert!(
        p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t.get("depends_on").is_none())
    );
    ok(d, &["validate"]);
    assert!(fails(d, &["task", "rm", "1"], 1).contains("task 1 not found"));
}

#[test]
fn concept_rm_refuses_parents_and_linked_concepts() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["concept", "add", "Parent"]);
    ok(d, &["concept", "add", "Child", "--parent", "1"]);
    ok(d, &["task", "add", "T", "--concept", "2"]);
    assert!(fails(d, &["concept", "rm", "1"], 1).contains("child concepts"));
    assert!(fails(d, &["concept", "rm", "2"], 1).contains("tasks reference it: 1"));
    ok(d, &["unlink", "1", "2"]);
    ok(d, &["concept", "rm", "2"]);
    ok(d, &["concept", "rm", "1"]);
    assert!(json(d)["concepts"].as_array().unwrap().is_empty());
}

#[test]
fn concept_edit_and_show() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["concept", "add", "Old", "--description", "first"]);
    ok(d, &["concept", "edit", "1", "--name", "  New  "]);
    let shown = ok(d, &["concept", "show", "1"]);
    assert!(shown.contains("New") && shown.contains("first"), "{shown}");
    ok(d, &["concept", "edit", "1", "--clear-description"]);
    assert!(json(d)["concepts"][0].get("description").is_none());
    assert!(fails(d, &["concept", "edit", "1", "--name", ""], 1).contains("empty"));
    assert!(fails(d, &["concept", "show", "7"], 1).contains("concept 7 not found"));
}

#[test]
fn every_export_renders_the_sample_fixture() {
    let dir = fixture_project("sample.json");
    let d = dir.path();
    for (fmt, kind, opener) in [
        ("plantuml", "tree", "@startmindmap"),
        ("plantuml", "wbs", "@startwbs"),
        ("plantuml", "dag", "@startuml"),
        ("plantuml", "gantt", "@startgantt"),
        ("dot", "tree", "digraph"),
        ("dot", "dag", "digraph"),
    ] {
        let out = ok(d, &["export", fmt, kind]);
        assert!(out.starts_with(opener), "{fmt} {kind}: {out}");
    }
    assert_eq!(run(d, &["export", "dot", "gantt"]).status.code(), Some(1));
    assert_eq!(
        run(d, &["export", "mermaid", "tree"]).status.code(),
        Some(1)
    );
}

#[test]
fn import_from_a_file_merges_and_dry_run_writes_nothing() {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["concept", "add", "Taxonomy"]);
    let graph = d.join("graph.jsonl");
    std::fs::write(
        &graph,
        r#"{"type":"node","id":"Child","docs":3,"category":"c"}
{"type":"node","id":"Parent","docs":9,"category":"c"}
{"type":"edge","kind":"typed","from":"Child","to":"Parent","rel":"is-a","weight":2}
"#,
    )
    .unwrap();
    let graph = graph.to_str().unwrap();

    let before = file(d);
    ok(d, &["import", graph, "--under", "1", "--dry-run"]);
    assert_eq!(file(d), before, "--dry-run wrote the file");

    ok(d, &["import", graph, "--under", "1"]);
    let tree = ok(d, &["concept", "tree"]);
    assert!(tree.contains("Parent") && tree.contains("Child"), "{tree}");

    // A second run merges by name: nothing new.
    let after_first = file(d);
    ok(d, &["import", graph, "--under", "1"]);
    let names: Vec<_> = json(d)["concepts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    // Taxonomy, the category umbrella "c", Parent, Child.
    assert_eq!(names.len(), 4, "{names:?}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&after_first).unwrap()["concepts"],
        json(d)["concepts"]
    );

    assert!(fails(d, &["import", "missing.jsonl", "--under", "1"], 1).contains("opening"));
}

#[test]
fn usage_errors_exit_2_and_runtime_errors_exit_1() {
    let dir = empty_project();
    let d = dir.path();
    fails(d, &["task", "add"], 2);
    fails(d, &["no-such-command"], 2);
    fails(d, &["task", "state", "1", "finished"], 2);
    fails(d, &["task", "show", "1"], 1);
}
