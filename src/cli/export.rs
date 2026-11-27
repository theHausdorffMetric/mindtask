//! `mindtask export` — the diagram exporters in [`mindtask::export`], with
//! the format, the diagram kind and the Gantt basis as clap value enums (so
//! `--help` lists them) and the root parsed by kind before anything runs.

use anyhow::{Result, bail};
use clap::ValueEnum;

use mindtask::chart::ChartBy;
use mindtask::export::{Diagram, Format};
use mindtask::model::project::Project;

/// `mindtask export <FORMAT>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum FormatArg {
    /// PlantUML: every diagram
    #[value(name = "plantuml")]
    PlantUml,
    /// Graphviz DOT: tree and dag
    #[value(alias = "graphviz")]
    Dot,
    /// Mermaid: not implemented yet (always an error)
    Mermaid,
}

impl From<FormatArg> for Format {
    fn from(f: FormatArg) -> Self {
        match f {
            FormatArg::PlantUml => Self::PlantUml,
            FormatArg::Dot => Self::Dot,
            FormatArg::Mermaid => Self::Mermaid,
        }
    }
}

/// `mindtask export <FORMAT> <DIAGRAM>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum DiagramArg {
    /// The concept tree as a mindmap (root: a concept ID)
    Tree,
    /// The task dependency graph (root: a task ID, with what depends on it)
    Dag,
    /// A Gantt chart of the whole project (no root; see --by)
    Gantt,
    /// A work breakdown: concepts, then their tasks (root: a concept ID)
    Wbs,
}

/// `--by` for the Gantt chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ChartByArg {
    /// Bars at their computed schedule offsets (needs durations)
    Schedule,
    /// Bars ending on their due dates (needs due dates)
    Due,
}

impl From<ChartByArg> for ChartBy {
    fn from(b: ChartByArg) -> Self {
        match b {
            ChartByArg::Schedule => Self::Schedule,
            ChartByArg::Due => Self::Due,
        }
    }
}

/// The typed diagram for the command line's kind, root and `--by`.
fn diagram(kind: DiagramArg, root: Option<&str>, by: Option<ChartByArg>) -> Result<Diagram> {
    if by.is_some() && kind != DiagramArg::Gantt {
        bail!("--by applies to gantt only");
    }
    Ok(match kind {
        DiagramArg::Tree => Diagram::Tree {
            root: root.map(str::parse).transpose()?,
        },
        DiagramArg::Wbs => Diagram::Wbs {
            root: root.map(str::parse).transpose()?,
        },
        DiagramArg::Dag => Diagram::Dag {
            root: root.map(str::parse).transpose()?,
        },
        DiagramArg::Gantt => {
            if root.is_some() {
                bail!("gantt diagrams do not take a root ID");
            }
            Diagram::Gantt {
                by: by.map(Into::into),
            }
        }
    })
}

/// Print the diagram; its notes (what it leaves out or rounds) go to stderr
/// so stdout stays a clean diagram.
pub fn run(
    project: &Project,
    format: FormatArg,
    kind: DiagramArg,
    root: Option<&str>,
    by: Option<ChartByArg>,
) -> Result<()> {
    let rendered = mindtask::export::render(project, format.into(), diagram(kind, root, by)?)?;
    for note in &rendered.notes {
        eprintln!("note: {note}");
    }
    say_raw!("{}", rendered.text);
    Ok(())
}
