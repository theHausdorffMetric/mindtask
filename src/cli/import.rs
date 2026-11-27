//! `mindtask import` — merge a typed concept-graph JSONL stream into the
//! concept tree (see [`mindtask::import`] for the projection semantics).

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{Context, Result};

use mindtask::import::{GraphInput, ImportReport, Projection, apply, parse_jsonl, project_tree};
use mindtask::model::id::ConceptId;
use mindtask::model::project::Project;

/// Read and parse the JSONL input, from a file or `-` for stdin.
///
/// Called before the project is loaded: a producer piped into `import -` can
/// run for a long time, and every other write landing on the project file in
/// the meantime would be overwritten by this command's save.
pub fn read_input(input: &Path) -> Result<GraphInput> {
    if input.as_os_str() == "-" {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .context("reading stdin")?;
        Ok(parse_jsonl(buf.as_bytes())?)
    } else {
        let f = File::open(input).with_context(|| format!("opening {}", input.display()))?;
        Ok(parse_jsonl(BufReader::new(f))?)
    }
}

/// Project and merge an already-read graph. A dry run rehearses on a copy and
/// leaves `proj` untouched.
pub fn run(
    proj: &mut Project,
    graph: &GraphInput,
    under: ConceptId,
    min_docs: usize,
    reparent: bool,
    dry_run: bool,
) -> Result<()> {
    let projection = project_tree(graph, min_docs);
    if graph.skipped_lines() > 0 {
        say!(
            "skipped {} line(s) of a type import does not read",
            graph.skipped_lines()
        );
    }
    print_projection(&projection);

    if projection.concepts.is_empty() {
        say!("nothing to import (no is-a-connected concepts above --min-docs).");
        return Ok(());
    }

    // Dry run: rehearse against a copy so the report is the real one.
    if dry_run {
        let mut copy = proj.clone();
        let report = apply(&mut copy, under, &projection, reparent)?;
        print_report(&report);
        say!("\ndry-run: nothing was saved.");
        return Ok(());
    }

    let report = apply(proj, under, &projection, reparent)?;
    print_report(&report);
    Ok(())
}

fn print_projection(p: &Projection) {
    let umbrellas = p.concepts.iter().filter(|c| c.umbrella).count();
    say!(
        "projection: {} concepts ({} category umbrellas); {} multi-parent edges dropped, {} cycle edges dropped",
        p.concepts.len(),
        umbrellas,
        p.multi_parent_dropped.len(),
        p.cycle_dropped.len()
    );
    for (child, parent) in &p.multi_parent_dropped {
        say!("  multi-parent: kept best parent of {child:?}, dropped is-a -> {parent:?}");
    }
    for (child, parent) in &p.cycle_dropped {
        say!("  cycle: dropped {child:?} is-a -> {parent:?} ({child:?} becomes a root)");
    }
}

fn print_report(r: &ImportReport) {
    say!(
        "import: {} added, {} kept (already present), {} re-parented, {} drifted",
        r.added.len(),
        r.kept.len(),
        r.reparented.len(),
        r.drift.len()
    );
    for (name, actual, projected) in &r.drift {
        say!(
            "  drift: {name:?} is under {actual:?}, projection says {projected:?} (kept; use --reparent to apply)"
        );
    }
}
