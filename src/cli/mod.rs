#[macro_use]
mod out;

mod concept;
mod config;
mod format;
mod import;
mod markdown;
mod project;
mod reference;
mod render;
mod report;
mod schedule;
mod search;
mod state_filter;
mod task;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use mindtask::model::id::{ConceptId, TaskId};
use mindtask::model::reference::RefOwner;
use mindtask::model::task::TaskState;

use format::OutputFormat;
use render::DescMode;
use state_filter::{StateArg, StateFilter};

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
    /// Link a task to a concept
    Link {
        /// Task ID (e.g. 1)
        task_id: TaskId,
        /// Concept ID (e.g. 1)
        concept_id: ConceptId,
    },
    /// Unlink a task from a concept
    Unlink {
        /// Task ID (e.g. 1)
        task_id: TaskId,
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
        /// Output format (plantuml, mermaid)
        format: mindtask::export::Format,
        /// Diagram type (tree, dag, gantt, wbs)
        diagram: mindtask::export::DiagramKind,
        /// Optional root ID (concept ID for tree/wbs, task ID for dag; not accepted for gantt)
        root: Option<String>,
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
    /// Show the computed schedule: earliest start/finish, slack, critical path
    Schedule {
        /// Show only tasks on the critical path
        #[arg(long)]
        critical: bool,
        /// Output format
        #[arg(long, value_enum, default_value_t)]
        format: OutputFormat,
    },
    /// Validate the project file: tree, DAG, cross-references, and that every
    /// relative ref points at an existing file
    Validate,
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
        #[arg(long)]
        description: Option<String>,
        /// Clear the description
        #[arg(long)]
        clear_description: bool,
        /// New duration in days
        #[arg(long, value_parser = task::parse_duration)]
        duration: Option<f64>,
        /// Clear the duration
        #[arg(long)]
        clear_duration: bool,
    },
    /// Remove a task
    Rm {
        /// Task ID to remove (e.g. 1)
        id: TaskId,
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
    /// Show details of a task
    Show {
        /// Task ID (e.g. 1)
        id: TaskId,
    },
    /// Set the state of a task
    State {
        /// Task ID (e.g. 1)
        id: TaskId,
        /// New state: todo, in_progress, or done
        state: TaskState,
    },
    /// Set or clear the due date of a task
    Due {
        /// Task ID (e.g. 1)
        id: TaskId,
        /// Due date (e.g. 2025-03-15T14:00, 2025-03-15T14:00[America/New_York])
        date: Option<String>,
        /// Clear the due date
        #[arg(long)]
        clear: bool,
    },
}

#[derive(Subcommand)]
enum DependCommand {
    /// Add a dependency between tasks
    Add {
        /// Task that depends on another (e.g. 2)
        task_id: TaskId,
        /// Task that must finish first (e.g. 1)
        depends_on: TaskId,
    },
    /// Remove a dependency between tasks
    Rm {
        /// Task that has the dependency (e.g. 2)
        task_id: TaskId,
        /// Dependency to remove (e.g. 1)
        depends_on: TaskId,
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
    /// when a cited page was renamed
    Mv {
        /// Path part to replace (e.g. knowledge/old.md)
        old: String,
        /// Replacement (e.g. knowledge/new.md)
        new: String,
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
            "no {} found in the current directory\n\
             Run 'mindtask init' to create a new project, or pass --file <PATH>.",
            PROJECT_FILE
        );
    }
}

fn load_project(path: &Path) -> Result<mindtask::model::project::Project> {
    let proj = mindtask::store::json::load(path)
        .with_context(|| format!("failed to load project from {}", path.display()))?;
    // Reject malformed on-disk files (duplicate IDs, dangling refs, cyclic tree)
    // before any command operates on them. Some of these would otherwise cause
    // incorrect results or hangs. `mindtask validate` reports the same errors.
    mindtask::graph::dag::validate_project(&proj).map_err(|e| {
        anyhow::anyhow!(
            "{} is invalid: {e}\n\
             Fix the file or run 'mindtask validate' for details.",
            path.display()
        )
    })?;
    Ok(proj)
}

