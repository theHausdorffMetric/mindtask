//! Shared terminal-output helpers: width resolution and text wrapping.
//!
//! Two widths, kept apart:
//!
//! - **Text width** — what descriptions wrap to: `--width`, else the
//!   project's `wrap_width`, else the terminal's width, else 80.
//! - **Table budget** — what a table is fitted to by shortening its name
//!   column: `--width`, else the terminal's width. Output that is not a
//!   terminal (a pipe, a file) has no budget, so no name is ever cut there;
//!   the stored `wrap_width` never cuts one either.
//!
//! Every column count is a display width (`unicode-width`): a CJK character
//! takes two columns, a combining mark none.

use std::io::IsTerminal;
use std::sync::OnceLock;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use mindtask::model::project::Project;

/// Default wrap width when no config is set and the terminal size is unknown
/// (e.g. output is piped).
pub const DEFAULT_WRAP_WIDTH: usize = 80;

/// Minimum columns a wrap/format target is clamped to, so a tiny configured
/// width never collapses output to nothing.
pub const MIN_WRAP_WIDTH: usize = 8;

/// The global `--width`, set once before any command renders.
static WIDTH: OnceLock<usize> = OnceLock::new();

/// Record `--width` for this run. Later calls are ignored.
pub fn set_width(width: Option<usize>) {
    if let Some(w) = width {
        let _ = WIDTH.set(w.max(MIN_WRAP_WIDTH));
    }
}

/// The width of the terminal stdout writes to; `None` when stdout is not a
/// terminal, whatever stderr or stdin are.
fn stdout_terminal_width() -> Option<usize> {
    let stdout = std::io::stdout();
    if !stdout.is_terminal() {
        return None;
    }
    terminal_size::terminal_size_of(stdout).map(|(terminal_size::Width(w), _)| w as usize)
}

/// The text width descriptions wrap to: `--width`, the project's
/// `wrap_width` (clamped to [`MIN_WRAP_WIDTH`]), the terminal, or
/// [`DEFAULT_WRAP_WIDTH`].
pub fn resolve_wrap_width(project: &Project) -> usize {
    if let Some(&w) = WIDTH.get() {
        return w;
    }
    if let Some(w) = project.wrap_width {
        return (w as usize).max(MIN_WRAP_WIDTH);
    }
    stdout_terminal_width().unwrap_or(DEFAULT_WRAP_WIDTH)
}

/// The budget tables are fitted to: `--width`, or the terminal's width;
/// unlimited (`usize::MAX`) when stdout is not a terminal.
pub fn table_budget() -> usize {
    WIDTH
        .get()
        .copied()
        .or_else(stdout_terminal_width)
        .unwrap_or(usize::MAX)
}

/// Display width of one character (control characters count as zero).
fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// Display width of `s` in terminal columns.
pub fn col_width(s: &str) -> usize {
    s.width()
}

/// Split one line into pieces of at most `width` columns (a character wider
/// than `width` gets a piece of its own).
fn split_columns(line: &str, width: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut piece = String::new();
    let mut used = 0;
    for c in line.chars() {
        let w = char_width(c);
        if used + w > width && !piece.is_empty() {
            pieces.push(std::mem::take(&mut piece));
            used = 0;
        }
        piece.push(c);
        used += w;
    }
    pieces.push(piece);
    pieces
}

