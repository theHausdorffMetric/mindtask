//! Every problem in a project, not just the first: what `validate` reports.
//!
//! [`validate_project`](super::dag::validate_project) stops at the first
//! structural error, which is right for a command about to work on the
//! project. [`check_project`] instead collects every problem, each tied to
//! the concept or task it concerns, in two kinds:
//!
//! - [`Kind::Structure`] — what makes the project unusable: duplicate IDs, a
//!   missing parent, dependency or concept, a parent cycle, a dependency
//!   cycle (with the tasks on it), an unknown timezone. Each one is also an
//!   error [`validate_project`](super::dag::validate_project) would report.
//! - [`Kind::Value`] — a stored value the commands would refuse as input:
//!   a name that is empty, padded or holds a control character, a blank
//!   description, a duration out of range, a ref that is not a usable URI,
//!   a dependency or concept listed twice. Commands still run on such a
//!   file; `validate` reports them so a hand edit or an old writer can be
//!   put right.

use std::collections::{HashMap, HashSet};
use std::fmt;

use petgraph::algo::tarjan_scc;
use serde::Serialize;

use crate::graph::dag::build_task_graph;
use crate::model::id::{ConceptId, TaskId};
use crate::model::project::Project;
use crate::model::validate::{
    MAX_DURATION_DAYS, blank_as_none, validate_duration, validate_name, validate_ref,
};

/// What a problem is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum Subject {
    Project,
    Concept(ConceptId),
    Task(TaskId),
}

impl fmt::Display for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Project => f.write_str("project"),
            Self::Concept(id) => write!(f, "concept {id}"),
            Self::Task(id) => write!(f, "task {id}"),
        }
    }
}

/// Whether a problem makes the project unusable, or is a value to correct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Structure,
    Value,
}

/// One problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub subject: Subject,
    pub kind: Kind,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.subject, self.message)
    }
}

/// Every problem in `project`: project-level first, then concepts and tasks
/// in file order.
pub fn check_project(project: &Project) -> Vec<Problem> {
    let mut out = Problems::default();
    project_level(project, &mut out);
    concepts(project, &mut out);
    tasks(project, &mut out);
    out.0
}

#[derive(Default)]
struct Problems(Vec<Problem>);

impl Problems {
    fn structure(&mut self, subject: Subject, message: impl Into<String>) {
        self.0.push(Problem {
            subject,
            kind: Kind::Structure,
            message: message.into(),
        });
    }

    fn value(&mut self, subject: Subject, message: impl Into<String>) {
        self.0.push(Problem {
            subject,
            kind: Kind::Value,
            message: message.into(),
        });
    }

    /// The value rules for a name and a description.
    fn texts(&mut self, subject: Subject, name: &str, description: Option<&str>) {
        match validate_name(name) {
            Err(e) => self.value(subject, format!("name {name:?}: {e}")),
            Ok(trimmed) if trimmed != name => {
                self.value(
                    subject,
                    format!("name {name:?} has leading or trailing whitespace"),
                );
            }
            Ok(_) => {}
        }
        if description.is_some() && blank_as_none(description.map(str::to_string)).is_none() {
            self.value(subject, "description is blank (store none instead)");
        }
    }

    /// The value rule for each ref.
    fn refs(&mut self, subject: Subject, refs: &[String]) {
        for uri in refs {
            match validate_ref(uri) {
                Err(e) => self.value(subject, format!("ref {uri:?}: {e}")),
                Ok(trimmed) if trimmed != *uri => {
                    self.value(
                        subject,
                        format!("ref {uri:?} has leading or trailing whitespace"),
                    );
                }
                Ok(_) => {}
            }
        }
        if let Some(dup) = first_duplicate(refs) {
            self.value(subject, format!("ref {dup:?} is listed twice"));
        }
    }
}

fn first_duplicate<T: Eq + std::hash::Hash>(items: &[T]) -> Option<&T> {
    let mut seen = HashSet::new();
    items.iter().find(|i| !seen.insert(*i))
}

fn project_level(project: &Project, out: &mut Problems) {
    if let Some(tz) = &project.timezone
        && jiff::tz::TimeZone::get(tz).is_err()
    {
        out.structure(
            Subject::Project,
            format!(
                "invalid timezone '{tz}' (set a valid one with `mindtask config timezone <IANA>`)"
            ),
        );
    }
}

