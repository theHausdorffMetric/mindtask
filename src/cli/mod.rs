#[macro_use]
mod out;

mod concept;
mod config;
mod daily;
mod diff;
mod export;
mod format;
mod import;
mod markdown;
mod project;
mod reference;
mod render;
mod report;
mod schedule;
mod search;
mod skill;
mod state_filter;
mod task;

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use mindtask::clock::Today;
use mindtask::model::id::{ConceptId, TaskId};
use mindtask::model::project::Project;
use mindtask::model::reference::RefOwner;
use mindtask::progress::TaskQuery;
use mindtask::store::json::Snapshot;
use mindtask::store::lock::WriteLock;

use format::OutputFormat;
use render::DescMode;
use state_filter::{StateArg, StateFilter, TaskStateArg};

const PROJECT_FILE: &str = ".mindtask.json";

/// Timezone assigned to a new project when `init` is run without `--timezone`.
const DEFAULT_TIMEZONE: &str = "Europe/Zurich";

#[derive(Parser)]
#[command(
    name = "mindtask",
    about = "Combine mindmaps with task dependency graphs",
    version
)]
pub struct Cli {
    /// Path to the project file to operate on, instead of `.mindtask.json`
    /// in the current directory
    #[arg(short = 'f', long = "file", global = true, value_name = "PATH")]
    file: Option<PathBuf>,

    /// The moment to take as now, instead of the system clock: any form
    /// `--due` accepts (e.g. 2026-11-28, 2026-11-28T09:00), read in the
    /// project timezone. Due dates are compared by calendar day there
    #[arg(long, global = true, value_name = "WHEN")]
    now: Option<String>,

