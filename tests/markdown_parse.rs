//! The Markdown output, read back by a CommonMark parser with GFM tables
//! (0.16.0 exit test): names and descriptions full of Markdown syntax come
//! out of the parser exactly as they went in, every table row keeps its
//! columns, and the only HTML in the page is the `<br>` the renderer writes.

mod common;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use common::*;

/// Names that are each some piece of Markdown or HTML syntax.
const HOSTILE: &[&str] = &[
    "a | b",
    "a \\| b",
    "back\\slash\\",
    "<b>bold</b> &amp; &copy;",
    "*em* _u_ **strong** ~~del~~",
    "`code` ``two``",
    "[link](http://x.example) ![img](x.png)",
    "# not a heading",
    "- not an item",
    "+ not an item",
    "* not an item",
    "1. not ordered",
    "2) not ordered",
    "> not a quote",
    "---",
    "***",
    "snake_case_name x_ _y",
    "html <!-- comment --> <br>",
    "<https://autolink.example>",
    "trailing hash #",
    "a  b",
    "{#id .class}",
    "C# 2.0 - a + b",
    "100% & 5 < 6 > 4",
    "日本語 — émoji 🚀",
];

/// The project: one concept and one task per hostile name, the task linked
/// to the concept, with the next name as its description over two lines and
/// a ref with awkward characters.
fn project() -> String {
    let concepts: Vec<_> = HOSTILE
        .iter()
        .enumerate()
        .map(|(i, n)| serde_json::json!({ "id": i + 1, "name": n, "description": n }))
        .collect();
    let tasks: Vec<_> = HOSTILE
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let next = HOSTILE[(i + 1) % HOSTILE.len()];
            serde_json::json!({
                "id": i + 1,
                "name": n,
                "duration": 1,
                "concepts": [i + 1],
                "description": format!("{n}\n{next}"),
                "refs": ["notes/a_(b)|c.md#x"],
            })
        })
        .collect();
    serde_json::json!({ "version": 2, "concepts": concepts, "tasks": tasks }).to_string()
}

/// What a parsed document contains, reduced to what the test checks.
#[derive(Default, Debug)]
struct Parsed {
    /// Each table: header cells, then the rows, each cell as plain text
    /// (`<br>` as `\n`).
    tables: Vec<Vec<Vec<String>>>,
    /// Each list item's own text, nested items excluded.
    items: Vec<String>,
    /// Heading texts.
    headings: Vec<String>,
    /// Markup inside a table cell or list item other than links and `<br>`,
    /// and HTML or a rule anywhere.
    stray: Vec<String>,
    /// Link destinations.
    links: Vec<String>,
}

fn parse(md: &str) -> Parsed {
    let mut p = Parsed::default();
    let mut cell: Option<String> = None;
    let mut row: Vec<String> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut heading: Option<String> = None;
    for event in Parser::new_ext(md, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        let text_target = if let Some(c) = cell.as_mut() {
            Some(c)
        } else if let Some(h) = heading.as_mut() {
            Some(h)
        } else {
            items.last_mut()
        };
        match event {
            Event::Start(Tag::Table(_)) => p.tables.push(Vec::new()),
            Event::Start(Tag::TableHead | Tag::TableRow) => row.clear(),
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                p.tables.last_mut().unwrap().push(std::mem::take(&mut row));
            }
            Event::Start(Tag::TableCell) => cell = Some(String::new()),
            Event::End(TagEnd::TableCell) => row.push(cell.take().unwrap()),
            Event::Start(Tag::Item) => items.push(String::new()),
            Event::End(TagEnd::Item) => p.items.push(items.pop().unwrap()),
            Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
            Event::End(TagEnd::Heading(_)) => p.headings.push(heading.take().unwrap()),
            Event::Start(Tag::Link { dest_url, .. }) => p.links.push(dest_url.to_string()),
            Event::Text(t) => {
                if let Some(target) = text_target {
                    target.push_str(&t);
                }
            }
            Event::InlineHtml(h) if &*h == "<br>" => {
                if let Some(target) = text_target {
                    target.push('\n');
                }
            }
            Event::Html(h) | Event::InlineHtml(h) => p.stray.push(format!("html {h:?}")),
            Event::Code(c) if cell.is_some() || !items.is_empty() => {
                p.stray.push(format!("code {c:?}"));
            }
            Event::Start(
                tag @ (Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Image { .. }
                | Tag::BlockQuote(_)
                | Tag::CodeBlock(_)),
            ) if cell.is_some() || !items.is_empty() => {
                p.stray.push(format!("{tag:?}"));
            }
            Event::Rule => p.stray.push("rule".into()),
            _ => {}
        }
    }
    p
}