fn concepts(project: &Project, out: &mut Problems) {
    let mut count: HashMap<ConceptId, usize> = HashMap::new();
    for c in &project.concepts {
        *count.entry(c.id).or_default() += 1;
    }
    let mut reported = HashSet::new();
    for c in &project.concepts {
        let s = Subject::Concept(c.id);
        if count[&c.id] > 1 && reported.insert(c.id) {
            out.structure(
                s,
                format!("duplicate concept ID ({} concepts share it)", count[&c.id]),
            );
        }
        if let Some(p) = c.parent {
            if p == c.id {
                out.structure(s, "is its own parent");
            } else if !count.contains_key(&p) {
                out.structure(s, format!("parent {p} does not exist"));
            }
        }
        out.texts(s, &c.name, c.description.as_deref());
        out.refs(s, &c.refs);
    }

    // Parent cycles: follow each chain once; a chain that returns to a
    // concept on the current walk closes a cycle.
    let parent: HashMap<ConceptId, ConceptId> = project
        .concepts
        .iter()
        .filter_map(|c| Some((c.id, c.parent?)))
        .filter(|(c, p)| c != p)
        .collect();
    let mut done: HashSet<ConceptId> = HashSet::new();
    for c in &project.concepts {
        let mut walk: Vec<ConceptId> = Vec::new();
        let mut cur = c.id;
        while !done.contains(&cur) {
            if let Some(at) = walk.iter().position(|&w| w == cur) {
                let mut cycle = walk[at..].to_vec();
                let lowest = cycle
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, id)| **id)
                    .unwrap()
                    .0;
                cycle.rotate_left(lowest);
                let path: Vec<String> = cycle
                    .iter()
                    .chain(&cycle[..1])
                    .map(ToString::to_string)
                    .collect();
                out.structure(
                    Subject::Concept(cycle[0]),
                    format!("on a parent cycle: {}", path.join(" → ")),
                );
                break;
            }
            walk.push(cur);
            match parent.get(&cur) {
                Some(&p) => cur = p,
                None => break,
            }
        }
        done.extend(walk);
    }
}

