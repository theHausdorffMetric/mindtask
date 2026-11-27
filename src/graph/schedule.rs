//! Critical Path Method (CPM) scheduling over the task DAG.
//!
//! Given finish-to-start dependencies and per-task durations (in days), a forward
//! pass computes the earliest each task can start/finish, a backward pass the
//! latest it can without delaying the project, and the difference is its
//! **slack**. Tasks with zero slack form the **critical path** — the chain that
//! sets the project duration. All values are derived; nothing is persisted.
//!
//! CPM constrains only on dependencies (unlimited resources). This is a
//! **baseline**: task state and due dates do not enter, so a finished task
//! still sits where the plan put it. See `docs/PHASE-6-PLAN.md`.
//!
//! A task without a duration is *unestimated*. It takes no time, so it still
//! passes its dependencies' finish on to its dependents, but it is never
//! critical: the schedule cannot say a task is on the longest path when it does
//! not know how long the task takes. An explicit `0` is a milestone and can be
//! critical. A project of length zero has no critical task at all — every task
//! would have zero slack, which says nothing.

use std::collections::HashMap;

use crate::graph::GraphError;
use crate::graph::dag::topological_order;
use crate::model::id::TaskId;
use crate::model::task::Task;

/// Slack within this of zero counts as critical (guards f64 rounding).
const EPSILON: f64 = 1e-9;

/// One task's computed schedule. Times are day-offsets from project start.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledTask {
    pub id: TaskId,
    /// Resolved duration in days (0.0 for an unestimated task).
    pub duration: f64,
    /// Whether the task carries a duration (an explicit `0` counts).
    pub estimated: bool,
    pub earliest_start: f64,
    pub earliest_finish: f64,
    pub latest_start: f64,
    pub latest_finish: f64,
    /// `latest_start - earliest_start`.
    pub slack: f64,
    /// Zero slack, estimated, and the project has a length.
    pub critical: bool,
}

/// The whole-project schedule, tasks in project (insertion) order.
#[derive(Debug, Clone)]
pub struct Schedule {
    pub tasks: Vec<ScheduledTask>,
    /// Project length in days (the maximum earliest-finish).
    pub duration: f64,
    /// Critical tasks in topological order (dependencies first).
    critical: Vec<TaskId>,
    /// Each longest chain, start to end; see [`Schedule::critical_chains`].
    chains: Vec<Vec<TaskId>>,
    /// Whether more chains exist than [`MAX_CHAINS`].
    chains_truncated: bool,
}

/// At most this many critical chains are listed; ties can multiply them.
pub const MAX_CHAINS: usize = 20;

impl Schedule {
    pub fn get(&self, id: TaskId) -> Option<&ScheduledTask> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Critical tasks (zero slack) in topological order. Note that when several
    /// chains tie for longest, this returns every critical task, not one chain.
    pub fn critical_path(&self) -> &[TaskId] {
        &self.critical
    }

    /// The longest chains one by one, each from a task that can start at day
    /// zero to one that finishes at the project's end, following only
    /// dependencies with no gap. Unestimated tasks a chain passes through are
    /// left out of it. At most [`MAX_CHAINS`], in a stable order.
    pub fn critical_chains(&self) -> &[Vec<TaskId>] {
        &self.chains
    }

    /// Whether [`critical_chains`](Self::critical_chains) was cut at
    /// [`MAX_CHAINS`].
    pub fn chains_truncated(&self) -> bool {
        self.chains_truncated
    }

    /// Tasks with no duration.
    pub fn unestimated(&self) -> usize {
        self.tasks.iter().filter(|t| !t.estimated).count()
    }
}

