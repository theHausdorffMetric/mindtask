//! `diff OLD [NEW]`: what changed between two versions of a project file.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};

use mindtask::diff::{Changed, EntityDiff, Entry, FieldChange, ProjectDiff, describe, label};
use mindtask::model::project::Project;

use super::format::{OutputFormat, print_json};
use super::markdown::Md;

/// Read one side: a path, or `-` for stdin.
fn read_side(path: &Path) -> Result<Project> {
    let (text, name) = if path.as_os_str() == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .context("reading the project from stdin")?;
        (text, "stdin".to_string())
    } else {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        (text, path.display().to_string())
    };
    mindtask::store::json::parse(&text).with_context(|| format!("{name} is not a project file"))
}

pub fn run(old: &Path, new: &Path, format: OutputFormat) -> Result<()> {
    if old.as_os_str() == "-" && new.as_os_str() == "-" {
        anyhow::bail!("only one side of a diff can be read from stdin");
    }
    let diff = ProjectDiff::between(&read_side(old)?, &read_side(new)?);
    match format {
        OutputFormat::Json => print_json(&diff),
        OutputFormat::Md => {
            say_raw!("{}", markdown(&diff));
            Ok(())
        }
        OutputFormat::Text => {
            for line in lines(&diff) {
                say!("{line}");
            }
            Ok(())
        }
    }
}

/// `a, b; c` — a changed entity's field changes on one line.
fn changes(list: &[FieldChange]) -> String {
    list.iter().map(describe).collect::<Vec<_>>().join("; ")
}

fn section<I: std::fmt::Display + Copy>(
    out: &mut Vec<String>,
    title: &str,
    kind: &str,
    diff: &EntityDiff<I>,
) {
    if diff.is_empty() {
        return;
    }
    out.push(format!(
        "{title}: {} added, {} removed, {} changed",
        diff.added.len(),
        diff.removed.len(),
        diff.changed.len()
    ));
    for Entry { id, name } in &diff.added {
        out.push(format!("  + {}", label(kind, id, name)));
    }
    for Entry { id, name } in &diff.removed {
        out.push(format!("  - {}", label(kind, id, name)));
    }
    for Changed {
        id,
        name,
        changes: c,
    } in &diff.changed
    {
        out.push(format!("  ~ {}: {}", label(kind, id, name), changes(c)));
    }
}

/// The text diff, one entity per line.
fn lines(diff: &ProjectDiff) -> Vec<String> {
    if diff.is_empty() {
        return vec!["No differences.".to_string()];
    }
    let mut out = Vec::new();
    if !diff.settings.is_empty() {
        out.push("Settings:".to_string());
        for c in &diff.settings {
            out.push(format!("  ~ {}", describe(c)));
        }
    }
    section(&mut out, "Concepts", "concept", &diff.concepts);
    section(&mut out, "Tasks", "task", &diff.tasks);
    out
}

fn markdown(diff: &ProjectDiff) -> String {
    let mut out = String::from("# Changes\n\n");
    if diff.is_empty() {
        out.push_str("_No differences._\n");
        return out;
    }
    let mut first = true;
    let mut heading = |out: &mut String, title: &str| {
        if !first {
            out.push('\n');
        }
        first = false;
        out.push_str(&format!("## {title}\n\n"));
    };
    if !diff.settings.is_empty() {
        heading(&mut out, "Settings");
        for c in &diff.settings {
            out.push_str(&format!("- {}\n", Md::block_text(&describe(c))));
        }
    }
    let mut entities = |out: &mut String, title: &str, kind: &str, lines: Vec<(char, String)>| {
        if lines.is_empty() {
            return;
        }
        heading(out, title);
        for (mark, line) in lines {
            let verb = match mark {
                '+' => "Added",
                '-' => "Removed",
                _ => "Changed",
            };
            out.push_str(&format!("- **{verb}** {kind} {}\n", Md::text(&line)));
        }
    };
    entities(
        &mut out,
        "Concepts",
        "concept",
        entity_lines(&diff.concepts),
    );
    entities(&mut out, "Tasks", "task", entity_lines(&diff.tasks));
    out
}

/// `(mark, "id \"name\"[: changes]")` per entity, for the Markdown list.
fn entity_lines<I: std::fmt::Display + Copy>(diff: &EntityDiff<I>) -> Vec<(char, String)> {
    let named = |id: &I, name: &str| format!("{id} {name:?}");
    diff.added
        .iter()
        .map(|e| ('+', named(&e.id, &e.name)))
        .chain(diff.removed.iter().map(|e| ('-', named(&e.id, &e.name))))
        .chain(diff.changed.iter().map(|c| {
            (
                '~',
                format!("{}: {}", named(&c.id, &c.name), changes(&c.changes)),
            )
        }))
        .collect()
}
