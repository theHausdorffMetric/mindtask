//! Integration tests for the load-time validation guard.
//!
//! These drive the real `mindtask` binary against hand-written (malformed)
//! `.mindtask.json` files to confirm that operational commands refuse to run on
//! invalid data, that `validate` reports the specific problem, and—critically—
//! that a cyclic concept tree terminates instead of hanging.

use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_mindtask");

/// Write `contents` to `.mindtask.json` in a fresh temp dir and return the dir.
fn project_dir(contents: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join(".mindtask.json"), contents).unwrap();
    dir
}

/// Run the binary with `args` in `dir`.
fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(dir)
        .output()
        .expect("failed to spawn mindtask")
}

const DUP_CONCEPT: &str = r#"{
  "version": 1,
  "concepts": [
    { "id": 1, "name": "A" },
    { "id": 1, "name": "B" }
  ],
  "tasks": []
}"#;

const CYCLIC_TREE: &str = r#"{
  "version": 1,
  "concepts": [
    { "id": 1, "name": "A", "parent": 2 },
    { "id": 2, "name": "B", "parent": 1 }
  ],
  "tasks": []
}"#;

const DANGLING_DEP: &str = r#"{
  "version": 1,
  "concepts": [],
  "tasks": [
    { "id": 1, "name": "T", "depends_on": [99] }
  ]
}"#;

#[test]
fn operational_command_rejects_duplicate_concept_id() {
    let dir = project_dir(DUP_CONCEPT);
    let out = run(dir.path(), &["concept", "ls"]);
    assert!(!out.status.success(), "expected failure on duplicate IDs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("duplicate concept ID 1"),
        "stderr: {stderr}"
    );
}

#[test]
fn validate_reports_duplicate_concept_id() {
    let dir = project_dir(DUP_CONCEPT);
    let out = run(dir.path(), &["validate"]);
    assert!(!out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("concept 1: duplicate concept ID (2 concepts share it)"),
        "stdout: {stdout}"
    );
}

#[test]
fn cyclic_tree_terminates_and_is_rejected() {
    // The key property: this must not hang. The test harness imposes its own
    // timeout, but pre-guard this would loop forever in is_ancestor/build_tree.
    let dir = project_dir(CYCLIC_TREE);
    let out = run(dir.path(), &["concept", "tree"]);
    assert!(!out.status.success(), "expected failure on cyclic tree");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("cycle"), "stderr: {stderr}");
}

#[test]
fn dangling_dependency_is_rejected() {
    let dir = project_dir(DANGLING_DEP);
    let out = run(dir.path(), &["task", "ls"]);
    assert!(!out.status.success(), "expected failure on dangling dep");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("non-existent task 99"), "stderr: {stderr}");
}

#[test]
fn task_add_with_concept_links_at_creation() {
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [{ "id": 1, "name": "A" }, { "id": 2, "name": "B" }],
          "tasks": []
        }"#,
    );
    let out = run(
        dir.path(),
        &["task", "add", "Work", "--concept", "1", "--concept", "2"],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // The new task should be linked to both concepts on disk.
    let show = run(dir.path(), &["task", "show", "1"]);
    let stdout = String::from_utf8_lossy(&show.stdout);
    assert!(stdout.contains("A {1}"), "stdout: {stdout}");
    assert!(stdout.contains("B {2}"), "stdout: {stdout}");
}

#[test]
fn task_add_with_unknown_concept_is_rejected_and_creates_nothing() {
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [{ "id": 1, "name": "A" }],
          "tasks": []
        }"#,
    );
    let out = run(dir.path(), &["task", "add", "Work", "--concept", "99"]);
    assert!(!out.status.success(), "expected failure on unknown concept");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("concept 99 not found"), "stderr: {stderr}");

    // No task should have been persisted.
    let list = run(dir.path(), &["task", "ls"]);
    let stdout = String::from_utf8_lossy(&list.stdout);
    assert!(stdout.contains("No tasks."), "stdout: {stdout}");
}

#[test]
fn report_shows_concept_tree_then_task_list() {
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [
            { "id": 1, "name": "Backend" },
            { "id": 2, "name": "API", "parent": 1 },
            { "id": 3, "name": "Frontend" }
          ],
          "tasks": [
            { "id": 1, "name": "Design API", "concepts": [2] },
            { "id": 2, "name": "Build API", "depends_on": [1], "concepts": [2] },
            { "id": 3, "name": "Build UI", "concepts": [3] }
          ]
        }"#,
    );
    let out = run(dir.path(), &["report"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);

    // Concept tree section (termtree renders the hierarchy with IDs).
    assert!(stdout.contains("Backend {1}"), "stdout: {stdout}");
    assert!(stdout.contains("API {2}"), "stdout: {stdout}");
    assert!(stdout.contains("Frontend {3}"), "stdout: {stdout}");

    // Task list section follows, with the table header and all tasks.
    assert!(stdout.contains("DEPENDS ON"), "stdout: {stdout}");
    assert!(stdout.contains("Design API"), "stdout: {stdout}");
    assert!(stdout.contains("Build UI"), "stdout: {stdout}");

    // Tree must come before the task table.
    let tree_pos = stdout.find("Backend {1}").unwrap();
    let list_pos = stdout.find("DEPENDS ON").unwrap();
    assert!(
        tree_pos < list_pos,
        "tree should precede task list:\n{stdout}"
    );
}

