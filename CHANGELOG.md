# Changelog

All notable changes to this project are documented here. The format is based
on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.18.0] - 2026-12-07

Breaking for library users only (jiff 1 types); the CLI and the file format
are unchanged.

### Changed
- **jiff 1.1** instead of 0.2 (task 337). For library users this is
  breaking: due dates are `jiff::ZonedDateTime` (jiff 1 renamed `Zoned`),
  e.g. `Task::due`, `parse_due` and `Clock::now`. For the CLI nothing
  changes: the project file is byte-identical, and `report`, `task ls`,
  `next`, `status`, `schedule` and `diff` print the same output as 0.17.1
  (compared on a real project file).
- Dependencies refreshed in `Cargo.lock`, so `cargo install --locked` gets
  serde_json 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650: serde_json
  parses the project file).

## [0.17.1] - 2026-11-29

No change in behaviour; republished so the crates.io page shows the cleaned
README.

### Changed
- README and test examples use made-up IPs and home paths instead of real
  ones.
- CI on GitHub Actions: fmt, clippy, test, doc, package, MSRV and audit, plus
  a weekly run.

## [0.17.0] - 2026-11-28

The first release since 0.14.0: daily views, from the 0.14.0 review
(`docs/REVIEW-0.14.0.md`). It also ships the work prepared as 0.15.0 (safe
writes) and 0.16.0 (correct output and import), listed in their own sections
below; neither was published or tagged on its own, and neither was 0.14.1.
File format unchanged.

### Added
- **One command per everyday question** (F22). With `--now` fixed the
  answers repeat:
  - `task ls --ready` (can start: todo or in progress, every dependency
    done) and `task ls --blocked` (waits on an open dependency; the
    dependency column becomes `BLOCKED BY`, and JSON rows carry
    `blocked_by`).
  - `task ls --overdue`, `--due-within DAYS`, `--concept ID` (the concept
    and everything below it), `--sort id|due`, `--group due|state`.
  - `mindtask next`: the ready tasks, in progress first, then by due day,
    then by how many tasks each unblocks; baseline slack only once some task
    has a duration.
  - `mindtask status [ID]`: counts by state, share done, ready, blocked,
    overdue, next due and how many open tasks carry an estimate, then a row
    per root concept (per child of ID), each task counted once per row.
  - `mindtask diff OLD|- [NEW]`: what changed between two versions of the
    file, by ID and field (`git show HEAD:.mindtask.json | mindtask diff -`).
  Each has `--format text|md|json` from the start (`mindtask.next.v1`,
  `mindtask.status.v1`, `mindtask.diff.v1`).
- **A clock** (F15): the global `--now <WHEN>` takes any `--due` form; the
  library takes the moment as an input (`mindtask::clock::Today`).
- **Fewer invocations** (F24): `task state/due/rm/show`, `link`/`unlink`
  and `depend add/rm` take a comma-separated list of IDs, all or nothing;
  `task add --depends-on IDS`; `depend chain A B C`; `task estimate
  ID=DAYS...` (`ID=-` clears); `task edit --append TEXT` adds a paragraph.
- `--width <COLS>` fits text output on purpose.
- Library: `mindtask::clock`, `mindtask::progress` (three state categories
  — actionable, parked, closed — so a later state joins one; `Board`,
  `TaskQuery`, `NextView`, `StatusView`), `mindtask::diff`,
  `store::json::parse`.

### Changed
- **Due dates are compared by calendar day in the project timezone.** A
  task due today stays due today until midnight, whatever its time; a done
  task is never overdue. `task show` says where an open task's due date
  stands (`overdue by 2 days`, `due tomorrow`).
- **Piped output is never cut** (F19). Tables shorten their name column only
  to `--width` or to the terminal stdout writes to; a pipe with stderr on a
  terminal used to be cut to that terminal's width. The stored `wrap_width`
  now only wraps descriptions and never cuts a name or a group title.
- Widths are display columns (`unicode-width`): CJK text takes two columns
  and aligns.
- A command that changed the project and then failed prints only its error.
- The skill pre-approves reading and the commands that add or change;
  removals, `concept normalize`, `import`, `init` and `skill install` ask
  first. It now says when and in which unit to estimate and how to keep
  notes (F23).

### Fixed
- A blank line inside a wrapped description no longer carries the indent as
  trailing spaces.

### Development
- New tests: `daily_views` (the exit test: eight questions, one command
  each, `--now` fixed), `pipe_tables`, `fewer_invocations`.

## 0.16.0 - not published (ships in 0.17.0)

Correct output and import, from the 0.14.0 review
(`docs/REVIEW-0.14.0.md`), on top of 0.15.0. File format unchanged.

