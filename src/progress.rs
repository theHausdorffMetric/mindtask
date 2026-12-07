//! Where the work stands: which tasks can start, which wait and on what,
//! and how far each part of the project has got.
//!
//! Every view here groups states into three [`Category`]s — actionable,
//! parked, closed — and decides on the category, never on a state by name,
//! so a state added later (`cancelled`, `waiting`) joins one category and
//! every view follows. Today's states fill two of the three: `todo` and
//! `in_progress` are actionable, `done` is closed, and nothing is parked yet.
//!
//! Dates are compared by calendar day ([`crate::clock`]); the views take the
//! clock as an argument.

use std::collections::{HashMap, HashSet};

use jiff::ZonedDateTime;
use jiff::civil::Date;
use serde::Serialize;

use crate::clock::Today;
use crate::graph::schedule::schedule;
use crate::model::id::{ConceptId, TaskId};
use crate::model::project::Project;
use crate::model::task::{Task, TaskState};
use crate::report::{in_project_tz, schema};

/// What a state means for the views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Work that can be (or is being) done: counts as open, can be ready,
    /// blocked or overdue.
    Actionable,
    /// Work set aside on purpose: open, but never ready, blocked or overdue.
    /// No state is parked yet.
    Parked,
    /// Finished work: unblocks its dependents, never overdue.
    Closed,
}

/// The category of `state`.
pub fn category(state: TaskState) -> Category {
    match state {
        TaskState::Todo | TaskState::InProgress => Category::Actionable,
        TaskState::Done => Category::Closed,
    }
}

/// Whether `state` counts as open work (anything not closed).
pub fn is_open(state: TaskState) -> bool {
    category(state) != Category::Closed
}

/// The project indexed for the readiness questions: tasks by ID, each
/// task's dependents, and the concept tree's children.
pub struct Board<'a> {
    project: &'a Project,
    by_id: HashMap<TaskId, &'a Task>,
    dependents: HashMap<TaskId, Vec<TaskId>>,
    children: HashMap<ConceptId, Vec<ConceptId>>,
}

impl<'a> Board<'a> {
    pub fn new(project: &'a Project) -> Self {
        let by_id = project.tasks.iter().map(|t| (t.id, t)).collect();
        let mut dependents: HashMap<TaskId, Vec<TaskId>> = HashMap::new();
        for task in &project.tasks {
            for &dep in &task.depends_on {
                dependents.entry(dep).or_default().push(task.id);
            }
        }
        let mut children: HashMap<ConceptId, Vec<ConceptId>> = HashMap::new();
        for concept in &project.concepts {
            if let Some(parent) = concept.parent {
                children.entry(parent).or_default().push(concept.id);
            }
        }
        Self {
            project,
            by_id,
            dependents,
            children,
        }
    }

    pub fn project(&self) -> &'a Project {
        self.project
    }

    pub fn task(&self, id: TaskId) -> Option<&'a Task> {
        self.by_id.get(&id).copied()
    }

    /// The dependencies of `task` that are not closed, in its own order. A
    /// dependency on a task that does not exist (only unvalidated data has
    /// one) does not block.
    pub fn blockers(&self, task: &Task) -> Vec<TaskId> {
        task.depends_on
            .iter()
            .copied()
            .filter(|&d| self.task(d).is_some_and(|t| is_open(t.state)))
            .collect()
    }

    /// Actionable, and every dependency closed.
    pub fn is_ready(&self, task: &Task) -> bool {
        category(task.state) == Category::Actionable && self.blockers(task).is_empty()
    }

    /// Actionable, and some dependency still open.
    pub fn is_blocked(&self, task: &Task) -> bool {
        category(task.state) == Category::Actionable && !self.blockers(task).is_empty()
    }

    /// The tasks that become ready when `id` closes: actionable dependents
    /// whose only open dependency is `id`. In project order.
    pub fn unblocks(&self, id: TaskId) -> Vec<TaskId> {
        let mut out: Vec<TaskId> = self
            .dependents
            .get(&id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&d| {
                self.task(d).is_some_and(|t| {
                    category(t.state) == Category::Actionable && self.blockers(t) == [id]
                })
            })
            .collect();
        out.dedup();
        out
    }

    /// `root` and every concept below it.
    pub fn subtree(&self, root: ConceptId) -> HashSet<ConceptId> {
        let mut out = HashSet::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if out.insert(id) {
                stack.extend(self.children.get(&id).into_iter().flatten().copied());
            }
        }
        out
    }

    /// The tasks linked to any concept in `concepts`, each once, in project
    /// order.
    pub fn tasks_in(&self, concepts: &HashSet<ConceptId>) -> Vec<&'a Task> {
        self.project
            .tasks
            .iter()
            .filter(|t| t.concepts.iter().any(|c| concepts.contains(c)))
            .collect()
    }
}