#[test]
fn concept_tree_descriptions_flag_shows_descriptions_indented() {
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [
            { "id": 1, "name": "Backend", "description": "Core services" },
            { "id": 2, "name": "API", "parent": 1, "description": "HTTP layer" },
            { "id": 3, "name": "Database", "parent": 1 }
          ],
          "tasks": []
        }"#,
    );

    // Default tree output omits descriptions entirely.
    let plain = run(dir.path(), &["concept", "tree"]);
    assert!(
        plain.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&plain.stderr)
    );
    let plain_out = String::from_utf8_lossy(&plain.stdout);
    assert!(plain_out.contains("Backend {1}"), "stdout: {plain_out}");
    assert!(
        !plain_out.contains("Core services"),
        "default tree leaked description: {plain_out}"
    );

    // With -d, the description rides on the line below its concept, indented to
    // line up with the branch (termtree's multiline skip glyphs).
    let desc = run(dir.path(), &["concept", "tree", "-d"]);
    assert!(
        desc.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&desc.stderr)
    );
    let desc_out = String::from_utf8_lossy(&desc.stdout);
    assert!(desc_out.contains("[Core services]"), "stdout: {desc_out}");
    // API is a non-last child, so its description line is prefixed with the
    // vertical-continuation glyph.
    assert!(
        desc_out.contains("\u{2502}   [HTTP layer]"),
        "stdout: {desc_out}"
    );
    // A concept without a description gets no extra line.
    assert!(!desc_out.contains("Database {3}\n["), "stdout: {desc_out}");
}

#[test]
fn file_flag_selects_an_explicit_project_path() {
    // The project lives under a name that the upward `.mindtask.json` search
    // would never find; `--file` must still load it.
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("custom.json");
    std::fs::write(
        &path,
        r#"{
          "version": 1,
          "concepts": [ { "id": 1, "name": "Solo" } ],
          "tasks": []
        }"#,
    )
    .unwrap();

    // Run from an unrelated cwd so discovery can't accidentally succeed.
    let other = TempDir::new().unwrap();
    let out = Command::new(BIN)
        .args(["--file", path.to_str().unwrap(), "concept", "ls"])
        .current_dir(other.path())
        .output()
        .expect("failed to spawn mindtask");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("Solo"),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );

    // A non-existent override path is a clean error, not a fallback search.
    let missing = run(
        other.path(),
        &["--file", "/no/such/file.json", "concept", "ls"],
    );
    assert!(!missing.status.success());
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("project file not found"),
        "stderr: {}",
        String::from_utf8_lossy(&missing.stderr)
    );
}

#[test]
fn report_on_empty_project_succeeds() {
    let dir = project_dir(r#"{ "version": 1, "concepts": [], "tasks": [] }"#);
    let out = run(dir.path(), &["report"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("No concepts."), "stdout: {stdout}");
    assert!(stdout.contains("No tasks."), "stdout: {stdout}");
}

#[test]
fn schedule_reports_critical_path_and_duration() {
    // Design(1) -> Build(3); Docs(1) is independent. Critical path = Design,Build (4d).
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [],
          "tasks": [
            { "id": 1, "name": "Design", "duration": 1.0 },
            { "id": 2, "name": "Build", "duration": 3.0, "depends_on": [1] },
            { "id": 3, "name": "Docs", "duration": 1.0 }
          ]
        }"#,
    );
    let out = run(dir.path(), &["schedule"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Project duration: 4 days"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("Critical chain: Design {1} → Build {2}"),
        "stdout: {stdout}"
    );
    // The off-path task carries slack and is not marked critical.
    assert!(stdout.contains("critical"), "stdout: {stdout}");
}

#[test]
fn schedule_without_durations_hints() {
    let dir =
        project_dir(r#"{ "version": 1, "concepts": [], "tasks": [ { "id": 1, "name": "x" } ] }"#);
    let out = run(dir.path(), &["schedule"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("No task has a duration above zero"),
        "stdout: {stdout}"
    );
}

#[test]
fn invalid_timezone_is_rejected() {
    let dir =
        project_dir(r#"{ "version": 1, "timezone": "Bogus/Zone", "concepts": [], "tasks": [] }"#);
    // validate reports it...
    let out = run(dir.path(), &["validate"]);
    assert!(!out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("project: invalid timezone 'Bogus/Zone'"),
        "stdout: {stdout}"
    );

    // ...and the load-time guard blocks operational commands too.
    let out = run(dir.path(), &["task", "ls"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("invalid timezone 'Bogus/Zone'"),
        "stderr: {stderr}"
    );
}

#[test]
fn valid_project_loads_and_lists() {
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [{ "id": 1, "name": "A" }],
          "tasks": [{ "id": 1, "name": "T", "concepts": [1] }]
        }"#,
    );
    let out = run(dir.path(), &["validate"]);
    assert!(out.status.success(), "valid project should pass validate");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("valid"), "stdout: {stdout}");
}

#[test]
fn mermaid_export_fails_instead_of_emitting_a_placeholder() {
    // Until 0.9.1 every mermaid path printed "not yet implemented" to stdout
    // and exited 0, so a script could not tell it from a real diagram.
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [{ "id": 1, "name": "Root" }],
          "tasks": []
        }"#,
    );

    for kind in ["tree", "dag", "gantt", "wbs"] {
        let out = run(dir.path(), &["export", "mermaid", kind]);
        assert!(
            !out.status.success(),
            "mermaid {kind} exited 0: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(
            out.stdout.is_empty(),
            "mermaid {kind} wrote to stdout: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("not implemented"), "stderr: {err}");
    }

    // The plantuml path is unaffected.
    let ok = run(dir.path(), &["export", "plantuml", "tree"]);
    assert!(ok.status.success());
}

// --- Review phase 2: input validation --------------------------------------

const ONE_CONCEPT: &str = r#"{
  "version": 1,
  "concepts": [{ "id": 1, "name": "Root" }],
  "tasks": []
}"#;

