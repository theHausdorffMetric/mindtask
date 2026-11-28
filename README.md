# mindtask

A CLI tool that combines **concept maps** (mindmaps) with **task dependency graphs** for planning and scheduling work.

## The Problem

Mindmaps are great for brainstorming and organizing ideas, but they don't capture *work* — dependencies, scheduling, critical paths. Task managers handle work well but lose the big-picture structure of how ideas relate. You end up maintaining both separately, with no connection between them.

## The Approach

mindtask maintains two linked structures in a single JSON file:

- **Concept tree** — a strict tree (each node has 0 or 1 parent) for organizing ideas, like a classic mindmap
- **Task DAG** — a directed acyclic graph of tasks with dependencies, enabling scheduling and critical path analysis

Tasks reference concepts, creating a bridge between *what you're thinking about* and *what you need to do*. The link is directional: tasks point to concepts, not the other way around. A task can reference multiple concepts, and multiple tasks can reference the same concept.

```
Concept Tree                Task DAG

  Project                   1: Design API ──→ 3: Integrate
  ├── Backend               2: Design DB ───┘
  │   ├── API
  │   └── Database          task 1 concepts = [API]
  └── Frontend              task 2 concepts = [Database]
      └── Components        task 3 concepts = [API, Database]
```

## Installation

```sh
cargo install mindtask
```

## Quick Start

```sh
# Initialize a new project (optionally with a default timezone)
mindtask init --timezone America/New_York

# Build a concept tree
mindtask concept add "Backend"
mindtask concept add "API" --parent 1
mindtask concept add "Database" --parent 1

# Create tasks and link them to concepts
mindtask task add "Design API" --duration 2 --due 2025-03-15
mindtask link 1 2            # link task 1 → concept 2 (API)
mindtask task add "Implement API" --due 2025-03-20
mindtask depend add 2 1      # task 2 depends on task 1

# Track progress
mindtask task state 1 done
mindtask task ls
```

Data is stored in `.mindtask.json` in the current directory — human-readable, versionable with git. The CLI looks for the project file in the current directory only (it does not walk up into parent directories). Pass `-f`/`--file <PATH>` (a global flag on any command) to operate on a specific project file instead.

## CLI Reference

### Project

```sh
mindtask init [--timezone <IANA_TZ>]    # Create a new .mindtask.json (or the file named by -f)
mindtask validate [--no-refs]           # Report every problem: structure, stored values, stale offsets, and (unless --no-refs) refs whose file is missing
mindtask config timezone [<IANA_TZ>]    # Get or set the project timezone
mindtask config timezone --show         # Show the current timezone
mindtask config wrap-width [<COLS>]     # Get or set the description wrap width
mindtask config wrap-width --clear      # Revert to terminal-width auto-detection
mindtask report [-d|--description[=short|full]] [--state <STATE,...>] [--format text|md|json]  # Whole project: concept tree + tasks grouped by concept, in tree order
mindtask skill print                    # Print the agent skill bundled with this binary
mindtask skill install [--dir <DIR>]    # Install it as <DIR>/mindtask/SKILL.md (default ~/.claude/skills)
mindtask skill check [--dir <DIR>]      # Exit 3 if the installed skill is missing or stale
```

Any command accepts the global `-f`/`--file <PATH>` flag to target a specific project file instead of searching from the current directory.

A command writes the project file only when it changed the project: reads,
dry runs, and writes that change nothing (`task state` to the state a task
already has, `link` to a concept already linked) leave the file — and its git
diff — untouched.

`validate` lists every problem it finds, each with the concept or task it
concerns, instead of stopping at the first. **Structural** problems — a
duplicate ID, a missing parent, dependency or concept, a parent cycle, a
dependency cycle (with the tasks on it), an unknown timezone — make every
other command refuse the file until they are fixed. **Stored values** that a
command would refuse as input — an empty, padded or control-character name, a
blank description, a duration outside 0 to 36500 days, an unusable ref, a
dependency listed twice — are reported but do not stop the other commands; a
hand edit or an older writer can leave them. `--no-refs` skips the ref check,
the only part that touches the filesystem.

The exit status tells failures apart:

| Status | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Runtime error: unknown ID, refused change, unreadable or invalid file |
| 2 | Usage error: unknown command, missing or malformed argument |
| 3 | A check failed: `validate` found a problem (structure, a stored value, a stale offset, a broken or unchecked ref), or `skill check` a stale skill |