/// Hard-wrap `text` to `width` columns, breaking at the column limit even
/// mid-word. Existing newlines are preserved as forced breaks. Splits only
/// between characters, so multibyte text stays valid.
#[cfg(test)]
pub fn hard_wrap(text: &str, width: usize) -> String {
    let width = width.max(1);
    text.split('\n')
        .flat_map(|src| split_columns(src, width))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Wrap `text` to `width` columns, breaking at whitespace so words stay whole.
///
/// A single token too long to ever fit (a URL, a long path) is hard-split by
/// [`hard_wrap`] rather than overflowing, so no line ever exceeds `width`.
/// Existing newlines are preserved as forced breaks, and because runs of
/// whitespace are consumed as separators no line carries trailing space.
pub fn wrap_words(text: &str, width: usize) -> String {
    let width = width.max(1);
    let mut out: Vec<String> = Vec::new();

    for src in text.split('\n') {
        // Pre-split over-long tokens so every token below is known to fit.
        let mut tokens: Vec<String> = Vec::new();
        for word in src.split_whitespace() {
            if col_width(word) > width {
                tokens.extend(split_columns(word, width));
            } else {
                tokens.push(word.to_string());
            }
        }
        if tokens.is_empty() {
            out.push(String::new());
            continue;
        }

        let mut line = String::new();
        let mut line_len = 0usize;
        for token in tokens {
            let tlen = col_width(&token);
            if line_len == 0 {
                line.push_str(&token);
                line_len = tlen;
            } else if line_len + 1 + tlen <= width {
                line.push(' ');
                line.push_str(&token);
                line_len += 1 + tlen;
            } else {
                out.push(std::mem::take(&mut line));
                line.push_str(&token);
                line_len = tlen;
            }
        }
        out.push(line);
    }
    out.join("\n")
}

/// Columns a description block is indented by when printed beneath a table row.
pub const DESC_INDENT: usize = 5;

/// Columns left for text after `indent` is consumed, floored at
/// [`MIN_WRAP_WIDTH`] so a deep indent never collapses output to nothing.
pub fn avail_width(width: usize, indent: usize) -> usize {
    width.saturating_sub(indent).max(MIN_WRAP_WIDTH)
}

/// Hard-wrap `text` into a block indented by `indent` columns, sized so the
/// indent plus the text still fits `width`. Every line carries the indent, so
/// the block reads as subordinate to whatever printed above it.
pub fn wrap_block(text: &str, indent: usize, width: usize) -> String {
    let pad = " ".repeat(indent);
    wrap_words(text, avail_width(width, indent))
        .lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{pad}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// How much of an entity's description a listing shows.
///
/// Descriptions in real projects run to paragraphs, so a listing needs two
/// densities: a one-line lede you can scan across a hundred rows, and the full
/// text when you are actually reading one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum DescMode {
    /// The flag was absent — print no descriptions at all.
    #[default]
    #[value(skip)]
    None,
    /// A single line, truncated with `…`
    Short,
    /// The complete description, wrapped
    Full,
}

/// Render `desc` as bracketed text fitted to `avail` columns, unindented.
///
/// This is the shared core of description rendering. Callers whose indent is
/// consumed by something already on the line — the concept tree, where
/// termtree draws the branch prefix — use this directly; callers that must pad
/// each line themselves use [`desc_block`].
pub fn desc_text(desc: &str, mode: DescMode, avail: usize) -> Option<String> {
    match mode {
        DescMode::None => None,
        // Truncate the text, not the rendered result, so the brackets stay
        // balanced and the `…` sits inside them.
        DescMode::Short => Some(format!(
            "[{}]",
            truncate(desc, avail.saturating_sub(2).max(1))
        )),
        DescMode::Full => Some(wrap_words(&format!("[{desc}]"), avail)),
    }
}

/// [`desc_text`], indented by `indent` columns on every line, to sit beneath a
/// table row. Returns `None` when nothing should print.
pub fn desc_block(desc: &str, mode: DescMode, indent: usize, width: usize) -> Option<String> {
    let pad = " ".repeat(indent);
    desc_text(desc, mode, avail_width(width, indent)).map(|text| {
        text.lines()
            .map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!("{pad}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// Truncate `s` to at most `max` display columns, appending `…` when
/// shortened. `max == 0` yields an empty string.
pub fn truncate(s: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if col_width(s) <= max {
        return s.to_string();
    }
    // Room for the text before the one-column `…`.
    let room = max - 1;
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = char_width(c);
        if used + w > room {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

/// Columns between adjacent table columns.
const GUTTER: usize = 2;

/// Natural width per column (the widest of the header and any cell), with the
/// `flex` column shrunk toward [`MIN_WRAP_WIDTH`] when the table would exceed
/// `budget`. Over-long cells in the shrunk column are truncated on render.
fn column_widths<'a, I>(headers: &[&str], rows: I, flex: Option<usize>, budget: usize) -> Vec<usize>
where
    I: IntoIterator<Item = &'a Vec<String>>,
{
    let ncols = headers.len();
    let mut widths: Vec<usize> = headers.iter().map(|h| col_width(h)).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(ncols) {
            widths[i] = widths[i].max(col_width(cell));
        }
    }

    if let Some(f) = flex.filter(|&f| f < ncols) {
        let sep = GUTTER * ncols.saturating_sub(1);
        let total: usize = widths.iter().sum::<usize>() + sep;
        if total > budget {
            let shrunk = widths[f].saturating_sub(total - budget);
            widths[f] = shrunk.max(MIN_WRAP_WIDTH).min(widths[f]);
        }
    }
    widths
}

/// Render a left-aligned text table. Each column is sized to its widest cell or
/// header. If the total width exceeds `budget`, the `flex` column (when given)
/// is shrunk toward [`MIN_WRAP_WIDTH`] and its over-long cells truncated with
/// `…`. Columns are separated by two spaces and the last column is not padded,
/// so no line carries trailing whitespace. Returns the table without a trailing
/// newline; callers `say!` it.
pub fn render_table(
    headers: &[&str],
    rows: &[Vec<String>],
    flex: Option<usize>,
    budget: usize,
) -> String {
    render_table_with_blocks(headers, rows, &[], flex, budget)
}

/// [`render_table`], with an optional pre-rendered text block printed beneath
/// each row (`blocks[i]` belongs to `rows[i]`; a shorter slice simply annotates
/// fewer rows). Blocks arrive already indented and wrapped — see [`desc_block`]
/// — so column alignment is unaffected: every row stays exactly one line.
pub fn render_table_with_blocks(
    headers: &[&str],
    rows: &[Vec<String>],
    blocks: &[Option<String>],
    flex: Option<usize>,
    budget: usize,
) -> String {
    let widths = column_widths(headers, rows, flex, budget);
    let gutter = " ".repeat(GUTTER);
    let mut lines: Vec<String> = Vec::with_capacity(rows.len() + 1);
    lines.push(header_row(headers, &widths, &gutter));
    push_rows(&mut lines, rows, blocks, &widths, &gutter);
    lines.join("\n")
}

/// One titled run of rows inside a grouped table — see [`render_table_grouped`].
pub struct TableGroup {
    /// Printed on its own line above the group's rows.
    pub title: String,
    pub rows: Vec<Vec<String>>,
    /// `blocks[i]` sits beneath `rows[i]`, as in [`render_table_with_blocks`].
    pub blocks: Vec<Option<String>>,
}

/// Prefix of a group-title line inside a table, so it reads as a divider
/// rather than as a row.
pub const GROUP_MARK: &str = "── ";

/// [`render_table_with_blocks`], with the rows split into titled groups. One
/// header row and one set of column widths span every group, so the columns
/// keep aligning across the whole table; each group's title is printed on its
/// own line, prefixed with [`GROUP_MARK`] and truncated to `budget`.
pub fn render_table_grouped(
    headers: &[&str],
    groups: &[TableGroup],
    flex: Option<usize>,
    budget: usize,
) -> String {
    let widths = column_widths(headers, groups.iter().flat_map(|g| &g.rows), flex, budget);
    let gutter = " ".repeat(GUTTER);
    let nrows: usize = groups.iter().map(|g| g.rows.len()).sum();
    let mut lines: Vec<String> = Vec::with_capacity(nrows + groups.len() + 1);
    lines.push(header_row(headers, &widths, &gutter));
    for group in groups {
        lines.push(truncate(&format!("{GROUP_MARK}{}", group.title), budget));
        push_rows(&mut lines, &group.rows, &group.blocks, &widths, &gutter);
    }
    lines.join("\n")
}

fn header_row(headers: &[&str], widths: &[usize], gutter: &str) -> String {
    let cells: Vec<String> = headers.iter().map(|h| h.to_string()).collect();
    render_row(&cells, widths, gutter)
}

/// Append each row, followed by its block when one is given.
fn push_rows(
    lines: &mut Vec<String>,
    rows: &[Vec<String>],
    blocks: &[Option<String>],
    widths: &[usize],
    gutter: &str,
) {
    for (i, row) in rows.iter().enumerate() {
        lines.push(render_row(row, widths, gutter));
        if let Some(Some(block)) = blocks.get(i) {
            lines.push(block.clone());
        }
    }
}

/// Render one row: each cell truncated to its column width, left-padded except
/// the last column. Trailing whitespace is trimmed (e.g. an empty last cell).
fn render_row(cells: &[String], widths: &[usize], gutter: &str) -> String {
    let last = widths.len().saturating_sub(1);
    let parts: Vec<String> = widths
        .iter()
        .enumerate()
        .map(|(i, &w)| {
            let cell = truncate(cells.get(i).map_or("", String::as_str), w);
            if i == last {
                cell
            } else {
                // Pad by display width: `{:<w$}` counts characters.
                let pad = w.saturating_sub(col_width(&cell));
                format!("{cell}{}", " ".repeat(pad))
            }
        })
        .collect();
    parts.join(gutter).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_wrap_short_text_unchanged() {
        assert_eq!(hard_wrap("hello", 80), "hello");
    }

    #[test]
    fn hard_wrap_breaks_at_column_limit_mid_word() {
        // No whitespace to break on: must split exactly at the width.
        assert_eq!(hard_wrap("abcdefghij", 4), "abcd\nefgh\nij");
    }

    #[test]
    fn hard_wrap_preserves_existing_newlines() {
        assert_eq!(hard_wrap("ab\ncd", 80), "ab\ncd");
    }

    #[test]
    fn hard_wrap_preserves_blank_lines() {
        assert_eq!(hard_wrap("a\n\nb", 80), "a\n\nb");
    }

    #[test]
    fn hard_wrap_wraps_each_source_line_independently() {
        assert_eq!(hard_wrap("abcd\nefgh", 2), "ab\ncd\nef\ngh");
    }

    #[test]
    fn hard_wrap_is_char_boundary_safe() {
        // Each `é` is multibyte; wrapping at 2 chars must not split a scalar.
        let wrapped = hard_wrap("ééé", 2);
        assert_eq!(wrapped, "éé\né");
        // Round-trips as valid UTF-8 with the expected char counts per line.
        let counts: Vec<usize> = wrapped.lines().map(|l| l.chars().count()).collect();
        assert_eq!(counts, vec![2, 1]);
    }

    #[test]
    fn resolve_wrap_width_prefers_config() {
        let mut p = Project::new();
        p.wrap_width = Some(33);
        assert_eq!(resolve_wrap_width(&p), 33);
    }

    #[test]
    fn resolve_wrap_width_clamps_config_to_minimum() {
        let mut p = Project::new();
        p.wrap_width = Some(1);
        assert_eq!(resolve_wrap_width(&p), MIN_WRAP_WIDTH);
    }

    #[test]
    fn truncate_keeps_short_and_exact() {
        assert_eq!(truncate("abc", 5), "abc");
        assert_eq!(truncate("abcde", 5), "abcde");
    }

    #[test]
    fn truncate_adds_ellipsis_and_is_char_safe() {
        assert_eq!(truncate("abcdef", 4), "abc…"); // 3 chars + …
        assert_eq!(truncate("abc", 1), "…");
        assert_eq!(truncate("abc", 0), "");
        // `…` counts as one char; result never exceeds `max`.
        assert_eq!(truncate("ééééé", 3).chars().count(), 3);
    }

    #[test]
    fn render_table_sizes_columns_to_content() {
        let rows = vec![
            vec!["1".to_string(), "short".to_string()],
            vec!["20".to_string(), "longer name".to_string()],
        ];
        let out = render_table(&["ID", "NAME"], &rows, Some(1), 200);
        let lines: Vec<&str> = out.lines().collect();
        // ID width = max("ID"=2, "1", "20") = 2; two-space gutter.
        assert_eq!(lines[0], "ID  NAME");
        assert_eq!(lines[1], "1   short");
        assert_eq!(lines[2], "20  longer name");
    }

    #[test]
    fn render_table_shrinks_flex_column_to_budget() {
        let rows = vec![vec!["1".to_string(), "abcdefghijklmnop".to_string()]];
        // Natural total (2 + 16 + 2 = 20) exceeds budget; NAME shrinks, floored
        // at MIN_WRAP_WIDTH (8), and its cell is truncated to fit.
        let out = render_table(&["ID", "NAME"], &rows, Some(1), 10);
        let name = out.lines().nth(1).unwrap();
        assert!(name.ends_with("abcdefg…"), "got: {name}");
    }

    #[test]
    fn render_table_no_trailing_whitespace_on_empty_last_cell() {
        let rows = vec![vec!["x".to_string(), String::new()]];
        let out = render_table(&["A", "B"], &rows, None, 200);
        let row = out.lines().nth(1).unwrap();
        assert_eq!(row, "x"); // padding + empty last cell trimmed away
    }

    #[test]
    fn wrap_words_breaks_on_whitespace() {
        assert_eq!(wrap_words("alpha beta gamma", 11), "alpha beta\ngamma");
    }

    #[test]
    fn wrap_words_never_leaves_trailing_space() {
        let wrapped = wrap_words("aaa bbb ccc ddd", 7);
        assert!(
            wrapped.lines().all(|l| l == l.trim_end()),
            "got: {wrapped:?}"
        );
    }

    #[test]
    fn wrap_words_hard_splits_a_token_too_long_to_fit() {
        // No break opportunity inside the token: split it rather than overflow.
        assert_eq!(wrap_words("ab abcdefghij", 4), "ab\nabcd\nefgh\nij");
    }

    #[test]
    fn wrap_words_preserves_blank_lines() {
        assert_eq!(wrap_words("a\n\nb", 80), "a\n\nb");
    }

    #[test]
    fn wrap_words_never_exceeds_width() {
        let text = "short 10.0.7.200/24 (ip neigh FAILED, no reply) supercalifragilistic";
        for w in 4..40 {
            assert!(
                wrap_words(text, w).lines().all(|l| l.chars().count() <= w),
                "width {w} overflowed"
            );
        }
    }

    #[test]
    fn desc_text_none_renders_nothing() {
        assert_eq!(desc_text("anything", DescMode::None, 40), None);
    }

    #[test]
    fn desc_short_is_one_line_with_balanced_brackets() {
        let out = desc_text(
            "a description far longer than the budget",
            DescMode::Short,
            20,
        )
        .unwrap();
        assert_eq!(out.lines().count(), 1);
        assert!(out.starts_with('[') && out.ends_with(']'), "got: {out}");
        assert!(out.chars().count() <= 20, "got: {out}");
    }

    #[test]
    fn desc_full_wraps_and_keeps_the_whole_text() {
        let out = desc_text("alpha beta gamma delta", DescMode::Full, 12).unwrap();
        assert!(out.lines().count() > 1, "expected a wrapped block: {out}");
        assert!(out.replace('\n', " ").contains("delta"));
    }

    #[test]
    fn desc_block_indents_every_line_and_fits_the_width() {
        let out = desc_block("alpha beta gamma delta epsilon", DescMode::Full, 5, 24).unwrap();
        assert!(out.lines().all(|l| l.starts_with("     ")), "got: {out}");
        assert!(out.lines().all(|l| l.chars().count() <= 24), "got: {out}");
    }

    #[test]
    fn desc_mode_parses_known_values_and_rejects_others() {
        use clap::ValueEnum;
        assert_eq!(DescMode::from_str("short", false), Ok(DescMode::Short));
        assert_eq!(DescMode::from_str("full", false), Ok(DescMode::Full));
        assert!(DescMode::from_str("nope", false).is_err());
        assert!(DescMode::from_str("none", false).is_err());
    }

    #[test]
    fn table_blocks_print_beneath_their_row() {
        let rows = vec![
            vec!["1".to_string(), "first".to_string()],
            vec!["2".to_string(), "second".to_string()],
        ];
        let blocks = vec![None, Some("     [note]".to_string())];
        let out = render_table_with_blocks(&["ID", "NAME"], &rows, &blocks, Some(1), 200);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1], "1   first");
        assert_eq!(lines[2], "2   second");
        assert_eq!(lines[3], "     [note]");
    }

    #[test]
    fn table_blocks_do_not_disturb_column_widths() {
        let rows = vec![vec!["1".to_string(), "x".to_string()]];
        let with = render_table_with_blocks(
            &["ID", "NAME"],
            &rows,
            &[Some("     block".to_string())],
            Some(1),
            200,
        );
        let without = render_table(&["ID", "NAME"], &rows, Some(1), 200);
        assert_eq!(with.lines().next(), without.lines().next());
        assert_eq!(with.lines().nth(1), without.lines().nth(1));
    }

    #[test]
    fn table_tolerates_a_blocks_slice_shorter_than_the_rows() {
        let rows = vec![
            vec!["1".to_string(), "a".to_string()],
            vec!["2".to_string(), "b".to_string()],
        ];
        let out = render_table_with_blocks(&["ID", "NAME"], &rows, &[], Some(1), 200);
        assert_eq!(out.lines().count(), 3);
    }

    #[test]
    fn grouped_table_shares_one_header_and_column_widths() {
        let groups = vec![
            TableGroup {
                title: "A".into(),
                rows: vec![vec!["1".into(), "x".into()]],
                blocks: vec![],
            },
            TableGroup {
                title: "B".into(),
                rows: vec![vec!["20".into(), "longer".into()]],
                blocks: vec![None],
            },
        ];
        let out = render_table_grouped(&["ID", "NAME"], &groups, Some(1), 200);
        let lines: Vec<&str> = out.lines().collect();
        // The ID column is sized by the widest cell in *any* group.
        assert_eq!(lines, ["ID  NAME", "── A", "1   x", "── B", "20  longer"]);
    }

    #[test]
    fn grouped_table_truncates_titles_to_budget_and_keeps_blocks() {
        let groups = vec![TableGroup {
            title: "a very long group title".into(),
            rows: vec![vec!["1".into(), "x".into()]],
            blocks: vec![Some("     [note]".into())],
        }];
        let out = render_table_grouped(&["ID", "NAME"], &groups, Some(1), 12);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1].chars().count(), 12, "got: {}", lines[1]);
        assert!(
            lines[1].starts_with(GROUP_MARK) && lines[1].ends_with('…'),
            "got: {}",
            lines[1]
        );
        assert_eq!(lines[3], "     [note]");
    }

    #[test]
    fn wide_characters_count_two_columns() {
        assert_eq!(col_width("日本語"), 6);
        // 2 + 2 + the one-column ellipsis.
        assert_eq!(truncate("日本語", 5), "日本…");
        // No room for half a character: the cut leaves a column free.
        assert_eq!(truncate("日本語", 4), "日…");
        assert_eq!(truncate("日本語", 6), "日本語");
        assert_eq!(hard_wrap("日本語", 4), "日本\n語");
        assert!(
            wrap_words("日本語 のタスク 名前", 8)
                .lines()
                .all(|l| col_width(l) <= 8)
        );
    }

    #[test]
    fn padding_aligns_wide_cells() {
        let rows = vec![
            vec!["日本".to_string(), "x".to_string()],
            vec!["ab".to_string(), "y".to_string()],
        ];
        let out = render_table(&["N", "V"], &rows, None, usize::MAX);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines, ["N     V", "日本  x", "ab    y"]);
    }

    #[test]
    fn an_unlimited_budget_never_truncates() {
        let long = "n".repeat(500);
        let rows = vec![vec!["1".to_string(), long.clone()]];
        let out = render_table(&["ID", "NAME"], &rows, Some(1), usize::MAX);
        assert!(out.contains(&long));
    }
}
