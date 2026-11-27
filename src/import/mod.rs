//! Import a typed concept-graph JSONL stream (the pdfdex contract) into the
//! concept tree: project the `is-a` sub-DAG onto a strict tree and merge it
//! under a target concept.
//!
//! The input is one JSON object per line — nodes first, then edges:
//!
//! ```text
//! {"type":"node","id":"Parametric VaR","docs":3,"category":"finance"}
//! {"type":"edge","kind":"typed","from":"Parametric VaR","to":"Value-at-Risk","rel":"is-a","weight":2}
//! ```
//!
//! Only `is-a` edges carry hierarchy. A `node` line and an `is-a` edge must
//! be well-formed — a missing or wrongly typed field, or a name the tree
//! cannot hold, is an error naming the line. Other edges are ignored, and
//! lines of an unknown `type` are skipped and counted (forward
//! compatibility with newer emitters). Names are trimmed once, here, so a
//! padded name matches its concept on the next run. The `is-a` slice is
//! generally a DAG (multi-parent) and may contain LLM-asserted cycles; the
//! projection makes it a strict tree:
//!
//! 1. **Multi-parent**: keep the highest-weight parent edge (ties: the
//!    alphabetically first parent).
//! 2. **Cycles**: drop the lowest-weight edge in each cycle (ties: the
//!    alphabetically first child); that child becomes a root. A self-loop is
//!    a cycle of one.
//! 3. **Roots**: concepts with no surviving parent group under an umbrella
//!    concept named after their `category`'s top-level segment; concepts
//!    without a category attach directly to the import target. Umbrellas
//!    have their own namespace: when a node carries the same name, the
//!    umbrella is called `<segment> (category)`.
//!
//! **Merge semantics: hand curation wins.** Concepts are matched by name
//! within the target subtree. Missing ones are added (parents before
//! children); existing ones are left exactly where they are — a differing
//! projected parent is only *reported* as drift unless `reparent` is set.
//! Nothing is ever deleted, and concepts outside the target subtree are
//! never touched.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use serde::Deserialize;

use crate::model::id::ConceptId;
use crate::model::project::{Project, ProjectError};
use crate::model::validate::validate_name;

/// Errors from parsing or applying an import.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// A line was not valid JSON.
    #[error("line {0}: invalid JSON: {1}")]
    BadLine(usize, serde_json::Error),
    /// A line was JSON but not a record import can use.
    #[error("line {line}: {reason}")]
    BadRecord { line: usize, reason: String },
    /// Reading the input failed.
    #[error("read error: {0}")]
    Io(#[from] std::io::Error),
    /// The target concept does not exist.
    #[error("target concept {0} not found")]
    TargetNotFound(ConceptId),
    /// A planned concept was refused by the project.
    #[error("cannot add concept {0:?}: {1}")]
    Concept(String, ProjectError),
}

/// A `node` line: what import reads of it.
#[derive(Debug, Deserialize)]
struct NodeLine {
    id: String,
    #[serde(default)]
    docs: usize,
    #[serde(default)]
    category: Option<String>,
}

/// An `is-a` edge: what import reads of it.
#[derive(Debug, Deserialize)]
struct IsALine {
    from: String,
    to: String,
    #[serde(default)]
    weight: usize,
}

/// The parsed graph: nodes and the raw `is-a` edges (child → parent).
#[derive(Debug, Default)]
pub struct GraphInput {
    /// node name → (doc count, top-level category segment).
    nodes: BTreeMap<String, (usize, Option<String>)>,
    /// (child, parent, weight) `is-a` assertions.
    is_a: Vec<(String, String, usize)>,
    /// Lines of an unknown `type`.
    skipped: usize,
}

impl GraphInput {
    /// How many lines had a `type` import does not know and were skipped.
    pub fn skipped_lines(&self) -> usize {
        self.skipped
    }
}