### Concepts

Concepts form a tree (each concept has at most one parent).

```sh
mindtask concept add <NAME> [--parent <ID>] [--description <TEXT>]
mindtask concept edit <ID> [--name <TEXT>] [--description <TEXT>] [--clear-description]
mindtask concept rm <ID>
mindtask concept mv <ID> --parent <ID|root>          # Re-parent (append to new parent's children)
mindtask concept mv <ID> --before <SIB>|--after <SIB> # Position among siblings (parent taken from SIB)
mindtask concept ls
mindtask concept tree [<ID>] [-d|--description[=short|full]] [--format text|md|json]
mindtask concept show <ID>
mindtask concept report <ID> [-d|--description[=short|full]] [--state <STATE,...>]
mindtask concept normalize [--dry-run]               # Renumber IDs to 1..n in tree (DFS pre-order) order
```

Removing a concept fails if it has children or is referenced by tasks — unlink or remove dependents first.

Concepts print in file (array) order, not by ID. Sibling order therefore follows the file: `concept mv --before/--after` repositions a concept among siblings (taking the new parent from the anchor), and `concept normalize` rewrites IDs to `1..n` in the exact order `tree` prints — remapping `parent` and task→concept links in step — as an on-demand tidy after reordering. `--dry-run` previews the old→new mapping without writing.