/// How `task ls` orders its rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// As the file stores them (the default).
    #[default]
    Stored,
    /// By task ID.
    Id,
    /// By the day the task is due, soonest first; undated tasks last.
    Due,
}

/// How `task ls` groups its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Grouping {
    /// Overdue, today, the next seven days, later, no due date.
    Due,
    /// One group per state.
    State,
}

/// Which tasks `task ls` shows: every condition given must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TaskQuery {
    /// The states shown (the resolved `--state`); serialised by the listing.
    #[serde(skip)]
    pub states: Vec<TaskState>,
    /// Only tasks that can start now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ready: bool,
    /// Only actionable tasks waiting on an open dependency.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    /// Only actionable tasks due on a day before today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overdue: bool,
    /// Only tasks due within this many days from today, overdue included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_within: Option<u32>,
    /// Only tasks linked to this concept or one below it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concept: Option<ConceptId>,
    pub sort: Sort,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<Grouping>,
}

impl TaskQuery {
    /// Whether `task` passes every condition but the state filter.
    pub fn matches_besides_state(
        &self,
        task: &Task,
        board: &Board<'_>,
        today: &Today,
        concepts: Option<&HashSet<ConceptId>>,
    ) -> bool {
        if self.ready && !board.is_ready(task) {
            return false;
        }
        if self.blocked && !board.is_blocked(task) {
            return false;
        }
        let actionable = category(task.state) == Category::Actionable;
        if self.overdue && !(actionable && task.due.as_ref().is_some_and(|d| today.is_overdue(d))) {
            return false;
        }
        if let Some(days) = self.due_within {
            let within = task
                .due
                .as_ref()
                .is_some_and(|d| today.days_until(d) <= i64::from(days));
            if !within {
                return false;
            }
        }
        if let Some(set) = concepts
            && !task.concepts.iter().any(|c| set.contains(c))
        {
            return false;
        }
        true
    }
}

/// A due-date bucket of `--group due`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DueBucket {
    Overdue,
    Today,
    /// Within the next seven days, today excluded.
    Week,
    Later,
    /// Closed, and due on a day before today: past, but not overdue.
    Earlier,
    None,
}

impl DueBucket {
    pub fn of(task: &Task, today: &Today) -> Self {
        let Some(due) = &task.due else {
            return Self::None;
        };
        match today.days_until(due) {
            d if d < 0 && category(task.state) == Category::Actionable => Self::Overdue,
            d if d < 0 => Self::Earlier,
            0 => Self::Today,
            d if d <= 7 => Self::Week,
            _ => Self::Later,
        }
    }

    /// The JSON key of the group.
    pub fn key(self) -> &'static str {
        match self {
            Self::Overdue => "overdue",
            Self::Today => "today",
            Self::Week => "week",
            Self::Later => "later",
            Self::Earlier => "earlier",
            Self::None => "none",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Overdue => "Overdue",
            Self::Today => "Due today",
            Self::Week => "Due in the next 7 days",
            Self::Later => "Due later",
            Self::Earlier => "Due earlier",
            Self::None => "No due date",
        }
    }
}

/// One group of a grouped listing: its rows are named by ID, in the
/// listing's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListGroup {
    /// `overdue`, `today`, `week`, `later`, `none`; or a state.
    pub key: String,
    pub title: String,
    pub tasks: Vec<TaskId>,
}

/// The rows `query` selects, in its order, with the groups when it groups,
/// and the tasks the state filter alone removed.
pub fn select<'a>(
    board: &Board<'a>,
    query: &TaskQuery,
    today: &Today,
) -> (Vec<&'a Task>, Option<Vec<ListGroup>>, Vec<&'a Task>) {
    let concepts = query.concept.map(|c| board.subtree(c));
    let (mut shown, hidden): (Vec<&Task>, Vec<&Task>) = board
        .project()
        .tasks
        .iter()
        .filter(|t| query.matches_besides_state(t, board, today, concepts.as_ref()))
        .partition(|t| query.states.contains(&t.state));
    match query.sort {
        Sort::Stored => {}
        Sort::Id => shown.sort_by_key(|t| t.id),
        // Stable: equal days keep the stored order.
        Sort::Due => shown.sort_by_key(|t| due_key(t, today)),
    }
    let groups = query.group.map(|g| group(&mut shown, g, today));
    (shown, groups, hidden)
}

