<!-- Exported from the 2026-11-26 review document. Its Findings and
     Comparison tabs and the roadmap chart are not part of this export;
     the roadmap is tracked as tasks 285–307 in the ideas tracker. -->

# mindtask 0.14.0 — review, comparison and plan

Nov 26, 2026 · @Dan

mindtask 0.14.0 is sound with reservations. The core held up under every test: no corrupt file, no silent data loss, correct critical-path numbers. It is not yet safe for several writers at once, and its schedule describes an undated plan in which nothing has started.

## Is it sound and fit for purpose?

Sound for one writer at a time. Not yet for several writers, and not yet for scheduling in the project-management sense.

| Use | Verdict | Evidence |
| --- | --- | --- |
| One person or one agent at a time, file in git | Sound | Every command validates the file before acting. Saves survived 1,060 kill attempts and forced write failures. 104 malformed files produced no panic and no silent data loss. |
| Several writers at once (parallel agents, agent plus person) | Not yet | No lock and no staleness check. 20 parallel `task add` calls all reported success; 2 tasks were stored. IDs are reused after a delete and collide across git branches. |
| Scheduling: dates, forecasts, what is late | Not yet | The critical-path numbers match an exact reference on 320 random graphs. But task state, due dates and today's date never enter, and there is no start date or calendar. |
| A second front end on the library (the planned TUI) | Not yet | About half of the behaviour lives in the binary, not the library. Phases 3 to 5 of the 0.9.0 review are all still open. |

The schedule also has little to work on today. The two project files reviewed here hold 0 of 115 and 1 of 34 tasks with an estimate. They are used as trackers: tree, states, descriptions, a few due dates and dependencies.

Worth preserving, all confirmed by experiment:

- One `Project` type enforces the invariants. 300 random sequences of 120 mutations never produced an invalid project.
- Saves are atomic and byte-stable. A state change is a one-line git diff.
- The loader refuses newer files and unknown fields instead of dropping data on the next save.
- The view models in `mindtask::report` feed text, Markdown, JSON and the Typst template from one place.
- Errors are specific, exit 2 for usage and 1 for runtime, and go to stderr only.
- Speed is not a concern: 2 to 6 ms per command on the real files, 0.10 to 0.25 s at 50,000 tasks.
- Ten direct dependencies, no rendering engine in the binary, and a test that ties the agent skill to the binary.

The quality gate on the published source is clean: rustfmt, clippy with warnings denied, 313 tests, rustdoc and `cargo audit`.

## Findings to fix first

No finding is critical: nothing corrupts a file in single-writer use. Twelve defects come first; each was reproduced by a second, independent reviewer. The Findings tab lists all 28 with their evidence.

| ID | Severity | What happens | Fix |
| --- | --- | --- | --- |
| F1 | Medium; high when agents write in parallel | Commands that start within about 5 ms of each other lose updates silently. All exit 0 and several are handed the same new ID. `import -` holds the window open for as long as its producer runs. | Advisory lock from load to save, plus a refusal when the file changed since load. Read stdin before loading. |
| F2 | Medium | IDs are not stable. The highest ID is reused after a delete. `concept normalize` renumbers almost every concept and prints the mapping only under `--dry-run`. | Persist a high-water mark per ID space. Let normalize reorder without renumbering by default. |
| F3 | Medium | Two git branches that each add a task get the same ID. Resolving the conflict for one side validates, with one task gone and its references rebound. | Document it now. Later a merge helper that renumbers one side. |
| F5 | Medium | `report \| head -20` panics with exit 101 every time. Success is printed before the save, so a write command on a broken pipe dies before saving. | Printers take a writer; a closed pipe ends quietly. Save first, then print. |
| F6 | Medium | The version check runs after the strict parse, so a newer file gives a serde error, not "upgrade mindtask". There is no migration layer. | Two-phase load with a migration chain, before any new field is added. |
| F9 | Medium | `--due` with a UTC offset or a mistyped zone is accepted and stored hours off. `Z` is rejected. | Parse offsets as instants and convert; reject contradictions. |
| F10 | Medium | `--description ""` is stored, and `task show` then panics. | Store a blank description as none; stop slicing the wrapped block. |
| F11 | Medium | Markdown output escapes pipes twice, which splits table rows, and passes HTML and block markers through raw. | Escape once, in one place, and test with a Markdown parser. |
| F13 | Medium | The Gantt export picks its mode by "any dependency exists". The 115-task file renders as 115 zero-length critical bars; durations without dependencies give an empty chart with exit 0. Bars are rounded to whole days and can contradict `schedule`. | Choose the mode from the data present. One constraint per dependency. No silent rounding. |
| F16 | Medium | Import drops whole components when a node shares a name with a category umbrella, skips wrong-typed lines, and re-adds padded names on every run. All silently. | Separate namespaces, line-numbered errors, trim once, a property test. |
| F4 | Low | Saving through a symlinked project file replaces the link; the real file goes stale. Group ownership is lost outside setgid directories. Killed saves leave `.tmp` copies. | Resolve the link for the save target, keep the group, name and sweep temp files. |
| F12 | Low to medium | PlantUML labels are only partly protected. A name ending in a backslash swallows the next node; Creole markup and `%function()` are interpreted. | Write risky characters as `<U+XXXX>`, which works in every position tested. |

