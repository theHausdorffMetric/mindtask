//! PlantUML diagram generation from project data.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write;

use super::one_line;
use crate::chart::{Chart, ChartBy, ChartRow, RowKind};
use crate::model::concept::Concept;
use crate::model::id::{ConceptId, TaskId};
use crate::model::project::Project;
use crate::model::task::{Task, TaskState};

// --- Labels -----------------------------------------------------------------
//
// Names are user text and go straight into PlantUML, which reads markup in
// every label: Creole (`**bold**`, `--strike--`, `~` escapes, `{{…}}`
// embeds), HTML-like tags (`<b>`, `<color>`, `<&icon>`), `%function()`
// calls, `$variables`, `[[links]]`, `\n` escapes — and a trailing `\` joins
// the next line, swallowing the next node. There is no general escape, but
// `<U+XXXX>` writes one character by its code point and is read as plain
// text in every position the exporters use (mindmap and WBS nodes, quoted
// component names, bracketed Gantt names). So every character that can start
// markup is written that way; the rest, and every non-ASCII character, is
// written as is. Whitespace is collapsed first (see [`one_line`]).

/// A name as a PlantUML label that renders exactly as written.
pub(crate) fn label(name: &str) -> String {
    let chars: Vec<char> = one_line(name).chars().collect();
    let mut out = String::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        let doubled = (i > 0 && chars[i - 1] == c) || chars.get(i + 1) == Some(&c);
        let risky = matches!(
            c,
            '\\' | '<' | '>' | '~' | '%' | '$' | '[' | ']' | '"' | '#' | '{' | '}' | '|' | '&'
                | '@' | '!' | '^'
        )
            // Creole markup is a doubled character: `**`, `//`, `__`, `--`,
            // `==`, `''`, `,,`, `..`.
            || (doubled && matches!(c, '-' | '*' | '/' | '_' | '=' | '\'' | ',' | '.'))
            // At the front: a multi-line node (`:…;`), a depth marker, a
            // comment.
            || (i == 0 && matches!(c, ':' | ';' | '*' | '+' | '-' | '\''));
        if risky {
            write!(out, "<U+{:04X}>", c as u32).unwrap();
        } else {
            out.push(c);
        }
    }
    out
}

/// Generate a PlantUML mindmap of the concept tree.
///
/// If `root_id` is given, only the subtree rooted at that concept is rendered.
/// The caller must ensure the concept exists.
pub fn tree(project: &Project, root_id: Option<ConceptId>) -> String {
    let mut out = String::from("@startmindmap\n");
    let mut seen = HashSet::new();

    match root_id {
        Some(id) => {
            let concept = project.get_concept(id).expect("caller validated existence");
            write_mindmap_node(&mut out, project, concept, 1, &mut seen);
        }
        None => {
            let roots = project.roots();
            if roots.len() == 1 {
                write_mindmap_node(&mut out, project, roots[0], 1, &mut seen);
            } else {
                writeln!(out, "* Project").unwrap();
                for root in roots {
                    write_mindmap_node(&mut out, project, root, 2, &mut seen);
                }
            }
        }
    }

    out.push_str("@endmindmap\n");
    out
}

/// One mindmap node and its subtree. `seen` guards the walk: a concept is
/// written once, so a parent cycle in unvalidated data cannot recurse forever.
fn write_mindmap_node(
    out: &mut String,
    project: &Project,
    concept: &Concept,
    depth: usize,
    seen: &mut HashSet<ConceptId>,
) {
    if !seen.insert(concept.id) {
        return;
    }
    for _ in 0..depth {
        out.push('*');
    }
    writeln!(out, " {}", label(&concept.name)).unwrap();

    for child in project.children_of(concept.id) {
        write_mindmap_node(out, project, child, depth + 1, seen);
    }
}

/// Generate a PlantUML component diagram of the task dependency DAG.
///
/// If `root_id` is given, only that task and all downstream dependents are shown.
/// The caller must ensure the task exists.
pub fn dag(project: &Project, root_id: Option<TaskId>) -> String {
    let tasks: Vec<&Task> = match root_id {
        Some(id) => collect_downstream(project, id),
        None => project.tasks.iter().collect(),
    };

    let mut out = String::from("@startuml\n");

    if !tasks.is_empty() {
        writeln!(out, "skinparam component {{").unwrap();
        writeln!(out, "  BackgroundColor<<done>> LightGreen").unwrap();
        writeln!(out, "  BackgroundColor<<in_progress>> Gold").unwrap();
        writeln!(out, "}}").unwrap();
        out.push('\n');
    }

    let task_ids: HashSet<TaskId> = tasks.iter().map(|t| t.id).collect();

    for task in &tasks {
        let stereotype = match task.state {
            TaskState::Done => " <<done>>",
            TaskState::InProgress => " <<in_progress>>",
            TaskState::Todo => "",
        };
        writeln!(
            out,
            "component \"{}\" as t{}{}",
            label(&task.name),
            task.id,
            stereotype
        )
        .unwrap();
    }

    if !tasks.is_empty() {
        out.push('\n');
    }

    for task in &tasks {
        for &dep in &task.depends_on {
            if task_ids.contains(&dep) {
                writeln!(out, "t{} --> t{}", dep, task.id).unwrap();
            }
        }
    }

    out.push_str("@enduml\n");
    out
}