    /// Columns to fit text output to: tables shorten their name column to
    /// it and descriptions wrap to it. Default: the terminal's width; off a
    /// terminal, tables are never shortened and descriptions wrap to the
    /// configured wrap width (else 80)
    #[arg(
        id = "output_width",
        long = "width",
        global = true,
        value_name = "COLS"
    )]
    width: Option<usize>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize a new project in the current directory (or at --file)
    Init {
        /// Default timezone (IANA name, e.g. "America/New_York")
        #[arg(long, default_value = DEFAULT_TIMEZONE)]
        timezone: String,
    },
    /// Manage concepts in the concept tree
    #[command(subcommand)]
    Concept(ConceptCommand),
    /// Manage tasks
    #[command(subcommand)]
    Task(TaskCommand),
    /// Manage task dependencies
    #[command(subcommand)]
    Depend(DependCommand),
    /// Link tasks to a concept
    Link {
        /// Task IDs, comma-separated (e.g. 1 or 1,2,3)
        #[arg(
            value_delimiter = ',',
            num_args = 1,
            required = true,
            value_name = "TASK_IDS"
        )]
        task_ids: Vec<TaskId>,
        /// Concept ID (e.g. 1)
        concept_id: ConceptId,
    },
    /// Unlink tasks from a concept
    Unlink {
        /// Task IDs, comma-separated (e.g. 1 or 1,2,3)
        #[arg(
            value_delimiter = ',',
            num_args = 1,
            required = true,
            value_name = "TASK_IDS"
        )]
        task_ids: Vec<TaskId>,
        /// Concept ID (e.g. 1)
        concept_id: ConceptId,
    },
    /// Manage refs: citations from tasks and concepts to pages (paths relative
    /// to the project file, e.g. an OKF bundle page, or URLs)
    #[command(subcommand)]
    Ref(RefCommand),
    /// Search concepts and tasks by name (and ref)
    Search {
        /// Search query (case-insensitive substring match)
        query: String,
        /// Also search descriptions, and show the matching excerpt
        #[arg(short, long)]
        description: bool,
    },
    /// Export project data as a diagram
    Export {
        /// Output format
        #[arg(value_enum)]
        format: export::FormatArg,
        /// Diagram type
        #[arg(value_enum)]
        diagram: export::DiagramArg,
        /// Optional root ID (concept ID for tree/wbs, task ID for dag; not accepted for gantt)
        root: Option<String>,
        /// What places the Gantt bars: the computed schedule, or due dates.
        /// Default: by schedule when some task has a duration, else by due date
        #[arg(long, value_enum)]
        by: Option<export::ChartByArg>,
    },
    /// Report the whole project: the concept tree, then the tasks grouped by
    /// concept in tree order (`task ls` is the flat, ID-ordered list)
    Report {
        /// Show descriptions: bare for the full text, `=short` for a
        /// one-line lede
        #[arg(
            short,
            long,
            value_name = "MODE",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "full"
        )]
        description: Option<DescMode>,
        /// Show only tasks in these states: todo, in_progress, done, or all
        /// (comma-separated or repeated)
        #[arg(
            long,
            value_name = "STATE,...",
            value_delimiter = ',',
            default_value = "todo,in_progress"
        )]
        state: Vec<StateArg>,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// What to work on: the tasks that can start now (every dependency
    /// done), in progress first, then by due date, then by how many tasks
    /// each unblocks
    Next {
        /// Show at most this many tasks
        #[arg(short = 'n', long, value_name = "N", default_value_t = 10)]
        limit: usize,
        /// Show every ready task
        #[arg(long, conflicts_with = "limit")]
        all: bool,
        /// Only tasks linked to this concept or one below it
        #[arg(long, value_name = "ID")]
        concept: Option<ConceptId>,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// How far along the project (or one concept) is: counts by state,
    /// share done, ready, blocked, overdue, next due, and how many open
    /// tasks carry an estimate; then one row per root concept (per child)
    Status {
        /// Concept to report on, with a row per child (default: the whole
        /// project, a row per root concept)
        id: Option<ConceptId>,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// What changed between two versions of a project file, matched by ID
    /// (e.g. `git show HEAD~1:.mindtask.json | mindtask diff -`)
    Diff {
        /// The older version: a path, or "-" for stdin
        old: PathBuf,
        /// The newer version (default: the project file)
        new: Option<PathBuf>,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// Show the computed schedule: earliest start/finish, slack, critical path
    Schedule {
        /// Show only tasks on the critical path
        #[arg(long)]
        critical: bool,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// Validate the project file and report every problem: tree, DAG,
    /// cross-references, stored values, and that every relative ref points
    /// at an existing file
    Validate {
        /// Skip the ref check (no filesystem access)
        #[arg(long)]
        no_refs: bool,
    },
    /// Import a typed concept-graph JSONL (e.g. pdfdex `graph --format jsonl`):
    /// project its is-a slice onto a strict tree under a target concept
    Import {
        /// JSONL file to read, or "-" for stdin
        input: PathBuf,
        /// Concept ID the imported taxonomy lands under (e.g. 4)
        #[arg(long)]
        under: ConceptId,
        /// Drop graph nodes seen in fewer than this many documents
        #[arg(long, default_value_t = 1)]
        min_docs: usize,
        /// Re-parent existing (name-matched) concepts to the projected parent
        /// instead of only reporting the drift
        #[arg(long)]
        reparent: bool,
        /// Print the projection and merge report without saving
        #[arg(long)]
        dry_run: bool,
    },
    /// Manage project configuration
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Print, install, or check the agent skill that documents this binary
    #[command(subcommand)]
    Skill(SkillCommand),
}

impl Command {
    /// Whether the command may change the project, and so takes the write lock
    /// before loading. Conservative: dry runs and `config` getters count too.
    /// A command classed as read-only that changes the project anyway is still
    /// saved safely — it takes the lock at save time — so a wrong entry here
    /// costs only the lock's protection for its load-to-save window.
    fn may_write(&self) -> bool {
        match self {
            Command::Init { .. }
            | Command::Skill(_)
            | Command::Report { .. }
            | Command::Next { .. }
            | Command::Status { .. }
            | Command::Diff { .. }
            | Command::Schedule { .. }
            | Command::Validate { .. }
            | Command::Search { .. }
            | Command::Export { .. } => false,
            Command::Concept(cmd) => !matches!(
                cmd,
                ConceptCommand::Ls
                    | ConceptCommand::Tree { .. }
                    | ConceptCommand::Show { .. }
                    | ConceptCommand::Report { .. }
            ),
            Command::Task(cmd) => !matches!(cmd, TaskCommand::Ls { .. } | TaskCommand::Show { .. }),
            Command::Ref(cmd) => !matches!(cmd, RefCommand::Ls { .. }),
            Command::Depend(_)
            | Command::Link { .. }
            | Command::Unlink { .. }
            | Command::Import { .. }
            | Command::Config(_) => true,
        }
    }
}

#[derive(Subcommand)]
enum ConceptCommand {
    /// Add a new concept
    Add {
        /// Name of the concept
        name: String,
        /// Parent concept ID (e.g. 1)
        #[arg(long)]
        parent: Option<ConceptId>,
        /// Description
        #[arg(long)]
        description: Option<String>,
        /// Ref to attach (repeatable, e.g. --ref knowledge/page.md)
        #[arg(long = "ref", value_name = "URI")]
        refs: Vec<String>,
    },
    /// Remove a concept
    Rm {
        /// Concept ID to remove (e.g. 1)
        id: ConceptId,
    },
    /// Edit a concept's name or description
    Edit {
        /// Concept ID (e.g. 1)
        id: ConceptId,
        /// New name
        #[arg(long)]
        name: Option<String>,
        /// New description (use --clear-description to remove)
        #[arg(long)]
        description: Option<String>,
        /// Clear the description
        #[arg(long)]
        clear_description: bool,
    },
    /// Move a concept to a new parent and/or position it among siblings
    Mv {
        /// Concept ID to move (e.g. 1)
        id: ConceptId,
        /// New parent concept ID (e.g. 2), or "root" to make it a root concept
        #[arg(long)]
        parent: Option<String>,
        /// Place immediately before this sibling (e.g. 3); parent is taken from it
        #[arg(long, conflicts_with_all = ["parent", "after"])]
        before: Option<ConceptId>,
        /// Place immediately after this sibling (e.g. 3); parent is taken from it
        #[arg(long, conflicts_with = "parent")]
        after: Option<ConceptId>,
    },
    /// List all concepts
    Ls,
    /// Display the concept tree
    Tree {
        /// Root concept ID to display a subtree (e.g. 1)
        id: Option<ConceptId>,
        /// Show descriptions: bare for the full text, `=short` for a
        /// one-line lede
        #[arg(
            short,
            long,
            value_name = "MODE",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "full"
        )]
        description: Option<DescMode>,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// Show details of a concept
    Show {
        /// Concept ID (e.g. 1)
        id: ConceptId,
    },
    /// Report on a concept subtree and all related tasks
    Report {
        /// Root concept ID (e.g. 1)
        id: ConceptId,
        /// Show descriptions: bare for the full text, `=short` for a
        /// one-line lede
        #[arg(
            short,
            long,
            value_name = "MODE",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "full"
        )]
        description: Option<DescMode>,
        /// Show only tasks in these states: todo, in_progress, done, or all
        /// (comma-separated or repeated)
        #[arg(
            long,
            value_name = "STATE,...",
            value_delimiter = ',',
            default_value = "todo,in_progress"
        )]
        state: Vec<StateArg>,
    },
    /// Renumber concept IDs to 1..n in tree (DFS pre-order) order
    Normalize {
        /// Show the planned renumbering without modifying the file
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum TaskCommand {
    /// Add a new task
    Add {
        /// Name of the task
        name: String,
        /// Description
        #[arg(long)]
        description: Option<String>,
        /// Duration in days
        #[arg(long, value_parser = task::parse_duration)]
        duration: Option<f64>,
        /// Due date (e.g. 2025-03-15T14:00, 2025-03-15T14:00[America/New_York])
        #[arg(long)]
        due: Option<String>,
        /// Concept ID to link the task to (repeatable, e.g. --concept 1 --concept 2)
        #[arg(long = "concept")]
        concepts: Vec<ConceptId>,
        /// Tasks the new task depends on (comma-separated or repeated,
        /// e.g. --depends-on 1,2)
        #[arg(long, value_delimiter = ',', value_name = "IDS")]
        depends_on: Vec<TaskId>,
        /// Ref to attach (repeatable, e.g. --ref knowledge/page.md#section)
        #[arg(long = "ref", value_name = "URI")]
        refs: Vec<String>,
    },
    /// Edit a task's name, description, or duration
    Edit {
        /// Task ID (e.g. 1)
        id: TaskId,
        /// New name
        #[arg(long)]
        name: Option<String>,
        /// New description (use --clear-description to remove)
        #[arg(long, conflicts_with = "append")]
        description: Option<String>,
        /// Clear the description
        #[arg(long, conflicts_with = "append")]
        clear_description: bool,
        /// Add TEXT to the end of the description, as a new paragraph
        #[arg(long, value_name = "TEXT")]
        append: Option<String>,
        /// New duration in days
        #[arg(long, value_parser = task::parse_duration)]
        duration: Option<f64>,
        /// Clear the duration
        #[arg(long)]
        clear_duration: bool,
    },
    /// Remove tasks
    Rm {
        /// Task IDs to remove, comma-separated (e.g. 1 or 1,2,3)
        #[arg(value_delimiter = ',', required = true, value_name = "IDS")]
        ids: Vec<TaskId>,
    },
    /// Set or clear durations: ID=DAYS pairs, `-` for DAYS to clear (e.g.
    /// `task estimate 3=2 4=0.5 7=-`)
    Estimate {
        /// ID=DAYS pairs
        #[arg(required = true, value_name = "ID=DAYS", value_parser = task::parse_estimate)]
        estimates: Vec<(TaskId, Option<f64>)>,
    },
    /// List all tasks
    Ls {
        /// Show only tasks in these states: todo, in_progress, done, or all
        /// (comma-separated or repeated)
        #[arg(
            long,
            value_name = "STATE,...",
            value_delimiter = ',',
            default_value = "todo,in_progress"
        )]
        state: Vec<StateArg>,
        /// Only tasks that can start now: todo or in progress, every
        /// dependency done
        #[arg(long, conflicts_with = "blocked")]
        ready: bool,
        /// Only tasks waiting on a dependency that is not done; the
        /// dependency column then lists only those
        #[arg(long)]
        blocked: bool,
        /// Only open tasks due on a day before today (in the project
        /// timezone)
        #[arg(long)]
        overdue: bool,
        /// Only tasks due within DAYS days from today, overdue ones included
        #[arg(long, value_name = "DAYS")]
        due_within: Option<u32>,
        /// Only tasks linked to this concept or one below it
        #[arg(long, value_name = "ID")]
        concept: Option<ConceptId>,
        /// Row order (default: as the file stores the tasks)
        #[arg(long, value_enum)]
        sort: Option<state_filter::SortArg>,
        /// Group the rows: by due date (overdue, today, next 7 days, later,
        /// none) or by state
        #[arg(long, value_enum)]
        group: Option<state_filter::GroupArg>,
        /// Show descriptions: bare for the full text, `=short` for a
        /// one-line lede
        #[arg(
            short,
            long,
            value_name = "MODE",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "full"
        )]
        description: Option<DescMode>,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// Show details of tasks
    Show {
        /// Task IDs, comma-separated (e.g. 1 or 1,2,3)
        #[arg(value_delimiter = ',', required = true, value_name = "IDS")]
        ids: Vec<TaskId>,
    },
    /// Set the state of tasks
    State {
        /// Task IDs, comma-separated (e.g. 1 or 1,2,3)
        #[arg(
            value_delimiter = ',',
            num_args = 1,
            required = true,
            value_name = "IDS"
        )]
        ids: Vec<TaskId>,
        /// New state
        #[arg(value_enum)]
        state: TaskStateArg,
    },
    /// Set or clear the due date of tasks
    Due {
        /// Task IDs, comma-separated (e.g. 1 or 1,2,3)
        #[arg(value_delimiter = ',', num_args = 1, action = clap::ArgAction::Set, required = true, value_name = "IDS")]
        ids: Vec<TaskId>,
        /// Due date (e.g. 2025-03-15T14:00, 2025-03-15T14:00[America/New_York])
        date: Option<String>,
        /// Clear the due date
        #[arg(long)]
        clear: bool,
    },
}

