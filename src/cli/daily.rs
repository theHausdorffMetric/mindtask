//! `next` and `status`: what to work on, and how far along the work is.

use anyhow::Result;

use mindtask::clock::{DueWhen, Today};
use mindtask::model::id::ConceptId;
use mindtask::model::project::Project;
use mindtask::progress::{NextRow, NextView, Rollup, StatusView};

use super::format::{OutputFormat, print_json};
use super::markdown::{Md, note, table, texts};
use super::render::{render_table, resolve_wrap_width};
use super::schedule::fmt_days;
use super::task::{format_due_short, join_ids};

/// A due day against today, short enough for a table cell.
fn when_cell(days: Option<i64>) -> String {
    match days {
        None => "-".to_string(),
        Some(d) if d < 0 => format!("{}d overdue", -d),
        Some(0) => "today".to_string(),
        Some(1) => "tomorrow".to_string(),
        Some(d) => format!("in {d}d"),
    }
}

/// `YYYY-MM-DD` of a due date, or `-`.
fn day_cell(due: Option<&jiff::Zoned>) -> String {
    due.map_or_else(|| "-".to_string(), |d| d.date().to_string())
}

fn concept_exists(project: &Project, concept: Option<ConceptId>) -> Result<()> {
    if let Some(c) = concept
        && project.get_concept(c).is_none()
    {
        anyhow::bail!("concept {c} not found");
    }
    Ok(())
}

pub fn next(
    project: &Project,
    today: &Today,
    limit: Option<usize>,
    concept: Option<ConceptId>,
    format: OutputFormat,
) -> Result<()> {
    concept_exists(project, concept)?;
    let view = NextView::build(project, today, limit, concept);
    match format {
        OutputFormat::Json => print_json(&view),
        OutputFormat::Md => {
            say_raw!("{}", next_markdown(&view));
            Ok(())
        }
        OutputFormat::Text => {
            next_text(project, &view);
            Ok(())
        }
    }
}

/// Header and cells of the `next` table; SLACK only when some row has it.
fn next_table(view: &NextView) -> (Vec<&'static str>, Vec<Vec<String>>) {
    let slack = view.tasks.iter().any(|r| r.slack.is_some());
    let mut headers = vec!["ID", "NAME", "STATE", "DUE", "WHEN", "UNBLOCKS"];
    if slack {
        headers.push("SLACK");
    }
    let rows = view
        .tasks
        .iter()
        .map(|r: &NextRow| {
            let mut cells = vec![
                r.id.to_string(),
                r.name.clone(),
                r.state.to_string(),
                r.due.as_ref().map_or_else(|| "-".into(), format_due_short),
                when_cell(r.due_in_days),
                join_ids(&r.unblocks),
            ];
            if slack {
                cells.push(r.slack.map_or_else(|| "-".into(), fmt_days));
            }
            cells
        })
        .collect();
    (headers, rows)
}

fn next_footer(view: &NextView) -> Vec<String> {
    let mut lines = Vec::new();
    if view.more > 0 {
        lines.push(format!(
            "{} more ready task(s) not shown (--all lists every one)",
            view.more
        ));
    }
    if view.blocked > 0 {
        lines.push(format!(
            "{} task(s) wait on an open dependency (mindtask task ls --blocked)",
            view.blocked
        ));
    }
    lines
}

fn next_text(project: &Project, view: &NextView) {
    if view.tasks.is_empty() {
        say!("No task is ready to start.");
    } else {
        let (headers, rows) = next_table(view);
        say!(
            "{}",
            render_table(&headers, &rows, Some(1), resolve_wrap_width(project))
        );
    }
    for line in next_footer(view) {
        say!("{line}");
    }
}

fn next_markdown(view: &NextView) -> String {
    let mut out = format!("# Next — {}\n\n", view.today);
    if view.tasks.is_empty() {
        out.push_str("_No task is ready to start._\n");
    } else {
        let (headers, rows) = next_table(view);
        let headers: Vec<String> = headers.iter().map(|h| title_case(h)).collect();
        let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
        let body: Vec<Vec<Md>> = rows.into_iter().map(texts).collect();
        out.push_str(&table(&headers, &[0], &body));
        out.push('\n');
    }
    for line in next_footer(view) {
        note(&mut out, &line);
    }
    out
}

