//! `mindtask schedule` — print the CPM schedule (earliest start/finish, slack,
//! and the critical path) computed by [`mindtask::graph::schedule`]. Read-only.

use anyhow::Result;

use mindtask::graph::schedule::MAX_CHAINS;
use mindtask::model::project::Project;
use mindtask::report::ScheduleView;

use super::format::{OutputFormat, print_json};
use super::markdown;
use super::render::{render_table, resolve_wrap_width};

/// Format a day value, trimming trailing zeros (`2`, `1.5`, `0`).
pub(super) fn fmt_days(d: f64) -> String {
    let s = format!("{d:.4}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Column headers of the schedule table; the unnamed last column carries the
/// `critical` marker.
pub(super) const SCHEDULE_HEADERS: [&str; 7] =
    ["ID", "NAME", "DUR", "START", "FINISH", "SLACK", ""];

/// The cells of one schedule row, in [`SCHEDULE_HEADERS`] order. An
/// unestimated task's duration is `-`: it is placed as if it took no time.
pub(super) fn schedule_cells(row: &mindtask::report::ScheduleRow) -> Vec<String> {
    vec![
        row.id.to_string(),
        row.name.clone(),
        if row.estimated {
            fmt_days(row.duration)
        } else {
            "-".to_string()
        },
        fmt_days(row.earliest_start),
        fmt_days(row.earliest_finish),
        fmt_days(row.slack),
        if row.critical {
            "critical".to_string()
        } else {
            String::new()
        },
    ]
}

/// The line that says what the schedule is: a baseline, and how much of the
/// project it covers.
pub(super) fn basis_note(view: &ScheduleView) -> String {
    let mut note = String::from(
        "Baseline: dependencies and durations only; task state, due dates \
         and today's date are not used.",
    );
    if view.unestimated > 0 {
        note.push_str(&format!(
            " {} of {} tasks have no duration: they take no time here and are \
             never critical.",
            view.unestimated,
            view.unestimated + view.estimated
        ));
    }
    note
}

/// The critical chains as lines of names, plus a line when the list was cut.
pub(super) fn chain_lines(project: &Project, view: &ScheduleView) -> Vec<String> {
    let mut lines: Vec<String> = view
        .critical_chains
        .iter()
        .map(|chain| {
            chain
                .iter()
                .map(|id| {
                    project
                        .get_task(*id)
                        .map_or_else(|| id.to_string(), |t| format!("{} {{{id}}}", t.name))
                })
                .collect::<Vec<_>>()
                .join(" → ")
        })
        .collect();
    if view.critical_chains_truncated {
        lines.push(format!(
            "… more tied chains not listed (first {MAX_CHAINS} shown)"
        ));
    }
    lines
}

/// What to print instead of a table when no task has a positive duration.
pub(super) const NOTHING_TO_SCHEDULE: &str = "No task has a duration above zero — nothing to schedule. \
     Add estimates with `mindtask task edit <ID> --duration <DAYS>`.";

pub fn run(project: &Project, critical_only: bool, format: OutputFormat) -> Result<()> {
    let view = ScheduleView::build(project, critical_only).map_err(|e| anyhow::anyhow!(e))?;
    match format {
        OutputFormat::Json => print_json(&view),
        OutputFormat::Md => {
            say_raw!("{}", markdown::schedule(project, &view));
            Ok(())
        }
        OutputFormat::Text => {
            run_text(project, &view);
            Ok(())
        }
    }
}

fn run_text(project: &Project, view: &ScheduleView) {
    if project.tasks.is_empty() {
        say!("No tasks.");
        return;
    }
    if !view.has_durations() {
        say!("{NOTHING_TO_SCHEDULE}");
        return;
    }

    let rows: Vec<Vec<String>> = view.tasks.iter().map(schedule_cells).collect();
    say!(
        "{}",
        render_table(
            &SCHEDULE_HEADERS,
            &rows,
            Some(1),
            resolve_wrap_width(project)
        )
    );

    say!("\nProject duration: {} days", fmt_days(view.duration));
    let chains = chain_lines(project, view);
    match chains.as_slice() {
        [] => {}
        [one] => say!("Critical chain: {one}"),
        many => {
            say!("Critical chains ({}):", view.critical_chains.len());
            for line in many {
                say!("  {line}");
            }
        }
    }
    say!("{}", basis_note(view));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmt_days_trims_trailing_zeros() {
        assert_eq!(fmt_days(2.0), "2");
        assert_eq!(fmt_days(1.5), "1.5");
        assert_eq!(fmt_days(0.0), "0");
        assert_eq!(fmt_days(-0.0), "0");
        assert_eq!(fmt_days(3.25), "3.25");
    }
}
