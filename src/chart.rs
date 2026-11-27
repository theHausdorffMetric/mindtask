//! Chart rows: what a Gantt chart shows, independent of the syntax that
//! draws it — the view model beside [`ScheduleView`](crate::report::ScheduleView).
//!
//! A chart is drawn **by schedule** (bars at their CPM offsets from day zero,
//! one constraint per dependency) or **by due date** (each bar ending on its
//! due day). [`Chart::build`] picks the mode from the data when asked to:
//! by schedule when some task has a positive duration, by due date when
//! none does but some task has a due date, and an error when neither — an
//! empty chart that exits 0 helps no one.
//!
//! Nothing is guessed. A task without a duration never becomes a bar: by
//! schedule it is left out, by due date it is a milestone on its due day.
//! An explicit duration of `0` is a milestone in both. Every task left out
//! is counted in [`Chart::omitted`], so a renderer can say so.

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use serde::Serialize;

use crate::graph::schedule::schedule;
use crate::model::id::TaskId;
use crate::model::project::Project;
use crate::model::task::{Task, TaskState};
use crate::report::in_project_tz;

/// The `schema` value of the chart document.
pub const SCHEMA: &str = "mindtask.chart.v1";

/// What places the bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartBy {
    /// The CPM baseline: offsets in days from a notional day zero.
    Schedule,
    /// Due dates: each bar ends on its task's due day.
    Due,
}

impl std::fmt::Display for ChartBy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Schedule => "schedule",
            Self::Due => "due",
        })
    }
}

/// A bar, or a milestone (no length).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Bar,
    Milestone,
}

/// One task on the chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChartRow {
    pub id: TaskId,
    pub name: String,
    pub state: TaskState,
    pub kind: RowKind,
    /// Length in days; `0` for a milestone.
    pub duration: f64,
    /// By schedule: the CPM earliest start, in days from day zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    /// By due date: the due day, in the project timezone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<Date>,
    /// On the critical path (by schedule only).
    pub critical: bool,
    /// The charted tasks whose end this one waits for: its dependencies,
    /// with any task not on the chart replaced by the charted tasks it in
    /// turn waits for. Empty by due date, where the dates fix the bars.
    pub after: Vec<TaskId>,
}

/// The chart document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chart {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    pub by: ChartBy,
    /// Charted tasks in project order.
    pub rows: Vec<ChartRow>,
    /// Tasks not charted: without a duration (by schedule) or without a due
    /// date (by due date).
    pub omitted: usize,
}

/// Why no chart can be drawn.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChartError {
    #[error(
        "nothing to chart: no task has a duration above zero or a due date \
         (set one with `mindtask task edit <ID> --duration <DAYS>` or `--due <DATE>`)"
    )]
    Nothing,
    #[error(
        "nothing to chart by schedule: no task has a duration above zero \
         (set one with `mindtask task edit <ID> --duration <DAYS>`)"
    )]
    NoDurations,
    #[error(
        "nothing to chart by due date: no task has a due date \
         (set one with `mindtask task edit <ID> --due <DATE>`)"
    )]
    NoDueDates,
    #[error(transparent)]
    Graph(#[from] crate::graph::GraphError),
}

impl Chart {
    /// Build the chart `by` the given basis, or by the one the data supports
    /// when `by` is `None`.
    pub fn build(project: &Project, by: Option<ChartBy>) -> Result<Self, ChartError> {
        let has_length = project
            .tasks
            .iter()
            .any(|t| t.duration.is_some_and(|d| d > 0.0));
        let has_due = project.tasks.iter().any(|t| t.due.is_some());
        let by = match by {
            Some(ChartBy::Schedule) if !has_length => return Err(ChartError::NoDurations),
            Some(ChartBy::Due) if !has_due => return Err(ChartError::NoDueDates),
            Some(by) => by,
            None if has_length => ChartBy::Schedule,
            None if has_due => ChartBy::Due,
            None => return Err(ChartError::Nothing),
        };
        Ok(match by {
            ChartBy::Schedule => by_schedule(project)?,
            ChartBy::Due => by_due(project),
        })
    }
}

fn kind(task: &Task) -> RowKind {
    if task.duration.is_some_and(|d| d > 0.0) {
        RowKind::Bar
    } else {
        RowKind::Milestone
    }
}

fn by_schedule(project: &Project) -> Result<Chart, ChartError> {
    let sched = schedule(&project.tasks)?;
    let charted: HashSet<TaskId> = project
        .tasks
        .iter()
        .filter(|t| t.duration.is_some())
        .map(|t| t.id)
        .collect();
    let mut upstream = Upstream {
        project,
        charted: &charted,
        memo: HashMap::new(),
    };
    let rows = project
        .tasks
        .iter()
        .filter(|t| charted.contains(&t.id))
        .map(|t| {
            let st = sched.get(t.id).expect("every task is scheduled");
            ChartRow {
                id: t.id,
                name: t.name.clone(),
                state: t.state,
                kind: kind(t),
                duration: st.duration,
                start: Some(st.earliest_start),
                due: None,
                critical: st.critical,
                after: upstream.of(t),
            }
        })
        .collect();
    Ok(Chart {
        schema: SCHEMA,
        by: ChartBy::Schedule,
        rows,
        omitted: project.tasks.len() - charted.len(),
    })
}

