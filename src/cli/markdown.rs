//! Markdown renderers (GitHub-flavoured) over the view models in
//! [`mindtask::report`] — the second output format the binary owns, beside
//! the terminal tables. Each command's output is a standalone document with
//! its own H1, so a page written beside the project file reads on its own
//! and pandoc can turn it into HTML as is.
//!
//! User text becomes Markdown in exactly one place, [`Md::text`], and the
//! builders take only [`Md`], so nothing is escaped twice or not at all.
//! Every character Markdown would read as syntax is backslash-escaped — `|`
//! cannot split a table row, `<b>` and `&amp;` show as written, a name
//! starting `# ` or `1. ` stays text — and line breaks become `<br>`, the
//! only HTML the renderer writes. A test parses the output to prove it.

use std::fmt;

use mindtask::model::project::Project;
use mindtask::report::{ConceptNode, Hidden, Report, ScheduleView, TaskListing, TaskRow};

use super::render::{DescMode, truncate};
use super::schedule::{basis_note, chain_lines, fmt_days, schedule_cells};
use super::state_filter::hidden_footer;
use super::task::{join_ids, row_cells};

/// A short description (`-d=short`) in Markdown is the text on one line,
/// cut to this many characters — a fixed length, so the page does not depend
/// on the terminal that wrote it.
pub(super) const LEDE_CHARS: usize = 80;

/// Markdown source: user text that passed through [`Md::text`] once, or
/// markup written by this module.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Md(String);

impl Md {
    /// Plain text as inline Markdown: every inline syntax character
    /// escaped, each run of line breaks one `<br>`, lines trimmed, control
    /// characters as spaces. Safe anywhere a block has already started — a
    /// table cell, a heading, after other text.
    pub(super) fn text(s: &str) -> Self {
        Self::escaped(s, false)
    }

    /// [`Md::text`] for text that opens a block — a list item's content —
    /// where a leading `# `, `- `, `+ ` or `1. ` would start a heading or a
    /// list of its own.
    pub(super) fn block_text(s: &str) -> Self {
        Self::escaped(s, true)
    }