### Fixed
- **No chart bar for a task without a duration** (F13). The Gantt export
  picked its mode by "any dependency exists": the 115-task tracker rendered
  as 115 zero-length critical bars, and durations without dependencies gave
  an empty chart with exit 0. The chart is now drawn from shared chart rows
  (`mindtask::chart`), by schedule when some task has a duration above zero,
  by due date when none does but some has a due date, and an error when
  neither. By schedule only estimated tasks are drawn; by due date a task
  without a duration is a milestone on its due day. Every task left out is
  counted on stderr (`note: …`) and as a comment in the chart. Each
  dependency is its own `starts at` constraint, and lengths are written to
  the hour (`1 day and 12 hours`) instead of being rounded to whole days;
  a duration that is not a whole hour is rounded and reported.
- **The schedule refuses what it cannot know** (F14, F21). A task without a
  duration takes no time but is never critical; a project of length zero
  has no critical task. Every rendering says the schedule is a baseline and
  how many tasks have no duration, and an unestimated task's duration prints
  as `-`.
- **Markdown escapes once** (F11). Cells were escaped twice, so a `|` in a
  name split its table row, while HTML, entities, emphasis and leading block
  markers passed through raw. User text now becomes Markdown in one place,
  every syntax character backslash-escaped; a test reads the output back
  with a CommonMark parser and checks every cell, item and heading.
- **PlantUML labels show as written** (F12). A name ending in a backslash
  swallowed the next node, and Creole markup, HTML-like tags and
  `%functions()` were interpreted. Every character that can start markup is
  now written as `<U+XXXX>`; checked against PlantUML 1.2026.6 in the
  mindmap, WBS, component and Gantt positions. Quotes and brackets in names
  are no longer replaced.
- **Import no longer drops data silently** (F16). A node named like a
  category umbrella became its own parent and vanished with its subtree; the
  umbrella is now `<category> (category)` in that case. A malformed `node`
  line or `is-a` edge (missing or wrongly typed field), a line without
  `type`, or an unusable name is an error naming the line, instead of being
  skipped. A padded node name was stored trimmed but matched untrimmed, so
  every rerun added it again; names are trimmed once, at parse time. Lines
  of an unknown type are still skipped, and now counted.
- **A ref to a file that cannot be checked is not called missing** (F17): a
  target behind a directory that cannot be searched shows as
  `permission denied`; `validate` lists it apart from broken refs.

### Added
- **`validate` reports every problem** (F7), each with the concept or task
  it concerns, instead of stopping at the first: structural problems
  (duplicate IDs, missing parent, dependency or concept, parent cycles as a
  path, dependency cycles with the tasks on them, unknown timezone) and
  stored values the commands would refuse as input (empty, padded or
  control-character names, blank descriptions, durations outside 0 to
  36500, unusable refs, entries listed twice). Value problems fail
  `validate` but do not stop other commands. `validate --no-refs` skips the
  filesystem check. Library: `mindtask::graph::check::check_project`.
- **`export plantuml gantt --by schedule|due`** forces the chart's basis.
- **`critical_chains`** in the schedule: each tied longest chain on its own
  (at most 20, `critical_chains_truncated` past that), in project order, in
  every rendering and the Typst template.
- **Percent-encoded refs resolve** (F17): `My%20Notes.md` finds
  `My Notes.md` (a ref cannot hold a space). A path that is not valid
  percent-encoding, or a file whose name holds the escape, is looked up as
  written.
- **`ref mv --prefix OLD NEW`** rewrites every ref under a moved directory,
  whole path segments only; every rewritten ref is checked first.
- **A `schema` key on every JSON document**: `mindtask.report.v1`,
  `mindtask.task-list.v1`, `mindtask.concept-tree.v1`,
  `mindtask.schedule.v1`. A new key keeps the number; a removed or changed
  one bumps it.

### Changed
- `schedule --format json` gains `basis`, `estimated`, `unestimated`,
  `critical_chains`, `critical_chains_truncated`, and `estimated` per row;
  `critical` is false for every unestimated task and for every task of a
  zero-length project. The text says `Critical chain(s):` instead of
  `Critical path:`, with IDs.
- Markdown `-d=short` is the description on one line cut at 80 characters,
  no longer at the terminal or `wrap_width` width.
- `validate` prints its findings on stdout, section by section; the summary
  stays on stderr.
- `--state`, `-d`/`--description`, `task state`, and `export`'s format,
  diagram and `--by` are clap value enums: `--help` lists each value with
  its meaning, and a bad value names the possible ones.
- Library API (0.9.0 review I6, S7, A3, A4, A5): `export::render(project,
  Format, Diagram)` takes the root typed per diagram and returns `Rendered
  { text, notes }` or `ExportError`; `graph` returns `GraphError`;
  `parse_due` returns `DueError` (the library no longer uses `anyhow`);
  `report::ConceptTree` is the concept-tree document; `TaskId` and
  `ConceptId` are `Ord`. `import::project_tree` is split along its phases.

### Development
- New tests: `markdown_parse` (pulldown-cmark, dev-dependency only),
  `gantt_chart` (no bar for an unestimated task on either board fixture;
  0.14.0 drew 120 and 33), `import_properties` (500 random graphs; the old
  importer fails at seed 1), `validate_report`, `refs_files`. One
  `clippy --fix` pass (I5). 416 tests; `just gate` passes on 1.89.