/// Collect a task and all tasks that transitively depend on it, in project
/// order.
pub(super) fn collect_downstream(project: &Project, root_id: TaskId) -> Vec<&Task> {
    // Build reverse adjacency: task -> tasks that depend on it
    let mut dependents: HashMap<TaskId, Vec<TaskId>> = HashMap::new();
    for task in &project.tasks {
        for &dep in &task.depends_on {
            dependents.entry(dep).or_default().push(task.id);
        }
    }

    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();

    visited.insert(root_id);
    queue.push_back(root_id);

    while let Some(id) = queue.pop_front() {
        if let Some(deps) = dependents.get(&id) {
            for &dep_id in deps {
                if visited.insert(dep_id) {
                    queue.push_back(dep_id);
                }
            }
        }
    }

    project
        .tasks
        .iter()
        .filter(|t| visited.contains(&t.id))
        .collect()
}

/// Generate a PlantUML Gantt chart from [`Chart`] rows.
///
/// By schedule, bars sit at their CPM offsets: each bar declares its length,
/// and every dependency becomes its own `starts at [tN]'s end` line —
/// PlantUML starts a task after the latest of them. A milestone follows the
/// bar that finishes last before it (PlantUML honours only one constraint
/// for a milestone). By due date, each bar ends on its due day and each
/// milestone happens on it.
///
/// Lengths are written to the hour (`1 day and 12 hours`), PlantUML's finest
/// unit; a duration that is not a whole number of hours is rounded, and the
/// returned notes say which tasks were. The notes also count the tasks left
/// off the chart. Each note is repeated in the chart as a `'` comment.
pub fn gantt(chart: &Chart) -> (String, Vec<String>) {
    let mut notes = Vec::new();
    if chart.omitted > 0 {
        let why = match chart.by {
            ChartBy::Schedule => "without a duration",
            ChartBy::Due => "without a due date",
        };
        notes.push(format!(
            "{} {} {why} {} not on the chart",
            chart.omitted,
            plural(chart.omitted, "task", "tasks"),
            plural(chart.omitted, "is", "are"),
        ));
    }
    let mut rounded = Vec::new();
    let mut length = |row: &ChartRow| {
        let (text, exact) = lasts(row.duration);
        if !exact {
            rounded.push(row.id.to_string());
        }
        text
    };

    let mut body = String::new();
    match chart.by {
        ChartBy::Schedule => {
            let by_id: HashMap<TaskId, &ChartRow> = chart.rows.iter().map(|r| (r.id, r)).collect();
            // Declarations first, then the constraints: PlantUML resolves a
            // reference line by line, so naming a task declared further down
            // is an error.
            let mut constraints = String::new();
            for row in &chart.rows {
                let name = label(&row.name);
                let bars = bars_before(row, &by_id);
                match row.kind {
                    RowKind::Bar => {
                        writeln!(body, "[{name}] as [t{}] lasts {}", row.id, length(row)).unwrap();
                        for bar in &bars {
                            writeln!(constraints, "[t{}] starts at [t{bar}]'s end", row.id)
                                .unwrap();
                        }
                    }
                    RowKind::Milestone => {
                        let last = bars
                            .iter()
                            .copied()
                            .max_by(|a, b| finish(by_id[a]).total_cmp(&finish(by_id[b])));
                        match last {
                            Some(bar) => {
                                writeln!(
                                    body,
                                    "[{name}] as [t{}] happens at [t{bar}]'s end",
                                    row.id
                                )
                            }
                            None => writeln!(body, "[{name}] as [t{}] happens at D+0", row.id),
                        }
                        .unwrap();
                    }
                }
                colour(&mut body, row);
            }
            body.push_str(&constraints);
        }
        ChartBy::Due => {
            // PlantUML needs a project start before absolute dates; the
            // earliest bar start, a day early to be safe.
            if let Some(start) = chart
                .rows
                .iter()
                .filter_map(|r| {
                    let days = r.duration.ceil() as i64 + 1;
                    r.due?.checked_sub(jiff::Span::new().days(days)).ok()
                })
                .min()
            {
                writeln!(body, "Project starts {start}").unwrap();
            }
            for row in &chart.rows {
                let name = label(&row.name);
                let due = row.due.expect("a due-date chart row has a due day");
                match row.kind {
                    RowKind::Bar => writeln!(
                        body,
                        "[{name}] as [t{}] lasts {} and ends {due}",
                        row.id,
                        length(row)
                    ),
                    RowKind::Milestone => {
                        writeln!(body, "[{name}] as [t{}] happens {due}", row.id)
                    }
                }
                .unwrap();
                colour(&mut body, row);
            }
        }
    }
    if !rounded.is_empty() {
        notes.push(format!(
            "rounded to the hour: the duration of {} {}",
            plural(rounded.len(), "task", "tasks"),
            rounded.join(", ")
        ));
    }

    let mut out = String::from("@startgantt\n");
    for note in &notes {
        writeln!(out, "' {note}").unwrap();
    }
    out.push_str(&body);
    out.push_str("@endgantt\n");
    (out, notes)
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

/// Where a charted row ends, by schedule.
fn finish(row: &ChartRow) -> f64 {
    row.start.unwrap_or(0.0) + row.duration
}

/// The bars a row waits for: its `after` list with each milestone replaced
/// by the bars that milestone waits for (a milestone has no end of its own
/// that PlantUML places correctly).
fn bars_before(row: &ChartRow, by_id: &HashMap<TaskId, &ChartRow>) -> Vec<TaskId> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut stack: Vec<TaskId> = row.after.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        match by_id.get(&id) {
            Some(r) if r.kind == RowKind::Bar => out.push(id),
            Some(r) => stack.extend(r.after.iter().rev().copied()),
            None => {}
        }
    }
    out
}