/// `UNBLOCKS` → `Unblocks`, `NEXT DUE` → `Next due`.
fn title_case(header: &str) -> String {
    let lower = header.to_lowercase();
    let mut chars = lower.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

pub fn status(
    project: &Project,
    today: &Today,
    concept: Option<ConceptId>,
    format: OutputFormat,
) -> Result<()> {
    let view = StatusView::build(project, today, concept).ok_or_else(|| {
        anyhow::anyhow!(
            "concept {} not found",
            concept.map(|c| c.to_string()).unwrap_or_default()
        )
    })?;
    match format {
        OutputFormat::Json => print_json(&view),
        OutputFormat::Md => {
            say_raw!("{}", status_markdown(project, &view));
            Ok(())
        }
        OutputFormat::Text => {
            status_text(project, &view);
            Ok(())
        }
    }
}

/// `35%`, rounded down so a project is only 100% done when it is.
fn percent(share: f64) -> String {
    format!("{}%", (share * 100.0 + 1e-9).floor())
}

/// The scope line, e.g. `Status of mindtask {6} on 2026-11-28`.
fn scope(project: &Project, view: &StatusView) -> String {
    match view.concept.and_then(|c| project.get_concept(c)) {
        Some(c) => format!("Status of {} {{{}}} on {}", c.name, c.id, view.today),
        None => format!("Status of the project on {}", view.today),
    }
}

/// The summary lines above the table.
fn summary(r: &Rollup) -> Vec<String> {
    if r.tasks == 0 {
        return vec!["No tasks.".to_string()];
    }
    let mut lines = vec![
        format!(
            "Tasks: {} — {} done ({}), {} in progress, {} todo",
            r.tasks,
            r.done,
            percent(r.share_done),
            r.in_progress,
            r.todo
        ),
        format!(
            "Open: {} — {} ready, {} blocked, {} overdue, {} due today",
            r.open, r.ready, r.blocked, r.overdue, r.due_today
        ),
    ];
    if let Some(n) = &r.next_due {
        let when = match n.due_in_days {
            d if d < 0 => DueWhen::Overdue { days: -d },
            0 => DueWhen::Today,
            d => DueWhen::Upcoming { days: d },
        };
        lines.push(format!(
            "Next due: {} {{{}}} on {} ({when})",
            n.name,
            n.id,
            n.due.date()
        ));
    }
    lines.push(format!(
        "Estimates: {} of {} open task(s) carry a duration",
        r.open_estimated, r.open
    ));
    lines
}

const STATUS_HEADERS: [&str; 8] = [
    "CONCEPT", "TASKS", "DONE", "OPEN", "READY", "BLOCKED", "OVERDUE", "NEXT DUE",
];

fn status_rows(view: &StatusView) -> Vec<Vec<String>> {
    view.rows
        .iter()
        .map(|row| {
            let r = &row.rollup;
            let name = match row.concept {
                Some(id) => format!("{} {{{id}}}", row.name),
                None => row.name.clone(),
            };
            vec![
                name,
                r.tasks.to_string(),
                percent(r.share_done),
                r.open.to_string(),
                r.ready.to_string(),
                r.blocked.to_string(),
                r.overdue.to_string(),
                day_cell(r.next_due.as_ref().map(|n| &n.due)),
            ]
        })
        .collect()
}

fn status_text(project: &Project, view: &StatusView) {
    say!("{}", scope(project, view));
    for line in summary(&view.total) {
        say!("{line}");
    }
    if !view.rows.is_empty() {
        say!("");
        say!(
            "{}",
            render_table(
                &STATUS_HEADERS,
                &status_rows(view),
                Some(0),
                resolve_wrap_width(project)
            )
        );
    }
}

fn status_markdown(project: &Project, view: &StatusView) -> String {
    let mut out = format!("# {}\n\n", Md::text(&scope(project, view)));
    for line in summary(&view.total) {
        out.push_str(&format!("- {}\n", Md::block_text(&line)));
    }
    if !view.rows.is_empty() {
        let headers: Vec<String> = STATUS_HEADERS.iter().map(|h| title_case(h)).collect();
        let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
        let body: Vec<Vec<Md>> = status_rows(view).into_iter().map(texts).collect();
        out.push('\n');
        out.push_str(&table(&headers, &[1, 2, 3, 4, 5, 6], &body));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_read_short() {
        assert_eq!(when_cell(None), "-");
        assert_eq!(when_cell(Some(-2)), "2d overdue");
        assert_eq!(when_cell(Some(0)), "today");
        assert_eq!(when_cell(Some(1)), "tomorrow");
        assert_eq!(when_cell(Some(5)), "in 5d");
        assert_eq!(percent(0.999), "99%");
        assert_eq!(percent(1.0), "100%");
        assert_eq!(percent(0.35), "35%");
        assert_eq!(title_case("NEXT DUE"), "Next due");
    }
}
