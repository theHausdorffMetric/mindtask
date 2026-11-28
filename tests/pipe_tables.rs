//! Tables a pipe can read (0.17.0, F19): off a terminal no name is cut,
//! `--width` fits a table on purpose, the stored wrap width only wraps
//! descriptions, and columns align by display width.

mod common;

use common::*;
use unicode_width::UnicodeWidthStr;

const LONG: &str = "A task name long enough to be cut by any eighty-column table, \
                    and then some more words";

fn board() -> tempfile::TempDir {
    let dir = empty_project();
    let d = dir.path();
    ok(d, &["concept", "add", "Area"]);
    ok(
        d,
        &[
            "task",
            "add",
            LONG,
            "--concept",
            "1",
            "--description",
            "one two three four five six seven eight nine ten eleven twelve",
        ],
    );
    ok(d, &["task", "add", "日本語のタスク名", "--concept", "1"]);
    ok(d, &["task", "add", "short", "--concept", "1"]);
    dir
}

#[test]
fn no_listing_cuts_a_name_off_a_terminal() {
    let dir = board();
    for args in [
        &["task", "ls"][..],
        &["report"],
        &["next"],
        &["search", "task"],
        &["concept", "report", "1"],
    ] {
        let out = ok(dir.path(), args);
        assert!(out.contains(LONG), "{args:?} cut the name:\n{out}");
        assert!(!out.contains('…'), "{args:?} truncated:\n{out}");
    }
}

#[test]
fn the_width_flag_fits_tables_and_descriptions() {
    let dir = board();
    let out = ok(dir.path(), &["--width", "60", "task", "ls", "-d"]);
    for line in out.lines() {
        assert!(line.width() <= 60, "{} columns: {line}", line.width());
    }
    assert!(out.contains('…'), "{out}");
}

#[test]
fn the_stored_wrap_width_wraps_descriptions_and_cuts_no_name() {
    let dir = board();
    ok(dir.path(), &["config", "wrap-width", "30"]);
    let out = ok(dir.path(), &["task", "ls", "-d"]);
    assert!(out.contains(LONG), "{out}");
    let desc: Vec<&str> = out.lines().filter(|l| l.starts_with("     ")).collect();
    assert!(desc.len() > 1, "description not wrapped:\n{out}");
    assert!(desc.iter().all(|l| l.width() <= 30), "{desc:?}");
}

#[test]
fn columns_align_by_display_width() {
    let dir = board();
    let out = ok(dir.path(), &["task", "ls"]);
    // The STATE column starts at the same display column on every row.
    let starts: Vec<usize> = out
        .lines()
        .skip(1)
        .map(|l| {
            let byte = l.find("todo").unwrap();
            l[..byte].width()
        })
        .collect();
    assert!(starts.windows(2).all(|w| w[0] == w[1]), "{starts:?}\n{out}");
}