/// Compute the CPM schedule. Returns `Err` if the dependencies contain a cycle
/// (a valid project never does — `validate_dag` rejects cycles on load).
pub fn schedule(tasks: &[Task]) -> Result<Schedule, GraphError> {
    // Dependencies-first order; also our cycle guard.
    let order = topological_order(tasks)?;

    let by_id: HashMap<TaskId, &Task> = tasks.iter().map(|t| (t.id, t)).collect();
    let dur = |id: TaskId| by_id.get(&id).and_then(|t| t.duration).unwrap_or(0.0);
    let estimated = |id: TaskId| by_id.get(&id).is_some_and(|t| t.duration.is_some());

    // Invert depends_on into a successors map.
    let mut successors: HashMap<TaskId, Vec<TaskId>> = HashMap::new();
    for t in tasks {
        for &dep in &t.depends_on {
            successors.entry(dep).or_default().push(t.id);
        }
    }

    // Forward pass: earliest start/finish.
    let mut es: HashMap<TaskId, f64> = HashMap::new();
    let mut ef: HashMap<TaskId, f64> = HashMap::new();
    for &id in &order {
        let t = by_id[&id];
        // Dangling deps (shouldn't occur in a valid project) are skipped.
        let start = t
            .depends_on
            .iter()
            .filter_map(|d| ef.get(d).copied())
            .fold(0.0_f64, f64::max);
        es.insert(id, start);
        ef.insert(id, start + dur(id));
    }
    let project = ef.values().copied().fold(0.0_f64, f64::max);

    // Backward pass: latest start/finish (reverse topological order).
    let mut ls: HashMap<TaskId, f64> = HashMap::new();
    let mut lf: HashMap<TaskId, f64> = HashMap::new();
    for &id in order.iter().rev() {
        let finish = match successors.get(&id) {
            Some(s) if !s.is_empty() => s
                .iter()
                .filter_map(|x| ls.get(x).copied())
                .fold(f64::INFINITY, f64::min),
            _ => project,
        };
        lf.insert(id, finish);
        ls.insert(id, finish - dur(id));
    }

    let tight = |id: &TaskId| (ls[id] - es[id]).abs() < EPSILON;
    let has_length = project >= EPSILON;
    let is_critical = |id: &TaskId| has_length && estimated(*id) && tight(id);

    // Assemble per-task results in project order.
    let scheduled: Vec<ScheduledTask> = tasks
        .iter()
        .map(|t| {
            let id = t.id;
            ScheduledTask {
                id,
                duration: dur(id),
                estimated: estimated(id),
                earliest_start: es[&id],
                earliest_finish: ef[&id],
                latest_start: ls[&id],
                latest_finish: lf[&id],
                slack: ls[&id] - es[&id],
                critical: is_critical(&id),
            }
        })
        .collect();

    // Critical tasks in topological order.
    let critical: Vec<TaskId> = order.iter().copied().filter(is_critical).collect();

    // Chains: walk zero-slack tasks along gap-free dependencies, from those
    // starting at day zero to those finishing at the end.
    let (chains, chains_truncated) = if has_length {
        // Chains and branches in project order, so the listing is stable and
        // reads like the file.
        let rank: HashMap<TaskId, usize> =
            tasks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        let mut next: HashMap<TaskId, Vec<TaskId>> = HashMap::new();
        for &id in order.iter().filter(|id| tight(id)) {
            let mut succ: Vec<TaskId> = successors
                .get(&id)
                .into_iter()
                .flatten()
                .copied()
                .filter(|s| tight(s) && (es[s] - ef[&id]).abs() < EPSILON)
                .collect();
            succ.sort_by_key(|s| rank[s]);
            succ.dedup();
            next.insert(id, succ);
        }
        let starts: Vec<TaskId> = tasks
            .iter()
            .map(|t| t.id)
            .filter(|id| tight(id) && es[id].abs() < EPSILON)
            .collect();
        let mut walk = ChainWalk {
            next: &next,
            is_end: &|id: TaskId| (ef[&id] - project).abs() < EPSILON,
            keep: &|id: TaskId| estimated(id),
            chains: Vec::new(),
            truncated: false,
            leaves: 0,
        };
        for s in starts {
            walk.visit(s, &mut Vec::new());
        }
        (walk.chains, walk.truncated)
    } else {
        (Vec::new(), false)
    };

    Ok(Schedule {
        tasks: scheduled,
        duration: project,
        critical,
        chains,
        chains_truncated,
    })
}

/// Depth-first enumeration of critical chains, stopping at [`MAX_CHAINS`].
struct ChainWalk<'a> {
    next: &'a HashMap<TaskId, Vec<TaskId>>,
    is_end: &'a dyn Fn(TaskId) -> bool,
    keep: &'a dyn Fn(TaskId) -> bool,
    chains: Vec<Vec<TaskId>>,
    truncated: bool,
    leaves: usize,
}