`concept report` shows the concept subtree, all tasks linked to concepts in that subtree, and all transitive upstream dependencies (tasks required by those tasks, even if linked to concepts outside the subtree). Upstream-only tasks are marked `(upstream dep)`. The task table honors the `--state` filter (see [Tasks](#tasks)): hidden direct tasks don't pull their dependency chains into the report.

### Tasks

Tasks form a dependency DAG. Each task has a workflow state (`todo`, `in_progress`, `done`).

```sh
mindtask task add <NAME> [--description <TEXT>] [--duration <DAYS>] [--due <DATE>] [--concept <ID>]... [--depends-on <IDS>]
mindtask task edit <ID> [--name <TEXT>] [--description <TEXT> | --append <TEXT> | --clear-description] [--duration <DAYS>] [--clear-duration]
mindtask task estimate <ID=DAYS>...         # several durations at once; ID=- clears
mindtask task rm <IDS>
mindtask task ls [--state <STATE,...>] [--ready | --blocked] [--overdue] [--due-within <DAYS>] [--concept <ID>]
                 [--sort id|due] [--group due|state] [-d|--description[=short|full]] [--format text|md|json]
mindtask task show <IDS>
mindtask task state <IDS> <todo|in_progress|done>
mindtask task due <IDS> <DATE>
mindtask task due <IDS> --clear
```

`<IDS>` is one ID or a comma-separated list (`3,4,7`); `link`, `unlink`,
`depend add` and `depend rm` take one too. A command over several IDs is all
or nothing: when one fails, nothing is saved and only the error is printed.
`--append` adds its text to the description as a new paragraph — a cheap way
to keep dated notes.

The task-listing commands — `task ls`, the top-level `report`, and `concept report` — default to showing open work only (`--state todo,in_progress`). Pass `--state` with any comma-separated or repeated combination of `todo`, `in_progress`, and `done`, or `--state all` for everything. Whenever the filter hides rows, a footer accounts for them, e.g. `(hidden: 12 done — --state all to show)`. `DEPENDS ON` cells always list dependency IDs verbatim, even when the referenced task's own row is hidden.

The top-level `report` is the orientation view, so its task table follows the shape of the project rather than creation order: rows are grouped by each task's *primary* concept — the first one it lists (the first `--concept` at `task add`, or the first `link`) — and the groups run in the order the tree above prints them (depth-first; a parent's own tasks before its children's). Within a group, rows ascend by ID. Each group is titled with the concept's breadcrumb, `Root › … › Name {ID}`, truncated to the wrap width; one header row and one set of column widths span the whole table. Concepts with no visible task get no group (the tree already shows them), tasks linked to no concept close the table under `(no concept)`, and a task linked to several concepts appears once, with every concept still listed in `CONCEPTS`. `task ls` remains the flat list, in the order the file stores the tasks (`--sort id` or `--sort due` to reorder), for looking a task up.

Due dates accept multiple formats:
- Date only: `2025-03-15` (midnight in project timezone)
- Datetime: `2025-03-15T14:00` (uses project timezone)
- An instant, with a UTC offset or `Z`: `2025-03-15T14:00-04:00`,
  `2025-03-15T18:00Z` — converted to the project timezone, so it keeps naming
  the same moment
- With a time zone (RFC 9557): `2025-03-15T14:00[America/New_York]`, optionally
  with the offset, `2025-03-15T14:00:00-04:00[America/New_York]`

An unknown zone, or an offset the zone does not have at that time, is an
error; nothing is guessed. A stored due date whose offset no longer matches its
zone (the zone's rules changed, or the file was edited by hand) is read by its
local time; `validate` lists it with the command that rewrites it, and the next
change to the project rewrites it too. A file whose project timezone is unknown
is refused by every command except `config timezone`, which repairs it.

### Descriptions

Pass `-d`/`--description` to `concept tree`, `concept report`, `task ls`, or the top-level `report` to print each description on the line(s) below its node or row, bracketed and indented. On `report` and `concept report` the flag covers both halves of the output — the concept tree *and* the task table.

Descriptions are prose, so they render as a block beneath a row rather than as a table column, and every row stays one line so the columns still align. Two densities are available:

| Form | Shows |
| --- | --- |
| `-d`, `--description` | The full text, wrapped over as many lines as it needs |
| `--description=short` | A one-line lede per entity, elided with `…` |

Reach for `=short` on large projects: full descriptions can easily multiply the length of a `report`.

An empty or all-whitespace `--description` on `add` or `edit` stores no description, as `--clear-description` does.

Wrapping is word-aware — a token too long to fit (a URL, a long path) is split rather than allowed to overflow — and fits the available width, which follows the terminal (falling back to 80 columns when the width is unknown, e.g. piped output). Set a fixed width with `config wrap-width <COLS>` to override detection, or `config wrap-width --clear` to go back to auto-detection.

**The `=` is required** when selecting a mode: `-d=short` and
`--description=short` work, but `-d short` fails with
`unexpected argument 'short' found`.

To read a single task's description in full, use `task show <ID>` — it wraps to
the same resolved width. To find which items mention a term, see
[Search](#search).

### Output formats

The listing commands — `report`, `task ls`, `concept tree`, and `schedule` —
take `--format`:

| Format | Output |
| --- | --- |
| `text` (default) | The terminal tables and tree described above |
| `md` (or `markdown`) | A standalone GitHub-flavoured Markdown document |
| `json` | The listing's view model, pretty-printed |

```sh
mindtask report --format md -d=short > report.md    # a page beside the project file
mindtask report --format json --state all > report.json
mindtask schedule --format json | xq '.critical_chains'
```

**Markdown.** Each document carries its own H1 (`# Project report`, `# Tasks`,
`# Concepts`, `# Schedule`). The concept tree is a nested bullet list,
`Name {ID}`; with `-d` the description follows after ` — ` (for `=short`, the
text on one line cut at 80 characters — a fixed length, so the page does not
depend on the terminal; the whole text otherwise) and refs follow as links. Tasks are one
GFM table per concept group under a `###` heading (the breadcrumb), with the
usual columns plus a `Description` column when `-d` is given and a `Refs`
column when any shown task has refs. Relative refs stay relative to the
project file, so write the page beside it. User text is escaped once: every
character Markdown would read as syntax (`|`, `*`, `_`, `<`, `&`, `[`, a
leading `#`, `-` or `1.` in a list item, …) is backslash-escaped, so names and
descriptions show exactly as written, and line breaks become `<br>` — the only
HTML in the page. A test reads the output back with a CommonMark parser. The
`--state` footer and the empty-case sentences print in italics.

**JSON.** The shape is the `mindtask::report` types (see [Library](#library)).
Every document starts with a `schema` key naming it and its version —
`mindtask.report.v1`, `mindtask.task-list.v1`, `mindtask.concept-tree.v1`,
`mindtask.schedule.v1`. A key may be added without a new version; a key removed
or changed in meaning bumps the number.

- `report` → `{ schema, timezone?, states, concepts, groups, hidden }` — `concepts`
  is the nested tree (`id`, `name`, `description?`, `refs?`, `children`);
  `groups` is the grouped table (`concept` — `null` for the unlinked group —,
  `title`, `tasks`); `hidden` counts the rows the `--state` filter removed
  per state.
- `task ls` → `{ schema, states, today, query?, tasks, groups?, hidden }`,
  the flat list; `query` echoes the filters beyond `--state`, `groups` (with
  `--group`) names each group's rows by ID, in the order of `tasks`.
- `next` → `{ schema, today, tasks, more, blocked }`; a row adds
  `due_in_days`, `unblocks` and `slack` (only once durations exist).
- `status` → `{ schema, today, concept?, total, rows }`; `total` and each row
  carry `tasks`, `todo`, `in_progress`, `done`, `share_done`, `open`,
  `ready`, `blocked`, `overdue`, `due_today`, `open_estimated`, `next_due?`.
- `diff` → `{ schema, settings, concepts, tasks }`, each of the last two
  `{ added, removed, changed }`; a change lists `field`, `old`, `new`, and for
  a list `added`/`removed`.
- `concept tree` → `{ schema, concepts }`.
- `schedule` → `{ schema, basis, duration, estimated, unestimated,
  critical_path, critical_chains, critical_chains_truncated, tasks }` —
  `basis` is `"baseline"` (see [Scheduling](#scheduling)); `critical_path` is
  every critical task, `critical_chains` each longest chain on its own (at most
  20); `tasks` carries every CPM figure per task (`estimated`,
  `earliest_start`, `latest_finish`, `slack`, `critical`, …). `--critical`
  narrows `tasks`, never the path or the chains.

A task row is `{ id, name, state, description?, duration?, due?, depends_on,
blocked_by?, concepts, refs? }`, with `due` as an RFC 9557 string in the project
timezone. JSON always carries the full description regardless of `-d`, and is
structured even where the text form prints a sentence (an empty `tasks`
array, not `No tasks.`).

**PDF and HTML** are produced outside the binary from those two outputs, by
tools you likely have: [Typst](https://typst.app) reads the JSON directly,
pandoc turns the Markdown into a standalone page, Graphviz draws the
diagrams. The repository's `justfile` has the recipes and
`templates/report.typ` the Typst layout (title, concept tree, grouped task
tables, schedule with the critical path highlighted, one page per diagram):

```sh
just report-pdf                                            # the test fixture
just states=all report-pdf ~/project/.mindtask.json "My project"
just desc=full report-html ~/project/.mindtask.json "My project"
```

Output lands in `build/`. `states` (`todo,in_progress` or `all`), `desc`
(`none`, `short`, `full`) and `out` are overridable. The pieces are also
available separately (`report-json`, `report-md`, `report-svg`) for your own
templates.

### Dependencies

```sh
mindtask depend add <TASK_ID> <DEPENDS_ON_ID>
mindtask depend rm <TASK_ID> <DEPENDS_ON_ID>
```

Names are trimmed and must be non-empty with no control characters; `--duration` must be a number of days from 0 (a milestone) to 36500 (a hundred years). Invalid values are rejected before anything is written.

Adding a dependency that would create a cycle is rejected. Removing a task automatically cleans up references from other tasks' dependency lists.

### Linking Tasks to Concepts

```sh
mindtask link <TASK_ID> <CONCEPT_ID>
mindtask unlink <TASK_ID> <CONCEPT_ID>
```

Links are many-to-many: a task can reference multiple concepts, and a concept can be referenced by multiple tasks. You can also link at creation time with `task add --concept <ID>` (repeatable), avoiding a separate `link` step.

### References (refs)

A ref is a citation from a task or concept to a page elsewhere — the bridge
from a work item to the knowledge it is grounded in, such as a page in a
Markdown knowledge bundle sitting beside the project file, or a URL.

```sh
mindtask ref add (--task <ID> | --concept <ID>) <URI>   # Attach a citation
mindtask ref rm  (--task <ID> | --concept <ID>) <URI>   # Detach it (exact string)
mindtask ref ls [--broken]                              # Every ref with its status: ok, missing, permission denied, external
mindtask ref mv <OLD> <NEW> [--dry-run]                 # Rewrite every ref whose path is OLD (fragments kept)
mindtask ref mv --prefix <OLD> <NEW> [--dry-run]        # Also every ref under OLD as a directory (wiki/a.md -> docs/a.md)
mindtask task add <NAME> --ref <URI> ...                # Attach at creation (repeatable); same for concept add
```

A ref is a URI reference (RFC 3986) stored verbatim. Two kinds, told apart by
the presence of a scheme:

| Kind | Example | Checked how |
| --- | --- | --- |
| Relative | `knowledge/llm-wiki.md`, `RND/log.md#2026-08-01`, `RND/`, `My%20Notes.md` | Resolved against the **project file's directory** (never the working directory, so `-f` from elsewhere behaves the same), percent-decoded first (a ref holds no space, so `My Notes.md` is cited as `My%20Notes.md`; a path that is not valid percent-encoding is looked up as written); `validate` fails when the file is missing. A `#fragment` is kept but not checked; a directory counts as existing. A target behind a directory that cannot be searched shows as `permission denied`, not missing, and `validate` lists it as unchecked. |
| Absolute | `https://…`, `mailto:…` | Syntax only — never fetched. `ref ls` shows it as `external`. |

Rejected at the door: an empty value, any whitespace or control character, a
filesystem-absolute path (`/home/…`, `C:\…` — it would not survive a clone), and
a bare `#fragment`. The same string twice on one owner is a duplicate. Refs keep
insertion order.

`task show` and `concept show` print a `Refs:` block, one ref per line;
`search` matches refs and prints the hit beneath the row. A broken ref never
blocks an operational command — only `validate` and `ref ls` look at the
filesystem — so a renamed page cannot lock you out of your own tracker; it
fails `validate` until `ref mv` (or `ref rm`) repairs the citations. When a
whole directory moved, `ref mv --prefix wiki docs` rewrites every ref under
`wiki/` — whole path segments only, so `wikis/` is left alone.

### Search

```sh
mindtask search <QUERY>                  # Search by name and ref (case-insensitive)
mindtask search <QUERY> -d|--description  # Also search descriptions, and show the matching excerpt
```

With `-d`, a row whose *description* matched is followed by an excerpt of the
surrounding text, with `…` marking each trimmed end — so a hit is never a black
box, and an unexpected substring match explains itself:

```
ID   NAME                                       STATE  DUE  DEPENDS ON  CONCEPTS
111  Fix Container Station lxdbr0 / Virtual S…  done   -    -           40
     …4 deletion), 10.0.7.1 no longer answers ARP from the LAN — verified from …
```

### Daily views

Each everyday question is one command. `--now <WHEN>` (any `--due` form) fixes
the clock, so the answer can be repeated; without it the system clock is used.

| Question | Command |
| --- | --- |
| What can I start now? | `mindtask task ls --ready` |
| What should I do next? | `mindtask next` |
| What is blocked, and by what? | `mindtask task ls --blocked` |
| What is overdue? | `mindtask task ls --overdue` |
| What is due this week? | `mindtask task ls --due-within 7 --sort due` |
| How far along is the project? | `mindtask status` |
| How much is left under a concept? | `mindtask status <ID>` |
| What changed since the last commit? | `git show HEAD:.mindtask.json \| mindtask diff -` |

```sh
mindtask next [-n <N> | --all] [--concept <ID>] [--format text|md|json]
mindtask status [ID] [--format text|md|json]
mindtask diff <OLD|-> [NEW] [--format text|md|json]
```

- **Ready** is todo or in progress with every dependency done; **blocked** is
  waiting on a dependency that is not. `task ls --blocked` lists only the open
  dependencies (`BLOCKED BY`), and every JSON task row carries them as
  `blocked_by`.
- **Due dates are compared by calendar day in the project timezone.** A task
  due today is due today until midnight, whatever time it carries, and overdue
  from the next day. A done task is never overdue. `--due-within N` includes
  the overdue ones; `--group due` splits them out (overdue, today, the next 7
  days, later, no due date).
- `next` orders the ready tasks: in progress first, then by due day, then by
  how many tasks each would unblock. Its slack column is the baseline
  schedule's and appears only once some task has a duration.
- `status` shows counts by state, the share done, ready, blocked, overdue, the
  next due date and how many open tasks carry an estimate — for the project,
  then one row per root concept; `status <ID>` does the same for a concept and
  its children. Each task counts once per row, however many of the row's
  concepts it is linked to.
- `diff` matches tasks and concepts by ID and lists what was added, removed
  and changed, field by field (state, due, dependencies, concepts, refs,
  name, parent, description). NEW defaults to the project file.
- Internally every state falls in one of three categories — actionable,
  parked, closed — and the views decide on the category, so a state added
  later joins one without changing them.

### Scheduling

`mindtask schedule` computes a Critical Path Method (CPM) schedule from task
durations (in days) and finish-to-start dependencies: each task's earliest
start/finish, its slack, the critical path, and the overall project duration.

```sh
mindtask schedule                 # full schedule table + critical chains
mindtask schedule --critical      # only the critical-path tasks
mindtask schedule --format json   # every CPM figure per task, as data
```

Times are day-offsets from the project start. A task without a `--duration`
is *unestimated*: it takes no time, so it still passes its dependencies on,
but it is never critical — the schedule cannot put a task on the longest path
without knowing how long it takes — and its duration prints as `-`. An
explicit `--duration 0` is a milestone and can be critical. If no task has a
duration above zero there is nothing to schedule, no task is critical, and
the command says so.

When several chains tie for longest, the critical path is all of their
tasks together; `Critical chains` lists each chain on its own (at most 20),
walking only dependencies with no gap. Every rendering ends with the basis
line: a baseline, and how many tasks have no duration.

The schedule is a **baseline, not a forecast**: it describes the undated plan
from its durations and dependencies alone. Task state, due dates and today's
date are not inputs, so a finished task keeps its full duration and can stay
on the critical path. Read it as "how long the plan takes", not "how much is
left" or "when it will finish".

### Import

Merge a typed concept-graph JSONL stream (the contract `pdfdex graph --format
jsonl` emits — one JSON object per line) into the concept tree as a strict
subtree.

```sh
mindtask import <FILE|-> --under <ID> [--min-docs <N>] [--reparent] [--dry-run]
```

The importer takes the graph's `is-a` edges and projects that sub-DAG onto a
tree merged under concept `<ID>`: multi-parent nodes keep their highest-weight
parent, cycles are broken at their weakest edge, and parentless concepts are
grouped under a category umbrella (named `<category> (category)` when a node
already carries the category's name, so the two never merge). `--min-docs <N>`
drops nodes seen in fewer than `N` documents (default 1).

The input is checked line by line: a `node` line or an `is-a` edge with a
missing or wrongly typed field, a line without `type`, or a name the tree
cannot hold is an error naming the line, and nothing is imported. Lines of a
`type` the importer does not read are skipped and counted. Names are trimmed,
so a padded name matches its concept on the next run.

Merging is by name within the target subtree and **add-only by default** —
existing concepts are never moved or deleted. When a projected parent differs
from the current one, the drift is reported but not applied unless you pass
`--reparent`. `--dry-run` prints the full projection and merge report without
writing anything.

### Export

Generate diagrams for external renderers. Two formats are implemented:
**`plantuml`** for all four diagram types, and **`dot`** (Graphviz, alias
`graphviz`) for the two that are graphs — `tree` and `dag`. `mermaid` is
accepted as a value but every call returns an error and exits non-zero, so a
script can never mistake a placeholder for a diagram; so do `dot gantt` and
`dot wbs`.

```sh
mindtask export <FORMAT> <DIAGRAM> [ROOT_ID] [--by schedule|due]
```

Diagram types:

| Diagram | Description | Root ID type | Formats |
|---------|-------------|--------------|---------|
| `tree`  | Concept tree (mindmap / left-to-right graph) | Concept ID (renders subtree) | plantuml, dot |
| `dag`   | Task dependency graph | Task ID (renders downstream) | plantuml, dot |
| `gantt` | Gantt chart — by schedule or by due date (see below) | — (rejected if given) | plantuml |
| `wbs`   | Work breakdown structure (concepts + tasks) | Concept ID (renders subtree) | plantuml |

Examples:

```sh
mindtask export plantuml tree           # Full concept tree
mindtask export plantuml tree 1         # Subtree rooted at concept 1
mindtask export plantuml dag            # Full task DAG
mindtask export plantuml dag 1          # Task 1 and its downstream dependents
mindtask export plantuml gantt          # Gantt chart, by schedule or due date as the data allows
mindtask export plantuml gantt --by due # Gantt chart of the due dates
mindtask export plantuml wbs            # Work breakdown structure
mindtask export plantuml wbs 1          # WBS subtree rooted at concept 1
mindtask export dot tree                # Concept tree as a Graphviz digraph
mindtask export dot dag 1               # Downstream of task 1, Graphviz
```

Output is written to stdout. Pipe to a file and render with PlantUML, or
straight into Graphviz (which needs no Java runtime):

```sh
mindtask export plantuml dag > dag.puml
java -jar plantuml.jar -tsvg dag.puml
mindtask export dot dag | dot -Tsvg -o dag.svg
```

In the DOT output, done tasks are greyed and in-progress ones gold; when the
project has durations, the critical path — its tasks and the edges between
them — is drawn bold. Several concept roots hang under a synthetic *Project*
node, as in the PlantUML mindmap.

#### The Gantt chart

The chart is drawn **by schedule** — bars at their CPM offsets, one
`starts at` constraint per dependency, the critical path in red — or **by due
date**, each bar ending on its task's due day in the project timezone.
Without `--by` it is by schedule when some task has a duration above zero, by
due date when none does but some task has a due date, and an error when
neither (nothing to chart). A task without a duration is never a bar: by
schedule it is left off, by due date it is a milestone on its due day; a
duration of `0` is a milestone either way. Lengths are written to the hour
(`1 day and 12 hours`), PlantUML's finest unit. What the chart leaves out or
rounds is printed to stderr (`note: 12 tasks without a duration are not on the
chart`) and repeated as a comment in the chart, so stdout stays a clean
diagram.

#### Names in generated diagrams

Names are user text written into diagram syntax. Whitespace runs (including
newlines) collapse to a single space everywhere. PlantUML reads markup in
every label — Creole (`**bold**`, `--strike--`, `~`), HTML-like tags,
`%functions()`, `$variables`, `[[links]]`, `\n` — so every character that
could start markup is written by its code point, `<U+XXXX>`, which PlantUML
shows as the character itself; a name renders exactly as written, quotes and
brackets included. DOT labels escape `"` and `\`, as that syntax allows. A
name that reduces to nothing renders as `(unnamed)`. Ordinary names pass
through untouched.

Tasks are identified in the output by their ID (`t<id>`), with the name used
only as a display label — so two tasks sharing a name stay distinct in the
generated chart.

## Concurrent writers

Parallel agents, an agent and a person, two shells: write commands may
overlap. Each one takes an advisory lock before it loads the project and
holds it until its save has replaced the file, so writers queue instead of
overwriting each other, and every new ID is handed out once. A writer waits
up to 5 seconds for the lock (`MINDTASK_LOCK_WAIT_MS` changes that), then
gives up with exit status 1 and nothing changed. Reads take no lock and never
wait: a save replaces the file in one rename, so a reader always sees one
whole version.

The lock is a sidecar file next to the project file, `.mindtask.json.lock`
(`<file>.lock` under `-f`), created with the project file's mode and group and
never deleted. Add it to `.gitignore`.

Writers that do not take the lock — mindtask 0.14 and older, an editor, a
`git checkout` — are caught at save time: if the file no longer holds what the
command loaded, the save is refused (exit status 1, "changed since this
command read it") and the other change is kept. Run the command again. Upgrade
every machine that writes a shared project file, since an older binary can
still overwrite a newer one's change.

## Limits

These hold for 0.17.x; the plan to lift them is in
[`docs/REVIEW-0.14.0.md`](https://github.com/theHausdorffMetric/mindtask/blob/master/docs/REVIEW-0.14.0.md).

- **IDs are not stable.** A new ID is the highest existing one plus one, so
  removing the highest-numbered task or concept lets its ID come back on the
  next `add`. `concept normalize` renumbers almost every concept and prints
  the old→new mapping only under `--dry-run`: run that first if anything
  outside the file cites concept IDs.
- **Git branches collide.** Two branches that each add a task give both tasks
  the same ID. Resolving the merge conflict by taking one side produces a file
  that validates, with one task gone and the other side's dependencies and
  links pointing at the survivor. Add tasks on one branch, or re-add them after
  a rebase.
- **`schedule` is a baseline** (see [Scheduling](#scheduling)).

Output goes to stdout only after the command has saved, so a write can no
longer be cut short by a closed pipe, and a reader that stops early
(`mindtask report | head`) ends the command quietly with exit 0.

Tables fit the terminal they are shown on by shortening the name column.
Output that is not a terminal — a pipe, a file — is never shortened, so
`mindtask task ls | grep …` sees every name whole; `--width <COLS>` fits a
table on purpose. Descriptions wrap to `--width`, else the configured
`wrap_width`, else the terminal, else 80 columns; the stored `wrap_width`
never cuts a name. Widths are display columns: a CJK character takes two.

## Data Model

```json
{
  "version": 2,
  "timezone": "America/New_York",
  "wrap_width": 80,
  "concepts": [
    { "id": 1, "name": "Backend" },
    { "id": 2, "name": "API", "parent": 1, "refs": ["docs/api-design.md"] },
    { "id": 3, "name": "Database", "parent": 1 }
  ],
  "tasks": [
    { "id": 1, "name": "Design API", "state": "done", "concepts": [2] },
    {
      "id": 2,
      "name": "Implement API",
      "state": "todo",
      "duration": 5.0,
      "due": "2025-03-15T00:00:00-04:00[America/New_York]",
      "depends_on": [1],
      "concepts": [2],
      "refs": ["docs/api-design.md#auth", "https://example.org/rfc"]
    }
  ]
}
```

Optional fields (`description`, `duration`, `due`, `depends_on`, `concepts`, `parent`, `refs`) are omitted from the JSON when empty or unset.

`version` is the **file-format version**, currently `2` (0.12.0 added `refs`).
A file declaring a newer version than the binary understands is refused with a
message to upgrade, and so is a file carrying a field the binary does not know
— in both cases rather than reading it and silently dropping data on the next
save. A version-1 file loads unchanged and is marked `2` when next saved. Note
that binaries **older than 0.12.0 do drop `refs`** on save, since they neither
check the version nor refuse unknown fields; upgrade every machine that writes
a shared project file before adding refs to it.

The file is written **atomically**: new contents go to a temp file alongside it,
are flushed to disk, and only then replace the target by rename, with the parent
directory fsynced so a save that reported success survives power loss. An
interrupted or failed save leaves the previous file intact rather than truncated.
This does mean a save needs write permission on the *directory*, not just the
file — writing into a read-only directory fails rather than silently falling back
to a truncating write. Replacing a file preserves its permission bits and,
where your account may set it, its group. A project file that is a symlink is
saved through the link: the file it points to is replaced and the link stays.
The temp file is named `<file>.XXXXXX.tmp`; one left behind by a killed save
is removed by the next write.

## Key Design Decisions

| Decision | Choice | Why |
|---|---|---|
| Concept structure | Strict tree | Proven mindmap model. Simple, intuitive. |
| Task structure | DAG | Dependencies must be acyclic for scheduling to work. |
| Linking | Tasks → Concepts | Keeps the concept tree clean and independent. |
| Storage | Single JSON file | Human-readable, versionable with git, no database needed. |
| IDs | Auto-increment integers | Simple to type, context distinguishes concepts from tasks. |
| Timezones | IANA via `jiff` | RFC 9557 format preserves timezone identity across serialization. |
| Refs | Plain URI references, relative to the project file | Clickable anywhere a path is; no custom scheme to teach other tools. Existence is the only check — mindtask never parses the cited page. |
| Format version | Newer files and unknown fields refused on load | A file from a newer mindtask is rejected loudly, not read with its additions silently dropped on save. |

## Library

mindtask is also usable as a Rust library (`use mindtask::...`):

- `mindtask::model` — `Project`, `Concept`, `Task`, typed IDs (`ConceptId`, `TaskId`), input validation (`validate_name`, `validate_duration`, `validate_ref`, `blank_as_none`), ref classification (`reference::{RefOwner, RefKind, classify}`), `FORMAT_VERSION`
- `mindtask::graph` — Tree validation, DAG cycle detection, topological sort, project validation (`GraphError`), every problem at once (`check::check_project`), the CPM schedule
- `mindtask::refs` — Ref resolution against the project file's directory and the existence check (`base_dir`, `status`, `check`)
- `mindtask::store` — JSON persistence (load/save; refuses newer format versions)
- `mindtask::report` — View models behind the listings (`Report`, `TaskListing`, `ScheduleView`, `ConceptTree`, with `NextView`, `StatusView` and `ProjectDiff` from the modules above; the primary-concept grouping and breadcrumbs) — also the shape of the CLI's JSON output
- `mindtask::clock` — `Today`: the current moment in the project timezone and the calendar-day rule for due dates (`when`, `days_until`, `is_overdue`)
- `mindtask::progress` — Readiness and progress: the three state categories, `Board` (blockers, ready, what a task unblocks, subtrees), the `task ls` query (`TaskQuery`, `select`), `NextView`, `StatusView` and its `Rollup`
- `mindtask::diff` — `ProjectDiff::between(old, new)`: what changed, by ID and field
- `mindtask::chart` — The Gantt chart's rows (`Chart::build`, by schedule or due date), the view model every Gantt renderer draws from
- `mindtask::export` — Diagram generation: `render(project, Format, Diagram)` with the root typed per kind, returning the text and its notes or an `ExportError` (PlantUML for every diagram, Graphviz DOT for tree and dag; Mermaid returns an error)

## License

GPL-3.0-only
