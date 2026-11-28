---
name: mindtask
description: >
  Use when the user wants to manage project concepts, tasks, or dependencies
  using mindtask. Triggers for requests like "add a task", "create a concept",
  "show the concept tree", "export a diagram", or any project planning activity
  involving mindtask.
# Pre-approved: reading, and the writes that add or change. Removals,
# renumbering (`concept normalize`) and `skill install` ask first.
allowed-tools: >-
  Bash(mindtask --version), Bash(mindtask --help:*),
  Bash(mindtask report:*), Bash(mindtask status:*), Bash(mindtask next:*),
  Bash(mindtask schedule:*), Bash(mindtask validate:*), Bash(mindtask search:*),
  Bash(mindtask export:*), Bash(mindtask diff:*),
  Bash(mindtask task ls:*), Bash(mindtask task show:*),
  Bash(mindtask task add:*), Bash(mindtask task edit:*),
  Bash(mindtask task state:*), Bash(mindtask task due:*),
  Bash(mindtask task estimate:*),
  Bash(mindtask concept ls:*), Bash(mindtask concept tree:*),
  Bash(mindtask concept show:*), Bash(mindtask concept report:*),
  Bash(mindtask concept add:*), Bash(mindtask concept edit:*),
  Bash(mindtask concept mv:*),
  Bash(mindtask depend add:*), Bash(mindtask depend chain:*),
  Bash(mindtask link:*), Bash(mindtask ref ls:*), Bash(mindtask ref add:*),
  Bash(mindtask ref mv:*), Bash(mindtask config:*),
  Bash(mindtask skill print:*), Bash(mindtask skill check:*)
metadata:
  # Crate version this reference was last verified against. The
  # `skill_doc_sync` integration test fails on release if this drifts
  # from Cargo.toml — bump it here when cutting a new mindtask version.
  documents-version: "0.17.0-dev"
---

# mindtask — CLI for concept maps + task dependency graphs

mindtask stores everything in a single `.mindtask.json` file in the current directory (the lookup does not walk up into parent directories). Any command accepts a global `-f`/`--file <PATH>` flag to target a specific project file instead.

Writes are atomic (temp file → fsync → rename), so an interrupted save leaves
the previous file intact. One consequence: saving needs write permission on the
*directory*, not just the file, so a command that modifies the project fails in
a read-only directory instead of silently succeeding.

