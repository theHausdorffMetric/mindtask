//! What changed between two versions of a project file.
//!
//! Concepts and tasks are matched by ID. A field-level change lists the old
//! and the new value; lists (dependencies, concepts, refs) are compared as
//! sets and report what was added and removed. Sibling order in the concept
//! tree is not compared. The versions come from anywhere — typically git
//! (`git show HEAD~1:.mindtask.json`) — so this module only compares two
//! parsed projects.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Display;
use std::hash::Hash;

use serde::Serialize;
use serde_json::Value;

use crate::model::concept::Concept;
use crate::model::id::{ConceptId, TaskId};
use crate::model::project::Project;
use crate::model::task::Task;
use crate::report::{in_project_tz, schema};

/// One field that differs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldChange {
    /// The field's name in the project file (`state`, `due`, `parent`, …).
    pub field: &'static str,
    /// The old value; `null` when it was unset.
    pub old: Value,
    /// The new value; `null` when it is now unset.
    pub new: Value,
    /// For a list: the items added.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<Value>,
    /// For a list: the items removed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Value>,
}

impl FieldChange {
    fn scalar<T: Serialize>(field: &'static str, old: &T, new: &T) -> Option<Self> {
        let (old, new) = (json(old), json(new));
        (old != new).then_some(Self {
            field,
            old,
            new,
            added: Vec::new(),
            removed: Vec::new(),
        })
    }

    fn set<T: Serialize + Eq + Hash + Clone>(
        field: &'static str,
        old: &[T],
        new: &[T],
    ) -> Option<Self> {
        let before: HashSet<&T> = old.iter().collect();
        let after: HashSet<&T> = new.iter().collect();
        let added: Vec<Value> = new
            .iter()
            .filter(|x| !before.contains(x))
            .map(json)
            .collect();
        let removed: Vec<Value> = old
            .iter()
            .filter(|x| !after.contains(x))
            .map(json)
            .collect();
        (!added.is_empty() || !removed.is_empty()).then(|| Self {
            field,
            old: json(&old),
            new: json(&new),
            added,
            removed,
        })
    }
}

fn json<T: Serialize + ?Sized>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// A concept or task present in only one version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry<I> {
    pub id: I,
    pub name: String,
}

/// A concept or task present in both versions, with what differs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Changed<I> {
    pub id: I,
    /// The name in the new version.
    pub name: String,
    pub changes: Vec<FieldChange>,
}

/// The differences in one ID space, each list in ID order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EntityDiff<I> {
    pub added: Vec<Entry<I>>,
    pub removed: Vec<Entry<I>>,
    pub changed: Vec<Changed<I>>,
}

impl<I> EntityDiff<I> {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

/// The `diff` document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectDiff {
    /// Always [`schema::DIFF`].
    pub schema: &'static str,
    /// Project settings that differ (`timezone`, `wrap_width`).
    pub settings: Vec<FieldChange>,
    pub concepts: EntityDiff<ConceptId>,
    pub tasks: EntityDiff<TaskId>,
}

impl ProjectDiff {
    pub fn is_empty(&self) -> bool {
        self.settings.is_empty() && self.concepts.is_empty() && self.tasks.is_empty()
    }

    /// Compare `old` with `new`. Due dates are compared as stored and shown
    /// in `new`'s timezone, so a timezone change alone does not mark every
    /// dated task changed.
    pub fn between(old: &Project, new: &Project) -> Self {
        let settings = [
            FieldChange::scalar("timezone", &old.timezone, &new.timezone),
            FieldChange::scalar("wrap_width", &old.wrap_width, &new.wrap_width),
        ]
        .into_iter()
        .flatten()
        .collect();
        Self {
            schema: schema::DIFF,
            settings,
            concepts: compare(
                &old.concepts,
                &new.concepts,
                |c| c.id,
                |c| &c.name,
                concept_changes,
            ),
            tasks: compare(
                &old.tasks,
                &new.tasks,
                |t| t.id,
                |t| &t.name,
                |a, b| task_changes(a, b, new),
            ),
        }
    }
}