## 0.15.0 - not published (ships in 0.17.0)

Safe writes, from the 0.14.0 review
(`docs/REVIEW-0.14.0.md`). The first part was cut as 0.14.1 on a branch but
not published; it ships here. File format unchanged.

### Fixed
- **Concurrent writers no longer lose updates** (F1). Every write command
  takes an advisory lock on a sidecar file, `<project file>.lock`, from before
  its load until after its save, so overlapping writes queue: 50 parallel
  `task add` calls now leave 50 tasks with 50 distinct IDs (0.14.0 kept about
  10). A writer waits up to 5 s (`MINDTASK_LOCK_WAIT_MS`), then exits 1 with
  nothing changed. The sidecar takes the project file's mode and group and is
  never deleted; add it to `.gitignore`. Reads take no lock. Uses
  `std::fs::File::lock`; no new dependency.
- **A due date with an offset is the instant it names** (F9).
  `--due 2026-12-01T10:00+05:00` was stored as 10:00 in the project zone, five
  hours off; it is now converted, to 06:00 in Zurich. `Z` is accepted. A
  mistyped zone (`[Europe/Zurch]`) was silently replaced by the project zone,
  and an offset that contradicts its zone (`+05:00[Europe/Zurich]`) was
  accepted; both are now errors.
- **A file with an unknown project timezone can be repaired** (F8): every
  command refused it, `config timezone` included, so only a hand edit helped.
  `config timezone <IANA>` now runs on such a file (it still refuses any other
  problem), and the error names it.
- **A stored due date whose offset no longer fits its zone no longer makes
  the file unreadable** (F8), as happens when a zone's rules change. It is
  read by its local time; `validate` lists each one (exit 3) with the command
  that rewrites it, and the next change to the project rewrites it anyway.
- **The project is validated before every save**, so a bug in a command can
  never write an invalid file.
- **Saving through a symlink keeps the link** (F4): the file it points to is
  updated, instead of the link being replaced by a regular file and the real
  file going stale. Writers through the link and through the real path share
  one lock.
- **A save keeps the file's group** (F4), where the account may set it, so
  a project shared through a group stays shared outside setgid directories.
- **No stray temp files** (F4): the temp file is named
  `<file>.XXXXXX.tmp`, and one left behind by a killed save is removed by the
  next write, under the lock.
- **A save refuses to overwrite a change it did not see** (F1). The file is
  read again just before the rename; if a writer that does not lock (an older
  mindtask, an editor, `git checkout`) changed it since the load, the save is
  refused with exit 1 and the other change is kept.
- **A newer file asks for an upgrade** (F6). `version` is now read before the
  strict parse, so a file from a newer format that adds fields is answered
  with "upgrade mindtask" instead of an `unknown field` parse error. Shipped
  ahead of any format change so that binaries in the field say the right thing.
- **`import -` reads its input before loading the project** (F1). The
  load-to-save window no longer lasts as long as the producer piped into it;
  a write that lands meanwhile is kept.
- **Output is printed after the save** (F5). Every command's stdout is
  buffered and written once the command is done, so a write into a closed
  pipe saves instead of dying between its "Added …" line and the save, and a
  save that fails prints only the error. A reader that closes the pipe early
  (`report | head -20`) ends the command quietly with exit 0 instead of a
  panic with exit 101.
- **A blank description is no description** (F10). `--description ""` (or
  only whitespace) on `task`/`concept` `add`/`edit` stores none, and
  `task show` no longer panics on a blank description stored by 0.14.0.
- **`init` honours `-f`** (F18): `mindtask -f board.json init` creates
  `board.json` instead of `.mindtask.json` in the current directory.
- Stray transcript text removed from the end of `CODE_REVIEW.md`.
- **`Project::edit_task` is atomic**: a refused duration or name no longer
  leaves the other fields of the same edit applied. Found by the new
  randomized model test; the CLI never saved such a half-edit, library
  callers could see one.

### Added
- **`mindtask skill print | install [--dir DIR] | check [--dir DIR]`** (F27):
  the agent skill is compiled into the binary, which prints it, installs it as
  `<DIR>/mindtask/SKILL.md` (default `~/.claude/skills`, written atomically),
  and checks an installed copy: missing or different exits 3 and names the
  version it documents. The skill file is now part of the package.

### Changed
- **A command saves only when it changed the project** (A2, S6 of the 0.9.0
  review). The project is loaded in one place and saved in one place, if and
  only if it differs from what was loaded; handlers no longer decide. Writes
  that change nothing (`task state` to the current state, `link` twice,
  `config wrap-width --clear` when unset, `ref mv` with no match) leave the
  file untouched, and a version-1 file is re-stamped `2` only by a real
  change. `ref mv --dry-run` now rehearses on a copy (it renamed the loaded
  project and relied on the caller not saving).
- **Exit status 3 when a check fails**: `validate` on a structural problem or
  a broken ref exits 3 (was 1). Runtime errors stay 1 and usage errors 2.