#[derive(Subcommand)]
enum DependCommand {
    /// Add dependencies: TASK_ID depends on each of DEPENDS_ON
    Add {
        /// Task that depends on others (e.g. 2)
        task_id: TaskId,
        /// Tasks that must finish first, comma-separated (e.g. 1 or 1,3)
        #[arg(value_delimiter = ',', required = true, value_name = "DEPENDS_ON")]
        depends_on: Vec<TaskId>,
    },
    /// Remove dependencies of a task
    Rm {
        /// Task that has the dependencies (e.g. 2)
        task_id: TaskId,
        /// Dependencies to remove, comma-separated (e.g. 1 or 1,3)
        #[arg(value_delimiter = ',', required = true, value_name = "DEPENDS_ON")]
        depends_on: Vec<TaskId>,
    },
    /// Make each task depend on the one before it: `depend chain 1 2 3`
    /// adds 2 → 1 and 3 → 2
    Chain {
        /// Task IDs in order, first to last (at least two)
        #[arg(num_args = 2.., required = true, value_name = "IDS")]
        ids: Vec<TaskId>,
    },
}

#[derive(Subcommand)]
enum RefCommand {
    /// Attach a ref to a task or concept
    #[command(group(clap::ArgGroup::new("owner").required(true).args(["task", "concept"])))]
    Add {
        /// URI reference: a path relative to the project file
        /// (e.g. knowledge/page.md#section) or a URL
        uri: String,
        /// Task the ref belongs to (e.g. --task 8)
        #[arg(long, value_name = "ID")]
        task: Option<TaskId>,
        /// Concept the ref belongs to (e.g. --concept 12)
        #[arg(long, value_name = "ID")]
        concept: Option<ConceptId>,
    },
    /// Detach a ref from a task or concept
    #[command(group(clap::ArgGroup::new("owner").required(true).args(["task", "concept"])))]
    Rm {
        /// The ref, exactly as stored
        uri: String,
        /// Task the ref belongs to (e.g. --task 8)
        #[arg(long, value_name = "ID")]
        task: Option<TaskId>,
        /// Concept the ref belongs to (e.g. --concept 12)
        #[arg(long, value_name = "ID")]
        concept: Option<ConceptId>,
    },
    /// List every ref with its status: ok, missing (relative, target absent),
    /// or external (URL, not checked)
    Ls {
        /// Show only refs whose target is missing
        #[arg(long)]
        broken: bool,
    },
    /// Rewrite every ref whose path is OLD to NEW, keeping fragments — for
    /// when a cited page was renamed (or, with --prefix, a directory moved)
    Mv {
        /// Path part to replace (e.g. knowledge/old.md)
        old: String,
        /// Replacement (e.g. knowledge/new.md)
        new: String,
        /// Also rewrite every ref under OLD as a directory: `--prefix wiki
        /// docs` turns wiki/a.md into docs/a.md (whole path segments only)
        #[arg(long)]
        prefix: bool,
        /// Show what would change without saving
        #[arg(long)]
        dry_run: bool,
    },
}

