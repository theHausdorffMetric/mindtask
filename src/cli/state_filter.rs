//! The `--state` filter shared by the task-listing commands.
//!
//! `report`, `task ls`, and `concept report` default to showing only open
//! work (`todo,in_progress`); `--state` widens or narrows that, with `all`
//! as shorthand for every state. Parsing lives here, CLI-side, so the
//! model's `TaskState` vocabulary stays free of the `all` pseudo-state.

use clap::ValueEnum;

use mindtask::model::task::TaskState;
use mindtask::progress::{Grouping, Sort};
use mindtask::report::Hidden;

/// Every state, in display order (also the footer's count order).
const ALL_STATES: [TaskState; 3] = [TaskState::Todo, TaskState::InProgress, TaskState::Done];

fn index(state: TaskState) -> usize {
    match state {
        TaskState::Todo => 0,
        TaskState::InProgress => 1,
        TaskState::Done => 2,
    }
}

/// A task state on the command line (`task state <ID> <STATE>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum TaskStateArg {
    /// Not yet started
    Todo,
    /// Being worked on
    #[value(name = "in_progress")]
    InProgress,
    /// Finished
    Done,
}

impl From<TaskStateArg> for TaskState {
    fn from(s: TaskStateArg) -> Self {
        match s {
            TaskStateArg::Todo => Self::Todo,
            TaskStateArg::InProgress => Self::InProgress,
            TaskStateArg::Done => Self::Done,
        }
    }
}

/// One `--state` value: a concrete state, or the `all` shorthand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum StateArg {
    /// Not yet started
    Todo,
    /// Being worked on
    #[value(name = "in_progress")]
    InProgress,
    /// Finished
    Done,
    /// Every state
    All,
}

impl StateArg {
    /// The state this value names; `None` for `all`.
    fn state(self) -> Option<TaskState> {
        match self {
            Self::Todo => Some(TaskState::Todo),
            Self::InProgress => Some(TaskState::InProgress),
            Self::Done => Some(TaskState::Done),
            Self::All => None,
        }
    }
}

/// `task ls --sort`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum SortArg {
    /// By task ID
    Id,
    /// By due day, soonest first; tasks without one last
    Due,
}

impl From<SortArg> for Sort {
    fn from(s: SortArg) -> Self {
        match s {
            SortArg::Id => Self::Id,
            SortArg::Due => Self::Due,
        }
    }
}

/// `task ls --group`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum GroupArg {
    /// Overdue, today, the next 7 days, later, no due date
    Due,
    /// One group per state
    State,
}

impl From<GroupArg> for Grouping {
    fn from(g: GroupArg) -> Self {
        match g {
            GroupArg::Due => Self::Due,
            GroupArg::State => Self::State,
        }
    }
}

/// The resolved set of states a listing shows.
#[derive(Clone, Copy, Debug)]
pub struct StateFilter {
    keep: [bool; 3],
}

impl StateFilter {
    pub fn new(args: &[StateArg]) -> Self {
        let mut keep = [false; 3];
        for arg in args {
            match arg.state() {
                None => keep = [true; 3],
                Some(s) => keep[index(s)] = true,
            }
        }
        Self { keep }
    }

    pub fn keeps(&self, state: TaskState) -> bool {
        self.keep[index(state)]
    }

    /// The kept states, in display order — what the view models record.
    pub fn states(&self) -> Vec<TaskState> {
        ALL_STATES.into_iter().filter(|&s| self.keeps(s)).collect()
    }
}

/// The one-line footer accounting for rows the filter removed, e.g.
/// `(hidden: 2 done — --state all to show)`, or `None` when nothing was.
pub fn hidden_footer(hidden: &Hidden) -> Option<String> {
    let counts = [hidden.todo, hidden.in_progress, hidden.done];
    let parts: Vec<String> = ALL_STATES
        .iter()
        .zip(counts)
        .filter(|&(_, c)| c > 0)
        .map(|(s, c)| format!("{c} {s}"))
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(format!(
            "(hidden: {} — --state all to show)",
            parts.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mindtask::model::id::TaskId;
    use mindtask::model::task::Task;

    fn task(id: u64, state: TaskState) -> Task {
        Task {
            id: TaskId(id),
            name: format!("t{id}"),
            description: None,
            duration: None,
            state,
            due: None,
            depends_on: vec![],
            concepts: vec![],
            refs: vec![],
        }
    }

    #[test]
    fn state_arg_parses_states_and_all() {
        let parse = |s| StateArg::from_str(s, false).unwrap();
        assert_eq!(parse("todo").state(), Some(TaskState::Todo));
        assert_eq!(parse("in_progress").state(), Some(TaskState::InProgress));
        assert_eq!(parse("done").state(), Some(TaskState::Done));
        assert_eq!(parse("all"), StateArg::All);
        assert!(StateArg::from_str("bogus", false).is_err());
        let names: Vec<_> = StateArg::value_variants()
            .iter()
            .map(|v| v.to_possible_value().unwrap().get_name().to_string())
            .collect();
        assert_eq!(names, ["todo", "in_progress", "done", "all"]);
    }

    #[test]
    fn task_state_arg_maps_onto_the_model() {
        for (arg, state) in [
            (TaskStateArg::Todo, TaskState::Todo),
            (TaskStateArg::InProgress, TaskState::InProgress),
            (TaskStateArg::Done, TaskState::Done),
        ] {
            assert_eq!(TaskState::from(arg), state);
            let name = arg.to_possible_value().unwrap().get_name().to_string();
            assert_eq!(name, state.to_string());
        }
    }

    #[test]
    fn filter_keeps_only_selected_states() {
        let f = StateFilter::new(&[StateArg::Todo, StateArg::InProgress]);
        assert!(f.keeps(TaskState::Todo));
        assert!(f.keeps(TaskState::InProgress));
        assert!(!f.keeps(TaskState::Done));
        assert_eq!(f.states(), [TaskState::Todo, TaskState::InProgress]);
    }

    #[test]
    fn all_overrides_everything() {
        let f = StateFilter::new(&[StateArg::Done, StateArg::All]);
        for s in ALL_STATES {
            assert!(f.keeps(s));
        }
        assert_eq!(f.states(), ALL_STATES);
    }

    #[test]
    fn footer_lists_nonzero_counts_in_state_order() {
        let tasks = [
            task(1, TaskState::Done),
            task(2, TaskState::Todo),
            task(3, TaskState::Done),
        ];
        assert_eq!(
            hidden_footer(&Hidden::count(tasks.iter())).unwrap(),
            "(hidden: 1 todo, 2 done — --state all to show)"
        );
    }

    #[test]
    fn footer_absent_when_nothing_hidden() {
        assert_eq!(hidden_footer(&Hidden::default()), None);
    }
}