- `Project` and `Task` implement `PartialEq`.
- **Durations are capped at 36,500 days** (a hundred years; F14):
  `--duration 1e9` is refused as a usage error.
- Library: `parse_due` follows the rules above; `graph::dag::{validate_structure,
  validate_timezone}` split out of `validate_project`;
  `model::task::stale_due_offset`; `model::validate::MAX_DURATION_DAYS`.
- Library: `store::lock` (`acquire`, `WriteLock`, `lock_path`),
  `store::json::{load_with_snapshot, save_if_unchanged, Snapshot}`, and the
  `StoreError` variants `Locked`, `LockError` and `Changed`.
- **Minimum supported Rust version is 1.89**, down from an untested 1.98, and
  now tested (`just test-msrv`, and in CI).

### Development
- `just gate`: rustfmt check, clippy on all targets with warnings denied,
  tests, rustdoc with warnings denied, `cargo audit`, and the test suite on
  the MSRV. CI on GitHub Actions runs the same recipes (F26).
- Randomized tests without a new dependency (`tests/model_properties.rs`):
  300 seeded sequences of 120 mutations, valid or not, must leave a project
  that validates, refusals must change nothing, and save-load-save must be
  byte-stable.
- Binary tests for the command families that had none (`config`, `depend`,
  `link`/`unlink`, `task due`, `task rm`) and deeper ones for `concept`,
  `export` and `import` (`tests/command_families.rs`).
- Two synthetic boards shaped like the real project files, a 120-task
  tracker and a 34-task plan (`tests/fixtures/generate-boards.sh`,
  deterministic; `just create-boards`), and every read command in every
  format run against both (`tests/boards.rs`). The test helpers and fixtures
  are now part of the package.

### Documentation
- README *Limits* section and skill *Limits to respect*: no write lock (never
  run writes in parallel), IDs reused after removing the highest one,
  `concept normalize` renumbers, git branches that both add tasks collide,
  and `schedule` is a baseline, not a forecast (F1, F2, F3, F21).
- `docs/REVIEW-0.14.0.md`: the 0.14.0 review and the roadmap to 0.18.0.

## [0.14.0] - 2026-11-01

Output formats: the listings can be read somewhere other than a terminal.
The binary gains Markdown and JSON; PDF and HTML come from Typst and pandoc
over those two, via recipes in the repository (design and the rule for what
lives where: `docs/OUTPUT-FORMATS-PLAN.md`). New flags, a new export format,
and a new library module, so a minor bump; file format and text output are
unchanged.

### Added
- **`--format text|md|json`** on `report`, `task ls`, `concept tree`, and
  `schedule` (`markdown` is an alias of `md`; `text` is the default and
  byte-identical to 0.13.0).
  - `md`: a standalone GitHub-flavoured Markdown document per command — the
    concept tree as a nested list (`-d` appends the lede or full text, refs as
    links), one GFM table per concept group under its breadcrumb heading, a
    `Description` column under `-d` and a `Refs` column when any shown task
    has refs; cells escape `|` and turn newlines into `<br>`; the `--state`
    footer and empty-case sentences in italics.
  - `json`: the listing's view model, pretty-printed — `report` is
    `{ timezone?, states, concepts, groups, hidden }`, `task ls`
    `{ states, tasks, hidden }`, `concept tree` `{ concepts }`, `schedule`
    `{ duration, critical_path, tasks }` with every CPM figure per task.
    Due dates are RFC 9557 strings in the project timezone; descriptions are
    always complete regardless of `-d`; output is structured even where the
    text form prints a sentence.
- **`export dot tree|dag [ROOT]`** — Graphviz DOT (alias `graphviz`): the
  concept tree left to right (several roots under a synthetic *Project*
  node) and the task DAG with done tasks greyed, in-progress gold, and the
  critical path bold when the project has durations. `dot gantt`/`dot wbs`
  return an error, like Mermaid does. Labels escape `"` and `\`.
- **`mindtask::report`** library module — the view models (`ConceptNode`,
  `TaskRow`, `TaskGroup`, `Hidden`; `Report`, `TaskListing`,
  `ScheduleView`, `concept_tree`) and the primary-concept grouping with
  breadcrumbs, moved out of the CLI. The JSON output is these types' serde
  form.
- **Report recipes** in the `justfile`: `report-json`, `report-md`,
  `report-svg`, `report-pdf` (Typst over `templates/report.typ`: title,
  concept tree, state-coloured task tables, schedule with the critical path
  highlighted, one page per diagram), `report-html` (pandoc with
  `templates/report.css`), `render-dot`; `states`, `desc`, `out`
  overridable. The templates ship in the crate package.

### Changed
- `export` now lists three formats in its error for an unknown one
  (`'plantuml', 'dot', or 'mermaid'`).
- `claude_skill/SKILL.md`: the hand-rolled Typst recipe is replaced by the
  `--format` section and the `just` recipes.

## [0.13.0] - 2026-09-29

The whole-project report now reads by project rather than by creation
order. Output-only: no file-format, command, or library API change, but the
report's row order is different, so a minor bump.

### Changed
- **`report` groups its task table by concept.** Each task sits under its
  primary concept (the first it lists), the groups run in the order the
  concept tree prints (DFS pre-order — a parent's own tasks before its
  children's), and rows ascend by ID within a group. Group titles are
  breadcrumbs (`── Root › … › Name {ID}`), truncated to the wrap width; one
  header row and one set of column widths span the whole table. Concepts
  with no visible task get no group; tasks with no concept close the table
  under `(no concept)`; a multi-concept task appears once, every concept
  still listed in `CONCEPTS`. The `--state` filter, its footer, and `-d`
  behave as before. `task ls` is unchanged: the flat, ID-ordered list.

## [0.12.0] - 2026-09-28

Refs: structured citations from tasks and concepts to pages elsewhere — the
bridge from a work item to the knowledge it is grounded in (a page of a
Markdown knowledge bundle beside the project file, or a URL) — and, with them,
the first file-format version bump. New commands and library API, so a minor
bump; nothing that 0.11.0 wrote is rejected.

### Added
- **`refs` on tasks and concepts.** A list of URI references stored verbatim.
  A *relative* ref (`knowledge/llm-wiki.md#ingest`) names a file relative to
  the project file's directory — never the working directory — and is checked
  for existence; an *absolute* ref (`https://…`) is syntax-checked only and
  never fetched. Rejected: empty, whitespace or control characters,
  filesystem-absolute paths, a bare `#fragment`; duplicates per owner.