/// The owner a `ref add`/`ref rm` targets. clap guarantees exactly one of the
/// two flags is present.
fn ref_owner(task: Option<TaskId>, concept: Option<ConceptId>) -> RefOwner {
    match (task, concept) {
        (Some(id), _) => RefOwner::Task(id),
        (None, Some(id)) => RefOwner::Concept(id),
        (None, None) => unreachable!("clap requires --task or --concept"),
    }
}

#[derive(Subcommand)]
enum SkillCommand {
    /// Print the skill bundled with this binary
    Print,
    /// Install the bundled skill as <DIR>/mindtask/SKILL.md
    Install {
        /// Skills directory (default: ~/.claude/skills)
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Check that the installed skill matches this binary (exit 3 if not)
    Check {
        /// Skills directory (default: ~/.claude/skills)
        #[arg(long)]
        dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ConfigCommand {
    /// Get or set the project timezone
    Timezone {
        /// Timezone to set (IANA name, e.g. "America/New_York")
        timezone: Option<String>,
        /// Show the current timezone
        #[arg(long)]
        show: bool,
    },
    /// Get or set the column width for wrapping descriptions in tree output
    WrapWidth {
        /// Width to set (columns). Omit to show the current value.
        width: Option<u32>,
        /// Clear the configured width (fall back to terminal width / 80)
        #[arg(long)]
        clear: bool,
        /// Show the current wrap width
        #[arg(long)]
        show: bool,
    },
}

/// Resolve the project file to use: an explicit `--file` override if given
/// (which must exist), otherwise `.mindtask.json` in the current directory.
/// The lookup does not walk up into parent directories.
fn resolve_project_file(override_path: Option<&Path>) -> Result<PathBuf> {
    match override_path {
        Some(p) => {
            if p.exists() {
                Ok(p.to_path_buf())
            } else {
                anyhow::bail!("project file not found: {}", p.display())
            }
        }
        None => find_project_file(),
    }
}

/// Look for `.mindtask.json` in the current directory only (no parent walk).
fn find_project_file() -> Result<PathBuf> {
    let dir = std::env::current_dir().context("cannot determine current directory")?;
    let candidate = dir.join(PROJECT_FILE);
    if candidate.exists() {
        Ok(candidate)
    } else {
        anyhow::bail!(
            "no {PROJECT_FILE} found in the current directory\n\
             Run 'mindtask init' to create a new project, or pass --file <PATH>."
        );
    }
}

/// How much of the project to check on load.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LoadCheck {
    /// Everything: the default for operational commands.
    Full,
    /// Everything but the project timezone: `config timezone`, so it can
    /// repair a file whose only problem is an unknown zone.
    Structure,
    /// Nothing: `validate`, which reports the problems itself.
    None,
}

/// Load the project, refusing a file that fails `check`. Returns the
/// snapshot the save checks against.
fn load_project(path: &Path, check: LoadCheck) -> Result<(Project, Snapshot)> {
    let (proj, snapshot) = mindtask::store::json::load_with_snapshot(path)
        .with_context(|| format!("failed to load project from {}", path.display()))?;
    // Reject malformed on-disk files (duplicate IDs, dangling refs, cyclic tree)
    // before any command operates on them. Some of these would otherwise cause
    // incorrect results or hangs. `mindtask validate` reports the same errors.
    let checked = match check {
        LoadCheck::Full => mindtask::graph::dag::validate_project(&proj),
        LoadCheck::Structure => mindtask::graph::dag::validate_structure(&proj),
        LoadCheck::None => Ok(()),
    };
    checked.map_err(|e| {
        anyhow::anyhow!(
            "{} is invalid: {e}\n\
             Fix the file or run 'mindtask validate' for details.",
            path.display()
        )
    })?;
    Ok((proj, snapshot))
}

/// The clock: `--now` read in the project timezone, else the system clock.
fn clock(project: &Project, now: Option<&str>) -> Result<Today> {
    match now {
        None => Ok(Today::system(project)),
        Some(text) => {
            let at = mindtask::model::task::parse_due(text, project.timezone_or_utc())
                .context("invalid --now")?;
            Ok(Today::new(at.timestamp(), project))
        }
    }
}

/// Save, unless another writer changed the file since `snapshot` was taken.
fn save_project(path: &Path, project: &Project, snapshot: &Snapshot) -> Result<()> {
    mindtask::store::json::save_if_unchanged(path, project, snapshot)
        .with_context(|| format!("failed to save project to {}", path.display()))
        // The buffered "Added …" / "Updated …" lines describe a change that
        // did not persist; only the error is printed.
        .inspect_err(|_| out::discard())
}

/// How long a write command waits for another writer's lock: 5 s, or
/// `MINDTASK_LOCK_WAIT_MS`.
fn lock_wait() -> Duration {
    std::env::var("MINDTASK_LOCK_WAIT_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map_or(Duration::from_secs(5), Duration::from_millis)
}

fn take_lock(path: &Path) -> Result<WriteLock> {
    Ok(mindtask::store::lock::acquire(path, lock_wait())?)
}

/// A check command found problems: `validate` on an invalid project or a
/// broken ref. Exits with status 3, apart from the runtime errors' 1.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct CheckFailed(pub String);

/// The process exit status for an error returned by [`run`]: 3 when a check
/// failed, 1 for every other runtime error. (Usage errors exit 2 from clap,
/// before [`run`] returns.)
pub fn exit_code(err: &anyhow::Error) -> u8 {
    if err.downcast_ref::<CheckFailed>().is_some() {
        3
    } else {
        1
    }
}

/// Run the command, then write its buffered output (see [`out`]). Output
/// reaches stdout only after any save, and a closed pipe ends quietly.
pub fn run() -> Result<()> {
    let result = dispatch();
    let flushed = out::flush().context("writing to stdout");
    result.and(flushed)
}

/// The one load site and the one save site.
///
/// Every command but `init` loads the project here, runs against it, and the
/// project is saved here if — and only if — the command changed it. Handlers
/// never decide whether to save, so a no-op (`task state` to the state a task
/// already has, `config wrap-width --clear` when none is set) leaves the file
/// untouched, and a dry run must rehearse on a copy.
fn dispatch() -> Result<()> {
    let Cli {
        file,
        now,
        width,
        command,
    } = Cli::parse();
    render::set_width(width);
    let file = file.as_deref();

    match command {
        Command::Init { timezone } => return project::init(file, timezone),
        Command::Diff { old, new, format } => {
            let new = match new {
                Some(p) => p,
                None => resolve_project_file(file)?,
            };
            return diff::run(&old, &new, format);
        }
        Command::Skill(cmd) => {
            return match cmd {
                SkillCommand::Print => {
                    skill::print();
                    Ok(())
                }
                SkillCommand::Install { dir } => skill::install(dir),
                SkillCommand::Check { dir } => skill::check(dir),
            };
        }
        _ => {}
    }
    let path = resolve_project_file(file)?;
    // Input first: the load-to-save window must not include the time a
    // producer piped into `import -` takes to run.
    let graph = match &command {
        Command::Import { input, .. } => Some(import::read_input(input)?),
        _ => None,
    };
    // A writer holds the lock from before its load until after its save, so
    // concurrent writers queue instead of overwriting each other.
    let mut lock = if command.may_write() {
        Some(take_lock(&path)?)
    } else {
        None
    };
    let check = match &command {
        Command::Validate { .. } => LoadCheck::None,
        Command::Config(ConfigCommand::Timezone { .. }) => LoadCheck::Structure,
        _ => LoadCheck::Full,
    };
    let (mut proj, snapshot) = load_project(&path, check)?;
    let loaded = proj.clone();
    let today = clock(&proj, now.as_deref())?;
    let result = execute(command, &mut proj, &path, graph, &today);
    if result.is_err() && proj != loaded {
        // A command that changed the project and then failed is not saved;
        // its buffered lines describe changes that did not persist.
        out::discard();
    }
    result?;
    if proj != loaded {
        // Every mutation goes through the model's guards, so this never fires
        // on a valid project; it keeps a bug from reaching the file.
        mindtask::graph::dag::validate_project(&proj).map_err(|e| {
            out::discard();
            anyhow::anyhow!("internal error: refusing to save an invalid project: {e}")
        })?;
        if lock.is_none() {
            lock = Some(take_lock(&path)?);
        }
        save_project(&path, &proj, &snapshot)?;
    }
    drop(lock);
    Ok(())
}

/// Run one command against the loaded project.
fn execute(
    command: Command,
    proj: &mut mindtask::model::project::Project,
    path: &Path,
    graph: Option<mindtask::import::GraphInput>,
    today: &Today,
) -> Result<()> {
    match command {
        Command::Init { .. } | Command::Skill(_) | Command::Diff { .. } => {
            unreachable!("handled before loading a project")
        }
        Command::Report {
            description,
            state,
            format,
        } => report::run(
            proj,
            &StateFilter::new(&state),
            description.unwrap_or_default(),
            format,
        ),
        Command::Next {
            limit,
            all,
            concept,
            format,
        } => daily::next(proj, today, (!all).then_some(limit), concept, format),
        Command::Status { id, format } => daily::status(proj, today, id, format),
        Command::Schedule { critical, format } => schedule::run(proj, critical, format),
        Command::Validate { no_refs } => project::validate(proj, path, no_refs),
        Command::Concept(cmd) => match cmd {
            ConceptCommand::Add {
                name,
                parent,
                description,
                refs,
            } => concept::add(proj, name, parent, description, refs),
            ConceptCommand::Rm { id } => concept::remove(proj, id),
            ConceptCommand::Edit {
                id,
                name,
                description,
                clear_description,
            } => concept::edit(proj, id, name, description, clear_description),
            ConceptCommand::Mv {
                id,
                parent,
                before,
                after,
            } => concept::mv(proj, id, parent, before, after),
            ConceptCommand::Ls => {
                concept::list(proj);
                Ok(())
            }
            ConceptCommand::Tree {
                id,
                description,
                format,
            } => concept::tree(proj, id, description.unwrap_or_default(), format),
            ConceptCommand::Show { id } => concept::show(proj, id),
            ConceptCommand::Report {
                id,
                description,
                state,
            } => concept::report(
                proj,
                id,
                description.unwrap_or_default(),
                &StateFilter::new(&state),
            ),
            ConceptCommand::Normalize { dry_run } => concept::normalize(proj, dry_run),
        },
        Command::Task(cmd) => match cmd {
            TaskCommand::Add {
                name,
                description,
                duration,
                due,
                concepts,
                depends_on,
                refs,
            } => task::add(
                proj,
                task::NewTask {
                    name,
                    description,
                    duration,
                    due,
                    concepts,
                    depends_on,
                    refs,
                },
            ),
            TaskCommand::Edit {
                id,
                name,
                description,
                clear_description,
                append,
                duration,
                clear_duration,
            } => task::edit(
                proj,
                id,
                task::TaskEdit {
                    name,
                    description,
                    clear_description,
                    append,
                    duration,
                    clear_duration,
                },
            ),
            TaskCommand::Rm { ids } => task::remove(proj, &ids),
            TaskCommand::Estimate { estimates } => task::estimate(proj, &estimates),
            TaskCommand::Ls {
                state,
                ready,
                blocked,
                overdue,
                due_within,
                concept,
                sort,
                group,
                description,
                format,
            } => {
                let query = TaskQuery {
                    states: StateFilter::new(&state).states(),
                    ready,
                    blocked,
                    overdue,
                    due_within,
                    concept,
                    sort: sort.map(Into::into).unwrap_or_default(),
                    group: group.map(Into::into),
                };
                task::list(proj, &query, today, description.unwrap_or_default(), format)
            }
            TaskCommand::Show { ids } => task::show(proj, &ids, today),
            TaskCommand::State { ids, state } => task::set_state(proj, &ids, state.into()),
            TaskCommand::Due { ids, date, clear } => task::set_due(proj, &ids, date, clear),
        },
        Command::Depend(cmd) => match cmd {
            DependCommand::Add {
                task_id,
                depends_on,
            } => task::add_deps(proj, task_id, &depends_on),
            DependCommand::Rm {
                task_id,
                depends_on,
            } => task::remove_deps(proj, task_id, &depends_on),
            DependCommand::Chain { ids } => task::chain(proj, &ids),
        },
        Command::Link {
            task_ids,
            concept_id,
        } => task::link(proj, &task_ids, concept_id),
        Command::Unlink {
            task_ids,
            concept_id,
        } => task::unlink(proj, &task_ids, concept_id),
        Command::Ref(cmd) => match cmd {
            RefCommand::Add { uri, task, concept } => {
                reference::add(proj, ref_owner(task, concept), &uri)
            }
            RefCommand::Rm { uri, task, concept } => {
                reference::rm(proj, ref_owner(task, concept), &uri)
            }
            RefCommand::Ls { broken } => {
                reference::ls(proj, mindtask::refs::base_dir(path), broken);
                Ok(())
            }
            RefCommand::Mv {
                old,
                new,
                prefix,
                dry_run,
            } => reference::mv(proj, &old, &new, prefix, dry_run),
        },
        Command::Import {
            under,
            min_docs,
            reparent,
            dry_run,
            ..
        } => {
            let graph = graph.expect("import input is read before loading");
            import::run(proj, &graph, under, min_docs, reparent, dry_run)
        }
        Command::Search { query, description } => {
            search::search(proj, &query, description);
            Ok(())
        }
        Command::Export {
            format,
            diagram,
            root,
            by,
        } => export::run(proj, format, diagram, root.as_deref(), by),
        Command::Config(cmd) => match cmd {
            ConfigCommand::Timezone { timezone, show } => config::timezone(proj, timezone, show),
            ConfigCommand::WrapWidth { width, clear, show } => {
                config::wrap_width(proj, width, clear, show)
            }
        },
    }
}
