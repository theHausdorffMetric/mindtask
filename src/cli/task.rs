use anyhow::{Context, Result};

use mindtask::clock::Today;
use mindtask::model::id::{ConceptId, TaskId};
use mindtask::model::project::Project;
use mindtask::model::reference::RefOwner;
use mindtask::model::task::{Task, TaskState, parse_due};
use mindtask::model::validate::{validate_duration, validate_ref};
use mindtask::progress::TaskQuery;
use mindtask::report::{TaskListing, TaskRow};

use super::format::{OutputFormat, print_json};
use super::markdown;
use super::reference::print_refs;
use super::render::{
    DESC_INDENT, DescMode, TableGroup, desc_block, render_table_grouped, render_table_with_blocks,
    resolve_wrap_width, table_budget, wrap_block,
};
use super::state_filter::hidden_footer;

/// Check a `--ref` list up front — each value valid, no repeats — so a bad
/// one is reported before the task or concept is created, with the same
/// wording `ref add` would use.
pub(super) fn check_refs(refs: &[String]) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for r in refs {
        let stored = validate_ref(r).context("invalid --ref")?;
        if !seen.insert(stored.clone()) {
            anyhow::bail!("duplicate --ref '{stored}'");
        }
    }
    Ok(())
}

/// clap `value_parser` for `--duration`: the model rule, applied at the parse
/// boundary so the error names the flag.
pub(super) fn parse_duration(s: &str) -> std::result::Result<f64, String> {
    let days: f64 = s.parse().map_err(|_| format!("'{s}' is not a number"))?;
    validate_duration(days).map_err(|e| e.to_string())
}

/// Format a ZonedDateTime datetime for display, converting to the project timezone.
fn format_due(due: &jiff::ZonedDateTime, project: &Project) -> String {
    let tz_name = project.timezone_or_utc();
    if let Ok(tz) = jiff::tz::TimeZone::get(tz_name) {
        let converted = due.with_time_zone(tz);
        format!("{converted}")
    } else {
        format!("{due}")
    }
}

/// Format a short due date for list columns (date + time, no seconds). The
/// value is printed in its own zone — view-model rows already carry the
/// project timezone (see [`TaskRow::from_task`]).
pub(super) fn format_due_short(due: &jiff::ZonedDateTime) -> String {
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        due.year(),
        due.month(),
        due.day(),
        due.hour(),
        due.minute()
    )
}