Six gaps concern purpose more than correctness. They shape the plan below.

| ID | Gap |
| --- | --- |
| F21 | The schedule is a baseline, not a forecast. Finished tasks stay on the critical path, and README and skill do not say so. This is your documented v1 decision; the cost is that the output reads as a forecast. |
| F22 | No command answers the everyday questions: what is ready, what is blocked and by what, what is overdue, how much is left under a concept, how far along the project is. |
| F23 | No timestamps, notes, priority or assignee. On the agent-maintained file the description is the database: every task has one, 70% contain a date, and they make up 58% of the file. |
| F24 | JSON exists on four listings only, always with full descriptions: 46 to 110 KB against 6 to 14 KB of text. Writes answer in prose. A 40-task project took 139 invocations to build. |
| F25 | The library is not yet a reusable core: validated load, concept report, search and both renderers live in the binary. The 0.9.0 review's phases 3 to 5 are untouched. |
| F26 | All 313 tests are example-based. A small randomized test found two import bugs within 20 cases. There is no CI, and `rust-version = "1.98"` is untested. |

## How it compares

mindtask is alone in keeping a concept map separate from the tasks, and nearly alone among command-line trackers in computing slack. What every comparable tool has and mindtask lacks is time: dates, today, and a record of what happened when.

| Capability | mindtask 0.14.0 | TaskJuggler 3.8 | Classical PM (MS Project, GanttProject, OpenProject) | Agent and CLI trackers (Beads, Backlog.md, Taskwarrior) | Mind-map hybrids (Xmind, MindManager, Freeplane) |
| --- | --- | --- | --- | --- | --- |
| Concept map separate from tasks | Yes, linked many-to-many | No, one task tree | No, the tree is the work breakdown | No | No, the task is a node of the map |
| Dependencies | Finish-to-start | Three types plus a gap | Four types plus lag; OpenProject and Redmine finish-to-start plus lag | Blocking links | In Gantt views |
| Slack and critical path | Yes | No | Yes | No, with two young exceptions | Some |
| Calendar dates, working days, holidays | No | Yes | Yes | Due and start dates only | In Gantt views |
| Resources and leveling | No | Yes, its core | MS Project, OmniPlan | Assignee and claim | Assignee |
| Tracking against today | No | Yes: bookings, `now`, completion | Yes: actuals, status date, baseline | Timestamps, done dates, burndown | Progress rollup |
| Rollups along the tree | No | Yes | Yes | Some | Yes |
| Ready or next query | No | No | Blocked filters | Yes, in every one | Some |
| Timestamps, notes, priority | No | Journal, priority | Yes | Yes | Task info |
| Text outputs | Terminal, Markdown, JSON, PlantUML, DOT | HTML, CSV, iCalendar, MS Project XML | Exports | Terminal, JSON | Exports |
| Interactive UI | None | None; static HTML Gantt | The product is a GUI | Some have a TUI or web view | The product is a GUI |
| Agent interface | CLI and skill; JSON on four listings | None; a text file to edit | Web APIs | CLI, JSON on every command, a `prime` briefing | Several offer MCP or a CLI |
| Storage | One JSON file in git, integer IDs | Text files | Files or a database | Files, git objects or a database; hash or UUID IDs | Proprietary files or cloud |

