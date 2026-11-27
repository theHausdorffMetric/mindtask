//! Export project data as diagrams for external renderers.
//!
//! Supported formats:
//! - [`Format::PlantUml`] — generates PlantUML syntax for tree, DAG, Gantt, and WBS diagrams.
//! - [`Format::Dot`] — Graphviz DOT for the two diagrams that are graphs,
//!   tree and DAG; Gantt and WBS return [`ExportError::Unsupported`].
//! - [`Format::Mermaid`] — accepted but not implemented; every call returns
//!   [`ExportError::Unsupported`], so a script never mistakes a placeholder
//!   for a diagram.
//!
//! A [`Diagram`] names the kind and carries its typed root (a concept for
//! tree and WBS, a task for the DAG) or, for the Gantt chart, its basis.
//! [`render`] checks the root exists and returns the text with any
//! [`Rendered::notes`] — what the diagram leaves out or approximates.

pub mod dot;
pub mod mermaid;
pub mod plantuml;

use std::fmt;
use std::str::FromStr;

use crate::chart::{Chart, ChartBy, ChartError};
use crate::model::id::{ConceptId, TaskId};
use crate::model::project::Project;

/// Placeholder for a name that sanitises to nothing.
pub(crate) const UNNAMED: &str = "(unnamed)";

/// Collapse every whitespace run — newlines and tabs included — to a single
/// space, and trim. Diagram syntaxes are line-oriented: an embedded newline
/// would split one declaration across two lines, silently producing a
/// different diagram. An empty result becomes [`UNNAMED`].
pub(crate) fn one_line(s: &str) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.is_empty() {
        UNNAMED.to_string()
    } else {
        joined
    }
}

/// Output format for diagram generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    PlantUml,
    Dot,
    Mermaid,
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlantUml => write!(f, "plantuml"),
            Self::Dot => write!(f, "dot"),
            Self::Mermaid => write!(f, "mermaid"),
        }
    }
}

impl FromStr for Format {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "plantuml" => Ok(Self::PlantUml),
            "dot" | "graphviz" => Ok(Self::Dot),
            "mermaid" => Ok(Self::Mermaid),
            _ => Err(format!(
                "invalid format '{s}': expected 'plantuml', 'dot', or 'mermaid'"
            )),
        }
    }
}

/// Type of diagram to generate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramKind {
    Tree,
    Dag,
    Gantt,
    Wbs,
}

impl fmt::Display for DiagramKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tree => write!(f, "tree"),
            Self::Dag => write!(f, "dag"),
            Self::Gantt => write!(f, "gantt"),
            Self::Wbs => write!(f, "wbs"),
        }
    }
}

impl FromStr for DiagramKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "tree" => Ok(Self::Tree),
            "dag" => Ok(Self::Dag),
            "gantt" => Ok(Self::Gantt),
            "wbs" => Ok(Self::Wbs),
            _ => Err(format!(
                "invalid diagram kind '{s}': expected 'tree', 'dag', 'gantt', or 'wbs'"
            )),
        }
    }
}

/// A diagram to draw, with what it is drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Diagram {
    /// The concept tree, or the subtree under `root`.
    Tree { root: Option<ConceptId> },
    /// The task DAG, or `root` and everything downstream of it.
    Dag { root: Option<TaskId> },
    /// The Gantt chart of the whole project, `by` schedule or due date, or
    /// by whichever the data supports (see [`Chart::build`]).
    Gantt { by: Option<ChartBy> },
    /// The work breakdown: concepts as structure, tasks as leaves.
    Wbs { root: Option<ConceptId> },
}

impl Diagram {
    pub fn kind(&self) -> DiagramKind {
        match self {
            Self::Tree { .. } => DiagramKind::Tree,
            Self::Dag { .. } => DiagramKind::Dag,
            Self::Gantt { .. } => DiagramKind::Gantt,
            Self::Wbs { .. } => DiagramKind::Wbs,
        }
    }
}

/// A rendered diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// The diagram source.
    pub text: String,
    /// What the diagram leaves out or approximates, one sentence each
    /// (also written into the diagram as comments where the syntax has
    /// them). Empty when it shows everything exactly.
    pub notes: Vec<String>,
}

impl Rendered {
    fn exact(text: String) -> Self {
        Self {
            text,
            notes: Vec::new(),
        }
    }
}

/// Why a diagram could not be rendered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExportError {
    #[error("concept {0} not found")]
    ConceptNotFound(ConceptId),
    #[error("task {0} not found")]
    TaskNotFound(TaskId),
    #[error("{format} {kind} export is not implemented ({reason}); use 'plantuml' instead")]
    Unsupported {
        format: Format,
        kind: DiagramKind,
        reason: &'static str,
    },
    #[error(transparent)]
    Chart(#[from] ChartError),
}