fn tasks(project: &Project, out: &mut Problems) {
    let concept_ids: HashSet<ConceptId> = project.concepts.iter().map(|c| c.id).collect();
    let mut count: HashMap<TaskId, usize> = HashMap::new();
    for t in &project.tasks {
        *count.entry(t.id).or_default() += 1;
    }
    let mut reported = HashSet::new();
    for t in &project.tasks {
        let s = Subject::Task(t.id);
        if count[&t.id] > 1 && reported.insert(t.id) {
            out.structure(
                s,
                format!("duplicate task ID ({} tasks share it)", count[&t.id]),
            );
        }
        for &d in &t.depends_on {
            if d == t.id {
                out.structure(s, "depends on itself");
            } else if !count.contains_key(&d) {
                out.structure(s, format!("depends on task {d}, which does not exist"));
            }
        }
        for &c in &t.concepts {
            if !concept_ids.contains(&c) {
                out.structure(s, format!("linked to concept {c}, which does not exist"));
            }
        }
        if let Some(d) = first_duplicate(&t.depends_on) {
            out.value(s, format!("depends on task {d} twice"));
        }
        if let Some(c) = first_duplicate(&t.concepts) {
            out.value(s, format!("linked to concept {c} twice"));
        }
        out.texts(s, &t.name, t.description.as_deref());
        if let Some(d) = t.duration
            && validate_duration(d).is_err()
        {
            out.value(
                s,
                format!("duration {d} is outside 0 to {MAX_DURATION_DAYS} days"),
            );
        }
        out.refs(s, &t.refs);
    }

    // Dependency cycles: each strongly connected component of more than
    // one task holds at least one; name its tasks.
    let (graph, _) = build_task_graph(&project.tasks);
    let mut cycles: Vec<Vec<TaskId>> = tarjan_scc(&graph)
        .into_iter()
        .filter(|scc| scc.len() > 1)
        .map(|scc| {
            let mut ids: Vec<TaskId> = scc.into_iter().map(|n| graph[n]).collect();
            ids.sort();
            ids.dedup();
            ids
        })
        .collect();
    cycles.sort();
    for ids in cycles {
        let list: Vec<String> = ids.iter().map(ToString::to_string).collect();
        out.structure(
            Subject::Task(ids[0]),
            format!(
                "on a dependency cycle through tasks {} (remove one dependency with \
                 `mindtask depend rm`)",
                list.join(", ")
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::dag::validate_project;
    use crate::model::concept::Concept;
    use crate::model::task::{Task, TaskState};

    fn task(id: u64, deps: &[u64]) -> Task {
        Task {
            id: TaskId(id),
            name: format!("t{id}"),
            description: None,
            duration: None,
            state: TaskState::Todo,
            due: None,
            depends_on: deps.iter().map(|&d| TaskId(d)).collect(),
            concepts: vec![],
            refs: vec![],
        }
    }

    fn concept(id: u64, parent: Option<u64>) -> Concept {
        Concept {
            id: ConceptId(id),
            name: format!("c{id}"),
            description: None,
            parent: parent.map(ConceptId),
            refs: vec![],
        }
    }

    fn messages(p: &Project) -> Vec<String> {
        check_project(p).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_clean_project_has_no_problem() {
        let mut p = Project::new();
        p.add_concept("A".into(), None, Some("d".into())).unwrap();
        p.add_task("t".into(), None, Some(2.0), None).unwrap();
        assert!(check_project(&p).is_empty());
    }

    #[test]
    fn every_structural_problem_is_reported_with_its_ids() {
        let mut p = Project::new();
        p.timezone = Some("Bogus/Zone".into());
        p.concepts = vec![
            concept(1, None),
            concept(1, None),
            concept(2, Some(9)),
            concept(3, Some(4)),
            concept(4, Some(3)),
        ];
        p.tasks = vec![
            task(1, &[2]),
            task(2, &[3]),
            task(3, &[1]),
            task(4, &[4, 77]),
            task(4, &[]),
        ];
        p.tasks[0].concepts.push(ConceptId(55));
        let m = messages(&p);
        for want in [
            "project: invalid timezone 'Bogus/Zone'",
            "concept 1: duplicate concept ID (2 concepts share it)",
            "concept 2: parent 9 does not exist",
            "concept 3: on a parent cycle: 3 → 4 → 3",
            "task 1: linked to concept 55, which does not exist",
            "task 4: duplicate task ID (2 tasks share it)",
            "task 4: depends on itself",
            "task 4: depends on task 77, which does not exist",
            "task 1: on a dependency cycle through tasks 1, 2, 3",
        ] {
            assert!(
                m.iter().any(|l| l.starts_with(want)),
                "missing {want:?} in {m:#?}"
            );
        }
        assert!(
            check_project(&p).iter().all(|x| x.kind == Kind::Structure),
            "{m:#?}"
        );
        assert!(validate_project(&p).is_err());
    }

    #[test]
    fn stored_values_are_held_to_the_input_rules() {
        let mut p = Project::new();
        p.concepts = vec![concept(1, None)];
        p.concepts[0].name = "  padded ".into();
        p.concepts[0].description = Some("   ".into());
        p.concepts[0].refs = vec!["/abs/x.md".into(), "a.md".into(), "a.md".into()];
        p.tasks = vec![task(1, &[]), task(2, &[1, 1])];
        p.tasks[0].name = "line\nbreak".into();
        p.tasks[0].duration = Some(-1.0);
        p.tasks[1].duration = Some(MAX_DURATION_DAYS + 1.0);
        p.tasks[1].concepts = vec![ConceptId(1), ConceptId(1)];
        let m = messages(&p);
        for want in [
            "concept 1: name \"  padded \" has leading or trailing whitespace",
            "concept 1: description is blank",
            "concept 1: ref \"/abs/x.md\": ",
            "concept 1: ref \"a.md\" is listed twice",
            "task 1: name \"line\\nbreak\": ",
            "task 1: duration -1 is outside",
            "task 2: duration 36501 is outside",
            "task 2: depends on task 1 twice",
            "task 2: linked to concept 1 twice",
        ] {
            assert!(
                m.iter().any(|l| l.starts_with(want)),
                "missing {want:?} in {m:#?}"
            );
        }
        assert!(
            check_project(&p).iter().all(|x| x.kind == Kind::Value),
            "{m:#?}"
        );
        // Commands still run on such a file.
        assert!(validate_project(&p).is_ok());
    }

    #[test]
    fn a_structural_problem_is_found_exactly_when_validation_fails() {
        // Single corruptions of a clean project, each checked both ways.
        let base = || {
            let mut p = Project::new();
            p.concepts = vec![concept(1, None), concept(2, Some(1))];
            p.tasks = vec![task(1, &[]), task(2, &[1])];
            p.tasks[1].concepts = vec![ConceptId(2)];
            p
        };
        let corruptions: Vec<fn(&mut Project)> = vec![
            |_| {},
            |p| p.concepts[1].parent = Some(ConceptId(9)),
            |p| p.concepts[0].parent = Some(ConceptId(2)),
            |p| p.concepts[1].id = ConceptId(1),
            |p| p.tasks[0].depends_on.push(TaskId(2)),
            |p| p.tasks[0].depends_on.push(TaskId(9)),
            |p| p.tasks[1].id = TaskId(1),
            |p| p.tasks[0].concepts.push(ConceptId(7)),
            |p| p.timezone = Some("Nope".into()),
        ];
        for (i, corrupt) in corruptions.iter().enumerate() {
            let mut p = base();
            corrupt(&mut p);
            let structural = check_project(&p).iter().any(|x| x.kind == Kind::Structure);
            assert_eq!(
                structural,
                validate_project(&p).is_err(),
                "case {i}: {:?}",
                messages(&p)
            );
        }
    }
}
