//! Graph validation for the concept tree and task dependency DAG.
//!
//! The [`tree`] module validates the parent-child concept hierarchy, while
//! [`dag`] handles task dependency cycle detection, topological ordering,
//! and full project validation. [`check`] collects every problem for
//! `validate`; [`schedule`] computes the CPM schedule.

pub mod check;
pub mod dag;
pub mod schedule;
pub mod tree;

use crate::model::id::{ConceptId, TaskId};

/// The first structural error in a project, as load and save report it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    #[error("duplicate concept ID {0}")]
    DuplicateConcept(ConceptId),
    #[error("duplicate task ID {0}")]
    DuplicateTask(TaskId),
    #[error("concept {concept} references non-existent parent {parent}")]
    MissingParent {
        concept: ConceptId,
        parent: ConceptId,
    },
    #[error("cycle detected in concept tree involving {0}")]
    ConceptCycle(ConceptId),
    #[error("task {task} depends on non-existent task {dependency}")]
    MissingDependency { task: TaskId, dependency: TaskId },
    #[error("task dependency graph contains a cycle")]
    TaskCycle,
    #[error("task {task} references non-existent concept {concept}")]
    MissingConcept { task: TaskId, concept: ConceptId },
    #[error("invalid timezone '{0}' (set a valid one with `mindtask config timezone <IANA>`)")]
    InvalidTimezone(String),
}