/// Sort key putting undated tasks after every dated one.
fn due_key(task: &Task, today: &Today) -> (bool, Option<Date>) {
    let day = task.due.as_ref().map(|d| today.due_day(d));
    (day.is_none(), day)
}

/// Reorder `rows` so each group is contiguous (stable within a group) and
/// return the groups in display order; empty groups are left out.
fn group(rows: &mut [&Task], by: Grouping, today: &Today) -> Vec<ListGroup> {
    let state_rank = |s: TaskState| match s {
        TaskState::Todo => 0,
        TaskState::InProgress => 1,
        TaskState::Done => 2,
    };
    let key = |t: &Task| match by {
        Grouping::Due => DueBucket::of(t, today) as usize,
        Grouping::State => state_rank(t.state),
    };
    rows.sort_by_key(|t| key(t));
    let mut groups: Vec<ListGroup> = Vec::new();
    for t in rows.iter() {
        let (k, title) = match by {
            Grouping::Due => {
                let b = DueBucket::of(t, today);
                (b.key().to_string(), b.title().to_string())
            }
            Grouping::State => (t.state.to_string(), t.state.to_string()),
        };
        match groups.last_mut() {
            Some(g) if g.key == k => g.tasks.push(t.id),
            _ => groups.push(ListGroup {
                key: k,
                title,
                tasks: vec![t.id],
            }),
        }
    }
    groups
}

/// One row of `next`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NextRow {
    pub id: TaskId,
    pub name: String,
    pub state: TaskState,
    /// Due date, in the project timezone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<ZonedDateTime>,
    /// Days from today to the due day; negative when overdue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_in_days: Option<i64>,
    /// The tasks that become ready when this one is done.
    pub unblocks: Vec<TaskId>,
    /// Days of slack in the baseline schedule; absent when the task has no
    /// duration or no task in the project has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slack: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    pub concepts: Vec<ConceptId>,
}

/// What to work on: the ready tasks, in progress first, then by due day,
/// then by how many tasks each unblocks.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NextView {
    /// Always [`schema::NEXT`].
    pub schema: &'static str,
    pub today: Date,
    pub tasks: Vec<NextRow>,
    /// Ready tasks past the limit, not listed.
    pub more: usize,
    /// Actionable tasks waiting on an open dependency.
    pub blocked: usize,
}

impl NextView {
    /// The first `limit` ready tasks (all when `None`), optionally only
    /// those under `concept`.
    pub fn build(
        project: &Project,
        today: &Today,
        limit: Option<usize>,
        concept: Option<ConceptId>,
    ) -> Self {
        let board = Board::new(project);
        let scope = concept.map(|c| board.subtree(c));
        let in_scope = |t: &&Task| {
            scope
                .as_ref()
                .is_none_or(|s| t.concepts.iter().any(|c| s.contains(c)))
        };
        let mut ready: Vec<(&Task, Vec<TaskId>)> = project
            .tasks
            .iter()
            .filter(in_scope)
            .filter(|t| board.is_ready(t))
            .map(|t| (t, board.unblocks(t.id)))
            .collect();
        ready.sort_by_key(|(t, unblocks)| {
            (
                t.state != TaskState::InProgress,
                due_key(t, today),
                std::cmp::Reverse(unblocks.len()),
                t.id,
            )
        });
        let blocked = project
            .tasks
            .iter()
            .filter(in_scope)
            .filter(|t| board.is_blocked(t))
            .count();
        let slack = slack_by_task(project);
        let limit = limit.unwrap_or(usize::MAX);
        let more = ready.len().saturating_sub(limit);
        let tasks = ready
            .into_iter()
            .take(limit)
            .map(|(t, unblocks)| NextRow {
                id: t.id,
                name: t.name.clone(),
                state: t.state,
                due: t.due.as_ref().map(|d| in_project_tz(d, project)),
                due_in_days: t.due.as_ref().map(|d| today.days_until(d)),
                unblocks,
                slack: slack.get(&t.id).copied(),
                duration: t.duration,
                concepts: t.concepts.clone(),
            })
            .collect();
        Self {
            schema: schema::NEXT,
            today: today.date(),
            tasks,
            more,
            blocked,
        }
    }
}