**TaskJuggler is complementary, not a superset.** It turns effort into dates through calendars and limited people, and reports against today. It has no slack, no critical path, no JSON or Markdown, and no commands that change a plan. It rests on one maintainer; its last feature release dates from 2020.

The test fixture, translated by hand to TaskJuggler, shows the gap. With elapsed days both tools say 10 days. On a Monday-to-Friday calendar TaskJuggler puts the last task on a date and two of four due dates are missed. With one person doing the work and one day off, all four are missed. mindtask can state none of this today. What it lacks is inputs, not charts: a start date, a calendar, today, and who does the work.

**The classical tools show which gaps matter.** Dependency types are not one of them: OpenProject and Redmine live with finish-to-start plus a lag. The gaps are calendar dates, tracking against today, and realism. Critical-path arithmetic assumes unlimited parallel work, which is wrong for one person.

**The agent trackers show what an agent needs.** All have a ready-work query, timestamps, notes, compact structured output and batch creation. They recommend a CLI with a skill over MCP, which is what mindtask already does. Beads is the warning about growth: it now carries a database, leases and federation.

### Outputs and UI: the routes, cheapest first

| Route | What you get | Effort | Fits your rule that rendering stays outside the binary |
| --- | --- | --- | --- |
| Mermaid blocks in the Markdown report | Tree, dependency graph, Gantt and board, rendered by GitLab, GitHub, VS Code and Obsidian with nothing installed | Days | Yes |
| Typst report on the `diagraph` and `timeliney` packages | PDF with tree, graph and Gantt, without Graphviz, PlantUML or Java | Days | Yes |
| Text Gantt, board and agenda in the terminal | A view that works over SSH and for agents | Days | Yes |
| Exports for existing GUIs | The tree in a mind mapper (markmap, OPML, Freeplane); the plan in TaskJuggler or GanttProject | A few days each | Yes |
| Single-file HTML viewer, as a template | Interactive tree, table, board and Gantt, offline, shareable as a file | About a week | Yes |
| Live read-only web view, separate crate | Watch the board change while agents work | Weeks | As a second crate |
| TUI on ratatui, separate crate | Keyboard review and editing over SSH | Three to four weeks | As a second crate |
| MCP server, separate crate | Typed tools for hosts without a shell | A few days once JSON is everywhere | As a second crate |
| Desktop GUI | A native window | Months, plus signing and per-OS builds | Not justified |

The live web view and the TUI compete for the same weeks. Build one, chosen by where you actually work. Every Gantt in this list needs calendar dates first.

Sources and the per-product detail are in the Comparison tab.

## Roadmap

_Roadmap chart, not exported: 0.14.1 → 0.15.0 → 0.16.0 → 0.17.0 → checkpoint → 0.18.0 (format 3) → three tracks in any order._

The top row runs in order and stays on the present file format. A diamond marks the test that ends a release. After the checkpoint the format changes once; the three tracks beside it can then run in any order, and the first of them needs no format change at all.

## The plan, phase by phase

Make the tracker you actually use safe and useful on the present file format; change the format once, after a checkpoint; then add dates, pictures and a machine contract as three tracks in the order you choose. Three independent drafts (tracker-first, scheduling-first, views-first) were merged, and three critics then challenged the result against the source. Sizes: S up to a day, M a few days, L one to two weeks, for you reviewing agent-written code.

### 0.14.1: a true patch, within days

| Item | What | Answers |
| --- | --- | --- |
| Read `version` before the strict parse (S) | A newer file is answered with "upgrade mindtask". This only helps binaries that are in the field before the format changes, so it ships first. | F6 |
| `import -` reads its input before loading (S) | Closes the long lost-update window. | F1 |
| Blank description stored as none; `init` honours `-f` (S) | Removes the `task show` panic. | F10, F18 |
| Tell operators the truth (S) | README and skill: the highest ID can be reused, `concept normalize` renumbers, branches collide, `schedule` is a baseline. Re-copy the skill into every repository; remove the stray text in CODE\_REVIEW.md. | F2, F3, F21, F27 |