/// Render `diagram` in `format`.
pub fn render(
    project: &Project,
    format: Format,
    diagram: Diagram,
) -> Result<Rendered, ExportError> {
    match diagram {
        Diagram::Tree { root } | Diagram::Wbs { root } => check_concept(project, root)?,
        Diagram::Dag { root } => check_task(project, root)?,
        Diagram::Gantt { .. } => {}
    }
    let unsupported = |reason| ExportError::Unsupported {
        format,
        kind: diagram.kind(),
        reason,
    };
    match (format, diagram) {
        (Format::Mermaid, _) => Err(unsupported(mermaid::NOT_YET)),
        (Format::Dot, Diagram::Gantt { .. } | Diagram::Wbs { .. }) => {
            Err(unsupported("Graphviz draws graphs, not charts"))
        }
        (Format::Dot, Diagram::Tree { root }) => Ok(Rendered::exact(dot::tree(project, root))),
        (Format::Dot, Diagram::Dag { root }) => Ok(Rendered::exact(dot::dag(project, root))),
        (Format::PlantUml, Diagram::Tree { root }) => {
            Ok(Rendered::exact(plantuml::tree(project, root)))
        }
        (Format::PlantUml, Diagram::Dag { root }) => {
            Ok(Rendered::exact(plantuml::dag(project, root)))
        }
        (Format::PlantUml, Diagram::Wbs { root }) => {
            Ok(Rendered::exact(plantuml::wbs(project, root)))
        }
        (Format::PlantUml, Diagram::Gantt { by }) => {
            let (text, notes) = plantuml::gantt(&Chart::build(project, by)?);
            Ok(Rendered { text, notes })
        }
    }
}

fn check_concept(project: &Project, root: Option<ConceptId>) -> Result<(), ExportError> {
    match root {
        Some(id) if project.get_concept(id).is_none() => Err(ExportError::ConceptNotFound(id)),
        _ => Ok(()),
    }
}

fn check_task(project: &Project, root: Option<TaskId>) -> Result<(), ExportError> {
    match root {
        Some(id) if project.get_task(id).is_none() => Err(ExportError::TaskNotFound(id)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_project() -> Project {
        let mut p = Project::new();
        p.add_concept("Backend".into(), None, None).unwrap();
        p.add_concept("Frontend".into(), None, None).unwrap();
        p.add_task("Build API".into(), None, Some(1.0), None)
            .unwrap();
        p.link_concept(TaskId(1), ConceptId(1)).unwrap();
        p
    }

    #[test]
    fn dot_covers_graphs_only() {
        let p = sample_project();
        let tree = Diagram::Tree { root: None };
        assert!(render(&p, Format::Dot, tree).is_ok());
        let dag = Diagram::Dag {
            root: Some(TaskId(1)),
        };
        assert!(render(&p, Format::Dot, dag).is_ok());
        for d in [Diagram::Gantt { by: None }, Diagram::Wbs { root: None }] {
            let err = render(&p, Format::Dot, d).unwrap_err().to_string();
            assert!(err.contains("not implemented"), "{err}");
            assert!(err.contains("plantuml"), "{err}");
        }
        let missing = Diagram::Dag {
            root: Some(TaskId(99)),
        };
        assert_eq!(
            render(&p, Format::Dot, missing),
            Err(ExportError::TaskNotFound(TaskId(99)))
        );
        assert_eq!("graphviz".parse::<Format>().unwrap(), Format::Dot);
        assert!("svg".parse::<Format>().unwrap_err().contains("'dot'"));
    }

    #[test]
    fn mermaid_is_refused_for_every_diagram() {
        let p = sample_project();
        for d in [
            Diagram::Tree { root: None },
            Diagram::Dag { root: None },
            Diagram::Gantt { by: None },
            Diagram::Wbs { root: None },
        ] {
            let err = render(&p, Format::Mermaid, d).unwrap_err().to_string();
            assert!(err.contains("mermaid") && err.contains("plantuml"), "{err}");
        }
    }

    #[test]
    fn one_line_collapses_whitespace_and_names_the_empty() {
        assert_eq!(one_line("  a\n\tb  c "), "a b c");
        assert_eq!(one_line(" \n "), UNNAMED);
    }

    #[test]
    fn wbs_validates_root() {
        let p = sample_project();
        let d = Diagram::Wbs {
            root: Some(ConceptId(999)),
        };
        assert_eq!(
            render(&p, Format::PlantUml, d),
            Err(ExportError::ConceptNotFound(ConceptId(999)))
        );
    }

    #[test]
    fn wbs_honors_root() {
        let p = sample_project();
        let d = Diagram::Wbs {
            root: Some(ConceptId(1)),
        };
        let out = render(&p, Format::PlantUml, d).unwrap().text;
        assert!(out.contains("Backend"), "{out}");
        assert!(out.contains("Build API"), "{out}");
        assert!(!out.contains("Frontend"), "{out}");
    }

    #[test]
    fn a_gantt_without_anything_to_chart_is_an_error() {
        let mut p = Project::new();
        p.add_task("x".into(), None, None, None).unwrap();
        let err = render(&p, Format::PlantUml, Diagram::Gantt { by: None }).unwrap_err();
        assert_eq!(err, ExportError::Chart(ChartError::Nothing));
    }
}