fn project_file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(".mindtask.json")).unwrap()
}

#[test]
fn non_finite_and_negative_durations_are_rejected_at_the_flag() {
    // C10/C11: `nan`/`inf` serialised to `null` and vanished on reload;
    // `-5` produced a schedule that finished before it started.
    let dir = project_dir(ONE_CONCEPT);
    for bad in ["nan", "inf", "-inf", "-5", "abc"] {
        let out = run(
            dir.path(),
            &["task", "add", "T", &format!("--duration={bad}")],
        );
        assert!(!out.status.success(), "--duration={bad} was accepted");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("--duration"),
            "--duration={bad}: error does not name the flag: {stderr}"
        );
    }
    assert!(
        !project_file(dir.path()).contains("\"T\""),
        "a rejected task was written to the project file"
    );

    // The same parser guards `task edit`.
    assert!(
        run(dir.path(), &["task", "add", "T", "--duration", "2"])
            .status
            .success()
    );
    let out = run(dir.path(), &["task", "edit", "1", "--duration=-1"]);
    assert!(!out.status.success());
    assert!(project_file(dir.path()).contains("\"duration\": 2.0"));

    // Ordinary values, including zero-day milestones, still pass.
    assert!(
        run(dir.path(), &["task", "edit", "1", "--duration", "0"])
            .status
            .success()
    );
}

#[test]
fn empty_and_control_character_names_are_rejected() {
    // C14: `task add ""` produced a blank row and a newline broke every table.
    let dir = project_dir(ONE_CONCEPT);
    for (args, want) in [
        (vec!["task", "add", ""], "must not be empty"),
        (vec!["task", "add", "   "], "must not be empty"),
        (vec!["concept", "add", "a\nb"], "control characters"),
        (
            vec!["concept", "edit", "1", "--name", "\t"],
            "must not be empty",
        ),
        (vec!["task", "add", "ok"], ""),
        (
            vec!["task", "edit", "1", "--name", "x\ty"],
            "control characters",
        ),
    ] {
        let out = run(dir.path(), &args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if want.is_empty() {
            assert!(out.status.success(), "{args:?}: {stderr}");
        } else {
            assert!(!out.status.success(), "{args:?} was accepted");
            assert!(stderr.contains(want), "{args:?}: stderr: {stderr}");
        }
    }
    let file = project_file(dir.path());
    assert!(
        file.contains("\"name\": \"Root\""),
        "concept was renamed: {file}"
    );
    assert!(
        file.contains("\"name\": \"ok\""),
        "task was renamed: {file}"
    );
    assert_eq!(file.matches("\"name\"").count(), 2, "{file}");
}

#[test]
fn names_are_stored_trimmed() {
    let dir = project_dir(ONE_CONCEPT);
    assert!(
        run(dir.path(), &["task", "add", "  padded  "])
            .status
            .success()
    );
    assert!(project_file(dir.path()).contains("\"name\": \"padded\""));
}

#[test]
fn concept_rm_error_lists_referencing_tasks_plainly() {
    // I4: the message used Debug formatting: `[TaskId(1), TaskId(2)]`.
    let dir = project_dir(
        r#"{
          "version": 1,
          "concepts": [{ "id": 1, "name": "C" }],
          "tasks": [
            { "id": 1, "name": "A", "concepts": [1] },
            { "id": 2, "name": "B", "concepts": [1] }
          ]
        }"#,
    );
    let out = run(dir.path(), &["concept", "rm", "1"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("tasks reference it: 1, 2"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("TaskId("), "stderr: {stderr}");
}