- **`mindtask ref add|rm|ls|mv`** and `--ref <URI>` (repeatable) on
  `task add` / `concept add`. `ref ls [--broken]` is the citation table
  (`KIND ID NAME REF STATUS`, status `ok` / `missing` / `external`); `ref mv
  <OLD> <NEW> [--dry-run]` rewrites every ref whose path part is `OLD`,
  keeping fragments — the remedy for a renamed page.
- **`validate` checks refs.** After the structural checks it lists every
  relative ref whose file is missing and exits non-zero ("Structure is
  valid." + the list + `Validation failed: N broken ref(s)`). Only `validate`
  and `ref ls` touch the filesystem: a broken ref never blocks an operational
  command, so a renamed page cannot lock you out of the tracker.
- `task show` / `concept show` print a `Refs:` block, one per line; `search`
  matches refs (in the default, name-only mode) and prints the hit beneath
  the row.
- Library: `model::reference` (`RefOwner`, `RefKind`, `classify`,
  `path_part`), `model::validate::validate_ref`, `mindtask::refs`
  (`base_dir`, `resolve`, `status`, `check`, `BrokenRef`),
  `Project::{add_ref, remove_ref, rename_ref, refs}`,
  `ProjectError::{InvalidRef, DuplicateRef, RefNotFound}`,
  `project::FORMAT_VERSION`, `StoreError::UnsupportedVersion`.

### Changed
- **File-format version 2.** `version` was written as `1` and never read;
  it now does its job. `Project::new` writes `2`; `load` refuses a file
  declaring a *higher* version ("…newer than this mindtask supports; upgrade
  mindtask"). A version-1 file loads unchanged and is marked `2` on its next
  save.
- **Unknown fields are refused on load** (`deny_unknown_fields` on
  `Project`, `Task`, `Concept`). A file written by a newer mindtask fails to
  parse instead of being read with its additions silently dropped on the next
  save. The `status` alias for `state` is still accepted. Hand-added keys
  break loading — the project file was never meant to be hand-edited.
- **Compatibility hazard, one-time.** Binaries *older than 0.12.0* neither
  check the version nor refuse unknown fields, so they load a file with refs
  and drop the refs on their next save. Upgrade every machine that writes a
  shared project file before the first `ref add`. The two measures above make
  this the last format change with that property.
- `search` help now reads "by name (and ref)"; `validate` help names the ref
  check.

## [0.11.0] - 2026-09-13

Input-validation release, closing phase 2 of the 0.9.0 architecture review.
`Project::add_task` now returns `Result` and `ProjectError` gained three
variants, so this is a minor bump; the CLI surface is unchanged apart from
rejecting values it previously accepted.

### Fixed
- **`--duration` rejects `nan`, `inf`, and negative values** (C10, C11).
  Non-finite durations serialised to JSON `null` and silently vanished on
  reload; negative ones produced a schedule in which a task finished before it
  started. clap now refuses them at the flag (`invalid value 'nan' for
  '--duration <DURATION>': …`), and `Project::add_task`/`edit_task` enforce
  the same rule for library callers. Zero (a milestone) remains valid; `-0` is
  stored as `0`.
- **Empty and control-character names are rejected** (C14). `task add ""`
  produced a blank row, and an embedded newline or tab misaligned every listing
  and split diagram declarations. Names are trimmed of surrounding whitespace,
  then must be non-empty and free of control characters — enforced in
  `add_concept`, `add_task`, `edit_concept`, and `edit_task`, so `import` is
  covered too. Existing files are not re-validated on load.
- **`concept rm` lists referencing tasks plainly** (I4): `tasks reference it:
  1, 2` instead of `[TaskId(1), TaskId(2)]`.
- `import` reports a node the project refuses (`cannot add concept "": name
  must not be empty`) instead of panicking.
- `task add` and `concept add` echo the stored (trimmed) name.

### Changed
- Library: `Project::add_task` returns `Result<TaskId>`; new
  `ProjectError::{EmptyName, ControlCharInName, InvalidDuration}` and
  `ImportError::Concept`; new `mindtask::model::validate` module exposing
  `validate_name` and `validate_duration`.

## [0.10.1] - 2026-09-13

Metadata-only release: no code changes.

### Changed
- The repository moved from sourcehut to GitHub
  (<https://github.com/theHausdorffMetric/mindtask>); `repository` in
  `Cargo.toml` and the version links at the end of this changelog now point
  there. Older versions on crates.io keep their sourcehut link.
- `Cargo.toml` now declares what ships with an `include` allowlist (sources,
  the integration tests except the repo-only skill-doc guard, README,
  CHANGELOG, LICENSE) instead of an `exclude` list, so a new file in the repo
  root no longer lands in the crate by default, and states `rust-version =
  "1.98"`. Package contents are unchanged except that `.gitignore` no
  longer ships.

## [0.10.0] - 2026-09-01

Data-safety and output-correctness release, closing C2 (atomic saves) and
phase 1 of the 0.9.0 architecture review. Two small library API changes make this a minor
rather than a patch bump; the CLI surface is unchanged.

### Fixed
- **Saves are now atomic** (code review C2). `save` used `std::fs::write`, which
  truncates the target and then rewrites it in place: an interrupt, crash, or
  full disk mid-write could leave `.mindtask.json` — the single source of truth
  for a whole project — truncated or half-written. The new contents now go to a
  temp file in the same directory, are flushed with `sync_all`, and only then
  replace the target via rename; the parent directory is fsynced so a save that
  reported success survives power loss. A failed save leaves the previous file
  untouched.
- Write failures no longer report themselves as read failures: `StoreError`
  gained a `WriteError` variant, so a full disk during save surfaces as
  "failed to write project file" rather than "failed to read project file".
- **The Gantt export no longer identifies tasks by name** (C9). Task names are
  not unique, so two tasks sharing one collapsed into a single PlantUML
  identifier — and a dependency between them emitted `[X] starts at [X]'s end`,
  a self-dependency the project does not contain. PlantUML *accepts* that, so
  the rendered chart was wrong rather than rejected. Tasks are now declared once
  as `[name] as [t<id>]` and addressed only by that alias, matching what the
  `dag` export already did.
- **Names are sanitised before being written into diagram syntax** (C8). A `"`
  closed a component label early, `[`/`]` unbalanced a Gantt label, and an
  embedded newline split one declaration across two lines. PlantUML has no
  escape mechanism for these, so offending characters are substituted with
  visually equivalent safe ones (`"`→`'`, `[`/`]`→`(`/`)`, whitespace runs
  collapsed); a name that sanitises to nothing renders as `(unnamed)`. Verified
  a no-op on ordinary names: `tree`, `dag`, and `wbs` output is byte-identical
  to 0.9.0 for a real 46-concept/135-task project.
- **`export mermaid` now fails instead of reporting success** (C5, open since
  the v0.2.1 review). Every mermaid path returned `Ok("… not yet implemented")`
  with exit status 0, which a script could not distinguish from a real diagram.
  It now returns an error and exits non-zero, writing nothing to stdout.

### Changed
- **Breaking (library API):** `mindtask::export::mermaid`'s four entry points
  return `Result<String, String>` rather than `String`.
- **Breaking (library API):** `mindtask::store::json::StoreError` gained a
  `WriteError` variant, so exhaustive matches on it need a new arm.
- **Behaviour:** saving into a read-only directory now fails instead of
  succeeding. Temp-file-plus-rename requires write permission on the
  *directory*, which an in-place write did not; this is inherent to atomic
  replacement. The failure is loud rather than falling back to a truncating
  write, which would reintroduce exactly the corruption risk C2 describes.
- Replacing an existing project file keeps its permission bits, so an atomic
  replace cannot silently tighten a 0644 file to the temp file's 0600. A newly
  created file is now 0600 rather than umask-dependent (typically 0644) — a
  safer default for a data file, and a no-op under a 0077 umask.
- `tempfile` moved from a dev-dependency to a runtime dependency (it backs the
  atomic save).

### Documentation
- Full architecture and code review at [`CODE_REVIEW-0.9.0.md`], re-verifying
  every finding of the v0.2.1 review against current code (five it listed as
  open were already fixed) and adding an architecture section the original
  lacked. The v0.2.1 file gains a forward pointer.

[`CODE_REVIEW-0.9.0.md`]: CODE_REVIEW-0.9.0.md

## [0.9.0] - 2026-09-01

### Added
- `-d`/`--description` on `task ls`, and on the *task* half of `report` and
  `concept report` — previously the flag reached only the concept tree, so a
  task's description was visible nowhere but `task show`. Descriptions render
  as a bracketed, indented block beneath their row (rows stay one line, so
  table columns still align), matching how the concept tree already shows them.
- `--description=short` on every command that takes `-d`: a one-line lede per
  entity, elided with `…`. Bare `-d` keeps its existing meaning (full text).
  Full descriptions can multiply the length of a `report` on a large project;
  `=short` keeps it scannable.
- `search -d` now prints an excerpt of the text around the match, with `…`
  marking each trimmed end. The flag previously widened the search to
  descriptions but showed nothing of what matched, so a hit — including an
  unexpected substring match — was a black box.

### Fixed
- `task show` printed the description as a single unwrapped line, ignoring both
  the detected terminal width and `config wrap-width`. It is now wrapped to the
  resolved width, with continuation lines aligned under the value column.

### Changed
- Description wrapping is word-aware: lines break at whitespace instead of
  mid-word. A token too long to fit (a URL, a long path) is still hard-split so
  no line exceeds the width. This also affects `concept tree -d`.

### Documentation
- README and the bundled Claude skill both gained a dedicated **Descriptions**
  section: `-d` is now a cross-cutting output flag rather than a concept-tree
  footnote, and the `=` in `-d=short` is required (`-d short` is a parse error).
- README documents `mindtask import`, which shipped in 0.8.0 undocumented there.
- Skill `documents-version` pinned to 0.9.0 (enforced by `skill_doc_sync`).

## [0.8.0] - 2026-08-02

### Added
- `mindtask import <FILE|-> --under <ID>`: consume a typed concept-graph
  JSONL stream (the `pdfdex graph --format jsonl` contract) and merge its
  `is-a` slice into the concept tree as a strict subtree. Multi-parent
  nodes keep their highest-weight parent, cycles are broken at their
  weakest edge, and parentless concepts group under a category umbrella.
  Merging is by name within the target subtree and add-only by default:
  existing concepts are never moved or deleted; parent drift is reported
  and only applied with `--reparent`. `--min-docs` prunes weak nodes,
  `--dry-run` rehearses without saving. New `mindtask::import` lib module.

### Fixed
- `export plantuml gantt` (schedule-driven variant) emitted `starts at`
  constraints interleaved with task declarations, producing PlantUML forward
  references — a dependency on a task declared later in schedule order made
  PlantUML fail with `Error line N`. All `lasts`/colour declarations are now
  emitted first, followed by all `starts at` constraints.

## [0.7.0] - 2026-07-22

### Added
- `--state <STATE,...>` filter on `report`, `task ls`, and `concept report`:
  any comma-separated or repeated combination of `todo`, `in_progress`, and
  `done`, or `all` for every state. When the filter hides rows, a one-line
  footer accounts for them (`(hidden: 12 done — --state all to show)`).

### Changed
- **Breaking (output):** `report`, `task ls`, and `concept report` now default
  to `--state todo,in_progress` — done tasks are hidden unless requested; pass
  `--state all` for the previous behavior. In `concept report`, a hidden
  direct task no longer pulls its upstream dependency chain into the report,
  and the `N direct + M upstream` summary counts visible tasks only.

## [0.6.0] - 2026-07-15

### Added
- `export plantuml wbs <CONCEPT_ID>` renders only the WBS subtree rooted at
  that concept (the "Unlinked" group is omitted). Previously the root argument
  was silently ignored for `wbs`.

### Fixed
- `export … gantt <ROOT>` and `export … wbs <ROOT>` no longer silently ignore
  the root argument (CODE_REVIEW C4): `wbs` validates it as a concept ID and
  honors it; `gantt` rejects a supplied root with an error.

## [0.5.1] - 2026-07-01

### Changed
- The default `.mindtask.json` lookup no longer walks up into parent
  directories — it resolves the file in the current directory only. Use
  `--file <PATH>` to operate on a project elsewhere. This avoids accidentally
  operating on an ancestor project from a subdirectory.

## [0.5.0] - 2026-07-01

### Added
- Critical Path Method (CPM) scheduling. `mindtask schedule` prints each task's
  earliest start/finish and slack, flags the critical path, and reports the
  overall project duration; `--critical` shows only the path. Built on a new
  pure library module, `mindtask::graph::schedule`.
- The PlantUML Gantt export (`export plantuml gantt`) is now schedule-driven:
  when tasks have dependencies it positions them by the computed schedule
  (relative days) and highlights the critical path, falling back to the
  due-date chart when there are no dependencies.
- `mindtask concept normalize` renumbers concept IDs to `1..n` in tree
  (DFS pre-order) order — the order `concept tree` prints — reordering the file
  to match and remapping `parent` and task→concept links in step (task
  dependencies are untouched). It's an on-demand tidy after reordering the tree;
  `--dry-run` shows the planned old→new mapping without writing.
- `mindtask concept mv` gained `--before <SIB>` / `--after <SIB>` to position a
  concept among its siblings (taking the new parent from the anchor), since
  sibling order follows file order. The existing `--parent` form is unchanged.

## [0.4.1] - 2026-06-21

### Fixed
- Table column alignment in the `task` and `search` listings. The `Display`
  impls for task/concept ids and task state ignored the formatter's
  width/alignment flags, so the ID and STATE columns were never padded and
  every row shifted out of line with the header. They now honor the flags.

### Changed
- Task and concept tables are now rendered through a shared `render_table`
  helper that sizes columns adaptively to their contents and shrinks them to
  fit the available width, replacing the previous fixed-width column formats
  and removing the duplicated per-command formatting code.

## [0.4.0] - 2026-06-09

### Added
- Concept descriptions printed with `-d`/`--description` in `concept tree`,
  `concept report`, and the top-level `report` are now hard-wrapped to the
  available width, keeping continuation lines aligned with the tree branches
  instead of overflowing and wrapping back to column 0. The wrap width follows
  the terminal (falling back to 80 when the width is unknown, e.g. piped output).
- `config wrap-width [<COLS>]` to get or set a fixed wrap width that overrides
  terminal detection; `--clear` reverts to auto-detection and `--show` prints
  the current value. The setting persists as `wrap_width` in the project file.

## [0.3.1] - 2026-06-08

### Added
- `concept tree` and `concept report` (and the top-level `report`) accept a
  `-d`/`--description` flag that prints each concept's description on the line
  below the node, indented to line up with the tree branches.
- Global `-f`/`--file <PATH>` flag to operate on an explicit project file,
  bypassing the search for `.mindtask.json` in the current directory and its
  parents.

### Changed
- Concept ids now render as `{id}` instead of `[id]` across `concept tree`,
  `concept report`, and `report`. Inline references in `concept ls` (the
  `PARENT` column), `concept show`, and `task show` (parent, children,
  dependencies, and linked concepts/tasks) now read as `Name {id}`.
- Standardized the description toggle on `-d`/`--description` (singular) across
  `search`, `concept tree`, `concept report`, and `report`. The display flag,
  briefly named `--descriptions` during development, is `--description` to match
  the existing `search` flag.
- Refreshed dependency lockfile (`cargo update`).

## [0.3.0] - 2026-05-31

### Added
- `concept report` subcommand: report on a concept subtree together with all
  related tasks (including transitive upstream dependencies).
- Top-level `report` command: the whole-project concept tree followed by the
  task list.
- Task–concept linking (`link`/`unlink`) and link-aware task creation.

### Changed
- Hardened load-time validation (duplicate ids, dangling dependencies, cyclic
  concept trees) and made dependency-edge removal strict.
- `init` now defaults the project timezone to `Europe/Zurich`, and timezones
  are validated.
- Excluded `CODE_REVIEW.md` from the published package.

## [0.2.0] - 2026-03-11

### Added
- Claude Code skill for the mindtask CLI.

### Changed
- README updates; excluded `claude_skill/` from the published package.

## [0.1.3] - 2026-03-09

### Added
- `concept edit` and `task edit` subcommands.

## [0.1.2] - 2026-02-24

### Added
- `concept tree` subcommand for hierarchical display of the concept tree.

### Changed
- Upgraded `petgraph` from 0.7 to 0.8.

## [0.1.1] - 2026-02-21

### Added
- `export` command for PlantUML diagram generation (including Gantt charts).

### Changed
- Rewrote the README and fixed clippy warnings.

## [0.1.0] - 2026-02-18

### Added
- Initial release. CLI combining a mindmap-style concept tree with a task
  dependency graph: concept and task management, task dependencies, `search`,
  due dates with per-project timezone support, and JSON file storage.

[Unreleased]: https://github.com/theHausdorffMetric/mindtask/compare/v0.18.0...HEAD
[0.18.0]: https://github.com/theHausdorffMetric/mindtask/compare/v0.17.1...v0.18.0
[0.17.1]: https://github.com/theHausdorffMetric/mindtask/compare/v0.17.0...v0.17.1
[0.17.0]: https://github.com/theHausdorffMetric/mindtask/compare/v0.14.0...v0.17.0
[0.14.0]: https://github.com/theHausdorffMetric/mindtask/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/theHausdorffMetric/mindtask/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/theHausdorffMetric/mindtask/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/theHausdorffMetric/mindtask/compare/v0.10.1...v0.11.0
[0.10.1]: https://github.com/theHausdorffMetric/mindtask/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.10.0
[0.9.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.9.0
[0.8.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.8.0
[0.7.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.7.0
[0.6.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.6.0
[0.5.1]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.5.1
[0.5.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.5.0
[0.4.1]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.4.1
[0.4.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.4.0
[0.3.1]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.3.1
[0.3.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.3.0
[0.2.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.2.0
[0.1.3]: https://github.com/theHausdorffMetric/mindtask/commits/master
[0.1.2]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.1.2
[0.1.1]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.1.1
[0.1.0]: https://github.com/theHausdorffMetric/mindtask/releases/tag/v0.1.0
