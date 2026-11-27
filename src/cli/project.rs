use std::path::Path;

use anyhow::{Context, Result};

use mindtask::graph::dag::validate_project;
use mindtask::model::project::Project;
use mindtask::model::task::stale_due_offset;
use mindtask::refs;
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

/// Structural validation, then the stored due dates and the ref check against
/// the project file's directory. A broken ref or a stale due-date offset fails
/// validation (exit 3) but is reported apart from structural errors, and never
/// stops an operational command (only `validate` runs these checks).
pub fn validate(project: &Project, path: &Path) -> Result<()> {
    if let Err(msg) = validate_project(project) {
        anyhow::bail!(CheckFailed(format!("Validation failed: {msg}")));
    }

    let stale = stale_due_offsets(path);
    let broken = refs::check(project, refs::base_dir(path));
    if broken.is_empty() && stale.is_empty() {
        say!("Project is valid.");
        return Ok(());
    }

    say!("Structure is valid.");
    let mut problems = Vec::new();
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
    if !broken.is_empty() {
        say!("{} broken ref(s):", broken.len());
        let owner_width = broken
            .iter()
            .map(|b| b.owner.to_string().len())
            .max()
            .unwrap_or(0);
        let uri_width = broken.iter().map(|b| b.uri.len()).max().unwrap_or(0);
        for b in &broken {
            say!(
                "  {:<owner_width$}  {:<uri_width$}  -> {}",
                b.owner.to_string(),
                b.uri,
                b.resolved.display()
            );
        }
        problems.push(format!("{} broken ref(s)", broken.len()));
    }
    anyhow::bail!(CheckFailed(format!(
        "Validation failed: {}",
        problems.join(", ")
    )));
}

/// `(task ID, stored text, as read)` for every due date in the file whose
/// stored offset contradicts its zone. Read from the file itself: the loaded
/// project already holds the resolved dates.
fn stale_due_offsets(path: &Path) -> Vec<(u64, String, jiff::Zoned)> {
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
