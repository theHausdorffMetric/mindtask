use std::path::Path;

use anyhow::{Context, Result};

use mindtask::graph::check::{Kind, Problem, check_project};
use mindtask::model::project::Project;
use mindtask::model::task::stale_due_offset;
use mindtask::refs::{self, BrokenRef, RefStatus};
use mindtask::store::json;

use super::{CheckFailed, PROJECT_FILE};

/// Create a new, empty project file: at `target` when `-f` names one,
/// otherwise `.mindtask.json` in the current directory. An existing file is
/// never overwritten.
pub fn init(target: Option<&Path>, timezone: String) -> Result<()> {
    let path = match target {
        Some(p) => p.to_path_buf(),
        None => std::env::current_dir()
            .context("cannot determine current directory")?
            .join(PROJECT_FILE),
    };

    if path.exists() {
        anyhow::bail!("{} already exists", path.display());
    }

    jiff::tz::TimeZone::get(&timezone).with_context(|| format!("invalid timezone '{timezone}'"))?;

    let mut project = Project::new();
    project.timezone = Some(timezone);
    json::save(&path, &project).context("failed to create project file")?;

    say!(
        "Created {} (timezone: {})",
        target.map_or_else(|| PROJECT_FILE.into(), |p| p.display().to_string()),
        project.timezone.as_deref().unwrap_or_default()
    );
    Ok(())
}

/// Every problem in the project, then the stored due dates and (unless
/// `no_refs`) the ref check against the project file's directory. Any
/// finding fails validation (exit 3); each section lists all of its
/// findings with the ID they concern.
pub fn validate(project: &Project, path: &Path, no_refs: bool) -> Result<()> {
    let found = check_project(project);
    let (structure, values): (Vec<&Problem>, Vec<&Problem>) =
        found.iter().partition(|p| p.kind == Kind::Structure);
    let stale = stale_due_offsets(path);
    let broken = if no_refs {
        Vec::new()
    } else {
        refs::check(project, refs::base_dir(path))
    };
    let unchecked = if no_refs { " (refs not checked)" } else { "" };
    if found.is_empty() && broken.is_empty() && stale.is_empty() {
        say!("Project is valid{unchecked}.");
        return Ok(());
    }

    let mut problems = Vec::new();
    if structure.is_empty() {
        say!("Structure is valid.");
    } else {
        say!(
            "{} structural problem(s) — commands refuse the file until they are fixed:",
            structure.len()
        );
        for p in &structure {
            say!("  {p}");
        }
        problems.push(format!("{} structural problem(s)", structure.len()));
    }
    if !values.is_empty() {
        say!(
            "{} stored value(s) the commands would refuse as input:",
            values.len()
        );
        for p in &values {
            say!("  {p}");
        }
        problems.push(format!("{} value(s) to correct", values.len()));
    }
    if !stale.is_empty() {
        say!(
            "{} due date(s) with an offset their zone does not have at that time \
             (read by their local time; the next change to the project rewrites them, or now:)",
            stale.len()
        );
        for (id, stored, read) in &stale {
            say!("  task {id}: {stored}");
            say!("    read as {read}");
            say!("    mindtask task due {id} --clear && mindtask task due {id} '{read}'");
        }
        problems.push(format!("{} stale due-date offset(s)", stale.len()));
    }
    let (missing, unreadable): (Vec<&BrokenRef>, Vec<&BrokenRef>) =
        broken.iter().partition(|b| b.status == RefStatus::Missing);
    if !missing.is_empty() {
        say!("{} broken ref(s):", missing.len());
        print_refs(&missing, false);
        problems.push(format!("{} broken ref(s)", missing.len()));
    }
    if !unreadable.is_empty() {
        say!(
            "{} ref(s) could not be checked (skip the ref check with --no-refs):",
            unreadable.len()
        );
        print_refs(&unreadable, true);
        problems.push(format!("{} unchecked ref(s)", unreadable.len()));
    }
    anyhow::bail!(CheckFailed(format!(
        "Validation failed: {}{unchecked}",
        problems.join(", ")
    )));
}

/// One line per ref: owner, ref, where it was looked for (and why it could
/// not be checked).
fn print_refs(refs: &[&BrokenRef], with_status: bool) {
    let owner_width = refs
        .iter()
        .map(|b| b.owner.to_string().len())
        .max()
        .unwrap_or(0);
    let uri_width = refs.iter().map(|b| b.uri.len()).max().unwrap_or(0);
    for b in refs {
        let why = if with_status {
            format!(" ({})", b.status)
        } else {
            String::new()
        };
        say!(
            "  {:<owner_width$}  {:<uri_width$}  -> {}{why}",
            b.owner.to_string(),
            b.uri,
            b.resolved.display()
        );
    }
}

/// `(task ID, stored text, as read)` for every due date in the file whose
/// stored offset contradicts its zone. Read from the file itself: the loaded
/// project already holds the resolved dates.
fn stale_due_offsets(path: &Path) -> Vec<(u64, String, jiff::ZonedDateTime)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(file) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let tasks = file["tasks"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    tasks
        .iter()
        .filter_map(|t| {
            let stored = t["due"].as_str()?;
            let read = stale_due_offset(stored)?;
            Some((t["id"].as_u64()?, stored.to_string(), read))
        })
        .collect()
}