/// Join a list of IDs into a table cell, or `-` when empty.
pub(super) fn join_ids<T: std::fmt::Display>(ids: &[T]) -> String {
    if ids.is_empty() {
        "-".to_string()
    } else {
        ids.iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The shared leading cells of a task-table row: ID, NAME, STATE, DUE,
/// DEPENDS ON. Callers append the final column (CONCEPTS, or a report marker).
pub(super) fn row_cells(row: &TaskRow) -> Vec<String> {
    let due = row
        .due
        .as_ref()
        .map_or_else(|| "-".to_string(), format_due_short);
    vec![
        row.id.to_string(),
        row.name.clone(),
        row.state.to_string(),
        due,
        join_ids(&row.depends_on),
    ]
}

/// [`row_cells`] for a task straight from the project — the listings that
/// select tasks themselves (`search`, `concept report`) use this.
pub(super) fn task_cells(task: &Task, project: &Project) -> Vec<String> {
    row_cells(&TaskRow::from_task(task, project))
}

/// The description block that sits beneath a task's table row, or `None` when
/// the task has no description or none was requested. Shared by every task
/// listing — `task ls`, `report`, and `concept report` — so `-d` renders
/// identically wherever tasks are tabulated.
pub(super) fn desc_block_for(
    description: Option<&str>,
    mode: DescMode,
    width: usize,
) -> Option<String> {
    description.and_then(|desc| desc_block(desc, mode, DESC_INDENT, width))
}

/// [`desc_block_for`] on a task straight from the project.
pub(super) fn task_desc_block(task: &Task, mode: DescMode, width: usize) -> Option<String> {
    desc_block_for(task.description.as_deref(), mode, width)
}

/// What `task add` creates.
pub struct NewTask {
    pub name: String,
    pub description: Option<String>,
    pub duration: Option<f64>,
    pub due: Option<String>,
    pub concepts: Vec<ConceptId>,
    pub depends_on: Vec<TaskId>,
    pub refs: Vec<String>,
}

pub fn add(project: &mut Project, new: NewTask) -> Result<()> {
    let NewTask {
        name,
        description,
        duration,
        due,
        concepts,
        depends_on,
        refs,
    } = new;
    let due = due
        .map(|d| parse_due(&d, project.timezone_or_utc()))
        .transpose()
        .context("invalid due date")?;

    // Validate all concepts exist before creating the task, so a bad ID doesn't
    // leave behind a half-linked task.
    for &cid in &concepts {
        if project.get_concept(cid).is_none() {
            anyhow::bail!("concept {cid} not found");
        }
    }
    for &dep in &depends_on {
        if project.get_task(dep).is_none() {
            anyhow::bail!("task {dep} not found (--depends-on)");
        }
    }
    check_refs(&refs)?;

    let id = project
        .add_task(name, description, duration, due)
        .context("failed to add task")?;
    for cid in &concepts {
        // Concepts validated above; link_concept is idempotent and re-checks.
        project
            .link_concept(id, *cid)
            .context("failed to link concept")?;
    }
    for &dep in &depends_on {
        // A new task has no dependents, so no dependency can close a cycle.
        project
            .add_dependency(id, dep)
            .context("failed to add dependency")?;
    }
    for r in &refs {
        // Refs validated above.
        project
            .add_ref(RefOwner::Task(id), r)
            .context("failed to add ref")?;
    }

    // Echo the stored name: the model trims it.
    let task = project.get_task(id).expect("task was just added");
    let mut notes = Vec::new();
    if !concepts.is_empty() {
        let linked = concepts
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        notes.push(format!("linked to concept(s) {linked}"));
    }
    if !task.depends_on.is_empty() {
        notes.push(format!("depends on {}", join_ids(&task.depends_on)));
    }
    if !task.refs.is_empty() {
        notes.push(format!("refs: {}", task.refs.join(", ")));
    }
    if notes.is_empty() {
        say!("Added task {id} \"{}\"", task.name);
    } else {
        say!("Added task {id} \"{}\" ({})", task.name, notes.join("; "));
    }
    Ok(())
}

/// What `task edit` changes.
pub struct TaskEdit {
    pub name: Option<String>,
    pub description: Option<String>,
    pub clear_description: bool,
    /// A paragraph to add at the end of the description.
    pub append: Option<String>,
    pub duration: Option<f64>,
    pub clear_duration: bool,
}

/// `text` added to `existing` as a new paragraph (a blank line between),
/// or `text` alone when there is no description yet. A blank `text` adds
/// nothing.
pub(super) fn append_paragraph(existing: Option<&str>, text: &str) -> Option<String> {
    let text = text.trim();
    let existing = existing.map(str::trim_end).filter(|e| !e.is_empty());
    match (existing, text.is_empty()) {
        (e, true) => e.map(str::to_string),
        (None, false) => Some(text.to_string()),
        (Some(e), false) => Some(format!("{e}\n\n{text}")),
    }
}

pub fn edit(project: &mut Project, id: TaskId, edit: TaskEdit) -> Result<()> {
    let TaskEdit {
        name,
        description,
        clear_description,
        append,
        duration,
        clear_duration,
    } = edit;
    let desc = if clear_description {
        Some(None)
    } else if let Some(text) = append {
        let task = project
            .get_task(id)
            .ok_or_else(|| anyhow::anyhow!("task {id} not found"))?;
        Some(append_paragraph(task.description.as_deref(), &text))
    } else {
        description.map(Some)
    };

    let dur = if clear_duration {
        Some(None)
    } else {
        duration.map(Some)
    };

    if name.is_none() && desc.is_none() && dur.is_none() {
        anyhow::bail!(
            "nothing to edit: provide --name, --description, --append, --duration, \
             --clear-description, and/or --clear-duration"
        );
    }

    project
        .edit_task(id, name, desc, dur)
        .context("failed to edit task")?;
    say!("Updated task {}", id);
    Ok(())
}

/// `ids` in order with repeats removed.
fn unique<T: PartialEq + Copy>(ids: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(ids.len());
    for &id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

pub fn remove(project: &mut Project, ids: &[TaskId]) -> Result<()> {
    for id in unique(ids) {
        let name = project
            .get_task(id)
            .map(|t| t.name.clone())
            .unwrap_or_default();
        project
            .remove_task(id)
            .with_context(|| format!("failed to remove task {id}"))?;
        say!("Removed task {} \"{}\"", id, name);
    }
    Ok(())
}

/// clap `value_parser` for one `task estimate` pair: `ID=DAYS`, or `ID=-`
/// to clear.
pub(super) fn parse_estimate(s: &str) -> std::result::Result<(TaskId, Option<f64>), String> {
    let (id, days) = s
        .split_once('=')
        .ok_or_else(|| format!("'{s}' is not ID=DAYS (e.g. 3=2.5, or 3=- to clear)"))?;
    let id: TaskId = id
        .trim()
        .parse()
        .map_err(|e| format!("'{s}': bad task ID: {e}"))?;
    let days = days.trim();
    if days == "-" {
        return Ok((id, None));
    }
    parse_duration(days).map(|d| (id, Some(d)))
}

pub fn estimate(project: &mut Project, estimates: &[(TaskId, Option<f64>)]) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for &(id, _) in estimates {
        if !seen.insert(id) {
            anyhow::bail!("task {id} is estimated twice");
        }
    }
    for &(id, days) in estimates {
        project
            .edit_task(id, None, None, Some(days))
            .with_context(|| format!("failed to estimate task {id}"))?;
        match days {
            Some(d) => say!("Set {id} duration to {d} days"),
            None => say!("Cleared duration for {id}"),
        }
    }
    Ok(())
}

/// Column headers of every task table that ends in the CONCEPTS column.
pub(super) const TASK_HEADERS: [&str; 6] = ["ID", "NAME", "STATE", "DUE", "DEPENDS ON", "CONCEPTS"];

pub fn list(
    project: &Project,
    query: &TaskQuery,
    today: &Today,
    desc: DescMode,
    format: OutputFormat,
) -> Result<()> {
    if let Some(c) = query.concept
        && project.get_concept(c).is_none()
    {
        anyhow::bail!("concept {c} not found");
    }
    let listing = TaskListing::query(project, query, today);
    match format {
        OutputFormat::Json => print_json(&listing),
        OutputFormat::Md => {
            say_raw!(
                "{}",
                markdown::task_listing(project, &listing, desc, query.blocked)
            );
            Ok(())
        }
        OutputFormat::Text => {
            list_text(project, &listing, desc, query.blocked);
            Ok(())
        }
    }
}

fn list_text(project: &Project, listing: &TaskListing, desc: DescMode, blocked: bool) {
    if project.tasks.is_empty() {
        say!("No tasks.");
        return;
    }

    if listing.tasks.is_empty() {
        if listing.query.is_some() {
            say!("No tasks match the filters.");
        } else {
            say!("No tasks in the selected states.");
        }
    } else {
        let width = resolve_wrap_width(project);
        let row_of = |row: &TaskRow| {
            let mut cells = row_cells(row);
            if blocked {
                cells[4] = join_ids(&row.blocked_by);
            }
            cells.push(join_ids(&row.concepts));
            cells
        };
        let block_of = |row: &TaskRow| desc_block_for(row.description.as_deref(), desc, width);
        let mut headers = TASK_HEADERS;
        if blocked {
            headers[4] = "BLOCKED BY";
        }
        let table = match &listing.groups {
            None => {
                let rows: Vec<Vec<String>> = listing.tasks.iter().map(row_of).collect();
                let blocks: Vec<Option<String>> = listing.tasks.iter().map(block_of).collect();
                render_table_with_blocks(&headers, &rows, &blocks, Some(1), table_budget())
            }
            Some(groups) => {
                let mut rest = listing.tasks.as_slice();
                let groups: Vec<TableGroup> = groups
                    .iter()
                    .map(|g| {
                        let (rows, tail) = rest.split_at(g.tasks.len().min(rest.len()));
                        rest = tail;
                        TableGroup {
                            title: format!("{} ({})", g.title, rows.len()),
                            rows: rows.iter().map(row_of).collect(),
                            blocks: rows.iter().map(block_of).collect(),
                        }
                    })
                    .collect();
                render_table_grouped(&headers, &groups, Some(1), table_budget())
            }
        };
        say!("{table}");
    }
    if let Some(footer) = hidden_footer(&listing.hidden) {
        say!("{footer}");
    }
}

fn show_one(project: &Project, id: TaskId, today: &Today) -> Result<()> {
    let task = project
        .get_task(id)
        .ok_or_else(|| anyhow::anyhow!("task {id} not found"))?;

    say!("ID:          {}", task.id);
    say!("Name:        {}", task.name);
    if let Some(desc) = &task.description {
        // Descriptions run to paragraphs, so wrap to the configured/terminal
        // width instead of emitting one unbounded line. Continuation lines are
        // indented to the value column, keeping the label edge clean.
        const LABEL: &str = "Description: ";
        let block = wrap_block(desc, LABEL.len(), resolve_wrap_width(project));
        // The block's first line carries the indent that the label replaces.
        // A blank description (stored by 0.14.0 and earlier) wraps to an
        // empty block with no indent to strip, so never slice blindly.
        let first_pad = " ".repeat(LABEL.len());
        say!(
            "{LABEL}{}",
            block.strip_prefix(&first_pad).unwrap_or(block.trim_start())
        );
    }
    if let Some(dur) = task.duration {
        say!("Duration:    {} days", dur);
    }
    say!("State:       {}", task.state);
    if let Some(due) = &task.due {
        if mindtask::progress::is_open(task.state) {
            say!(
                "Due:         {} ({})",
                format_due(due, project),
                today.when(due)
            );
        } else {
            say!("Due:         {}", format_due(due, project));
        }
    }

    if !task.depends_on.is_empty() {
        let dep_strs: Vec<String> = task
            .depends_on
            .iter()
            .map(|d| {
                let name = project.get_task(*d).map_or("???", |t| t.name.as_str());
                format!("{name} {{{d}}}")
            })
            .collect();
        say!("Depends on:  {}", dep_strs.join(", "));
    }

    if !task.concepts.is_empty() {
        let concept_strs: Vec<String> = task
            .concepts
            .iter()
            .map(|c| {
                let name = project.get_concept(*c).map_or("???", |co| co.name.as_str());
                format!("{name} {{{c}}}")
            })
            .collect();
        say!("Concepts:    {}", concept_strs.join(", "));
    }

    print_refs(&task.refs);

    Ok(())
}

/// `task show`: each task in turn, a blank line between.
pub fn show(project: &Project, ids: &[TaskId], today: &Today) -> Result<()> {
    // Check every ID first, so a bad one prints nothing.
    let ids = unique(ids);
    if let Some(missing) = ids.iter().find(|&&id| project.get_task(id).is_none()) {
        anyhow::bail!("task {missing} not found");
    }
    for (i, &id) in ids.iter().enumerate() {
        if i > 0 {
            say!();
        }
        show_one(project, id, today)?;
    }
    Ok(())
}

pub fn set_state(project: &mut Project, ids: &[TaskId], state: TaskState) -> Result<()> {
    for id in unique(ids) {
        project
            .set_task_state(id, state)
            .with_context(|| format!("failed to set the state of task {id}"))?;
        say!("Set {} state to {}", id, state);
    }
    Ok(())
}

pub fn set_due(
    project: &mut Project,
    ids: &[TaskId],
    date: Option<String>,
    clear: bool,
) -> Result<()> {
    let due = match (clear, date) {
        (true, _) => None,
        (false, Some(text)) => {
            Some(parse_due(&text, project.timezone_or_utc()).context("invalid due date")?)
        }
        (false, None) => anyhow::bail!("provide a date or use --clear"),
    };
    for id in unique(ids) {
        project
            .set_task_due(id, due.clone())
            .with_context(|| format!("failed to set the due date of task {id}"))?;
        match &due {
            None => say!("Cleared due date for {}", id),
            Some(d) => say!("Set {} due to {}", id, format_due(d, project)),
        }
    }
    Ok(())
}

pub fn add_deps(project: &mut Project, task_id: TaskId, depends_on: &[TaskId]) -> Result<()> {
    for dep in unique(depends_on) {
        project
            .add_dependency(task_id, dep)
            .context("failed to add dependency")?;
        say!("Added dependency: {} depends on {}", task_id, dep);
    }
    Ok(())
}

pub fn remove_deps(project: &mut Project, task_id: TaskId, depends_on: &[TaskId]) -> Result<()> {
    for dep in unique(depends_on) {
        project
            .remove_dependency(task_id, dep)
            .context("failed to remove dependency")?;
        say!(
            "Removed dependency: {} no longer depends on {}",
            task_id,
            dep
        );
    }
    Ok(())
}

/// `depend chain A B C`: B depends on A, C on B.
pub fn chain(project: &mut Project, ids: &[TaskId]) -> Result<()> {
    if let Some(w) = ids.windows(2).find(|w| w[0] == w[1]) {
        anyhow::bail!("task {} follows itself in the chain", w[0]);
    }
    for pair in ids.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        project
            .add_dependency(after, before)
            .context("failed to add dependency")?;
        say!("Added dependency: {} depends on {}", after, before);
    }
    Ok(())
}

pub fn link(project: &mut Project, task_ids: &[TaskId], concept_id: ConceptId) -> Result<()> {
    for id in unique(task_ids) {
        project
            .link_concept(id, concept_id)
            .context("failed to link concept")?;
        say!("Linked {} to {}", id, concept_id);
    }
    Ok(())
}

pub fn unlink(project: &mut Project, task_ids: &[TaskId], concept_id: ConceptId) -> Result<()> {
    for id in unique(task_ids) {
        project
            .unlink_concept(id, concept_id)
            .context("failed to unlink concept")?;
        say!("Unlinked {} from {}", id, concept_id);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_adds_a_paragraph() {
        assert_eq!(append_paragraph(None, " note "), Some("note".into()));
        assert_eq!(
            append_paragraph(Some("first\n"), "second"),
            Some("first\n\nsecond".into())
        );
        assert_eq!(append_paragraph(Some("kept"), "  "), Some("kept".into()));
        assert_eq!(append_paragraph(Some(" "), "new"), Some("new".into()));
    }

    #[test]
    fn estimate_pairs_parse_and_clear() {
        assert_eq!(parse_estimate("3=2.5"), Ok((TaskId(3), Some(2.5))));
        assert_eq!(parse_estimate("3 = -"), Ok((TaskId(3), None)));
        assert!(parse_estimate("3").is_err());
        assert!(parse_estimate("x=1").is_err());
        assert!(parse_estimate("3=-1").is_err());
    }
}
