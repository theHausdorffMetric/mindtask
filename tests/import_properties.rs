//! Randomized properties of `import` (seeded xorshift, so a failure names a
//! reproducible seed). Each case is a random concept graph with padded
//! names, nodes named like categories, multi-parents, cycles, self-loops and
//! lines of other types:
//!
//! - every endpoint of an `is-a` edge the projection kept is in the tree,
//!   so no component is dropped silently;
//! - every planned parent comes before its children, and names are unique;
//! - the merged project validates;
//! - a second run adds nothing (padded names match their concepts).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use mindtask::graph::dag::validate_project;
use mindtask::import::{apply, parse_jsonl, project_tree};
use mindtask::model::project::Project;

const CASES: u64 = 500;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len() as u64) as usize]
    }
}

const NAMES: &[&str] = &[
    "A",
    " A ",
    "B",
    "B  ",
    "C",
    "D",
    "finance",
    "risk",
    "stats",
    "finance (category)",
    "Ünï",
    "a|b",
];
const CATEGORIES: &[&str] = &["finance", "finance/risk", " stats ", "A", "", "risk/x"];

fn line(rng: &mut Rng) -> String {
    let name = |rng: &mut Rng| serde_json::to_string(rng.pick(NAMES)).unwrap();
    match rng.below(10) {
        0..=3 => {
            let category = if rng.chance(70) {
                format!(
                    ",\"category\":{}",
                    serde_json::to_string(rng.pick(CATEGORIES)).unwrap()
                )
            } else {
                String::new()
            };
            format!(
                "{{\"type\":\"node\",\"id\":{},\"docs\":{}{category}}}",
                name(rng),
                rng.below(5)
            )
        }
        4..=8 => format!(
            "{{\"type\":\"edge\",\"kind\":\"typed\",\"from\":{},\"to\":{},\"rel\":\"{}\",\"weight\":{}}}",
            name(rng),
            name(rng),
            if rng.chance(85) { "is-a" } else { "uses" },
            rng.below(4)
        ),
        _ => "{\"type\":\"meta\",\"note\":\"ignored\"}".to_string(),
    }
}

#[test]
fn import_keeps_every_kept_edge_and_is_idempotent() {
    for seed in 1..=CASES {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let jsonl: String = (0..rng.below(30) + 1)
            .map(|_| line(&mut rng) + "\n")
            .collect();
        let min_docs = rng.below(3) as usize;
        let ctx = || format!("seed {seed}, min_docs {min_docs}:\n{jsonl}");

        let graph = parse_jsonl(Cursor::new(&jsonl)).unwrap_or_else(|e| panic!("{e}\n{}", ctx()));
        let plan = project_tree(&graph, min_docs);

        // Names are unique, and every parent is planned before its child
        // (or is the target).
        let mut seen = BTreeSet::new();
        for c in &plan.concepts {
            if let Some(p) = &c.parent {
                assert!(
                    seen.contains(p.as_str()),
                    "{} before parent {p}\n{}",
                    c.name,
                    ctx()
                );
            }
            assert!(
                seen.insert(c.name.as_str()),
                "duplicate {}\n{}",
                c.name,
                ctx()
            );
        }

        // Every endpoint of a kept is-a edge is planned. Kept = the eligible,
        // trimmed edges minus those the projection reports dropping.
        let trimmed = |s: &str| s.trim().to_string();
        let docs: BTreeMap<String, u64> = jsonl
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| v["type"] == "node")
            .map(|v| {
                (
                    trimmed(v["id"].as_str().unwrap()),
                    v["docs"].as_u64().unwrap(),
                )
            })
            .collect();
        let eligible =
            |n: &str| min_docs <= 1 || docs.get(n).copied().unwrap_or(0) >= min_docs as u64;
        let mut kept: Vec<(String, String)> = jsonl
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| v["type"] == "edge" && v["rel"] == "is-a")
            .map(|v| {
                (
                    trimmed(v["from"].as_str().unwrap()),
                    trimmed(v["to"].as_str().unwrap()),
                )
            })
            .filter(|(c, p)| eligible(c) && eligible(p))
            .collect();
        for dropped in plan.multi_parent_dropped.iter().chain(&plan.cycle_dropped) {
            let at = kept
                .iter()
                .position(|e| e == dropped)
                .unwrap_or_else(|| panic!("dropped {dropped:?} was never kept\n{}", ctx()));
            kept.remove(at);
        }
        for (c, p) in &kept {
            assert!(
                seen.contains(c.as_str()),
                "kept edge child {c:?} missing\n{}",
                ctx()
            );
            assert!(
                seen.contains(p.as_str()),
                "kept edge parent {p:?} missing\n{}",
                ctx()
            );
        }

        // Merge, validate, and merge again.
        let mut project = Project::new();
        let target = project.add_concept("target".into(), None, None).unwrap();
        let first =
            apply(&mut project, target, &plan, false).unwrap_or_else(|e| panic!("{e}\n{}", ctx()));
        validate_project(&project).unwrap_or_else(|e| panic!("{e}\n{}", ctx()));
        assert_eq!(first.added.len(), plan.concepts.len(), "{}", ctx());
        assert_eq!(project.concepts.len(), 1 + plan.concepts.len(), "{}", ctx());
        let second = apply(&mut project, target, &plan, false).unwrap();
        assert!(
            second.added.is_empty(),
            "rerun added {:?}\n{}",
            second.added,
            ctx()
        );
        assert!(
            second.drift.is_empty(),
            "rerun drifted {:?}\n{}",
            second.drift,
            ctx()
        );
    }
}