/// Baseline slack of every estimated task, or nothing when no task has a
/// positive duration (then every slack is zero and says nothing).
fn slack_by_task(project: &Project) -> HashMap<TaskId, f64> {
    let Ok(sched) = schedule(&project.tasks) else {
        return HashMap::new();
    };
    if sched.duration.abs() < 1e-9 {
        return HashMap::new();
    }
    sched
        .tasks
        .iter()
        .filter(|st| st.estimated)
        .map(|st| (st.id, st.slack))
        .collect()
}

/// The earliest due date among some open tasks.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NextDue {
    pub id: TaskId,
    pub name: String,
    pub due: ZonedDateTime,
    pub due_in_days: i64,
}

/// Counts over a set of tasks, each counted once.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rollup {
    pub tasks: usize,
    pub todo: usize,
    pub in_progress: usize,
    pub done: usize,
    /// `done / tasks`, from 0 to 1; 0 when there are no tasks.
    pub share_done: f64,
    /// Open tasks.
    pub open: usize,
    /// Actionable tasks that can start now.
    pub ready: usize,
    /// Actionable tasks waiting on an open dependency.
    pub blocked: usize,
    /// Actionable tasks due before today.
    pub overdue: usize,
    /// Open tasks due today.
    pub due_today: usize,
    /// Open tasks that carry a duration.
    pub open_estimated: usize,
    /// The open task due soonest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_due: Option<NextDue>,
}

impl Rollup {
    pub fn of(tasks: &[&Task], board: &Board<'_>, today: &Today) -> Self {
        let mut r = Self {
            tasks: tasks.len(),
            todo: 0,
            in_progress: 0,
            done: 0,
            share_done: 0.0,
            open: 0,
            ready: 0,
            blocked: 0,
            overdue: 0,
            due_today: 0,
            open_estimated: 0,
            next_due: None,
        };
        let mut soonest: Option<(Date, TaskId, &Task)> = None;
        for &t in tasks {
            match t.state {
                TaskState::Todo => r.todo += 1,
                TaskState::InProgress => r.in_progress += 1,
                TaskState::Done => r.done += 1,
            }
            if !is_open(t.state) {
                continue;
            }
            r.open += 1;
            if t.duration.is_some() {
                r.open_estimated += 1;
            }
            if board.is_ready(t) {
                r.ready += 1;
            } else if board.is_blocked(t) {
                r.blocked += 1;
            }
            if let Some(due) = &t.due {
                let actionable = category(t.state) == Category::Actionable;
                match today.days_until(due) {
                    d if d < 0 && actionable => r.overdue += 1,
                    0 => r.due_today += 1,
                    _ => {}
                }
                let key = (today.due_day(due), t.id, t);
                if soonest.as_ref().is_none_or(|s| (key.0, key.1) < (s.0, s.1)) {
                    soonest = Some(key);
                }
            }
        }
        if r.tasks > 0 {
            r.share_done = r.done as f64 / r.tasks as f64;
        }
        r.next_due = soonest.map(|(_, _, t)| {
            let due = t.due.as_ref().expect("only dated tasks are kept");
            NextDue {
                id: t.id,
                name: t.name.clone(),
                due: in_project_tz(due, board.project()),
                due_in_days: today.days_until(due),
            }
        });
        r
    }
}

/// One line of the `status` table: a concept's subtree, or the tasks no
/// listed subtree holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatusRow {
    /// `None` for the remainder row.
    pub concept: Option<ConceptId>,
    /// The concept's name, or the remainder row's title.
    pub name: String,
    #[serde(flatten)]
    pub rollup: Rollup,
}

/// Title of the `status` row for tasks linked to no concept.
pub const NO_CONCEPT: &str = "(no concept)";
/// Title of the `status ID` row for tasks on the concept itself, under none
/// of its children.
pub const ON_CONCEPT: &str = "(on the concept itself)";

/// How far along the project (or one concept) is: totals, then a row per
/// root concept (per child of the concept), each task counted once per row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatusView {
    /// Always [`schema::STATUS`].
    pub schema: &'static str,
    pub today: Date,
    /// The concept reported on; absent for the whole project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concept: Option<ConceptId>,
    pub total: Rollup,
    pub rows: Vec<StatusRow>,
}