Inputs are validated at the boundary: names are trimmed and must be non-empty
with no control characters (tab, newline); `--duration` must be a number of days
from 0 (a milestone) to 36500; refs must be well-formed URI references (see
[Refs](#refs-citations-to-pages)). Rejected values exit non-zero and leave the
file untouched. A blank `--description ""` stores no description.

The file format is **version 2** (since 0.12.0: `refs` on tasks and
concepts). A file declaring a newer version, or carrying a field this build
does not know, is refused with a message to upgrade mindtask — never read with
data silently dropped. Older (version 1) files load unchanged and are marked
`2` on their next save. **Binaries older than 0.12.0 do drop `refs` on save**,
so upgrade every machine that writes a shared project file before the first
`ref add`.

## Limits to respect (0.17.x)

- **Parallel writes queue on a lock** (since 0.15.0): each write command
  locks `<project file>.lock` from load to save, so overlapping writes all land
  and get distinct IDs. A write that waited 5 s for the lock, or found the file
  changed by a writer that does not lock (mindtask 0.14 or older, an editor,
  git), exits 1 with "run the command again" and changes nothing — rerun it.
  If `mindtask --version` is older than 0.15, run writes one at a time.
- **IDs are not stable.** A new ID is the highest existing one plus one, so
  removing the highest-numbered task or concept makes its ID come back for the
  next `add`. Do not cite a removed ID anywhere.
- **`concept normalize` renumbers almost every concept**, and prints the
  old→new mapping only with `--dry-run`. Run `--dry-run` first and update any
  text that cites concept IDs; do not run it unasked.
- **Git branches collide.** Two branches that each add a task give both the
  same ID. Resolving the merge conflict by taking one side still validates, but
  one task is gone and the other side's references point at the survivor.
  Add tasks on one branch only, or re-add them after rebasing.
- **`schedule` is a baseline, not a forecast.** It uses durations and
  dependencies only: task state, due dates and today's date are not inputs, and
  done tasks keep their full duration (and can stay on the critical path). Do
  not report it as remaining time or a finish date. A task without a duration
  is never critical; every output says how many such tasks there are.
- Output is printed after the save, so `| head` cannot interrupt a write; a
  reader that closes the pipe early ends the command quietly.
- A command writes the file only when it changed the project, so a no-op
  (`task state` to the current state) leaves `git diff` empty. Exit status:
  0 success, 1 runtime error, 2 usage error, 3 a check failed (`validate`,
  `skill check`).

## Command reference

### Project

```
mindtask init [--timezone <IANA>]     # Create .mindtask.json (or the file named by -f)
mindtask validate [--no-refs]         # Report every problem with its ID: structure, stored values, stale offsets, refs (exit 3 on any)
mindtask config timezone [TZ]         # Get/set timezone (--show to display)
mindtask config wrap-width [COLS]     # Get/set description wrap width (--show to display, --clear to auto-detect)
mindtask report [-d[=short|full]] [--state <STATE,...>] [--format text|md|json]  # Whole project: concept tree + tasks grouped by concept in tree order; -d adds descriptions to both halves
mindtask skill print                  # Print this skill, as bundled with the binary
mindtask skill install [--dir <DIR>]  # Install it as <DIR>/mindtask/SKILL.md (default ~/.claude/skills)
mindtask skill check [--dir <DIR>]    # Exit 3 if the installed skill is missing or differs from the binary's
```

### Concepts (tree structure)

```
mindtask concept add <NAME> [--parent <ID>] [--description <DESC>]
mindtask concept rm <ID>
mindtask concept mv <ID> --parent <ID|root>          # Re-parent (append to new parent's children)
mindtask concept mv <ID> --before <SIB> | --after <SIB> # Position among siblings (parent taken from SIB)
mindtask concept edit <ID> [--name <NAME>] [--description <DESC>] [--clear-description]
mindtask concept ls
mindtask concept tree [ID] [-d[=short|full]] [--format text|md|json]  # Full tree (or subtree); -d adds descriptions
mindtask concept show <ID>
mindtask concept report <ID> [-d[=short|full]] [--state <STATE,...>]  # Subtree + linked tasks + upstream deps; -d adds descriptions
mindtask concept normalize [--dry-run] # Renumber IDs to 1..n in tree (DFS pre-order) order
```

Concepts print in file (array) order, not by ID. `normalize` rewrites the file
so IDs run `1..n` in the exact order `tree` prints (each parent immediately
followed by its subtree), remapping `parent` links and task→concept links in
step; task dependencies are untouched. It's an on-demand tidy — run it after
hand-reordering the file or moving concepts around. `--dry-run` shows the
planned old→new mapping without writing.

### Tasks (DAG structure)

```
mindtask task add <NAME> [--description <DESC>] [--duration <DAYS>] [--due <DATETIME>]
                         [--concept <ID> ...] [--depends-on <IDS>]  # links and dependencies at creation
mindtask task rm <IDS>
mindtask task edit <ID> [--name <NAME>] [--description <DESC> | --append <TEXT> | --clear-description]
                        [--duration <DAYS>] [--clear-duration]
mindtask task estimate <ID=DAYS>...     # Durations for several tasks at once; ID=- clears one
mindtask task ls [--state <STATE,...>] [-d[=short|full]] [--format text|md|json]
mindtask task show <IDS>
mindtask task state <IDS> <todo|in_progress|done>
mindtask task due <IDS> [DATE] [--clear]
```

`<IDS>` is one ID or a comma-separated list (`3,4,7`). A command over several
IDs is all or nothing: if one fails, none is changed and nothing is printed
but the error. `--append` adds its text as a new paragraph at the end of the
description — use it for a dated note instead of rewriting the description.

The task-listing commands (`task ls`, `report`, `concept report`) default to
`--state todo,in_progress` — **done tasks are hidden**. `--state` takes any
comma-separated or repeated combination of `todo`, `in_progress`, `done`, or
`all` for everything. A footer accounts for hidden rows, e.g.
`(hidden: 12 done — --state all to show)`; dependency IDs in `DEPENDS ON`
stay verbatim even when the referenced task's row is hidden. In
`concept report`, hidden direct tasks don't pull their upstream chains in.

`report` groups its task table by concept: each task sits under its
*primary* concept (the first it lists — the first `--concept` at `task add`,
or the first `link`), groups run in the order the tree above prints them
(depth-first, a parent's own tasks before its children's), and rows ascend by
ID within a group. Group titles are breadcrumbs (`── Root › … › Name {ID}`).
Concepts with no visible task get no group; tasks with no concept close the
table under `(no concept)`; a multi-concept task appears once, all its
concepts still in `CONCEPTS`. `task ls` is the flat, ID-ordered list — use
it to look a task up by ID.

### Daily views (ready, blocked, overdue, progress, changes)

```
mindtask next [-n <N> | --all] [--concept <ID>] [--format text|md|json]  # What to work on: ready tasks, in progress first, then by due day, then by tasks unblocked
mindtask status [ID] [--format text|md|json]       # Counts by state, % done, ready/blocked/overdue, next due, estimates; a row per root concept (per child of ID)
mindtask task ls [--ready | --blocked] [--overdue] [--due-within <DAYS>] [--concept <ID>]
                 [--sort id|due] [--group due|state]  # Filters combine with each other and with --state
mindtask diff <OLD|-> [NEW] [--format text|md|json] # What changed between two versions of the file (NEW defaults to the project file)
```

| Question | One command |
| --- | --- |
| What can I start now? | `mindtask task ls --ready` |
| What should I do next? | `mindtask next` |
| What is blocked, and by what? | `mindtask task ls --blocked` |
| What is overdue? | `mindtask task ls --overdue` |
| What is due this week? | `mindtask task ls --due-within 7 --sort due` |
| How far along is the project? | `mindtask status` |
| How much is left under a concept? | `mindtask status <ID>` |
| What changed since the last commit? | `git show HEAD:.mindtask.json \| mindtask diff -` |

- **Ready** means todo or in progress with every dependency done; **blocked**
  means waiting on a dependency that is not done. With `--blocked` the
  dependency column lists only the open ones (`BLOCKED BY`; `blocked_by` in
  JSON rows).
- **Due dates are compared by calendar day in the project timezone.** A task
  due today stays "due today" until midnight, whatever its time; it is overdue
  from the next day. Done tasks are never overdue. `--due-within N` includes
  overdue tasks.
- `--concept <ID>` takes the concept and everything below it. `status` counts
  each task once per row, however many of the row's concepts it is linked to.
- `next` shows baseline slack only once some task has a duration.
- The global `--now <WHEN>` (any `--due` form) fixes the clock, so an answer
  can be repeated; without it the system clock is used.
- `diff` matches tasks and concepts by ID and lists field changes (state,
  due, dependencies, …); a description change is reported, not printed, in
  text (JSON carries both texts).

### Estimates and notes

A duration is an estimate of **working days of effort** (Monday to Friday),
not elapsed calendar time and not a deadline — a deadline is `--due`.

- **Estimate a task when its end is clear** — you could say when it is
  done. Leave a vague or open-ended task without a duration rather than
  guess; `status` counts how many open tasks carry one, and an unestimated
  task is never critical.
- **Units:** days, in halves for anything under a week (`0.5`, `1`, `2.5`);
  `0` marks a milestone. Over 20 days, split the task instead.
- **Ask before inventing numbers.** Use an estimate the user gave, or one
  the work itself supports (a stated plan, a comparable finished task). Say
  which estimates you set.
- **Re-estimate, don't stretch:** when a task turns out bigger, set the new
  duration (`task estimate 7=4`) rather than leaving the old one.
- Several at once: `mindtask task estimate 3=2 4=0.5 9=-` (`-` clears).
- **Notes go in with `--append`**, dated, one paragraph each:
  `mindtask task edit 7 --append "2026-11-28: blocked on the vendor reply"`.
  Do not rewrite the whole description to add a note, and keep dates that
  are deadlines in `--due`, not in prose.

### Pre-approved commands

The skill pre-approves reading and the commands that add or change
(`task add/edit/state/due/estimate`, `concept add/edit/mv`, `depend add/chain`,
`link`, `ref add/mv`, `config`). **Removals ask first** (`task rm`,
`concept rm`, `depend rm`, `unlink`, `ref rm`), as do `concept normalize`
(it renumbers IDs), `import`, `init` and `skill install`. The rules match
the command's start, so put global flags after it — `mindtask task ls -f
plan.json`, `mindtask next --now 2026-11-28` — not before.

### Descriptions (`-d`)

`-d`/`--description` adds descriptions to `concept tree`, `concept report`,
`task ls`, and `report`. On `report` and `concept report` it covers **both**
halves — the concept tree *and* the task table.

```
mindtask task ls -d                   # full text, wrapped
mindtask task ls -d=short             # one-line lede per task, elided with …
mindtask report -d=short --state all  # scan a whole project
```

| Form | Shows |
|------|-------|
| `-d`, `--description` | Full text, wrapped over as many lines as needed |
| `-d=short`, `--description=short` | One line per entity, truncated with `…` |
| `-d=full` | Explicit form of bare `-d` |

**The `=` is required.** `-d=short` works; `-d short` fails with
`unexpected argument 'short' found`.

Descriptions render as a bracketed block indented beneath their row or node —
never as a table column — so rows stay one line and columns keep aligning.
Prefer `=short` on a large project: full text can multiply the output length
(on a real project, `report --state all` runs roughly 2x its plain length with
`-d=short` and roughly 7x with `-d`).

Wrapping is word-aware and follows `config wrap-width`, else the terminal, else
80 columns. To read **one** task's description in full, use `task show <ID>`.

### Output formats (`--format`)

`report`, `task ls`, `concept tree`, and `schedule` take
`--format text|md|json` (`markdown` = `md`). `text` is the default.

```
mindtask report --format md -d=short > report.md     # standalone GFM page: nested list + one table per concept group
mindtask report --format json --state all             # the view model: { schema, timezone?, states, concepts, groups, hidden }
mindtask task ls --format json                        # { schema, states, tasks, hidden } — flat, ID-ordered
mindtask concept tree --format json                   # { schema, concepts } — nested { id, name, description?, refs?, children }
mindtask schedule --format json                       # { schema, basis, duration, estimated, unestimated, critical_path, critical_chains, … , tasks }
```

Markdown: each document has its own H1; `-d` adds a `Description` column
(for `=short`, one line cut at 80 characters) and a `Refs` column appears when
any shown task has refs; relative refs stay relative to the project file; user
text is escaped once, so names show exactly as written. JSON: every document
starts with `schema` (`mindtask.<document>.v<N>`; a new key keeps the number, a
removed or changed one bumps it); always the full
description regardless of `-d`; `due` as RFC 9557 in the project timezone;
structured even when text would print a sentence (empty `tasks`, not
`No tasks.`). Prefer `--format json` over parsing the text tables.

### Dependencies (between tasks)

```
mindtask depend add <TASK_ID> <DEPENDS_ON>   # TASK_ID depends on DEPENDS_ON (one ID or a list: 1,3)
mindtask depend rm <TASK_ID> <DEPENDS_ON>
mindtask depend chain <ID> <ID> [<ID>...]    # Each depends on the one before: chain 1 2 3 adds 2→1, 3→2
```

The first argument is the task that **has** the dependency; the second is the task that must finish first.

### Schedule (critical path)

```
mindtask schedule [--critical] [--format text|md|json]  # Earliest start/finish, slack, critical chains, project duration
```

Computes a Critical Path Method (CPM) schedule from task durations and
dependencies: each task's earliest start/finish and slack, the critical path,
and the overall project duration. `--critical` restricts output to the tasks on
the critical path. A task without a duration takes no time and is **never
critical** (its duration prints as `-`); `--duration 0` is a milestone and can
be. With no duration above zero there is nothing to schedule and nothing is
critical. Tied longest chains are listed one by one (`critical_chains`, at
most 20).

The schedule is a **baseline**: day offsets from a notional start, computed
from durations and dependencies alone. State, due dates and today are ignored,
so a done task still counts its full duration. Each output ends with that basis
and the count of tasks without a duration (`basis`, `unestimated` in JSON).

### Linking (task <-> concept)

```
mindtask link <TASK_IDS> <CONCEPT_ID>     # e.g. link 3,4,5 2
mindtask unlink <TASK_IDS> <CONCEPT_ID>
```

### Refs (citations to pages)

```
mindtask ref add (--task <ID> | --concept <ID>) <URI>   # Attach a citation
mindtask ref rm  (--task <ID> | --concept <ID>) <URI>   # Detach it (exact string)
mindtask ref ls [--broken]                              # Citation table: KIND ID NAME REF STATUS (ok | missing | permission denied | external)
mindtask ref mv <OLD> <NEW> [--dry-run]                 # After a page rename: rewrite every ref whose path is OLD (fragments kept)
mindtask ref mv --prefix <OLD> <NEW> [--dry-run]        # After a directory move: also every ref under OLD (whole segments)
mindtask task add <NAME> --ref <URI> ...                # Attach at creation (repeatable); same for concept add
```

A ref is a URI reference stored verbatim — the bridge from a work item to the
knowledge it is grounded in (an OKF bundle page, a doc, a URL). Two kinds:

- **Relative** (`knowledge/llm-wiki.md`, `RND/log.md#2026-08-01`, `RND/`): a
  path relative to the **project file's directory**, never the cwd, so `-f`
  from elsewhere resolves it the same way. Percent-decoded before the lookup:
  cite `My Notes.md` as `My%20Notes.md`. `validate` fails (exit 3) when the
  file is missing, or when it cannot be checked (`permission denied`); a
  `#fragment` is kept but not checked; a directory counts as existing.
- **Absolute** (`https://…`, `mailto:…`): has a scheme; syntax-checked only,
  never fetched; shown as `external` by `ref ls`.

Rejected: empty, any whitespace or control character, filesystem-absolute
paths (`/home/…`, `C:\…` — not portable across clones), a bare `#fragment`.
The same string twice on one owner is a duplicate. `task show` / `concept
show` print a `Refs:` block, one per line; `search` matches refs and prints
the hit beneath the row. A broken ref never blocks an operational command —
only `validate` and `ref ls` look at the filesystem.

### Search

```
mindtask search <QUERY> [-d]          # -d also searches descriptions, and shows the matching excerpt
```

Case-insensitive substring match across concepts and tasks. Plain `search`
matches names and refs. With `-d` it also matches description text and prints an
excerpt of the surrounding text beneath the row, `…` marking each trimmed end —
so a hit always explains itself (including an unexpected substring match, e.g.
`search ARP -d` matching "K**arp**athy"). Here `-d` is a plain boolean; it takes
no `=short`/`=full` value.

### Import (concept-graph JSONL → concept subtree)

```
mindtask import <FILE|-> --under <ID> [--min-docs <N>] [--reparent] [--dry-run]
```

Reads a typed concept-graph JSONL stream (one JSON object per line — the
contract `pdfdex graph --format jsonl` emits), takes its `is-a` edges, and
projects that sub-DAG onto a strict tree merged under concept `<ID>`:
multi-parent nodes keep their highest-weight parent, cycles are broken at
their weakest edge, and parentless concepts group under a category umbrella
(`<category> (category)` when a node has the category's name). A malformed
`node` or `is-a` line is an error naming its line, and nothing is imported;
lines of an unknown `type` are skipped and counted; names are trimmed.
Merging is by name within the target subtree and **add-only by default**:
existing concepts are never moved or deleted — a differing projected parent
is reported as drift unless `--reparent` is passed. `--dry-run` prints the
full projection and merge report without saving.

### Export

```
mindtask export <FORMAT> <DIAGRAM> [ROOT]
```

Formats: **`plantuml`** (all four diagrams) and **`dot`** (Graphviz, alias
`graphviz`; `tree` and `dag` only — `dot gantt`/`dot wbs` error). `mermaid`
parses as a value but every call returns an error and exits non-zero — it is
not implemented, and never emits a placeholder you could mistake for a
diagram. Prefer `dot` where Graphviz is installed: PlantUML needs Java.

Names are written into diagram syntax exactly as they are: whitespace runs
collapse; in PlantUML every character that could start markup is written as
`<U+XXXX>`, which renders as the character; DOT escapes `"` and `\`;
`(unnamed)` for an empty result. Ordinary names are untouched. Tasks are identified in the output by `t<id>` with the name as a
display label, so same-named tasks stay distinct.

Diagram types and what they show:

| Diagram | Content               | ROOT argument          | Formats        |
|---------|-----------------------|------------------------|----------------|
| `tree`  | Concept hierarchy     | Concept ID (subtree)   | plantuml, dot  |
| `wbs`   | Concepts + linked tasks as WBS | Concept ID (subtree) | plantuml |
| `dag`   | Task dependency graph | Task ID (subgraph)     | plantuml, dot  |
| `gantt` | Bars by schedule or by due date (`--by`) | — | plantuml |

```
mindtask export dot dag | dot -Tsvg -o dag.svg    # done greyed, in progress gold, critical path bold
```

The Gantt chart is by schedule when some task has a duration above zero, by
due date when none does but some task has a due date, and an error when
neither; `--by schedule` or `--by due` forces one. A task without a duration
is never a bar (left off by schedule, a milestone on its due day by due date).
What the chart leaves out or rounds goes to stderr as `note: …`; stdout is the
clean diagram.

### PDF and HTML reports

PDF and HTML are produced outside the binary from `--format json` and
`--format md`: Typst reads the JSON (`templates/report.typ` in the
repository — title, concept tree, grouped task tables, schedule, one page per
Graphviz diagram), pandoc converts the Markdown. The repository `justfile`
wires it up; needs `typst`, `dot`, `pandoc`:

```sh
just states=all report-pdf  ~/project/.mindtask.json "My project"   # → build/report.pdf
just desc=full  report-html ~/project/.mindtask.json "My project"   # → build/report.html
```

`states` (`todo,in_progress` default, or `all`), `desc` (`none|short|full`),
`out` (build directory) are overridable; `report-json`, `report-md`,
`report-svg` give the pieces for a template of your own. Without the
repository, the same is three commands: `report --format json` +
`schedule --format json` beside a copy of `report.typ`, then
`typst compile --input title=… --input diagrams=tree,dag report.typ`.

## Date format

Due dates accept these formats:

- `2026-03-15` — date (midnight in the project timezone)
- `2026-03-15T14:00` — naive datetime (uses project timezone)
- `2026-03-15T14:00+01:00`, `2026-03-15T13:00Z` — an instant, converted to the
  project timezone
- `2026-03-15T14:00[America/New_York]` — datetime with IANA timezone

An unknown zone or an offset that contradicts the zone is refused. If
`validate` reports a stale due-date offset, run the repair command it prints;
if every command reports an invalid project timezone, `mindtask config
timezone <IANA>` repairs it.

## Data model

- **Concepts** form a tree (forest). Each concept has an ID, name, optional description, optional parent, and refs.
- **Tasks** form a DAG via dependencies. Each task has an ID, name, optional description, state (`todo`/`in_progress`/`done`), optional duration (days), optional due date, and refs.
- **Links** bridge concepts and tasks — a task can be linked to one or more concepts.
- **Refs** point outward — URI references (bundle-relative paths or URLs) citing the pages a task or concept is grounded in.

## Workflow tips

- Always `mindtask init` before other commands — it creates `.mindtask.json`.
- `mindtask skill check` tells whether this skill matches the installed binary; if it reports the skill stale, `mindtask skill install` (or reading `mindtask skill print`) gives the current one.
- Build the concept tree first, then add tasks, linking them at creation with `task add --concept <ID>` (repeatable) instead of a separate `link` step.
- Cite the page a task or concept is grounded in with `--ref <PATH>` at creation or `ref add` later, rather than only naming it in the description: `validate` checks refs, prose it cannot. After renaming a cited page, `ref mv <OLD> <NEW>` fixes every citation.
- `add` commands echo the new ID (`Added task 1 "..."`); capture it from that output instead of re-running `search`/`ls`.
- Use `mindtask concept tree` to review structure before exporting; add `-d` to see each concept's description inline.
- To survey what a project is actually about, `mindtask report -d=short --state all` — one lede per concept and task. See [Descriptions](#descriptions--d); note the `=` is required.
- To read one task's description in full, `mindtask task show <ID>`; to find which tasks mention something, `mindtask search <TERM> -d`, which prints the matching excerpt.
- `mindtask export plantuml wbs` gives the richest view: concepts + tasks together.
- Chain commands: add a task (with `--concept` to link it), set its dependency, then export.
- Use `mindtask search` to find IDs of existing items before editing or linking.
- Use `mindtask concept report <ID>` to see all work needed for a concept area, including transitive dependencies from outside the subtree.
- Listings hide done tasks by default; add `--state all` when you need the full history (a footer line tells you when rows were hidden).