### Phase 1: safe writes (0.15.0, format 2, three to four weeks)

Exit: 50 parallel `task add` calls leave 50 tasks with 50 distinct IDs; no command exits 101 into a closed pipe; the binary detects a stale skill.

| Item | What | Answers |
| --- | --- | --- |
| Gate, CI and a safety net (M) | `just gate` with fmt, clippy, tests, doc, audit and a tested minimum Rust version of 1.89 or later. Binary-level tests for the command families that have none. Property tests: validity under random mutations, save then load. Two synthetic boards with the shape of the real ones as fixtures. | F26 |
| One load site, one save site, exit codes (M) | Handlers return unchanged or modified with a receipt. No-op commands stop rewriting the file. Exit status 0, 1 runtime, 2 usage, 3 check failed. Closes A2 and S6 of the 0.9.0 review. | F5 |
| Lock plus staleness check (M) | `std::fs::File::lock` on a sidecar file from load to rename, polled for five seconds; the rename is refused when the file changed. The sidecar takes the mode and group of the project file and is never deleted. No new dependency. | F1 |
| All output through one writer (M to L) | Save, then print; a closed pipe ends quietly. This touches all 103 print sites. | F5 |
| Side effects of save by rename (M) | Resolve a symlink for the save target, keep the group, name and sweep temp files. | F4 |
| Boundary fixes (M) | `--due` offsets parsed as instants; a file with an unknown zone or stale offset can be repaired with `config timezone` and `validate`; durations capped; the project is validated before every save. | F8, F9, F14 |
| `mindtask skill` (S) | The binary prints, installs and checks its own skill. The Cargo `include` list must gain the skill file. | F27 |

### Phase 2: correct output and import (0.16.0, format 2, two to three weeks)

Exit: no chart contains a bar for an unestimated task; no due date is dropped without a printed count; the Markdown report passes a parser-backed test.