impl ChainWalk<'_> {
    fn visit(&mut self, id: TaskId, path: &mut Vec<TaskId>) {
        if self.truncated {
            return;
        }
        path.push(id);
        let succ = self.next.get(&id).map(Vec::as_slice).unwrap_or_default();
        // A zero-slack task with no gap-free successor finishes at the end.
        if succ.is_empty() && (self.is_end)(id) {
            self.leaves += 1;
            let chain: Vec<TaskId> = path.iter().copied().filter(|&t| (self.keep)(t)).collect();
            if !chain.is_empty() && !self.chains.contains(&chain) {
                if self.chains.len() == MAX_CHAINS {
                    self.truncated = true;
                } else {
                    self.chains.push(chain);
                }
            }
            // Paths that differ only in unestimated tasks collapse to one
            // chain; stop before such duplicates take exponential time.
            if self.leaves >= MAX_CHAINS * 500 {
                self.truncated = true;
            }
        }
        for &s in succ {
            self.visit(s, path);
        }
        path.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::id::TaskId;
    use crate::model::project::Project;
    use crate::model::task::{Task, TaskState};

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// Assert a task's full schedule row.
    #[allow(clippy::too_many_arguments)] // test helper: one arg per CPM field
    fn assert_row(
        s: &Schedule,
        id: u64,
        es: f64,
        ef: f64,
        ls: f64,
        lf: f64,
        slack: f64,
        crit: bool,
    ) {
        let t = s
            .get(TaskId(id))
            .unwrap_or_else(|| panic!("task {id} missing"));
        assert!(
            approx(t.earliest_start, es),
            "task {id} ES: {} != {es}",
            t.earliest_start
        );
        assert!(
            approx(t.earliest_finish, ef),
            "task {id} EF: {} != {ef}",
            t.earliest_finish
        );
        assert!(
            approx(t.latest_start, ls),
            "task {id} LS: {} != {ls}",
            t.latest_start
        );
        assert!(
            approx(t.latest_finish, lf),
            "task {id} LF: {} != {lf}",
            t.latest_finish
        );
        assert!(
            approx(t.slack, slack),
            "task {id} slack: {} != {slack}",
            t.slack
        );
        assert_eq!(t.critical, crit, "task {id} critical");
    }

    #[test]
    fn worked_example_matches_hand_computation() {
        // A(2) E(4) independent; B(1)->C(3)->D(5); D also depends on A.
        let mut p = Project::new();
        p.add_task("A Design API".into(), None, Some(2.0), None)
            .unwrap(); // 1
        p.add_task("B Design DB".into(), None, Some(1.0), None)
            .unwrap(); // 2
        p.add_task("C Implement DB".into(), None, Some(3.0), None)
            .unwrap(); // 3
        p.add_task("D Implement API".into(), None, Some(5.0), None)
            .unwrap(); // 4
        p.add_task("E Frontend".into(), None, Some(4.0), None)
            .unwrap(); // 5
        p.add_dependency(TaskId(3), TaskId(2)).unwrap(); // C depends on B
        p.add_dependency(TaskId(4), TaskId(1)).unwrap(); // D depends on A
        p.add_dependency(TaskId(4), TaskId(3)).unwrap(); // D depends on C

        let s = schedule(&p.tasks).unwrap();
        assert!(approx(s.duration, 9.0), "project: {}", s.duration);
        assert_row(&s, 1, 0.0, 2.0, 2.0, 4.0, 2.0, false); // A
        assert_row(&s, 2, 0.0, 1.0, 0.0, 1.0, 0.0, true); // B
        assert_row(&s, 3, 1.0, 4.0, 1.0, 4.0, 0.0, true); // C
        assert_row(&s, 4, 4.0, 9.0, 4.0, 9.0, 0.0, true); // D
        assert_row(&s, 5, 0.0, 4.0, 5.0, 9.0, 5.0, false); // E
        assert_eq!(s.critical_path(), &[TaskId(2), TaskId(3), TaskId(4)]);
    }

    #[test]
    fn empty_project_is_zero_length() {
        let s = schedule(&[]).unwrap();
        assert!(s.tasks.is_empty());
        assert!(approx(s.duration, 0.0));
        assert!(s.critical_path().is_empty());
    }

    #[test]
    fn single_task_is_critical() {
        let mut p = Project::new();
        p.add_task("only".into(), None, Some(3.0), None).unwrap();
        let s = schedule(&p.tasks).unwrap();
        assert!(approx(s.duration, 3.0));
        assert_row(&s, 1, 0.0, 3.0, 0.0, 3.0, 0.0, true);
    }

    #[test]
    fn unestimated_tasks_take_no_time_and_are_never_critical() {
        let mut p = Project::new();
        p.add_task("unestimated".into(), None, None, None).unwrap(); // 1
        p.add_task("work".into(), None, Some(2.0), None).unwrap(); // 2
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        let s = schedule(&p.tasks).unwrap();
        assert!(approx(s.duration, 2.0));
        assert!(!s.get(TaskId(1)).unwrap().estimated);
        assert_row(&s, 1, 0.0, 0.0, 0.0, 0.0, 0.0, false);
        assert_row(&s, 2, 0.0, 2.0, 0.0, 2.0, 0.0, true);
        assert_eq!(s.critical_path(), &[TaskId(2)]);
        assert_eq!(s.critical_chains(), &[vec![TaskId(2)]]);
        assert_eq!(s.unestimated(), 1);
    }

    #[test]
    fn an_explicit_zero_is_a_milestone_and_can_be_critical() {
        let mut p = Project::new();
        p.add_task("work".into(), None, Some(2.0), None).unwrap(); // 1
        p.add_task("milestone".into(), None, Some(0.0), None)
            .unwrap(); // 2
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        let s = schedule(&p.tasks).unwrap();
        assert_row(&s, 2, 2.0, 2.0, 2.0, 2.0, 0.0, true);
        assert_eq!(s.critical_chains(), &[vec![TaskId(1), TaskId(2)]]);
    }

    #[test]
    fn a_zero_length_project_has_no_critical_task() {
        let mut p = Project::new();
        p.add_task("a".into(), None, None, None).unwrap();
        p.add_task("b".into(), None, Some(0.0), None).unwrap();
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        let s = schedule(&p.tasks).unwrap();
        assert!(s.tasks.iter().all(|t| !t.critical));
        assert!(s.critical_path().is_empty());
        assert!(s.critical_chains().is_empty());
    }

    #[test]
    fn tied_chains_are_listed_one_by_one() {
        // A(1) -> C(1), B(1) -> C; D(2) alone. Three chains of length 2.
        let mut p = Project::new();
        for (n, d) in [("A", 1.0), ("B", 1.0), ("C", 1.0), ("D", 2.0)] {
            p.add_task(n.into(), None, Some(d), None).unwrap();
        }
        p.add_dependency(TaskId(3), TaskId(1)).unwrap();
        p.add_dependency(TaskId(3), TaskId(2)).unwrap();
        let s = schedule(&p.tasks).unwrap();
        let mut chains = s.critical_chains().to_vec();
        chains.sort();
        assert_eq!(
            chains,
            [
                vec![TaskId(1), TaskId(3)],
                vec![TaskId(2), TaskId(3)],
                vec![TaskId(4)]
            ]
        );
        assert!(!s.chains_truncated());
    }

    #[test]
    fn a_chain_passes_through_an_unestimated_task_without_listing_it() {
        // A(1) -> U(?) -> B(1)
        let mut p = Project::new();
        p.add_task("A".into(), None, Some(1.0), None).unwrap();
        p.add_task("U".into(), None, None, None).unwrap();
        p.add_task("B".into(), None, Some(1.0), None).unwrap();
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        p.add_dependency(TaskId(3), TaskId(2)).unwrap();
        let s = schedule(&p.tasks).unwrap();
        assert_eq!(s.critical_chains(), &[vec![TaskId(1), TaskId(3)]]);
    }

    #[test]
    fn many_tied_chains_are_cut_at_the_limit() {
        // 25 independent one-day tasks: 25 chains, listed up to the limit.
        let mut p = Project::new();
        for i in 0..25 {
            p.add_task(format!("t{i}"), None, Some(1.0), None).unwrap();
        }
        let s = schedule(&p.tasks).unwrap();
        assert_eq!(s.critical_chains().len(), MAX_CHAINS);
        assert!(s.chains_truncated());
        assert_eq!(s.critical_path().len(), 25);
    }

    #[test]
    fn diamond_dependencies() {
        // A(1) -> B(2), A -> C(4), B -> D(1), C -> D. Longest path A,C,D = 6.
        let mut p = Project::new();
        p.add_task("A".into(), None, Some(1.0), None).unwrap(); // 1
        p.add_task("B".into(), None, Some(2.0), None).unwrap(); // 2
        p.add_task("C".into(), None, Some(4.0), None).unwrap(); // 3
        p.add_task("D".into(), None, Some(1.0), None).unwrap(); // 4
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        p.add_dependency(TaskId(3), TaskId(1)).unwrap();
        p.add_dependency(TaskId(4), TaskId(2)).unwrap();
        p.add_dependency(TaskId(4), TaskId(3)).unwrap();
        let s = schedule(&p.tasks).unwrap();
        assert!(approx(s.duration, 6.0));
        // B is off the critical path (slack 2: C takes 4 vs B's 2).
        assert_row(&s, 2, 1.0, 3.0, 3.0, 5.0, 2.0, false);
        assert_eq!(s.critical_path(), &[TaskId(1), TaskId(3), TaskId(4)]);
    }

    #[test]
    fn cycle_is_an_error() {
        // Hand-built cyclic tasks (the CLI/load path would reject these).
        let mk = |id: u64, dep: u64| Task {
            id: TaskId(id),
            name: format!("t{id}"),
            description: None,
            duration: Some(1.0),
            state: TaskState::Todo,
            due: None,
            depends_on: vec![TaskId(dep)],
            concepts: vec![],
            refs: vec![],
        };
        let tasks = vec![mk(1, 2), mk(2, 1)];
        assert!(schedule(&tasks).is_err());
    }
}