impl StatusView {
    /// `None` when `concept` names no concept.
    pub fn build(project: &Project, today: &Today, concept: Option<ConceptId>) -> Option<Self> {
        let board = Board::new(project);
        let (scope_tasks, children, remainder_title): (Vec<&Task>, Vec<ConceptId>, &str) =
            match concept {
                None => (
                    project.tasks.iter().collect(),
                    project.roots().iter().map(|c| c.id).collect(),
                    NO_CONCEPT,
                ),
                Some(id) => {
                    project.get_concept(id)?;
                    (
                        board.tasks_in(&board.subtree(id)),
                        project.children_of(id).iter().map(|c| c.id).collect(),
                        ON_CONCEPT,
                    )
                }
            };
        let mut covered: HashSet<TaskId> = HashSet::new();
        let mut rows = Vec::new();
        for child in children {
            let tasks = board.tasks_in(&board.subtree(child));
            if tasks.is_empty() {
                continue;
            }
            covered.extend(tasks.iter().map(|t| t.id));
            rows.push(StatusRow {
                concept: Some(child),
                name: project
                    .get_concept(child)
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
                rollup: Rollup::of(&tasks, &board, today),
            });
        }
        let rest: Vec<&Task> = scope_tasks
            .iter()
            .copied()
            .filter(|t| !covered.contains(&t.id))
            .collect();
        if !rest.is_empty() {
            rows.push(StatusRow {
                concept: None,
                name: remainder_title.to_string(),
                rollup: Rollup::of(&rest, &board, today),
            });
        }
        // One remainder row alone is the total again.
        if rows.len() == 1 && rows[0].concept.is_none() {
            rows.clear();
        }
        Some(Self {
            schema: schema::STATUS,
            today: today.date(),
            concept,
            total: Rollup::of(&scope_tasks, &board, today),
            rows,
        })
    }
}

