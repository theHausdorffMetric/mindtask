//! `validate` reports every problem with the ID it concerns (0.16.0, F7):
//! structural problems and stored values, the tasks on a cycle, and broken
//! refs unless `--no-refs`.

mod common;

use common::*;

const BROKEN: &str = r#"{
  "version": 2,
  "concepts": [
    { "id": 1, "name": "Root" },
    { "id": 2, "name": "Orphan", "parent": 9 },
    { "id": 3, "name": " Padded", "description": "  " }
  ],
  "tasks": [
    { "id": 1, "name": "a", "depends_on": [3] },
    { "id": 2, "name": "b", "depends_on": [1] },
    { "id": 3, "name": "c", "depends_on": [2], "duration": -2 },
    { "id": 4, "name": "d", "depends_on": [99], "concepts": [42],
      "refs": ["missing.md"] }
  ]
}"#;

#[test]
fn every_problem_is_listed_with_its_id() {
    let dir = project_with(BROKEN);
    let out = run(dir.path(), &["validate"]);
    assert_eq!(out.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&out.stdout);
    for want in [
        "4 structural problem(s)",
        "  concept 2: parent 9 does not exist",
        "  task 4: depends on task 99, which does not exist",
        "  task 4: linked to concept 42, which does not exist",
        "  task 1: on a dependency cycle through tasks 1, 2, 3",
        "3 stored value(s) the commands would refuse as input:",
        "  concept 3: name \" Padded\" has leading or trailing whitespace",
        "  concept 3: description is blank",
        "  task 3: duration -2 is outside 0 to 36500 days",
        "1 broken ref(s):",
    ] {
        assert!(stdout.contains(want), "missing {want:?} in:\n{stdout}");
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "Validation failed: 4 structural problem(s), 3 value(s) to correct, 1 broken ref(s)"
        ),
        "{stderr}"
    );
}

#[test]
fn no_refs_skips_the_filesystem_check() {
    let dir = project_with(
        r#"{"version":2,"concepts":[],"tasks":[{"id":1,"name":"a","refs":["missing.md"]}]}"#,
    );
    let err = fails(dir.path(), &["validate"], 3);
    assert!(err.contains("1 broken ref(s)"), "{err}");
    let out = ok(dir.path(), &["validate", "--no-refs"]);
    assert_eq!(out, "Project is valid (refs not checked).\n");
}

#[test]
fn values_alone_fail_validation_but_do_not_stop_commands() {
    let dir = project_with(
        r#"{"version":2,"concepts":[],"tasks":[{"id":1,"name":"a","duration":40000}]}"#,
    );
    let out = run(dir.path(), &["validate"]);
    assert_eq!(out.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.starts_with("Structure is valid.\n"), "{stdout}");
    assert!(stdout.contains("task 1: duration 40000"), "{stdout}");
    ok(dir.path(), &["task", "ls"]);
}