fn compare<T, I, Id, Name, Ch>(
    old: &[T],
    new: &[T],
    id: Id,
    name: Name,
    changes: Ch,
) -> EntityDiff<I>
where
    I: Ord + Copy,
    Id: Fn(&T) -> I,
    Name: Fn(&T) -> &String,
    Ch: Fn(&T, &T) -> Vec<FieldChange>,
{
    let before: BTreeMap<I, &T> = old.iter().map(|x| (id(x), x)).collect();
    let after: BTreeMap<I, &T> = new.iter().map(|x| (id(x), x)).collect();
    let entry = |x: &T| Entry {
        id: id(x),
        name: name(x).clone(),
    };
    let mut diff = EntityDiff {
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
    };
    for (key, &x) in &after {
        match before.get(key) {
            None => diff.added.push(entry(x)),
            Some(&was) => {
                let ch = changes(was, x);
                if !ch.is_empty() {
                    diff.changed.push(Changed {
                        id: *key,
                        name: name(x).clone(),
                        changes: ch,
                    });
                }
            }
        }
    }
    for (key, &x) in &before {
        if !after.contains_key(key) {
            diff.removed.push(entry(x));
        }
    }
    diff
}

fn concept_changes(old: &Concept, new: &Concept) -> Vec<FieldChange> {
    [
        FieldChange::scalar("name", &old.name, &new.name),
        FieldChange::scalar("parent", &old.parent, &new.parent),
        FieldChange::scalar("description", &old.description, &new.description),
        FieldChange::set("refs", &old.refs, &new.refs),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn task_changes(old: &Task, new: &Task, project: &Project) -> Vec<FieldChange> {
    let due = |t: &Task| t.due.as_ref().map(|d| in_project_tz(d, project));
    let due_change = {
        let (a, b) = (due(old), due(new));
        let same = match (&a, &b) {
            (Some(x), Some(y)) => x.timestamp() == y.timestamp(),
            (None, None) => true,
            _ => false,
        };
        (!same)
            .then(|| FieldChange::scalar("due", &a, &b))
            .flatten()
    };
    [
        FieldChange::scalar("name", &old.name, &new.name),
        FieldChange::scalar("state", &old.state, &new.state),
        due_change,
        FieldChange::scalar("duration", &old.duration, &new.duration),
        FieldChange::set("depends_on", &old.depends_on, &new.depends_on),
        FieldChange::set("concepts", &old.concepts, &new.concepts),
        FieldChange::set("refs", &old.refs, &new.refs),
        FieldChange::scalar("description", &old.description, &new.description),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A value of `field` as one line of text: a name quoted, a due date as
/// `YYYY-MM-DD HH:MM`, `null` as `-`, lists as comma-separated items.
pub fn show_value(field: &str, value: &Value) -> String {
    match value {
        Value::Null => "-".to_string(),
        Value::String(s) if field == "name" => format!("{s:?}"),
        Value::String(s) if field == "due" => s
            .parse::<jiff::ZonedDateTime>()
            .map_or_else(|_| s.clone(), |z| z.strftime("%Y-%m-%d %H:%M").to_string()),
        Value::String(s) => s.clone(),
        Value::Array(items) if items.is_empty() => "-".to_string(),
        Value::Array(items) => items.iter().map(show_item).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

/// A list item: IDs and refs bare.
pub fn show_item(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `+a +b -c`: the added and removed items of a list change.
pub fn show_set_change(change: &FieldChange) -> String {
    change
        .added
        .iter()
        .map(|v| format!("+{}", show_item(v)))
        .chain(change.removed.iter().map(|v| format!("-{}", show_item(v))))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `field` holds a list (compared as a set).
pub fn is_set_field(field: &str) -> bool {
    matches!(field, "depends_on" | "concepts" | "refs")
}

/// One change as `field old → new`, a list as `field +a -b`, and a
/// description only as `description changed` (its text can be long).
pub fn describe(change: &FieldChange) -> String {
    if is_set_field(change.field) {
        return format!("{} {}", change.field, show_set_change(change));
    }
    if change.field == "description" {
        return match (&change.old, &change.new) {
            (Value::Null, _) => "description added".into(),
            (_, Value::Null) => "description removed".into(),
            _ => "description changed".into(),
        };
    }
    format!(
        "{} {} → {}",
        change.field,
        show_value(change.field, &change.old),
        show_value(change.field, &change.new)
    )
}

/// `kind id "name"`, as each line of the text diff names its entity.
pub fn label(kind: &str, id: impl Display, name: &str) -> String {
    format!("{kind} {id} {name:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::task::{TaskState, parse_due};

    fn base() -> Project {
        let mut p = Project::new();
        p.timezone = Some("Europe/Zurich".into());
        let root = p.add_concept("Root".into(), None, None).unwrap();
        p.add_concept("Gone".into(), Some(root), None).unwrap();
        p.add_task("A".into(), None, None, None).unwrap();
        p.add_task("B".into(), Some("old".into()), None, None)
            .unwrap();
        p.add_task("C".into(), None, None, None).unwrap();
        p.link_concept(TaskId(1), root).unwrap();
        p
    }

    #[test]
    fn identical_projects_have_no_diff() {
        let p = base();
        assert!(ProjectDiff::between(&p, &p).is_empty());
    }

    #[test]
    fn adds_removes_and_field_changes() {
        let old = base();
        let mut new = old.clone();
        new.remove_task(TaskId(3)).unwrap();
        new.add_task("D".into(), None, None, None).unwrap();
        new.set_task_state(TaskId(1), TaskState::Done).unwrap();
        new.add_dependency(TaskId(2), TaskId(1)).unwrap();
        new.edit_task(
            TaskId(2),
            Some("B2".into()),
            Some(Some("new".into())),
            Some(Some(2.0)),
        )
        .unwrap();
        new.set_task_due(
            TaskId(1),
            Some(parse_due("2026-12-01", "Europe/Zurich").unwrap()),
        )
        .unwrap();
        new.remove_concept(ConceptId(2)).unwrap();
        new.wrap_width = Some(100);

        let d = ProjectDiff::between(&old, &new);
        assert_eq!(d.settings.len(), 1);
        assert_eq!(describe(&d.settings[0]), "wrap_width - → 100");
        assert_eq!(
            d.concepts.removed,
            [Entry {
                id: ConceptId(2),
                name: "Gone".into()
            }]
        );
        assert_eq!(
            d.tasks.removed,
            [Entry {
                id: TaskId(3),
                name: "C".into()
            }]
        );
        assert_eq!(d.tasks.added[0].name, "D");
        let lines: Vec<(u64, Vec<String>)> = d
            .tasks
            .changed
            .iter()
            .map(|c| (c.id.0, c.changes.iter().map(describe).collect()))
            .collect();
        assert_eq!(
            lines,
            [
                (
                    1,
                    vec![
                        "state todo → done".to_string(),
                        "due - → 2026-12-01 00:00".to_string(),
                    ]
                ),
                (
                    2,
                    vec![
                        "name \"B\" → \"B2\"".to_string(),
                        "duration - → 2.0".to_string(),
                        "depends_on +1".to_string(),
                        "description changed".to_string(),
                    ]
                ),
            ]
        );
    }

    #[test]
    fn the_same_instant_in_another_zone_is_no_change() {
        let mut old = base();
        old.set_task_due(
            TaskId(1),
            Some(parse_due("2026-12-01T09:00", "Europe/Zurich").unwrap()),
        )
        .unwrap();
        let mut new = old.clone();
        new.get_task_mut(TaskId(1)).unwrap().due =
            Some(parse_due("2026-12-01T08:00Z", "UTC").unwrap());
        assert!(ProjectDiff::between(&old, &new).tasks.is_empty());
    }
}