/// Parse the JSONL stream; see the module docs for what is an error.
pub fn parse_jsonl(reader: impl BufRead) -> Result<GraphInput, ImportError> {
    let mut input = GraphInput::default();
    for (i, line) in reader.lines().enumerate() {
        let n = i + 1;
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let bad = |reason: String| ImportError::BadRecord { line: n, reason };
        let value: serde_json::Value =
            serde_json::from_str(&line).map_err(|e| ImportError::BadLine(n, e))?;
        let name = |field: &str, raw: &str| {
            validate_name(raw).map_err(|e| bad(format!("{field} {raw:?}: {e}")))
        };
        match value.get("type").and_then(serde_json::Value::as_str) {
            Some("node") => {
                let node = NodeLine::deserialize(&value).map_err(|e| bad(format!("node: {e}")))?;
                let id = name("node id", &node.id)?;
                let top = node
                    .category
                    .as_deref()
                    .and_then(|c| c.split('/').next())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| name("category", s))
                    .transpose()?;
                input.nodes.insert(id, (node.docs, top));
            }
            Some("edge")
                if value.get("rel").and_then(serde_json::Value::as_str) == Some("is-a") =>
            {
                let edge =
                    IsALine::deserialize(&value).map_err(|e| bad(format!("is-a edge: {e}")))?;
                input.is_a.push((
                    name("from", &edge.from)?,
                    name("to", &edge.to)?,
                    edge.weight,
                ));
            }
            Some("edge") => {} // other relations carry no hierarchy
            Some(_) => input.skipped += 1,
            None => return Err(bad("no \"type\"".into())),
        }
    }
    Ok(input)
}

/// One planned concept in parents-before-children order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedConcept {
    /// Concept name (node id from the stream, or an umbrella category name).
    pub name: String,
    /// Projected parent name; `None` = directly under the import target.
    pub parent: Option<String>,
    /// Doc count from the stream (0 for umbrella concepts).
    pub docs: usize,
    /// True for synthetic category umbrella concepts.
    pub umbrella: bool,
}

/// The strict-tree projection of the `is-a` slice, plus what it cost.
#[derive(Debug, Default)]
pub struct Projection {
    /// Concepts in insertion order (every parent precedes its children).
    pub concepts: Vec<PlannedConcept>,
    /// (child, dropped parent) edges removed by multi-parent resolution.
    pub multi_parent_dropped: Vec<(String, String)>,
    /// (child, parent) edges removed to break cycles.
    pub cycle_dropped: Vec<(String, String)>,
}

/// Project the `is-a` sub-DAG onto a strict forest. Only concepts touched by
/// at least one surviving `is-a` edge are included (plus their umbrellas);
/// isolated nodes stay out of the tree. `min_docs` drops weak nodes first.
pub fn project_tree(input: &GraphInput, min_docs: usize) -> Projection {
    let mut proj = Projection::default();
    let best = best_parents(input, min_docs, &mut proj);
    let parent_of = break_cycles(best, &mut proj);
    let (umbrellas, planned) = assemble(input, &parent_of);
    proj.concepts = emit(umbrellas, planned);
    proj
}

/// A child's surviving parent edge: `child → (parent, weight)`.
type ParentOf = BTreeMap<String, (String, usize)>;

/// Doc count and top-level category of a node. Edge endpoints missing from
/// the node list (defensive) count as docs=0, category unknown.
fn node_info(input: &GraphInput, name: &str) -> (usize, Option<String>) {
    input.nodes.get(name).cloned().unwrap_or((0, None))
}