fn save_project(path: &Path, project: &mindtask::model::project::Project) -> Result<()> {
    mindtask::store::json::save(path, project)
        .with_context(|| format!("failed to save project to {}", path.display()))
        // The buffered "Added …" / "Updated …" lines describe a change that
        // did not persist; only the error is printed.
        .inspect_err(|_| out::discard())
}

/// Run the command, then write its buffered output (see [`out`]). Output
/// reaches stdout only after any save, and a closed pipe ends quietly.
pub fn run() -> Result<()> {
    let result = dispatch();
    let flushed = out::flush().context("writing to stdout");
    result.and(flushed)
}

fn dispatch() -> Result<()> {
    let Cli { file, command } = Cli::parse();
    let file = file.as_deref();

    match command {
        Command::Init { timezone } => project::init(file, timezone),
        Command::Report {
            description,
            state,
            format,
        } => {
            let path = resolve_project_file(file)?;
            let proj = load_project(&path)?;
            report::run(
                &proj,
                &StateFilter::new(&state),
                description.unwrap_or_default(),
                format,
            )
        }
        Command::Schedule { critical, format } => {
            let path = resolve_project_file(file)?;
            let proj = load_project(&path)?;
            schedule::run(&proj, critical, format)
        }
        Command::Validate => {
            let path = resolve_project_file(file)?;
            // Load without the validating wrapper so this command can produce its
            // own diagnostic instead of being blocked by load_project's check.
            let proj = mindtask::store::json::load(&path)
                .with_context(|| format!("failed to load project from {}", path.display()))?;
            project::validate(&proj, mindtask::refs::base_dir(&path))
        }
        Command::Concept(cmd) => {
            let path = resolve_project_file(file)?;
            let mut proj = load_project(&path)?;
            match cmd {
                ConceptCommand::Add {
                    name,
                    parent,
                    description,
                    refs,
                } => concept::add(&mut proj, name, parent, description, refs)?,
                ConceptCommand::Rm { id } => concept::remove(&mut proj, id)?,
                ConceptCommand::Edit {
                    id,
                    name,
                    description,
                    clear_description,
                } => concept::edit(&mut proj, id, name, description, clear_description)?,
                ConceptCommand::Mv {
                    id,
                    parent,
                    before,
                    after,
                } => concept::mv(&mut proj, id, parent, before, after)?,
                ConceptCommand::Ls => {
                    concept::list(&proj);
                    return Ok(());
                }
                ConceptCommand::Tree {
                    id,
                    description,
                    format,
                } => {
                    concept::tree(&proj, id, description.unwrap_or_default(), format)?;
                    return Ok(());
                }
                ConceptCommand::Show { id } => {
                    concept::show(&proj, id)?;
                    return Ok(());
                }
                ConceptCommand::Report {
                    id,
                    description,
                    state,
                } => {
                    concept::report(
                        &proj,
                        id,
                        description.unwrap_or_default(),
                        &StateFilter::new(&state),
                    )?;
                    return Ok(());
                }
                ConceptCommand::Normalize { dry_run } => {
                    concept::normalize(&mut proj, dry_run)?;
                    if dry_run {
                        return Ok(());
                    }
                }
            }
            save_project(&path, &proj)
        }
        Command::Task(cmd) => {
            let path = resolve_project_file(file)?;
            let mut proj = load_project(&path)?;
            match cmd {
                TaskCommand::Add {
                    name,
                    description,
                    duration,
                    due,
                    concepts,
                    refs,
                } => task::add(&mut proj, name, description, duration, due, concepts, refs)?,
                TaskCommand::Edit {
                    id,
                    name,
                    description,
                    clear_description,
                    duration,
                    clear_duration,
                } => task::edit(
                    &mut proj,
                    id,
                    name,
                    description,
                    clear_description,
                    duration,
                    clear_duration,
                )?,
                TaskCommand::Rm { id } => task::remove(&mut proj, id)?,
                TaskCommand::Ls {
                    state,
                    description,
                    format,
                } => {
                    task::list(
                        &proj,
                        &StateFilter::new(&state),
                        description.unwrap_or_default(),
                        format,
                    )?;
                    return Ok(());
                }
                TaskCommand::Show { id } => {
                    task::show(&proj, id)?;
                    return Ok(());
                }
                TaskCommand::State { id, state } => task::set_state(&mut proj, id, state)?,
                TaskCommand::Due { id, date, clear } => task::set_due(&mut proj, id, date, clear)?,
            }
            save_project(&path, &proj)
        }
        Command::Depend(cmd) => {
            let path = resolve_project_file(file)?;
            let mut proj = load_project(&path)?;
            match cmd {
                DependCommand::Add {
                    task_id,
                    depends_on,
                } => task::add_dep(&mut proj, task_id, depends_on)?,
                DependCommand::Rm {
                    task_id,
                    depends_on,
                } => task::remove_dep(&mut proj, task_id, depends_on)?,
            }
            save_project(&path, &proj)
        }
        Command::Link {
            task_id,
            concept_id,
        } => {
            let path = resolve_project_file(file)?;
            let mut proj = load_project(&path)?;
            task::link(&mut proj, task_id, concept_id)?;
            save_project(&path, &proj)
        }
        Command::Unlink {
            task_id,
            concept_id,
        } => {
            let path = resolve_project_file(file)?;
            let mut proj = load_project(&path)?;
            task::unlink(&mut proj, task_id, concept_id)?;
            save_project(&path, &proj)
        }
        Command::Ref(cmd) => {
            let path = resolve_project_file(file)?;
            let mut proj = load_project(&path)?;
            let modified = match cmd {
                RefCommand::Add { uri, task, concept } => {
                    reference::add(&mut proj, ref_owner(task, concept), &uri)?
                }
                RefCommand::Rm { uri, task, concept } => {
                    reference::rm(&mut proj, ref_owner(task, concept), &uri)?
                }
                RefCommand::Ls { broken } => {
                    reference::ls(&proj, mindtask::refs::base_dir(&path), broken);
                    false
                }
                RefCommand::Mv { old, new, dry_run } => {
                    reference::mv(&mut proj, &old, &new, dry_run)?
                }
            };
            if modified {
                save_project(&path, &proj)?;
            }
            Ok(())
        }
        Command::Import {
            input,
            under,
            min_docs,
            reparent,
            dry_run,
        } => {
            let path = resolve_project_file(file)?;
            // Input first: the load-to-save window must not include the time
            // a producer piped into `import -` takes to run.
            let graph = import::read_input(&input)?;
            let mut proj = load_project(&path)?;
            if import::run(&mut proj, &graph, under, min_docs, reparent, dry_run)? {
                save_project(&path, &proj)?;
            }
            Ok(())
        }
        Command::Search { query, description } => {
            let path = resolve_project_file(file)?;
            let proj = load_project(&path)?;
            search::search(&proj, &query, description);
            Ok(())
        }
        Command::Export {
            format,
            diagram,
            root,
        } => {
            let path = resolve_project_file(file)?;
            let proj = load_project(&path)?;
            let output = mindtask::export::render(&proj, format, diagram, root.as_deref())
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            say_raw!("{output}");
            Ok(())
        }
        Command::Config(cmd) => {
            let path = resolve_project_file(file)?;
            let mut proj = load_project(&path)?;
            match cmd {
                ConfigCommand::Timezone { timezone, show } => {
                    if config::timezone(&mut proj, timezone, show)? {
                        save_project(&path, &proj)?;
                    }
                }
                ConfigCommand::WrapWidth { width, clear, show } => {
                    if config::wrap_width(&mut proj, width, clear, show)? {
                        save_project(&path, &proj)?;
                    }
                }
            }
            Ok(())
        }
    }
}
