//! Randomized properties of the library model (no extra dependency: a seeded
//! xorshift generator, so every failure names a reproducible seed).
//!
//! - Every mutation, accepted or refused, leaves a project that validates.
//! - A refused mutation leaves the project exactly as it was.
//! - Save, load, save gives the same bytes.

use mindtask::graph::dag::validate_project;
use mindtask::model::id::{ConceptId, TaskId};
use mindtask::model::project::{Placement, Project};
use mindtask::model::reference::RefOwner;
use mindtask::model::task::TaskState;
use mindtask::store::json;

const SEQUENCES: u64 = 300;
const STEPS: usize = 120;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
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

/// Names and texts, including the ones the validators must refuse or trim.
const NAMES: &[&str] = &[
    "A",
    "Beta",
    "  padded  ",
    "",
    " ",
    "tab\there",
    "nl\nx",
    "Ünï",
    "a|b",
    "C",
];
const DESCS: &[&str] = &["", "  ", "text", "line\nbreak", "pipe | and <b>"];
const URIS: &[&str] = &[
    "docs/a.md",
    "https://example.org/x",
    "bad uri",
    "",
    "notes.md#s",
    "docs/a.md",
];

/// An ID in a range that covers existing IDs, and some that do not exist.
fn concept_id(rng: &mut Rng, p: &Project) -> ConceptId {
    ConceptId(rng.below(p.concepts.len() as u64 + 3))
}
fn task_id(rng: &mut Rng, p: &Project) -> TaskId {
    TaskId(rng.below(p.tasks.len() as u64 + 3))
}

/// Apply one random mutation; `Ok(())` when the model accepted it.
fn mutate(rng: &mut Rng, p: &mut Project) -> Result<(), String> {
    let e = |e: mindtask::model::project::ProjectError| e.to_string();
    match rng.below(17) {
        0 | 1 => {
            let parent = rng.chance(70).then(|| concept_id(rng, p));
            let desc = rng.chance(50).then(|| rng.pick(DESCS).to_string());
            p.add_concept(rng.pick(NAMES).into(), parent, desc)
                .map(drop)
                .map_err(e)
        }
        2 => p.remove_concept(concept_id(rng, p)).map_err(e),
        3 => {
            let id = concept_id(rng, p);
            let name = rng.chance(50).then(|| rng.pick(NAMES).to_string());
            let desc = rng
                .chance(50)
                .then(|| rng.chance(80).then(|| rng.pick(DESCS).to_string()));
            p.edit_concept(id, name, desc).map_err(e)
        }
        4 => {
            let id = concept_id(rng, p);
            let parent = rng.chance(80).then(|| concept_id(rng, p));
            p.move_concept(id, parent).map_err(e)
        }
        5 => {
            let id = concept_id(rng, p);
            let anchor = concept_id(rng, p);
            let placement = if rng.chance(50) {
                Placement::Before(anchor)
            } else {
                Placement::After(anchor)
            };
            p.move_concept_positioned(id, placement).map_err(e)
        }
        6 | 7 => {
            let desc = rng.chance(50).then(|| rng.pick(DESCS).to_string());
            let dur = rng
                .chance(40)
                .then(|| [0.0, 1.5, 3.0, -1.0, f64::NAN][rng.below(5) as usize]);
            p.add_task(rng.pick(NAMES).into(), desc, dur, None)
                .map(drop)
                .map_err(e)
        }
        8 => p.remove_task(task_id(rng, p)).map_err(e),
        9 => {
            let id = task_id(rng, p);
            let name = rng.chance(50).then(|| rng.pick(NAMES).to_string());
            let desc = rng
                .chance(50)
                .then(|| rng.chance(80).then(|| rng.pick(DESCS).to_string()));
            let dur = rng.chance(50).then(|| {
                rng.chance(80)
                    .then(|| [0.0, 2.0, -3.0, f64::INFINITY][rng.below(4) as usize])
            });
            p.edit_task(id, name, desc, dur).map_err(e)
        }
        10 | 11 => {
            let (a, b) = (task_id(rng, p), task_id(rng, p));
            p.add_dependency(a, b).map_err(e)
        }
        12 => {
            let (a, b) = (task_id(rng, p), task_id(rng, p));
            p.remove_dependency(a, b).map_err(e)
        }
        13 => {
            let (t, c) = (task_id(rng, p), concept_id(rng, p));
            if rng.chance(70) {
                p.link_concept(t, c).map_err(e)
            } else {
                p.unlink_concept(t, c).map_err(e)
            }
        }
        14 => {
            let state =
                [TaskState::Todo, TaskState::InProgress, TaskState::Done][rng.below(3) as usize];
            p.set_task_state(task_id(rng, p), state).map_err(e)
        }
        15 => {
            let owner = if rng.chance(50) {
                RefOwner::Task(task_id(rng, p))
            } else {
                RefOwner::Concept(concept_id(rng, p))
            };
            let uri = rng.pick(URIS);
            if rng.chance(70) {
                p.add_ref(owner, uri).map_err(e)
            } else {
                p.remove_ref(owner, uri).map_err(e)
            }
        }
        _ => {
            let plan = p.plan_normalization().map_err(e)?;
            p.apply_normalization(&plan);
            Ok(())
        }
    }
}

fn snapshot(p: &Project) -> String {
    serde_json::to_string(p).unwrap()
}

#[test]
fn random_mutations_keep_the_project_valid_and_refusals_atomic() {
    for seed in 1..=SEQUENCES {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut p = Project::new();
        let mut accepted = 0;
        for step in 0..STEPS {
            let before = snapshot(&p);
            let outcome = mutate(&mut rng, &mut p);
            if let Err(why) = validate_project(&p) {
                panic!("seed {seed} step {step}: invalid after {outcome:?}: {why}");
            }
            match outcome {
                Ok(()) => accepted += 1,
                Err(why) => assert_eq!(
                    snapshot(&p),
                    before,
                    "seed {seed} step {step}: refused ({why}) but changed the project"
                ),
            }
        }
        assert!(
            accepted > STEPS / 10,
            "seed {seed}: only {accepted} accepted"
        );
    }
}

#[test]
fn save_load_save_is_byte_stable() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("p.json");
    for seed in 1..=60 {
        let mut rng = Rng((seed * 7919) | 1);
        let mut p = Project::new();
        for _ in 0..STEPS {
            let _ = mutate(&mut rng, &mut p);
        }
        json::save(&path, &p).unwrap();
        let first = std::fs::read(&path).unwrap();
        let loaded = json::load(&path).unwrap();
        assert_eq!(
            snapshot(&loaded),
            snapshot(&p),
            "seed {seed}: load changed it"
        );
        json::save(&path, &loaded).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            first,
            "seed {seed}: bytes drifted"
        );
    }
}