/// [`TaskRow`] with the open dependencies of an actionable task.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::task::parse_due;

    /// 1 done ─▶ 2 todo ─▶ 4 todo
    /// 3 in_progress ─────┘     5 todo (no deps), due yesterday
    fn project() -> Project {
        let mut p = Project::new();
        p.timezone = Some("Europe/Zurich".into());
        for name in ["A", "B", "C", "D", "E"] {
            p.add_task(name.into(), None, None, None).unwrap();
        }
        p.set_task_state(TaskId(1), TaskState::Done).unwrap();
        p.set_task_state(TaskId(3), TaskState::InProgress).unwrap();
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        p.add_dependency(TaskId(4), TaskId(2)).unwrap();
        p.add_dependency(TaskId(4), TaskId(3)).unwrap();
        let due = |s| Some(parse_due(s, "Europe/Zurich").unwrap());
        p.set_task_due(TaskId(5), due("2026-11-27")).unwrap();
        p.set_task_due(TaskId(2), due("2026-12-01")).unwrap();
        p
    }

    fn today(p: &Project) -> Today {
        Today::new(
            parse_due("2026-11-28T10:00", "Europe/Zurich")
                .unwrap()
                .timestamp(),
            p,
        )
    }

    #[test]
    fn readiness_follows_open_dependencies() {
        let p = project();
        let b = Board::new(&p);
        let t = |id| p.get_task(TaskId(id)).unwrap();
        assert!(!b.is_ready(t(1)), "done is closed, not ready");
        assert!(b.is_ready(t(2)));
        assert!(b.is_ready(t(3)));
        assert!(b.is_blocked(t(4)));
        assert_eq!(b.blockers(t(4)), [TaskId(2), TaskId(3)]);
        assert!(b.is_ready(t(5)));
        // 4 waits on two tasks, so neither alone unblocks it.
        assert!(b.unblocks(TaskId(2)).is_empty());
    }

    #[test]
    fn closing_the_last_blocker_unblocks() {
        let mut p = project();
        p.set_task_state(TaskId(3), TaskState::Done).unwrap();
        let b = Board::new(&p);
        assert_eq!(b.unblocks(TaskId(2)), [TaskId(4)]);
    }

    #[test]
    fn next_puts_in_progress_first_then_due_then_unblocks() {
        let p = project();
        let view = NextView::build(&p, &today(&p), None, None);
        let ids: Vec<u64> = view.tasks.iter().map(|r| r.id.0).collect();
        assert_eq!(ids, [3, 5, 2]);
        assert_eq!(view.tasks[1].due_in_days, Some(-1));
        assert_eq!(view.blocked, 1);
        assert!(view.tasks.iter().all(|r| r.slack.is_none()));
        let limited = NextView::build(&p, &today(&p), Some(1), None);
        assert_eq!(limited.tasks.len(), 1);
        assert_eq!(limited.more, 2);
    }

    #[test]
    fn slack_appears_once_durations_do() {
        let mut p = project();
        p.edit_task(TaskId(2), None, None, Some(Some(2.0))).unwrap();
        p.edit_task(TaskId(5), None, None, Some(Some(1.0))).unwrap();
        let view = NextView::build(&p, &today(&p), None, None);
        let slack: HashMap<u64, Option<f64>> =
            view.tasks.iter().map(|r| (r.id.0, r.slack)).collect();
        assert_eq!(slack[&2], Some(0.0));
        assert_eq!(slack[&5], Some(1.0));
        assert_eq!(slack[&3], None, "unestimated");
    }

    #[test]
    fn query_filters_by_day_and_groups() {
        let p = project();
        let b = Board::new(&p);
        let today = today(&p);
        let q = |f: fn(&mut TaskQuery)| {
            let mut q = TaskQuery {
                states: vec![TaskState::Todo, TaskState::InProgress],
                ..Default::default()
            };
            f(&mut q);
            select(&b, &q, &today)
                .0
                .iter()
                .map(|t| t.id.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(q(|q| q.overdue = true), [5]);
        assert_eq!(q(|q| q.due_within = Some(3)), [2, 5]);
        assert_eq!(q(|q| q.due_within = Some(0)), [5]);
        assert_eq!(q(|q| q.blocked = true), [4]);
        assert_eq!(q(|q| q.ready = true), [2, 3, 5]);
        assert_eq!(q(|q| q.sort = Sort::Due), [5, 2, 3, 4]);

        let grouped = TaskQuery {
            states: vec![TaskState::Todo, TaskState::InProgress, TaskState::Done],
            group: Some(Grouping::Due),
            ..Default::default()
        };
        let (rows, groups, _) = select(&b, &grouped, &today);
        let groups = groups.unwrap();
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["overdue", "week", "none"]);
        assert_eq!(groups[0].tasks, [TaskId(5)]);
        let order: Vec<u64> = rows.iter().map(|t| t.id.0).collect();
        assert_eq!(order, [5, 2, 1, 3, 4]);
    }

    #[test]
    fn hidden_counts_only_tasks_the_other_filters_kept() {
        let p = project();
        let b = Board::new(&p);
        let q = TaskQuery {
            states: vec![TaskState::Todo],
            ready: true,
            ..Default::default()
        };
        let (shown, _, hidden) = select(&b, &q, &today(&p));
        assert_eq!(shown.len(), 2);
        // 3 is ready but in progress; 1 is done and so never ready.
        assert_eq!(hidden.iter().map(|t| t.id.0).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn status_counts_each_task_once_per_row() {
        let mut p = project();
        let root = p.add_concept("Root".into(), None, None).unwrap();
        let a = p.add_concept("A".into(), Some(root), None).unwrap();
        let other = p.add_concept("Other".into(), None, None).unwrap();
        // Task 2 sits on the root and on a child: one task in Root's row.
        p.link_concept(TaskId(2), root).unwrap();
        p.link_concept(TaskId(2), a).unwrap();
        p.link_concept(TaskId(1), a).unwrap();
        p.link_concept(TaskId(5), other).unwrap();
        let today = today(&p);
        let view = StatusView::build(&p, &today, None).unwrap();
        assert_eq!(view.total.tasks, 5);
        assert_eq!(view.total.done, 1);
        assert!((view.total.share_done - 0.2).abs() < 1e-9);
        assert_eq!(view.total.overdue, 1);
        assert_eq!(view.total.next_due.as_ref().unwrap().id, TaskId(5));
        let names: Vec<(&str, usize)> = view
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.rollup.tasks))
            .collect();
        assert_eq!(names, [("Root", 2), ("Other", 1), (NO_CONCEPT, 2)]);

        let sub = StatusView::build(&p, &today, Some(root)).unwrap();
        assert_eq!(sub.total.tasks, 2);
        let names: Vec<(&str, usize)> = sub
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.rollup.tasks))
            .collect();
        assert_eq!(names, [("A", 2)]);
        assert!(StatusView::build(&p, &today, Some(ConceptId(99))).is_none());
    }
}