/// Phase 1, multi-parent resolution: the best edge per child (weight desc, then
/// parent asc), among nodes eligible by doc count. Self-loops are dropped as
/// cycles of one.
fn best_parents(input: &GraphInput, min_docs: usize, proj: &mut Projection) -> ParentOf {
    let eligible = |name: &str| min_docs <= 1 || node_info(input, name).0 >= min_docs;
    let mut best: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
    for (child, parent, weight) in &input.is_a {
        if !eligible(child) || !eligible(parent) {
            continue;
        }
        if child == parent {
            proj.cycle_dropped.push((child.clone(), parent.clone()));
            continue;
        }
        match best.get(child.as_str()) {
            Some(&(cur_parent, cur_w))
                if cur_w > *weight || (cur_w == *weight && cur_parent <= parent.as_str()) =>
            {
                proj.multi_parent_dropped
                    .push((child.clone(), parent.clone()));
            }
            Some(&(cur_parent, _)) => {
                proj.multi_parent_dropped
                    .push((child.clone(), cur_parent.to_string()));
                best.insert(child, (parent, *weight));
            }
            None => {
                best.insert(child, (parent, *weight));
            }
        }
    }
    best.into_iter()
        .map(|(c, (p, w))| (c.to_string(), (p.to_string(), w)))
        .collect()
}

/// Phase 2, cycle breaking on the child→parent functional graph: walk each chain;
/// when a walk returns to an in-progress node, drop the weakest edge in the
/// cycle (ties: alphabetically first child).
fn break_cycles(mut parent_of: ParentOf, proj: &mut Projection) -> ParentOf {
    let children: Vec<String> = parent_of.keys().cloned().collect();
    let mut done: BTreeSet<String> = BTreeSet::new();
    for start in &children {
        if done.contains(start) {
            continue;
        }
        let mut path: Vec<String> = Vec::new();
        let mut cur = start.clone();
        loop {
            if done.contains(&cur) {
                break;
            }
            if let Some(pos) = path.iter().position(|n| n == &cur) {
                // Cycle: path[pos..] loops back to `cur`. Drop its weakest edge.
                let cycle = &path[pos..];
                let victim = cycle
                    .iter()
                    .min_by_key(|n| (parent_of[n.as_str()].1, n.as_str()))
                    .expect("cycle is non-empty")
                    .clone();
                let (vp, _) = parent_of.remove(&victim).expect("victim has a parent");
                proj.cycle_dropped.push((victim, vp));
                break;
            }
            path.push(cur.clone());
            match parent_of.get(&cur) {
                Some((p, _)) => cur = p.clone(),
                None => break,
            }
        }
        done.extend(path);
    }
    parent_of
}

/// Phase 3, assembly: every node touched by a surviving edge, each root
/// under its category's umbrella when it has one. Returns the umbrellas
/// (segment → concept name) and the planned nodes by name.
///
/// An umbrella never takes a node's name: that node would become its own
/// parent and drop out with everything under it.
fn assemble<'a>(
    input: &GraphInput,
    parent_of: &'a ParentOf,
) -> (BTreeMap<String, String>, BTreeMap<&'a str, PlannedConcept>) {
    let mut in_tree: BTreeSet<&str> = BTreeSet::new();
    for (c, (p, _)) in parent_of {
        in_tree.insert(c);
        in_tree.insert(p);
    }
    let taken = |n: &str| input.nodes.contains_key(n) || in_tree.contains(n);
    let umbrella_name = |segment: &str| {
        let mut name = segment.to_string();
        while taken(&name) {
            name.push_str(" (category)");
        }
        name
    };
    let mut umbrellas: BTreeMap<String, String> = BTreeMap::new();
    let mut planned: BTreeMap<&str, PlannedConcept> = BTreeMap::new();
    for &name in &in_tree {
        let (docs, category) = node_info(input, name);
        let parent = match parent_of.get(name) {
            Some((p, _)) => Some(p.clone()),
            None => category.map(|c| {
                umbrellas
                    .entry(c)
                    .or_insert_with_key(|c| umbrella_name(c))
                    .clone()
            }),
        };
        planned.insert(
            name,
            PlannedConcept {
                name: name.to_string(),
                parent,
                docs,
                umbrella: false,
            },
        );
    }
    (umbrellas, planned)
}