/// `N days`, `N days and H hours` or `H hours`, and whether that is exact.
/// A bar is at least an hour long.
fn lasts(days: f64) -> (String, bool) {
    let hours_f = days * 24.0;
    let hours = (hours_f.round() as i64).max(1);
    let exact = (hours as f64 - hours_f).abs() < 1e-6;
    let (d, h) = (hours / 24, hours % 24);
    let day_part = format!("{d} {}", if d == 1 { "day" } else { "days" });
    let hour_part = format!("{h} {}", if h == 1 { "hour" } else { "hours" });
    let text = match (d, h) {
        (_, 0) => day_part,
        (0, _) => hour_part,
        _ => format!("{day_part} and {hour_part}"),
    };
    (text, exact)
}

/// Critical tasks in Tomato; the rest by state (done green, in progress gold).
fn colour(out: &mut String, row: &ChartRow) {
    let colour = if row.critical {
        "Tomato"
    } else {
        match row.state {
            TaskState::Done => "LightGreen",
            TaskState::InProgress => "Gold",
            TaskState::Todo => return,
        }
    };
    writeln!(out, "[t{}] is colored in {colour}", row.id).unwrap();
}

/// Generate a PlantUML WBS diagram with concepts as structure and tasks as leaves.
///
/// Tasks linked to multiple concepts appear under each. Unlinked tasks are
/// grouped under a separate "Unlinked" node.
///
/// If `root_id` is given, only the subtree rooted at that concept is rendered
/// (the "Unlinked" group is omitted — those tasks belong to no subtree).
/// The caller must ensure the concept exists.
pub fn wbs(project: &Project, root_id: Option<ConceptId>) -> String {
    let mut out = String::from("@startwbs\n");
    let mut seen = HashSet::new();

    // Build map: concept_id -> tasks linked to it
    let mut concept_tasks: HashMap<ConceptId, Vec<&Task>> = HashMap::new();
    let mut linked_task_ids: HashSet<TaskId> = HashSet::new();

    for task in &project.tasks {
        for &cid in &task.concepts {
            concept_tasks.entry(cid).or_default().push(task);
            linked_task_ids.insert(task.id);
        }
    }

    match root_id {
        Some(id) => {
            let concept = project.get_concept(id).expect("caller validated existence");
            write_wbs_concept(&mut out, project, concept, &concept_tasks, 1, &mut seen);
        }
        None => {
            let roots = project.roots();
            let unlinked: Vec<&Task> = project
                .tasks
                .iter()
                .filter(|t| !linked_task_ids.contains(&t.id))
                .collect();

            if roots.len() == 1 && unlinked.is_empty() {
                write_wbs_concept(&mut out, project, roots[0], &concept_tasks, 1, &mut seen);
            } else if !roots.is_empty() || !unlinked.is_empty() {
                writeln!(out, "* Project").unwrap();
                for root in &roots {
                    write_wbs_concept(&mut out, project, root, &concept_tasks, 2, &mut seen);
                }
                if !unlinked.is_empty() {
                    writeln!(out, "** Unlinked").unwrap();
                    for task in &unlinked {
                        writeln!(out, "*** {}", label(&task.name)).unwrap();
                    }
                }
            }
        }
    }

    out.push_str("@endwbs\n");
    out
}

