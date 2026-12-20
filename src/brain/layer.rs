//! Memory layer types (SPEC §6): what the layers gatherer produces and context/recall render.

use std::path::PathBuf;

use super::Topic;
use crate::config::Name;

/// Which layer a doc belongs to, most general first.
#[derive(Debug, Clone, PartialEq)]
pub enum LayerId {
    Global,
    Space(Name),
    Repo(Name),
    Project,
}

impl LayerId {
    /// Section heading in a rendered context: `Global`, `Space: s`, `Repo: r`, `Project`.
    pub fn heading(&self) -> String {
        match self {
            LayerId::Global => "Global".into(),
            LayerId::Space(s) => format!("Space: {s}"),
            LayerId::Repo(r) => format!("Repo: {r}"),
            LayerId::Project => "Project".into(),
        }
    }

    /// Short scope label: `global`, `space:s`, `repo:r`, `project`.
    pub fn label(&self) -> String {
        match self {
            LayerId::Global => "global".into(),
            LayerId::Space(s) => format!("space:{s}"),
            LayerId::Repo(r) => format!("repo:{r}"),
            LayerId::Project => "project".into(),
        }
    }
}

/// A markdown file read from the brain.
#[derive(Debug, Clone, PartialEq)]
pub struct Doc {
    pub path: PathBuf,
    pub text: String,
}

/// A workflow folder: its name, the description from its front matter, and where it lives.
#[derive(Debug, Clone, PartialEq)]
pub struct Workflow {
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub id: LayerId,
    pub rules: Option<Doc>,
    pub learnings: Option<Doc>,
    pub workflows: Vec<Workflow>,
    /// `knowledge/*.md`, sorted by file name: indexed in AGENTS.md, bodies read on demand.
    pub knowledge: Vec<Topic>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_heading_and_label() {
        let s = LayerId::Space("artcraft".parse().unwrap());
        let r = LayerId::Repo("web".parse().unwrap());
        assert_eq!(LayerId::Global.heading(), "Global");
        assert_eq!(s.heading(), "Space: artcraft");
        assert_eq!(r.heading(), "Repo: web");
        assert_eq!(LayerId::Project.heading(), "Project");
        assert_eq!(LayerId::Global.label(), "global");
        assert_eq!(s.label(), "space:artcraft");
        assert_eq!(r.label(), "repo:web");
        assert_eq!(LayerId::Project.label(), "project");
    }
}