    fn escaped(s: &str, block_start: bool) -> Self {
        let mut out = String::with_capacity(s.len());
        for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let first = out.is_empty();
            if !first {
                out.push_str("<br>");
            }
            escape_line(line, block_start && first, &mut out);
        }
        Self(out)
    }

    /// Markup written here, taken as is.
    fn raw(s: impl Into<String>) -> Self {
        Self(s.into())
    }

    /// `[text](uri)`: the text escaped as text, the destination escaped for
    /// a link destination.
    fn link(uri: &str) -> Self {
        let mut dest = String::with_capacity(uri.len());
        for c in uri.chars() {
            if matches!(c, '\\' | '(' | ')' | '<' | '>' | '|') {
                dest.push('\\');
            }
            dest.push(if c.is_control() { ' ' } else { c });
        }
        Self(format!("[{}]({dest})", Self::text(uri)))
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Md {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Escape one trimmed, non-empty line into `out`.
///
/// Inline syntax is escaped wherever it appears (`>` and `*` with it, which
/// also covers a quote and a `*` list). With `block_start`, the markers that
/// open a heading, a list or a thematic break are escaped at the front too.
fn escape_line(line: &str, block_start: bool, out: &mut String) {
    // `1.` / `1)` starts an ordered list; escape the delimiter.
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let ordered =
        block_start && digits > 0 && matches!(line.as_bytes().get(digits), Some(b'.' | b')'));
    let chars: Vec<char> = line.chars().collect();
    let alnum = |i: Option<usize>| {
        i.and_then(|i| chars.get(i))
            .is_some_and(|c| c.is_alphanumeric())
    };
    for (i, &c) in chars.iter().enumerate() {
        // An `_` between two letters or digits can neither open nor close
        // emphasis, so `in_progress` stays as written.
        let intraword = c == '_' && alnum(i.checked_sub(1)) && alnum(Some(i + 1));
        let syntax = (matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~' | '&' | '!'
        ) && !intraword)
            || (block_start && i == 0 && matches!(c, '#' | '-' | '+'))
            || (ordered && i == digits);
        if syntax {
            out.push('\\');
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
}

/// Each ref as a link, comma-separated; empty when there are none.
fn ref_links(refs: &[String]) -> Md {
    Md::raw(
        refs.iter()
            .map(|r| Md::link(r).0)
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// The description as the `-d` mode asks for it: one line cut to
/// [`LEDE_CHARS`] for `short`, the whole text for `full`, nothing otherwise.
fn description(desc: Option<&str>, mode: DescMode) -> Option<Md> {
    let desc = desc?;
    match mode {
        DescMode::None => None,
        DescMode::Short => {
            let one_line = desc.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(Md::text(&truncate(&one_line, LEDE_CHARS)))
        }
        DescMode::Full => Some(Md::text(desc)),
    }
}

/// A GFM table: header, alignment row (`numeric` columns right-aligned),
/// rows. No trailing newline.
pub(super) fn table(headers: &[&str], numeric: &[usize], rows: &[Vec<Md>]) -> String {
    let mut lines = Vec::with_capacity(rows.len() + 2);
    lines.push(format!("| {} |", headers.join(" | ")));
    let align: Vec<&str> = (0..headers.len())
        .map(|i| if numeric.contains(&i) { "---:" } else { "---" })
        .collect();
    lines.push(format!("|{}|", align.join("|")));
    for row in rows {
        let cells: Vec<&str> = row.iter().map(|c| c.0.as_str()).collect();
        lines.push(format!("| {} |", cells.join(" | ")));
    }
    lines.join("\n")
}

/// Plain cells as table cells.
pub(super) fn texts(cells: Vec<String>) -> Vec<Md> {
    cells.iter().map(|c| Md::text(c)).collect()
}

/// The concept tree as a nested bullet list, two spaces per level.
fn tree_list(out: &mut String, nodes: &[ConceptNode], depth: usize, mode: DescMode) {
    for node in nodes {
        let indent = "  ".repeat(depth);
        out.push_str(&format!(
            "{indent}- {} {{{}}}",
            Md::block_text(&node.name),
            node.id
        ));
        if let Some(desc) = description(node.description.as_deref(), mode) {
            out.push_str(&format!(" — {desc}"));
        }
        if !node.refs.is_empty() {
            out.push_str(&format!(" · {}", ref_links(&node.refs)));
        }
        out.push('\n');
        tree_list(out, &node.children, depth + 1, mode);
    }
}

/// `# Concepts` and the tree — the `concept tree` document.
pub fn concept_tree(nodes: &[ConceptNode], mode: DescMode) -> String {
    let mut out = String::from("# Concepts\n\n");
    if nodes.is_empty() {
        out.push_str("_No concepts._\n");
    } else {
        tree_list(&mut out, nodes, 0, mode);
    }
    out
}

/// Which optional columns a task table carries.
struct TaskColumns {
    description: bool,
    refs: bool,
    /// `Blocked by` (the open dependencies) in place of `Depends on`.
    blocked: bool,
}

impl TaskColumns {
    fn for_rows<'a>(rows: impl Iterator<Item = &'a TaskRow>, mode: DescMode) -> Self {
        Self {
            description: mode != DescMode::None,
            refs: rows.into_iter().any(|r| !r.refs.is_empty()),
            blocked: false,
        }
    }

    fn headers(&self) -> Vec<&'static str> {
        let deps = if self.blocked {
            "Blocked by"
        } else {
            "Depends on"
        };
        let mut h = vec!["ID", "Name", "State", "Due", deps, "Concepts"];
        if self.description {
            h.push("Description");
        }
        if self.refs {
            h.push("Refs");
        }
        h
    }

    fn cells(&self, row: &TaskRow, mode: DescMode) -> Vec<Md> {
        let mut cells = row_cells(row);
        if self.blocked {
            cells[4] = join_ids(&row.blocked_by);
        }
        cells.push(join_ids(&row.concepts));
        let mut cells = texts(cells);
        if self.description {
            cells.push(description(row.description.as_deref(), mode).unwrap_or_default());
        }
        if self.refs {
            cells.push(ref_links(&row.refs));
        }
        cells
    }
}

/// One task table over `rows`.
fn task_table(rows: &[TaskRow], cols: &TaskColumns, mode: DescMode) -> String {
    let body: Vec<Vec<Md>> = rows.iter().map(|r| cols.cells(r, mode)).collect();
    table(&cols.headers(), &[0], &body)
}

/// An italic line of plain text.
pub(super) fn note(out: &mut String, text: &str) {
    let text = Md::text(text);
    if !text.is_empty() {
        out.push_str(&format!("\n_{text}_\n"));
    }
}

fn footer(out: &mut String, hidden: &Hidden) {
    if let Some(f) = hidden_footer(hidden) {
        note(out, &f);
    }
}

/// `# Project report` — the tree, then one table per concept group.
pub fn report(project: &Project, report: &Report, mode: DescMode) -> String {
    let mut out = String::from("# Project report\n\n## Concepts\n\n");
    if report.concepts.is_empty() {
        out.push_str("_No concepts._\n");
    } else {
        tree_list(&mut out, &report.concepts, 0, mode);
    }
    out.push_str("\n## Tasks\n\n");
    if project.tasks.is_empty() {
        out.push_str("_No tasks._\n");
        return out;
    }
    if report.groups.is_empty() {
        out.push_str("_No tasks in the selected states._\n");
    } else {
        let cols = TaskColumns::for_rows(report.tasks(), mode);
        for (i, group) in report.groups.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&format!("### {}\n\n", Md::text(&group.title)));
            out.push_str(&task_table(&group.tasks, &cols, mode));
            out.push('\n');
        }
    }
    footer(&mut out, &report.hidden);
    out
}

/// `# Tasks` — the table of `task ls`: one, or one per group under its
/// own heading. With `blocked`, the open dependencies replace `Depends on`.
pub fn task_listing(
    project: &Project,
    listing: &TaskListing,
    mode: DescMode,
    blocked: bool,
) -> String {
    let mut out = String::from("# Tasks\n\n");
    if project.tasks.is_empty() {
        out.push_str("_No tasks._\n");
        return out;
    }
    if listing.tasks.is_empty() {
        out.push_str(if listing.query.is_some() {
            "_No tasks match the filters._\n"
        } else {
            "_No tasks in the selected states._\n"
        });
    } else {
        let mut cols = TaskColumns::for_rows(listing.tasks.iter(), mode);
        cols.blocked = blocked;
        match &listing.groups {
            None => {
                out.push_str(&task_table(&listing.tasks, &cols, mode));
                out.push('\n');
            }
            Some(groups) => {
                let mut rest = listing.tasks.as_slice();
                for (i, group) in groups.iter().enumerate() {
                    let (rows, tail) = rest.split_at(group.tasks.len().min(rest.len()));
                    rest = tail;
                    if i > 0 {
                        out.push('\n');
                    }
                    out.push_str(&format!("## {}\n\n", Md::text(&group.title)));
                    out.push_str(&task_table(rows, &cols, mode));
                    out.push('\n');
                }
            }
        }
    }
    footer(&mut out, &listing.hidden);
    out
}

/// `# Schedule` — the CPM table, project duration, critical chains, basis.
pub fn schedule(project: &Project, view: &ScheduleView) -> String {
    let mut out = String::from("# Schedule\n\n");
    if project.tasks.is_empty() {
        out.push_str("_No tasks._\n");
        return out;
    }
    if !view.has_durations() {
        out.push_str(
            "_No task has a duration above zero — nothing to schedule. \
             Add estimates with `mindtask task edit <ID> --duration <DAYS>`._\n",
        );
        return out;
    }
    let rows: Vec<Vec<Md>> = view
        .tasks
        .iter()
        .map(|r| {
            let mut cells = schedule_cells(r);
            cells[6] = if r.critical {
                "✓".into()
            } else {
                String::new()
            };
            texts(cells)
        })
        .collect();
    out.push_str(&table(
        &[
            "ID", "Name", "Duration", "Start", "Finish", "Slack", "Critical",
        ],
        &[0, 2, 3, 4, 5],
        &rows,
    ));
    out.push_str(&format!(
        "\n\n**Project duration:** {} days\n",
        fmt_days(view.duration)
    ));
    let chains = chain_lines(project, view);
    match chains.as_slice() {
        [] => {}
        [one] => out.push_str(&format!("\n**Critical chain:** {}\n", Md::text(one))),
        many => {
            out.push_str("\n**Critical chains:**\n\n");
            for line in many {
                out.push_str(&format!("- {}\n", Md::block_text(line)));
            }
        }
    }
    note(&mut out, &basis_note(view));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mindtask::model::id::{ConceptId, TaskId};
    use mindtask::model::task::TaskState;

    fn md(s: &str) -> String {
        Md::text(s).0
    }

    #[test]
    fn text_escapes_syntax_once_and_breaks_lines() {
        assert_eq!(md("a | b"), "a \\| b");
        assert_eq!(md("a \\| b"), "a \\\\\\| b");
        assert_eq!(md("one\ntwo\n\nthree "), "one<br>two<br>three");
        assert_eq!(md(""), "");
        assert_eq!(md("<b>&amp;</b>"), "\\<b\\>\\&amp;\\</b\\>");
        assert_eq!(
            md("*x* _y_ `z` [l](u) ~s~"),
            "\\*x\\* \\_y\\_ \\`z\\` \\[l\\](u) \\~s\\~"
        );
    }

    #[test]
    fn leading_block_markers_are_escaped_where_a_block_starts() {
        let md = |s: &str| Md::block_text(s).0;
        assert_eq!(super::Md::text("- x").0, "- x");
        assert_eq!(md("# h"), "\\# h");
        assert_eq!(md("- item"), "\\- item");
        assert_eq!(md("+ item"), "\\+ item");
        assert_eq!(md("> quote"), "\\> quote");
        assert_eq!(md("12. x"), "12\\. x");
        assert_eq!(md("3) x"), "3\\) x");
        assert_eq!(md("C# 2.0 - a"), "C# 2.0 - a");
    }

    #[test]
    fn links_escape_their_destination() {
        assert_eq!(Md::link("a.md").0, "[a.md](a.md)");
        assert_eq!(Md::link("a_(b).md").0, "[a\\_(b).md](a_\\(b\\).md)");
    }

    #[test]
    fn table_aligns_numeric_columns_right_and_does_not_escape_again() {
        let t = table(
            &["ID", "Name"],
            &[0],
            &[texts(vec!["1".into(), "x|y".into()])],
        );
        assert_eq!(t, "| ID | Name |\n|---:|---|\n| 1 | x\\|y |");
    }

    #[test]
    fn tree_list_nests_and_annotates() {
        let nodes = vec![ConceptNode {
            id: ConceptId(1),
            name: "Root".into(),
            description: Some("Top\nlevel".into()),
            refs: vec!["a.md".into()],
            children: vec![ConceptNode {
                id: ConceptId(2),
                name: "Child".into(),
                description: None,
                refs: vec![],
                children: vec![],
            }],
        }];
        let md = concept_tree(&nodes, DescMode::Full);
        assert_eq!(
            md,
            "# Concepts\n\n- Root {1} — Top<br>level · [a.md](a.md)\n  - Child {2}\n"
        );
        let short = concept_tree(&nodes, DescMode::Short);
        assert!(short.contains("— Top level ·"), "{short}");
        let none = concept_tree(&nodes, DescMode::None);
        assert!(!none.contains("—"), "{none}");
    }

    #[test]
    fn the_short_description_has_a_fixed_length() {
        let long = "word ".repeat(40);
        let d = description(Some(&long), DescMode::Short).unwrap();
        assert_eq!(d.0.chars().count(), LEDE_CHARS);
        assert!(d.0.ends_with('…'));
    }

    #[test]
    fn task_columns_appear_only_when_needed() {
        let row = TaskRow {
            id: TaskId(1),
            name: "n".into(),
            state: TaskState::Todo,
            description: Some("d".into()),
            duration: None,
            due: None,
            depends_on: vec![],
            blocked_by: vec![],
            concepts: vec![],
            refs: vec![],
        };
        let plain = TaskColumns::for_rows([&row].into_iter(), DescMode::None);
        assert_eq!(plain.headers().len(), 6);
        assert_eq!(plain.cells(&row, DescMode::None).len(), 6);
        let with_desc = TaskColumns::for_rows([&row].into_iter(), DescMode::Full);
        assert_eq!(with_desc.headers().last(), Some(&"Description"));
        let with_refs = TaskRow {
            refs: vec!["x.md".into()],
            ..row.clone()
        };
        let cols = TaskColumns::for_rows([&with_refs].into_iter(), DescMode::Short);
        assert_eq!(cols.headers().len(), 8);
        assert_eq!(cols.cells(&with_refs, DescMode::Short)[7].0, "[x.md](x.md)");
    }
}