fn by_due(project: &Project) -> Chart {
    let rows: Vec<ChartRow> = project
        .tasks
        .iter()
        .filter_map(|t| {
            let due = t.due.as_ref()?;
            Some(ChartRow {
                id: t.id,
                name: t.name.clone(),
                state: t.state,
                kind: kind(t),
                duration: t.duration.unwrap_or(0.0),
                start: None,
                due: Some(in_project_tz(due, project).date()),
                critical: false,
                after: Vec::new(),
            })
        })
        .collect();
    Chart {
        schema: SCHEMA,
        by: ChartBy::Due,
        omitted: project.tasks.len() - rows.len(),
        rows,
    }
}

/// The charted tasks a task waits for, looking through tasks that are not
/// charted. Memoised: a deep chain of uncharted tasks is walked once.
struct Upstream<'a> {
    project: &'a Project,
    charted: &'a HashSet<TaskId>,
    memo: HashMap<TaskId, Vec<TaskId>>,
}

impl Upstream<'_> {
    /// Charted dependencies of `task`, in project order, each once.
    fn of(&mut self, task: &Task) -> Vec<TaskId> {
        let mut found: Vec<TaskId> = Vec::new();
        for &dep in &task.depends_on {
            if self.charted.contains(&dep) {
                found.push(dep);
            } else {
                found.extend(self.through(dep));
            }
        }
        let rank: HashMap<TaskId, usize> = self
            .project
            .tasks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id, i))
            .collect();
        found.sort_by_key(|id| rank.get(id).copied().unwrap_or(usize::MAX));
        found.dedup();
        found
    }

    /// What an uncharted task stands for: its own charted dependencies.
    fn through(&mut self, id: TaskId) -> Vec<TaskId> {
        if let Some(hit) = self.memo.get(&id) {
            return hit.clone();
        }
        // Guard against revisiting on malformed (cyclic) input.
        self.memo.insert(id, Vec::new());
        let found = match self.project.get_task(id) {
            Some(task) => self.of(task),
            None => Vec::new(),
        };
        self.memo.insert(id, found.clone());
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(p: &mut Project, name: &str, duration: Option<f64>) -> TaskId {
        p.add_task(name.into(), None, duration, None).unwrap()
    }

    #[test]
    fn the_mode_follows_the_data() {
        let mut p = Project::new();
        task(&mut p, "a", None);
        assert_eq!(Chart::build(&p, None), Err(ChartError::Nothing));
        assert_eq!(
            Chart::build(&p, Some(ChartBy::Schedule)),
            Err(ChartError::NoDurations)
        );
        assert_eq!(
            Chart::build(&p, Some(ChartBy::Due)),
            Err(ChartError::NoDueDates)
        );

        let due = crate::model::task::parse_due("2025-04-05", "UTC").unwrap();
        p.set_task_due(TaskId(1), Some(due)).unwrap();
        assert_eq!(Chart::build(&p, None).unwrap().by, ChartBy::Due);

        task(&mut p, "b", Some(2.0));
        assert_eq!(Chart::build(&p, None).unwrap().by, ChartBy::Schedule);
        assert_eq!(
            Chart::build(&p, Some(ChartBy::Due)).unwrap().by,
            ChartBy::Due
        );
    }

    #[test]
    fn by_schedule_an_unestimated_task_is_left_out_and_counted() {
        // a(2) -> u(?) -> b(1); m(0) after b.
        let mut p = Project::new();
        let a = task(&mut p, "a", Some(2.0));
        let u = task(&mut p, "u", None);
        let b = task(&mut p, "b", Some(1.0));
        let m = task(&mut p, "m", Some(0.0));
        p.add_dependency(u, a).unwrap();
        p.add_dependency(b, u).unwrap();
        p.add_dependency(m, b).unwrap();
        let c = Chart::build(&p, None).unwrap();
        assert_eq!(c.omitted, 1);
        let ids: Vec<TaskId> = c.rows.iter().map(|r| r.id).collect();
        assert_eq!(ids, [a, b, m]);
        assert_eq!(c.rows[1].after, [a], "b waits for a through u");
        assert_eq!(c.rows[1].start, Some(2.0));
        assert_eq!(c.rows[2].kind, RowKind::Milestone);
        assert!(c.rows.iter().all(|r| r.critical));
    }

    #[test]
    fn every_dependency_is_a_constraint() {
        let mut p = Project::new();
        let a = task(&mut p, "a", Some(1.0));
        let b = task(&mut p, "b", Some(3.0));
        let c = task(&mut p, "c", Some(1.0));
        p.add_dependency(c, b).unwrap();
        p.add_dependency(c, a).unwrap();
        let chart = Chart::build(&p, None).unwrap();
        assert_eq!(chart.rows[2].after, [a, b]);
    }

    #[test]
    fn by_due_an_unestimated_task_is_a_milestone() {
        let mut p = Project::new();
        p.timezone = Some("Europe/Zurich".into());
        let due = crate::model::task::parse_due("2025-04-05T23:30Z", "UTC").unwrap();
        let a = p
            .add_task("a".into(), None, None, Some(due.clone()))
            .unwrap();
        let b = p.add_task("b".into(), None, Some(2.0), Some(due)).unwrap();
        task(&mut p, "c", Some(1.0));
        let c = Chart::build(&p, Some(ChartBy::Due)).unwrap();
        assert_eq!(c.omitted, 1);
        assert_eq!(c.rows[0].id, a);
        assert_eq!(c.rows[0].kind, RowKind::Milestone);
        assert_eq!(c.rows[1].id, b);
        assert_eq!(c.rows[1].kind, RowKind::Bar);
        // 23:30 UTC is the next day in Zurich.
        assert_eq!(c.rows[1].due, Some(jiff::civil::date(2025, 4, 6)));
    }
}