/// A description as the page shows it: lines trimmed, empty ones dropped.
fn shown(desc: &str) -> String {
    desc.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn task_tables_carry_every_name_and_description_as_written() {
    let dir = project_with(&project());
    for args in [
        &["task", "ls", "--format", "md", "-d"][..],
        &["report", "--format", "md", "-d", "--state", "all"][..],
    ] {
        let md = ok(dir.path(), args);
        let doc = parse(&md);
        assert!(doc.stray.is_empty(), "{args:?}: {:?}\n{md}", doc.stray);
        let rows: Vec<&Vec<String>> = doc.tables.iter().flat_map(|t| t.iter().skip(1)).collect();
        assert_eq!(rows.len(), HOSTILE.len(), "{args:?}\n{md}");
        for table in &doc.tables {
            let width = table[0].len();
            assert_eq!(width, 8, "{args:?}: {:?}", table[0]);
            assert!(
                table.iter().all(|r| r.len() == width),
                "{args:?}: {table:?}"
            );
        }
        for (i, name) in HOSTILE.iter().enumerate() {
            let row = rows
                .iter()
                .find(|r| r[0] == (i + 1).to_string())
                .unwrap_or_else(|| panic!("{args:?}: no row {}\n{md}", i + 1));
            assert_eq!(row[1], *name, "{args:?}");
            let next = HOSTILE[(i + 1) % HOSTILE.len()];
            assert_eq!(row[6], shown(&format!("{name}\n{next}")), "{args:?}");
            assert_eq!(row[7], "notes/a_(b)|c.md#x", "{args:?}");
        }
        assert!(
            doc.links.iter().all(|l| l == "notes/a_(b)|c.md#x"),
            "{:?}",
            doc.links
        );
    }
}

#[test]
fn the_concept_tree_and_group_titles_carry_every_name_as_written() {
    let dir = project_with(&project());
    let md = ok(dir.path(), &["concept", "tree", "--format", "md", "-d"]);
    let doc = parse(&md);
    assert!(doc.stray.is_empty(), "{:?}\n{md}", doc.stray);
    assert_eq!(doc.headings, ["Concepts"], "{md}");
    assert_eq!(doc.items.len(), HOSTILE.len(), "{md}");
    for (i, name) in HOSTILE.iter().enumerate() {
        assert_eq!(
            doc.items[i],
            format!("{name} {{{}}} — {name}", i + 1),
            "{md}"
        );
    }

    let report = ok(dir.path(), &["report", "--format", "md"]);
    let doc = parse(&report);
    let groups: Vec<&String> = doc.headings.iter().skip(3).collect();
    for (i, name) in HOSTILE.iter().enumerate() {
        assert_eq!(*groups[i], format!("{name} {{{}}}", i + 1), "{report}");
    }
}

#[test]
fn the_schedule_carries_every_name_as_written() {
    let dir = project_with(&project());
    let md = ok(dir.path(), &["schedule", "--format", "md"]);
    let doc = parse(&md);
    assert!(doc.stray.is_empty(), "{:?}\n{md}", doc.stray);
    let table = &doc.tables[0];
    assert!(table.iter().all(|r| r.len() == 7), "{table:?}");
    for (i, name) in HOSTILE.iter().enumerate() {
        assert_eq!(table[i + 1][1], *name);
    }
    // Every task is its own one-day chain; each list item names one.
    let chains: Vec<&String> = doc.items.iter().collect();
    assert_eq!(chains.len(), HOSTILE.len().min(20) + 1, "{md}");
    for (i, name) in HOSTILE.iter().take(20).enumerate() {
        assert_eq!(*chains[i], format!("{name} {{{}}}", i + 1), "{md}");
    }
}