| Item | What | Answers |
| --- | --- | --- |
| Schedule: refuse and label (S) | No critical task in a zero-length project; an unestimated task is never critical; `basis: baseline` and the unestimated count in every output; chains as a new key `critical_chains`; one `schema` key on all four JSON documents. | F14, F21 |
| Gantt from shared chart rows (M) | Chart rows become a view model beside the schedule; every renderer draws from them. Without durations: the due chart, or an error. With durations: only estimated tasks and explicit milestones, the rest counted. \`--by schedule | due\`. |
| Markdown that survives its content (M) | Escape once; one inline escaper; a fixed lede length; a parser-backed test. | F11 |
| PlantUML labels shown as written (S) | `<U+XXXX>` for risky characters; a guard in the tree walkers. | F12 |
| Import correctness (M) | Umbrellas in their own namespace; bad lines are errors with line numbers; names trimmed once; a randomized test. | F16 |
| `validate` reports everything (M) | Value rules on stored data; all problems with IDs; the tasks on a cycle; `--no-refs`. | F7 |
| Refs that can cite real files (M) | Percent-decoding; `ref mv --prefix`; permission errors no longer read as missing. | F17 |
| Rest of the 0.9.0 review (M) | Typed export root and export errors, `ValueEnum` for all five value types, split `project_tree`, one `clippy --fix` commit. | F25, F27 |

### Phase 3: daily views (0.17.0, format 2, three to four weeks)

Exit: with `--now` fixed, eight everyday questions are each answered by one command; piped listings cut no task name. Every new view is a typed view model with `--format` from its first release.

| Item | What | Answers |
| --- | --- | --- |
| A clock and one day rule (S) | `--now` for tests; a due date is compared by calendar day in the project zone. | F15, F22 |
| Ready, blocked, `next` (M) | Order: in progress, due date, number of tasks unblocked. Slack is empty on files without durations. Views use three categories (actionable, parked, closed), so a later state only joins one. | F22 |
| Due filters and grouping (M) | `--overdue`, `--due-within`, `--concept`, `--sort due`, `--group due` and `--group state`. Flags on `task ls`, not new commands. | F22 |
| Rollups and `mindtask status` (M) | Per concept, each task once: counts by state, share done, next due, overdue. `status` also prints how many open tasks carry an estimate. | F22 |
| Tables a pipe can read (M) | `--width`; no truncation when stdout is not a terminal; the stored width wraps descriptions and never cuts a name; `unicode-width`. | F19 |
| Fewer invocations (M) | Several IDs per command, `task add --depends-on`, `depend chain`, `task estimate ID=DAYS`, and `task edit --append TEXT` as the cheap test of note-taking. | F24 |
| `mindtask diff OLD NEW` (M) | What changed between two versions of the file; git supplies the versions. | F22 |
| Skill rules (S) | When and in which unit to estimate; narrower pre-approved commands. | F23 |

### Checkpoint: four weeks of use

The core ends here: about 9 to 13 full-time weeks. Use 0.17 on every project file for four weeks. Write an inventory of every project file, machine and account with its `mindtask --version`: your documents name a third board and a second machine that this review did not see. Then write the format-3 design note from what you observed: how often descriptions were rewritten, whether `--append` was used, whether estimates appeared.

### Phase 4: format 3 (0.18.0, the one flag day, four to five weeks)

Exit: every file in the inventory is migrated and validates; older binaries from 0.14.1 on say "upgrade mindtask"; no ID is ever reused.

| Item | What | Answers |
| --- | --- | --- |
| Design note (S) | Every field, its JSON shape and migration rule; date and state semantics; whether `wrap_width` leaves the file. | F6 |
| Migration chain and `mindtask migrate` (M) | Frozen structs for versions 1 and 2. Reading works on old files; writing needs an explicit migrate that keeps a backup. The silent version re-stamp goes. | F6 |
| Stable IDs (M) | Persisted counters; `concept normalize` reorders without renumbering. This reverses an item the 0.9.0 review listed as a strength. | F2 |
| Timestamps (M) | Created, modified, started, completed, stamped by the binary. The write session sets the clock once; no mutator signature changes. | F23 |
| Notes (M) | An append-only log per task, built only if `--append` was used. | F23 |
| States and dates (M) | `cancelled`, and `waiting` if the checkpoint shows the need; `not_before`; due as a date or a moment; priority. Assignee and `task claim` only if several agents write. | F8, F15, F23 |
| Views on the new data (S) | `--done-since`, `--changed-since`, `--stale`, and a projection by count from completion dates. It is the one finish estimate that works without durations. | F22 |

### After format 3: three tracks

| Track | What | Size |
| --- | --- | --- |
| Dates on flags | A working-day calendar from flags and a holiday file; `schedule --as-of` with done tasks at zero; late flags; "N of M tasks estimated"; `--assume DAYS`. Nothing is stored. This is the experiment that shows whether scheduling pays. | Two weeks |
| Pictures and pages | One route per medium. Terminal: text with rollups and a text plan chart. Git forge: Mermaid in the Markdown report. PDF: Typst, with the template printed by the binary. PlantUML is frozen at bug fixes. | Two to three weeks |
| Machine contract | JSON where a consumer is named, `--brief`, receipts with stable error codes, `mindtask apply` for an atomic batch, `mindtask lint`. | Four to six weeks |

### Later, each on evidence

- **Full forecast**, only if dates on flags are in use: a backward pass from due dates with negative slack, a one-person schedule, what-if and comparison with a saved schedule. The one-person schedule reverses the scope line of your Phase 6 plan.
- **Single-file HTML viewer.** It amends your rule that rendering stays outside the binary and needs your consent.
- **Exports**: TaskJuggler, MS Project XML (the importing tool reschedules), iCalendar, CSV, mind-map formats.
- **Merge tool** for parallel branches, and `repair` for duplicate IDs.
- **The library as a shared core**, then a TUI or a served viewer as a separate crate. One of them, not both.
- **From your roadmap**: shell completions, colour, PlantUML hyperlinks for refs.

### Not planned

Resource pools, cost, portfolio levels; dependency types beyond finish-to-start; automatic rescheduling; a server or watcher in the main crate; an MCP server before a host without a shell matters; a desktop GUI; a database, hash IDs or leases; tags, subtasks and checklists; estimate ranges and simulation; an archive file. Deep-chain performance (F28) is left until that code is next touched.

### Size and risks

- **Size.** In full-time weeks: the core 9 to 13, format 3 another 4 to 5, the three tracks 8 to 11, the full forecast 4 to 6. Calendar time is that divided by the share of a week you give it. The critics read the upper ends as likely.
- **Old writers.** Binaries before 0.12 strip format-3 fields silently; 0.12 to 0.14.0 answer with a parse error. One file reviewed here is still version 1. The inventory is the gate.
- **Habit.** Agents may keep rewriting descriptions. The skill rule and `--append` come first; notes follow only if they are used.
- **Unused scheduling.** If estimates are never entered, the forecast sits idle. Nothing in the core depends on a duration.
- **Git.** From format 3 on, two branches that both write the file conflict on the counter and `modified` lines. That is the intended signal until the merge tool exists.
- **Growth.** A new top-level command needs a reason a flag cannot meet. The core adds four: `next`, `status`, `skill`, `diff`.

## Decisions that are yours

Four answers reorder the plan. The plan above assumes the defaults.

| Question | Default assumed | If otherwise |
| --- | --- | --- |
| 1. Is scheduling a goal, or is mindtask a tracker with an ordering? | A tracker first. Dates on flags is a two-week experiment after format 3; the full forecast waits for evidence. | Yes: dates on flags moves in front of format 3, which then stores the inputs it used. No: the forecast is dropped and the README loses "scheduling". |
| 2. Who writes at the same time, and where? | One person and several agents per checkout; several machines through git; branches now and then. | Routine parallel branches: the merge tool follows format 3 directly, and entities get a hidden unique ID. Strictly one writer: the lock stays, `task claim` goes. |
| 3. Where do you read the output? | Terminal first, the Git forge second, PDF now and then. | Forge or browser first: pictures move ahead of format 3, and the HTML viewer follows the machine contract. Terminal only: pictures shrink to the text chart. |
| 4. Are durations working days, and will estimates be entered? | Working days, Monday to Friday. Whether estimates appear is reviewed at the checkpoint. | Elapsed days: the calendar shrinks to a start date. No estimates: stop after format 3; the projection by count is the forecast. |

Three more follow from the constraints.

| Question | Default assumed | If otherwise |
| --- | --- | --- |
| 5. May the file format change? | Once, to version 3, after the checkpoint. A later change only for inputs a release has already used from flags. | No: timestamps and notes go into a sidecar journal; stable IDs and new states cannot be done. |
| 6. Is the library a product? | Internal. The promise is the JSON with its `schema` key. | A product: feature-gate the CLI dependencies and document the API before phase 3; allow two more weeks. |
| 7. Is an optional TaskJuggler export acceptable? | Yes, later and one-way, never required. | No: the one-person schedule is the only route to an honest date for one person. |

Five smaller choices are taken inside items and each reverses something you documented. Say no to any of them and the item changes, not the plan.

- New project files follow the umask instead of 0600 (your 0.10.0 decision).
- `concept normalize` reorders without renumbering unless `--renumber` is given.
- The skill no longer pre-approves every mindtask command: `migrate`, `normalize --renumber`, `skill install` and removals ask.
- Due dates are compared by calendar day, not by time of day.
- Once dates exist, `schedule` shows remaining work from today by default; `--baseline` gives today's output.

## How this was produced

- **Source.** The crates.io package 0.14.0, byte-identical to the Git tag `v0.14.0`.
- **Review.** Seven reviewers read the code by area. Two tested the binary as a black box: scale, concurrency, kills, hostile files, git merges, and every command in README and skill. One checked the 0.9.0 review item by item. A second reviewer then had to reproduce each finding.
- **Comparison.** Five research topics from primary sources, each fact-checked. TaskJuggler 3.8.4 was installed in an isolated directory and run on the test fixture.
- **Plan.** Three independent drafts, merged, then challenged by three critics. They raised nine must-fix objections. All nine are applied: the Gantt rule that failed on the second real file, a forecast that needed data no file holds, patch numbers on breaking releases, and a cut line that sat too late.
- **Evidence.** Scripts and transcripts are in the session's scratch directory under `work/`, one folder per reviewer. That directory is temporary; say so if you want them kept.