/// Phase 4, output: umbrellas first, then the forest parents-before-children (DFS
/// from roots, children in name order).
fn emit(
    umbrellas: BTreeMap<String, String>,
    planned: BTreeMap<&str, PlannedConcept>,
) -> Vec<PlannedConcept> {
    let mut out: Vec<PlannedConcept> = umbrellas
        .into_values()
        .map(|name| PlannedConcept {
            name,
            parent: None,
            docs: 0,
            umbrella: true,
        })
        .collect();
    let mut children_of: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut roots: Vec<&str> = Vec::new();
    for (name, pc) in &planned {
        match pc.parent.as_deref() {
            Some(p) if planned.contains_key(p) => {
                children_of.entry(p).or_default().push(name);
            }
            _ => roots.push(name),
        }
    }
    let mut stack: Vec<&str> = roots.into_iter().rev().collect();
    while let Some(name) = stack.pop() {
        out.push(planned[name].clone());
        if let Some(kids) = children_of.get(name) {
            for k in kids.iter().rev() {
                stack.push(k);
            }
        }
    }
    out
}

/// What `apply` did (or would do, on a dry run).
#[derive(Debug, Default)]
pub struct ImportReport {
    /// Names added, in insertion order.
    pub added: Vec<String>,
    /// Names that already existed in the subtree and were left untouched.
    pub kept: Vec<String>,
    /// Existing concepts whose projected parent differs from their actual one:
    /// `(name, actual parent, projected parent)`.
    pub drift: Vec<(String, String, String)>,
    /// Names re-parented (only with `reparent`).
    pub reparented: Vec<String>,
}