fn write_wbs_concept(
    out: &mut String,
    project: &Project,
    concept: &Concept,
    concept_tasks: &HashMap<ConceptId, Vec<&Task>>,
    depth: usize,
    seen: &mut HashSet<ConceptId>,
) {
    if !seen.insert(concept.id) {
        return;
    }
    for _ in 0..depth {
        out.push('*');
    }
    writeln!(out, " {}", label(&concept.name)).unwrap();

    // Tasks linked to this concept as leaves
    if let Some(tasks) = concept_tasks.get(&concept.id) {
        for task in tasks {
            for _ in 0..=depth {
                out.push('*');
            }
            writeln!(out, " {}", label(&task.name)).unwrap();
        }
    }

    for child in project.children_of(concept.id) {
        write_wbs_concept(out, project, child, concept_tasks, depth + 1, seen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::UNNAMED;
    use crate::model::project::Project;

    fn sample_project() -> Project {
        let mut p = Project::new();
        // Concepts: Backend (1), API (2) under Backend, Frontend (3)
        p.add_concept("Backend".into(), None, None).unwrap();
        p.add_concept("API".into(), Some(ConceptId(1)), None)
            .unwrap();
        p.add_concept("Frontend".into(), None, None).unwrap();

        // Tasks: Design API (1), Build API (2), Build UI (3)
        p.add_task("Design API".into(), None, None, None).unwrap();
        p.add_task("Build API".into(), None, None, None).unwrap();
        p.add_task("Build UI".into(), None, None, None).unwrap();

        // Build API depends on Design API
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();

        // Link tasks to concepts
        p.link_concept(TaskId(1), ConceptId(2)).unwrap(); // Design API -> API
        p.link_concept(TaskId(2), ConceptId(2)).unwrap(); // Build API -> API
        p.link_concept(TaskId(3), ConceptId(3)).unwrap(); // Build UI -> Frontend

        p
    }

    #[test]
    fn tree_full() {
        let p = sample_project();
        let output = tree(&p, None);
        assert!(output.starts_with("@startmindmap\n"));
        assert!(output.ends_with("@endmindmap\n"));
        assert!(output.contains("* Project\n"));
        assert!(output.contains("** Backend\n"));
        assert!(output.contains("*** API\n"));
        assert!(output.contains("** Frontend\n"));
    }

    #[test]
    fn tree_single_root() {
        let mut p = Project::new();
        p.add_concept("Root".into(), None, None).unwrap();
        p.add_concept("Child".into(), Some(ConceptId(1)), None)
            .unwrap();
        let output = tree(&p, None);
        // Single root: no synthetic "Project" wrapper
        assert!(output.contains("* Root\n"));
        assert!(output.contains("** Child\n"));
        assert!(!output.contains("Project"));
    }

    #[test]
    fn tree_subtree() {
        let p = sample_project();
        let output = tree(&p, Some(ConceptId(1)));
        assert!(output.contains("* Backend\n"));
        assert!(output.contains("** API\n"));
        assert!(!output.contains("Frontend"));
    }

    #[test]
    fn tree_empty_project() {
        let p = Project::new();
        let output = tree(&p, None);
        assert!(output.starts_with("@startmindmap\n"));
        assert!(output.ends_with("@endmindmap\n"));
    }

    #[test]
    fn dag_full() {
        let p = sample_project();
        let output = dag(&p, None);
        assert!(output.starts_with("@startuml\n"));
        assert!(output.ends_with("@enduml\n"));
        assert!(output.contains("component \"Design API\" as t1"));
        assert!(output.contains("component \"Build API\" as t2"));
        assert!(output.contains("component \"Build UI\" as t3"));
        assert!(output.contains("t1 --> t2"));
    }

    #[test]
    fn dag_with_root() {
        let p = sample_project();
        // Root = task 1 (Design API), downstream = task 2 (Build API depends on it)
        let output = dag(&p, Some(TaskId(1)));
        assert!(output.contains("Design API"));
        assert!(output.contains("Build API"));
        assert!(!output.contains("Build UI"));
        assert!(output.contains("t1 --> t2"));
    }

    #[test]
    fn dag_leaf_task() {
        let p = sample_project();
        // Task 3 has no downstream dependents
        let output = dag(&p, Some(TaskId(3)));
        assert!(output.contains("Build UI"));
        assert!(!output.contains("Design API"));
        assert!(!output.contains("Build API"));
    }

    #[test]
    fn dag_colored_states() {
        let mut p = Project::new();
        p.add_task("Done task".into(), None, None, None).unwrap();
        p.add_task("WIP task".into(), None, None, None).unwrap();
        p.add_task("Todo task".into(), None, None, None).unwrap();
        p.set_task_state(TaskId(1), TaskState::Done).unwrap();
        p.set_task_state(TaskId(2), TaskState::InProgress).unwrap();
        let output = dag(&p, None);
        assert!(output.contains("t1 <<done>>"));
        assert!(output.contains("t2 <<in_progress>>"));
        // Todo tasks have no stereotype
        assert!(output.contains("\"Todo task\" as t3\n"));
    }

    #[test]
    fn dag_empty_project() {
        let p = Project::new();
        let output = dag(&p, None);
        assert_eq!(output, "@startuml\n@enduml\n");
    }

    fn chart(p: &Project, by: Option<ChartBy>) -> (String, Vec<String>) {
        gantt(&Chart::build(p, by).unwrap())
    }

    #[test]
    fn gantt_by_due_ends_each_bar_on_its_due_day() {
        let mut p = Project::new();
        p.timezone = Some("UTC".into());
        let due = crate::model::task::parse_due("2025-03-15", "UTC").unwrap();
        p.add_task("Deploy".into(), None, Some(2.0), Some(due.clone()))
            .unwrap();
        p.add_task("Quick".into(), None, None, Some(due)).unwrap();
        p.add_task("No due".into(), None, None, None).unwrap();
        let (out, notes) = chart(&p, Some(ChartBy::Due));
        assert!(out.starts_with("@startgantt\n"), "{out}");
        assert!(out.ends_with("@endgantt\n"), "{out}");
        assert!(out.contains("Project starts 2025-03-12\n"), "{out}");
        assert!(
            out.contains("[Deploy] as [t1] lasts 2 days and ends 2025-03-15\n"),
            "{out}"
        );
        // No duration: a milestone on the due day, never a bar.
        assert!(
            out.contains("[Quick] as [t2] happens 2025-03-15\n"),
            "{out}"
        );
        assert!(!out.contains("No due"), "{out}");
        assert_eq!(notes, ["1 task without a due date is not on the chart"]);
        assert!(out.contains("' 1 task without a due date is not on the chart\n"));
    }

    #[test]
    fn gantt_colours_by_state_off_the_critical_path() {
        let mut p = Project::new();
        let due = crate::model::task::parse_due("2025-03-15", "UTC").unwrap();
        p.add_task("Done".into(), None, None, Some(due)).unwrap();
        p.set_task_state(TaskId(1), TaskState::Done).unwrap();
        let (out, _) = chart(&p, None);
        assert!(out.contains("[t1] is colored in LightGreen"), "{out}");
    }

    #[test]
    fn gantt_by_schedule_draws_only_estimated_tasks() {
        // 115 unestimated tasks with dependencies once gave 115 zero-length
        // critical bars; now they are counted and left out.
        let mut p = Project::new();
        p.add_task("A".into(), None, Some(1.0), None).unwrap(); // 1
        p.add_task("U".into(), None, None, None).unwrap(); // 2
        p.add_task("B".into(), None, Some(2.0), None).unwrap(); // 3
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        p.add_dependency(TaskId(3), TaskId(2)).unwrap();
        let (out, notes) = chart(&p, None);
        assert!(out.contains("[A] as [t1] lasts 1 day\n"), "{out}");
        assert!(out.contains("[B] as [t3] lasts 2 days\n"), "{out}");
        assert!(!out.contains("[U]"), "{out}");
        assert!(out.contains("[t3] starts at [t1]'s end\n"), "{out}");
        assert!(out.contains("[t1] is colored in Tomato"), "{out}");
        assert_eq!(notes, ["1 task without a duration is not on the chart"]);
    }

    #[test]
    fn gantt_by_schedule_gives_every_dependency_a_constraint() {
        let mut p = Project::new();
        p.add_task("A".into(), None, Some(1.0), None).unwrap();
        p.add_task("B".into(), None, Some(3.0), None).unwrap();
        p.add_task("C".into(), None, Some(1.0), None).unwrap();
        p.add_dependency(TaskId(3), TaskId(1)).unwrap();
        p.add_dependency(TaskId(3), TaskId(2)).unwrap();
        let (out, _) = chart(&p, None);
        assert!(out.contains("[t3] starts at [t1]'s end\n"), "{out}");
        assert!(out.contains("[t3] starts at [t2]'s end\n"), "{out}");
    }

    #[test]
    fn gantt_milestones_follow_the_last_bar_before_them() {
        // A(1), B(3) -> M(0) -> C(1); N(0) alone.
        let mut p = Project::new();
        p.add_task("A".into(), None, Some(1.0), None).unwrap(); // 1
        p.add_task("B".into(), None, Some(3.0), None).unwrap(); // 2
        p.add_task("M".into(), None, Some(0.0), None).unwrap(); // 3
        p.add_task("C".into(), None, Some(1.0), None).unwrap(); // 4
        p.add_task("N".into(), None, Some(0.0), None).unwrap(); // 5
        p.add_dependency(TaskId(3), TaskId(1)).unwrap();
        p.add_dependency(TaskId(3), TaskId(2)).unwrap();
        p.add_dependency(TaskId(4), TaskId(3)).unwrap();
        let (out, _) = chart(&p, None);
        assert!(out.contains("[M] as [t3] happens at [t2]'s end\n"), "{out}");
        assert!(out.contains("[N] as [t5] happens at D+0\n"), "{out}");
        // C waits for the bars behind the milestone, not the milestone.
        assert!(out.contains("[t4] starts at [t1]'s end\n"), "{out}");
        assert!(out.contains("[t4] starts at [t2]'s end\n"), "{out}");
        assert!(!out.contains("[t3]'s end"), "{out}");
    }

    #[test]
    fn gantt_lengths_are_exact_to_the_hour_and_rounding_is_reported() {
        assert_eq!(lasts(1.5), ("1 day and 12 hours".into(), true));
        assert_eq!(lasts(0.25), ("6 hours".into(), true));
        assert_eq!(lasts(2.0), ("2 days".into(), true));
        assert_eq!(lasts(1.0 / 24.0), ("1 hour".into(), true));
        assert_eq!(lasts(0.1), ("2 hours".into(), false));
        assert_eq!(lasts(0.001), ("1 hour".into(), false));

        let mut p = Project::new();
        p.add_task("A".into(), None, Some(0.1), None).unwrap();
        let (out, notes) = chart(&p, None);
        assert!(out.contains("[A] as [t1] lasts 2 hours\n"), "{out}");
        assert_eq!(notes, ["rounded to the hour: the duration of task 1"]);
    }

    #[test]
    fn gantt_constraints_follow_all_declarations() {
        // Task 1 depends on task 2, so its constraint references a task that
        // is declared later. PlantUML rejects forward references: every
        // `starts at` must come after the last declaration.
        let mut p = Project::new();
        p.add_task("Late".into(), None, Some(1.0), None).unwrap(); // 1
        p.add_task("Early".into(), None, Some(2.0), None).unwrap(); // 2
        p.add_dependency(TaskId(1), TaskId(2)).unwrap();
        let (out, _) = chart(&p, None);
        assert!(out.contains("[t1] starts at [t2]'s end"), "{out}");
        let lines: Vec<&str> = out.lines().collect();
        let last_decl = lines.iter().rposition(|l| l.contains("] lasts ")).unwrap();
        let first_constraint = lines
            .iter()
            .position(|l| l.contains("] starts at "))
            .unwrap();
        assert!(
            last_decl < first_constraint,
            "constraint emitted before a declaration:\n{out}"
        );
    }

    #[test]
    fn wbs_full() {
        let p = sample_project();
        let output = wbs(&p, None);
        assert!(output.starts_with("@startwbs\n"));
        assert!(output.ends_with("@endwbs\n"));
        assert!(output.contains("Backend"));
        assert!(output.contains("API"));
        assert!(output.contains("Design API"));
        assert!(output.contains("Build API"));
        assert!(output.contains("Frontend"));
        assert!(output.contains("Build UI"));
    }

    #[test]
    fn wbs_unlinked_tasks() {
        let mut p = Project::new();
        p.add_concept("Topic".into(), None, None).unwrap();
        p.add_task("Linked".into(), None, None, None).unwrap();
        p.add_task("Unlinked".into(), None, None, None).unwrap();
        p.link_concept(TaskId(1), ConceptId(1)).unwrap();
        let output = wbs(&p, None);
        assert!(output.contains("Unlinked"));
    }

    #[test]
    fn wbs_empty() {
        let p = Project::new();
        let output = wbs(&p, None);
        assert_eq!(output, "@startwbs\n@endwbs\n");
    }

    #[test]
    fn wbs_subtree() {
        let p = sample_project();
        let output = wbs(&p, Some(ConceptId(1)));
        assert!(output.contains("* Backend\n"));
        assert!(output.contains("** API\n"));
        assert!(output.contains("Design API"));
        assert!(output.contains("Build API"));
        assert!(!output.contains("Frontend"));
        assert!(!output.contains("Build UI"));
        assert!(!output.contains("Project"));
    }

    #[test]
    fn wbs_subtree_omits_unlinked_group() {
        let mut p = Project::new();
        p.add_concept("Topic".into(), None, None).unwrap();
        p.add_task("Linked".into(), None, None, None).unwrap();
        p.add_task("Floating".into(), None, None, None).unwrap();
        p.link_concept(TaskId(1), ConceptId(1)).unwrap();
        let output = wbs(&p, Some(ConceptId(1)));
        assert!(output.contains("Linked"));
        assert!(!output.contains("Floating"));
        assert!(!output.contains("Unlinked"));
    }

    #[test]
    fn wbs_task_under_multiple_concepts() {
        let mut p = Project::new();
        p.add_concept("A".into(), None, None).unwrap();
        p.add_concept("B".into(), None, None).unwrap();
        p.add_task("Shared".into(), None, None, None).unwrap();
        p.link_concept(TaskId(1), ConceptId(1)).unwrap();
        p.link_concept(TaskId(1), ConceptId(2)).unwrap();
        let output = wbs(&p, None);
        // "Shared" appears under both A and B
        let count = output.matches("Shared").count();
        assert_eq!(count, 2);
    }

    // --- Hostile names -----------------------------------------------------
    //
    // Names are user text interpolated into generated syntax. Until 0.9.1 they
    // went in raw, so a quote, a bracket, or a newline produced broken output —
    // and two tasks sharing a name collapsed into one Gantt identifier. These
    // pin the guarantees rather than any particular rendering.

    /// Names that previously broke one or more diagram kinds.
    const HOSTILE: [&str; 6] = [
        r#"He said "hello""#,
        "Fix [urgent] bug",
        "line one\nline two",
        "   ",
        "tabs\tand\nnewlines",
        "trailing bracket ]",
    ];

    fn hostile_project() -> Project {
        let mut p = Project::new();
        p.timezone = Some("UTC".into());
        let root = p.add_concept("Root".into(), None, None).unwrap();
        for (i, name) in HOSTILE.iter().enumerate() {
            let due = crate::model::task::parse_due("2025-03-15", "UTC").unwrap();
            // `add_task` refuses these names since 0.11.0, but a hand-edited
            // file can still carry them, so set them behind the boundary check.
            let id = p
                .add_task(
                    format!("placeholder {i}"),
                    None,
                    Some(i as f64 + 1.0),
                    Some(due),
                )
                .unwrap();
            p.get_task_mut(id).unwrap().name = (*name).to_string();
            p.link_concept(id, root).unwrap();
        }
        p
    }

    /// Every declaration must occupy exactly one line: an embedded newline
    /// would otherwise split it and silently change the diagram.
    fn assert_no_stray_blank_or_split_lines(out: &str, what: &str) {
        for line in out.lines() {
            assert!(
                !line.starts_with("line two"),
                "{what}: a name's newline split a declaration:\n{out}"
            );
        }
    }

    #[test]
    fn hostile_names_keep_component_quotes_balanced() {
        let out = dag(&hostile_project(), None);
        for line in out.lines().filter(|l| l.starts_with("component ")) {
            assert_eq!(
                line.matches('"').count(),
                2,
                "unbalanced quotes in: {line}\n{out}"
            );
        }
        assert_no_stray_blank_or_split_lines(&out, "dag");
    }

    #[test]
    fn hostile_names_keep_gantt_brackets_balanced() {
        for out in [chart(&hostile_project(), Some(ChartBy::Due)).0, {
            // Also exercise the schedule-driven branch.
            let mut p = hostile_project();
            p.add_dependency(TaskId(2), TaskId(1)).unwrap();
            chart(&p, Some(ChartBy::Schedule)).0
        }] {
            for line in out.lines().filter(|l| l.starts_with('[')) {
                assert_eq!(
                    line.matches('[').count(),
                    line.matches(']').count(),
                    "unbalanced brackets in: {line}\n{out}"
                );
            }
            assert_no_stray_blank_or_split_lines(&out, "gantt");
        }
    }

    #[test]
    fn hostile_names_do_not_break_mindmap_or_wbs_structure() {
        let p = hostile_project();
        for (what, out) in [("tree", tree(&p, None)), ("wbs", wbs(&p, None))] {
            for line in out.lines() {
                if line.starts_with('@') || line.is_empty() {
                    continue;
                }
                assert!(
                    line.starts_with('*'),
                    "{what}: a name leaked a line without a depth marker: {line:?}\n{out}"
                );
            }
        }
    }

    #[test]
    fn a_whitespace_only_name_still_gets_a_label() {
        let mut p = Project::new();
        let id = p.add_task("x".into(), None, Some(1.0), None).unwrap();
        p.get_task_mut(id).unwrap().name = "   ".into(); // bypasses validate_name
        let out = dag(&p, None);
        assert!(out.contains(UNNAMED), "{out}");
    }

    #[test]
    fn duplicate_task_names_stay_distinct_in_the_gantt() {
        // The C9 regression: identifying tasks by name merged these two and
        // emitted `[X] starts at [X]'s end` — a dependency that never existed.
        let mut p = Project::new();
        p.add_task("Same".into(), None, Some(1.0), None).unwrap(); // 1
        p.add_task("Same".into(), None, Some(1.0), None).unwrap(); // 2
        p.add_dependency(TaskId(2), TaskId(1)).unwrap();
        let (out, _) = chart(&p, None);

        assert!(out.contains("[Same] as [t1] lasts"), "{out}");
        assert!(out.contains("[Same] as [t2] lasts"), "{out}");
        assert!(out.contains("[t2] starts at [t1]'s end"), "{out}");
        // No constraint may name the same alias on both sides.
        for line in out.lines().filter(|l| l.contains("starts at")) {
            let (lhs, rhs) = line.split_once(" starts at ").unwrap();
            assert_ne!(
                lhs.trim(),
                rhs.trim_end_matches("'s end"),
                "self-dependency: {line}"
            );
        }
    }

    #[test]
    fn labels_leave_ordinary_names_alone() {
        // Ordinary names pass through untouched, so diagrams of a real
        // project stay readable as source.
        for name in [
            "Plain name",
            "Fix (10.0.0.0/24) overlap",
            "a - b — c",
            "mindtask 0.14.1: read version before the strict parse (F6)",
            "snake_case a/b x*y, it's ok; v1.2",
            "日本語 🚀",
        ] {
            assert_eq!(label(name), name);
        }
        assert_eq!(label("a\n b\tc"), "a b c");
        assert_eq!(label("  "), UNNAMED);
    }

    #[test]
    fn labels_write_markup_characters_by_code_point() {
        for (name, want) in [
            ("end\\", "end<U+005C>"),
            ("a \\n b", "a <U+005C>n b"),
            ("<b>x</b>", "<U+003C>b<U+003E>x<U+003C>/b<U+003E>"),
            (
                "**b** --s--",
                "<U+002A><U+002A>b<U+002A><U+002A> <U+002D><U+002D>s<U+002D><U+002D>",
            ),
            ("%date()", "<U+0025>date()"),
            (
                "[[http://x]]",
                "<U+005B><U+005B>http:<U+002F><U+002F>x<U+005D><U+005D>",
            ),
            ("say \"hi\"", "say <U+0022>hi<U+0022>"),
            (":multi;", "<U+003A>multi;"),
            ("- dash", "<U+002D> dash"),
            ("'c", "<U+0027>c"),
            ("<U+0041>", "<U+003C>U+0041<U+003E>"),
        ] {
            assert_eq!(label(name), want, "{name:?}");
        }
    }

    #[test]
    fn a_concept_cycle_does_not_recurse_forever() {
        // A hand-edited file can hold a parent cycle; load rejects it, but
        // the exporters must not hang on in-memory data either.
        let mut p = Project::new();
        p.add_concept("a".into(), None, None).unwrap();
        p.add_concept("b".into(), Some(ConceptId(1)), None).unwrap();
        p.concepts[0].parent = Some(ConceptId(2));
        let t = tree(&p, Some(ConceptId(1)));
        assert_eq!(t.matches(" a\n").count(), 1, "{t}");
        let w = wbs(&p, Some(ConceptId(1)));
        assert_eq!(w.matches(" a\n").count(), 1, "{w}");
    }
}
