use std::path::Path;

use anyhow::{Context, Result};

use mindtask::graph::dag::validate_project;
use mindtask::model::project::Project;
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

/// Structural validation, then the ref check against `base` (the project
/// file's directory). A broken ref fails validation — this is the lint gate
/// for citations — but is reported apart from structural errors, and never
/// stops an operational command (only `validate` runs this check).
pub fn validate(project: &Project, base: &Path) -> Result<()> {
    if let Err(msg) = validate_project(project) {
        anyhow::bail!(CheckFailed(format!("Validation failed: {msg}")));
    }

    let broken = refs::check(project, base);
    if broken.is_empty() {
        say!("Project is valid.");
        return Ok(());
    }

    say!("Structure is valid.");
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
    anyhow::bail!(CheckFailed(format!(
        "Validation failed: {} broken ref(s)",
        broken.len()
    )));
}