/// Merge a projection into the tree under `target`. Matching is by name
/// within the target's subtree; see the module docs for the semantics.
pub fn apply(
    project: &mut Project,
    target: ConceptId,
    projection: &Projection,
    reparent: bool,
) -> Result<ImportReport, ImportError> {
    if project.get_concept(target).is_none() {
        return Err(ImportError::TargetNotFound(target));
    }

    // Name → id for every concept currently in the target's subtree.
    let mut by_name: BTreeMap<String, ConceptId> = BTreeMap::new();
    let mut stack = vec![target];
    while let Some(id) = stack.pop() {
        for child in project.children_of(id) {
            by_name.insert(child.name.clone(), child.id);
            stack.push(child.id);
        }
    }

    let mut report = ImportReport::default();
    for pc in &projection.concepts {
        // Projected parent id: the named parent if planned/known, else target.
        let parent_id = pc
            .parent
            .as_ref()
            .and_then(|p| by_name.get(p))
            .copied()
            .unwrap_or(target);
        match by_name.get(&pc.name) {
            Some(&existing) => {
                let actual = project
                    .get_concept(existing)
                    .and_then(|c| c.parent)
                    .unwrap_or(target);
                if actual != parent_id {
                    let actual_name = project
                        .get_concept(actual)
                        .map(|c| c.name.clone())
                        .unwrap_or_default();
                    let projected_name = project
                        .get_concept(parent_id)
                        .map(|c| c.name.clone())
                        .unwrap_or_default();
                    if reparent && project.move_concept(existing, Some(parent_id)).is_ok() {
                        report.reparented.push(pc.name.clone());
                    } else {
                        report
                            .drift
                            .push((pc.name.clone(), actual_name, projected_name));
                    }
                } else {
                    report.kept.push(pc.name.clone());
                }
            }
            None => {
                let description = if pc.umbrella {
                    Some("pdfdex import: category umbrella".to_string())
                } else {
                    Some(format!("pdfdex import: {} docs", pc.docs))
                };
                let id = project
                    .add_concept(pc.name.clone(), Some(parent_id), description)
                    .map_err(|e| ImportError::Concept(pc.name.clone(), e))?;
                by_name.insert(pc.name.clone(), id);
                report.added.push(pc.name.clone());
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn parse(s: &str) -> GraphInput {
        parse_jsonl(Cursor::new(s)).unwrap()
    }

    const SIMPLE: &str = r#"
{"type":"node","id":"Parametric VaR","docs":3,"category":"finance/risk"}
{"type":"node","id":"Value-at-Risk","docs":9,"category":"finance/risk"}
{"type":"node","id":"Isolated","docs":5,"category":"statistics"}
{"type":"edge","kind":"cooccur","a":"x","b":"y","weight":4}
{"type":"edge","kind":"typed","from":"Parametric VaR","to":"Value-at-Risk","rel":"is-a","weight":2}
{"type":"edge","kind":"typed","from":"Parametric VaR","to":"Value-at-Risk","rel":"uses","weight":9}
"#;

    #[test]
    fn parse_keeps_only_is_a_edges_and_all_nodes() {
        let g = parse(SIMPLE);
        assert_eq!(g.nodes.len(), 3);
        assert_eq!(g.is_a.len(), 1);
        assert_eq!(g.nodes["Parametric VaR"], (3, Some("finance".into())));
    }

    #[test]
    fn parse_rejects_malformed_json_but_skips_unknown_types() {
        assert!(parse_jsonl(Cursor::new("{not json}")).is_err());
        let g = parse(r#"{"type":"meta","hello":1}"#);
        assert!(g.nodes.is_empty());
    }

    #[test]
    fn projection_groups_roots_under_category_umbrella() {
        let g = parse(SIMPLE);
        let p = project_tree(&g, 1);
        // Umbrella "finance" first, then Value-at-Risk under it, then the child.
        let names: Vec<(&str, Option<&str>)> = p
            .concepts
            .iter()
            .map(|c| (c.name.as_str(), c.parent.as_deref()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("finance", None),
                ("Value-at-Risk", Some("finance")),
                ("Parametric VaR", Some("Value-at-Risk")),
            ]
        );
        // The isolated node stays out.
        assert!(!p.concepts.iter().any(|c| c.name == "Isolated"));
    }

    #[test]
    fn multi_parent_keeps_highest_weight() {
        let g = parse(
            r#"
{"type":"node","id":"VPIN","docs":2,"category":"finance"}
{"type":"node","id":"Volume Measure","docs":3}
{"type":"node","id":"Toxicity Metric","docs":3}
{"type":"edge","kind":"typed","from":"VPIN","to":"Volume Measure","rel":"is-a","weight":1}
{"type":"edge","kind":"typed","from":"VPIN","to":"Toxicity Metric","rel":"is-a","weight":3}
"#,
        );
        let p = project_tree(&g, 1);
        let vpin = p.concepts.iter().find(|c| c.name == "VPIN").unwrap();
        assert_eq!(vpin.parent.as_deref(), Some("Toxicity Metric"));
        assert_eq!(
            p.multi_parent_dropped,
            vec![("VPIN".into(), "Volume Measure".into())]
        );
    }

    #[test]
    fn cycle_is_broken_at_weakest_edge() {
        let g = parse(
            r#"
{"type":"node","id":"A","docs":1}
{"type":"node","id":"B","docs":1}
{"type":"node","id":"C","docs":1}
{"type":"edge","kind":"typed","from":"A","to":"B","rel":"is-a","weight":3}
{"type":"edge","kind":"typed","from":"B","to":"C","rel":"is-a","weight":2}
{"type":"edge","kind":"typed","from":"C","to":"A","rel":"is-a","weight":1}
"#,
        );
        let p = project_tree(&g, 1);
        // Weakest edge C→A dropped: C becomes root, chain A→B→C survives.
        assert_eq!(p.cycle_dropped, vec![("C".into(), "A".into())]);
        let c = p.concepts.iter().find(|c| c.name == "C").unwrap();
        assert_eq!(c.parent, None);
        let a = p.concepts.iter().find(|c| c.name == "A").unwrap();
        assert_eq!(a.parent.as_deref(), Some("B"));
    }

    #[test]
    fn min_docs_prunes_weak_nodes() {
        let g = parse(SIMPLE);
        let p = project_tree(&g, 5);
        // Parametric VaR (3 docs) is pruned; nothing is left connected.
        assert!(p.concepts.is_empty());
    }

    fn project_with_target() -> (Project, ConceptId) {
        let mut proj = Project::new();
        let root = proj.add_concept("pdf-library".into(), None, None).unwrap();
        (proj, root)
    }

    #[test]
    fn apply_adds_parents_before_children_and_is_idempotent() {
        let (mut proj, root) = project_with_target();
        let g = parse(SIMPLE);
        let plan = project_tree(&g, 1);

        let r1 = apply(&mut proj, root, &plan, false).unwrap();
        assert_eq!(r1.added, vec!["finance", "Value-at-Risk", "Parametric VaR"]);
        assert!(r1.kept.is_empty());
        assert!(crate::graph::tree::validate_tree(&proj).is_ok());

        // Second run: everything matches by name, nothing changes.
        let r2 = apply(&mut proj, root, &plan, false).unwrap();
        assert!(r2.added.is_empty());
        assert_eq!(r2.kept.len(), 3);
        assert_eq!(proj.concepts.len(), 4); // root + 3 imported
    }

    #[test]
    fn apply_reports_drift_but_keeps_hand_curation() {
        let (mut proj, root) = project_with_target();
        let g = parse(SIMPLE);
        let plan = project_tree(&g, 1);
        apply(&mut proj, root, &plan, false).unwrap();

        // Dan moves "Parametric VaR" directly under the root by hand.
        let var = proj
            .concepts
            .iter()
            .find(|c| c.name == "Parametric VaR")
            .unwrap()
            .id;
        proj.move_concept(var, Some(root)).unwrap();

        let r = apply(&mut proj, root, &plan, false).unwrap();
        assert_eq!(r.drift.len(), 1);
        assert_eq!(r.drift[0].0, "Parametric VaR");
        // Still where Dan put it.
        assert_eq!(proj.get_concept(var).unwrap().parent, Some(root));

        // With reparent, the projection wins.
        let r = apply(&mut proj, root, &plan, true).unwrap();
        assert_eq!(r.reparented, vec!["Parametric VaR"]);
        assert_ne!(proj.get_concept(var).unwrap().parent, Some(root));
    }

    #[test]
    fn apply_never_touches_concepts_outside_the_target() {
        let (mut proj, root) = project_with_target();
        // A hand-curated concept with a colliding name OUTSIDE the target.
        proj.add_concept("Value-at-Risk".into(), None, Some("mine".into()))
            .unwrap();
        let g = parse(SIMPLE);
        let plan = project_tree(&g, 1);
        let r = apply(&mut proj, root, &plan, false).unwrap();
        // A fresh one is added inside the subtree; the outside one is untouched.
        assert!(r.added.contains(&"Value-at-Risk".to_string()));
        let outside = proj
            .concepts
            .iter()
            .find(|c| c.description.as_deref() == Some("mine"))
            .unwrap();
        assert_eq!(outside.parent, None);
    }

    #[test]
    fn apply_missing_target_errors() {
        let mut proj = Project::new();
        let plan = Projection::default();
        assert!(matches!(
            apply(&mut proj, ConceptId(9), &plan, false),
            Err(ImportError::TargetNotFound(_))
        ));
    }

    fn line_error(s: &str) -> (usize, String) {
        match parse_jsonl(Cursor::new(s)) {
            Err(ImportError::BadRecord { line, reason }) => (line, reason),
            other => panic!("expected a bad record, got {other:?}"),
        }
    }

    #[test]
    fn a_refused_node_name_is_an_error_naming_its_line() {
        let (line, reason) = line_error(
            "\n{\"type\":\"node\",\"id\":\"Parent\"}\n{\"type\":\"node\",\"id\":\"  \",\"docs\":3}\n",
        );
        assert_eq!(line, 3);
        assert!(reason.contains("node id"), "{reason}");
        let (line, reason) = line_error(r#"{"type":"node","id":"tab\there"}"#);
        assert_eq!(line, 1);
        assert!(reason.contains("control"), "{reason}");
    }

    #[test]
    fn a_wrongly_typed_line_is_an_error_not_skipped() {
        // 0.14.0 skipped these silently.
        let (line, reason) = line_error(r#"{"type":"node","id":7}"#);
        assert_eq!(line, 1);
        assert!(reason.starts_with("node:"), "{reason}");
        let (_, reason) = line_error(r#"{"type":"node","id":"A","docs":"3"}"#);
        assert!(reason.starts_with("node:"), "{reason}");
        let (_, reason) = line_error(r#"{"type":"edge","rel":"is-a","from":"A"}"#);
        assert!(
            reason.contains("is-a edge") && reason.contains("to"),
            "{reason}"
        );
        let (_, reason) =
            line_error(r#"{"type":"edge","rel":"is-a","from":"A","to":"B","weight":-1}"#);
        assert!(reason.contains("is-a edge"), "{reason}");
        let (_, reason) = line_error(r#"{"id":"A"}"#);
        assert!(reason.contains("type"), "{reason}");
        // Other relations and unknown types are not import's business.
        let g = parse(
            r#"{"type":"edge","rel":"uses","weight":"heavy"}
{"type":"meta","v":1}
{"type":"cluster","n":[1,2]}"#,
        );
        assert_eq!(g.skipped_lines(), 2);
        assert!(g.is_a.is_empty());
    }

    #[test]
    fn names_are_trimmed_once_so_a_rerun_adds_nothing() {
        let g = parse(
            r#"{"type":"node","id":"  Child ","category":" finance "}
{"type":"node","id":"Parent  "}
{"type":"edge","rel":"is-a","from":" Child","to":"Parent ","weight":1}"#,
        );
        let plan = project_tree(&g, 1);
        let names: Vec<&str> = plan.concepts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Parent", "Child"]);
        let (mut proj, root) = project_with_target();
        assert_eq!(apply(&mut proj, root, &plan, false).unwrap().added.len(), 2);
        let again = apply(&mut proj, root, &plan, false).unwrap();
        assert!(again.added.is_empty(), "{again:?}");
        assert_eq!(proj.concepts.len(), 3);
    }

    #[test]
    fn a_node_named_like_an_umbrella_keeps_its_component() {
        // 0.14.0: "finance" became its own parent and dropped out with its
        // whole subtree.
        let g = parse(
            r#"{"type":"node","id":"finance","docs":4,"category":"finance"}
{"type":"node","id":"Risk","docs":2,"category":"finance/risk"}
{"type":"node","id":"VaR","docs":2,"category":"finance/risk"}
{"type":"edge","rel":"is-a","from":"Risk","to":"finance","weight":1}
{"type":"edge","rel":"is-a","from":"VaR","to":"Risk","weight":1}"#,
        );
        let plan = project_tree(&g, 1);
        let names: Vec<(&str, Option<&str>)> = plan
            .concepts
            .iter()
            .map(|c| (c.name.as_str(), c.parent.as_deref()))
            .collect();
        assert_eq!(
            names,
            [
                ("finance (category)", None),
                ("finance", Some("finance (category)")),
                ("Risk", Some("finance")),
                ("VaR", Some("Risk")),
            ]
        );
        let (mut proj, root) = project_with_target();
        apply(&mut proj, root, &plan, false).unwrap();
        assert!(crate::graph::tree::validate_tree(&proj).is_ok());
        assert_eq!(proj.concepts.len(), 5);
        assert!(
            apply(&mut proj, root, &plan, false)
                .unwrap()
                .added
                .is_empty()
        );
    }

    #[test]
    fn a_self_loop_is_reported_as_a_dropped_cycle() {
        let g = parse(r#"{"type":"edge","rel":"is-a","from":"A","to":"A","weight":1}"#);
        let p = project_tree(&g, 1);
        assert_eq!(p.cycle_dropped, [("A".to_string(), "A".to_string())]);
        assert!(p.concepts.is_empty());
    }
}
