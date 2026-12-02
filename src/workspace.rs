//! Projects and workspaces (SPEC §7.2-§7.6, §10.2). Owner: M2.

mod cmdline;
mod refresh;
mod spawn;

pub use refresh::refresh;
#[allow(unused_imports)] // fork and review (M5) call these
pub use spawn::{Made, NewSpec, Start, create, launch, spawn};

use std::path::PathBuf;

use anyhow::{Result, bail};

use crate::cli::{
    AddArgs, ContextArgs, DoneArgs, DropArgs, NewArgs, OpenArgs, PathArgs, RenameArgs,
};
use crate::config::{self, Name, ProjectConfig};
use crate::error;
use crate::locate::{App, Space};

/// A project: its brain folder, its workspace and its project.toml.
#[derive(Debug, Clone)]
pub struct Project {
    pub name: Name,
    /// `<brain>/spaces/<s>/projects/<name>`
    pub dir: PathBuf,
    /// `<root>/work/<name>`
    pub ws: PathBuf,
    pub cfg: ProjectConfig,
}

impl Project {
    pub fn load(space: &Space, name: &Name) -> Result<Project> {
        let dir = space.project_dir(name);
        let toml = dir.join("project.toml");
        if !toml.is_file() {
            let known = space.projects()?;
            let known = if known.is_empty() {
                "none".to_string()
            } else {
                known
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            bail!(
                "no project '{name}' in space {} (projects: {known}) → projectash ls",
                space.name
            );
        }
        Ok(Project {
            name: name.clone(),
            ws: space.workspace(name),
            cfg: config::read(&toml)?,
            dir,
        })
    }
}

pub fn new(app: &App, a: &NewArgs) -> Result<()> {
    spawn::new(app, a)
}

pub fn open(app: &App, a: &OpenArgs) -> Result<()> {
    spawn::open(app, a)
}

pub fn add(app: &App, a: &AddArgs) -> Result<()> {
    spawn::add(app, a)
}

pub fn drop(_app: &App, _a: &DropArgs) -> Result<()> {
    error::todo("drop")
}

pub fn overview(_app: &App) -> Result<()> {
    error::todo("main")
}

pub fn path(app: &App, a: &PathArgs) -> Result<()> {
    refresh::path(app, a)
}

pub fn rename(_app: &App, _a: &RenameArgs) -> Result<()> {
    error::todo("rename")
}

pub fn done(_app: &App, _a: &DoneArgs) -> Result<()> {
    error::todo("done")
}

pub fn context(app: &App, a: &ContextArgs) -> Result<()> {
    refresh::context(app, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(tmp: &std::path::Path) -> Space {
        Space {
            name: "artcraft".parse().unwrap(),
            dir: tmp.join("brain/spaces/artcraft"),
            root: tmp.join("code"),
            cfg: toml::from_str("root = \"~/code\"").unwrap(),
        }
    }

    fn write_project(sp: &Space, name: &str) {
        let dir = sp.project_dir(&name.parse().unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let toml = format!(
            "name = \"{name}\"\ncreated = \"2026-03-01\"\nblueprint = \"fix\"\n\n[repos.web]\nbase = \"main\"\n"
        );
        std::fs::write(dir.join("project.toml"), toml).unwrap();
    }

    #[test]
    fn project_load_ok() {
        let tmp = tempfile::tempdir().unwrap();
        let sp = space(tmp.path());
        write_project(&sp, "fix-login");
        let name: Name = "fix-login".parse().unwrap();
        let p = Project::load(&sp, &name).unwrap();
        assert_eq!(p.name, name);
        assert_eq!(
            p.dir,
            tmp.path().join("brain/spaces/artcraft/projects/fix-login")
        );
        assert_eq!(p.ws, tmp.path().join("code/work/fix-login"));
        assert_eq!(p.cfg.blueprint, "fix");
        assert_eq!(p.cfg.repos.len(), 1);
    }

    #[test]
    fn project_load_unknown_lists_projects() {
        let tmp = tempfile::tempdir().unwrap();
        let sp = space(tmp.path());
        write_project(&sp, "b");
        write_project(&sp, "a");
        let err = Project::load(&sp, &"nope".parse().unwrap()).unwrap_err();
        assert_eq!(
            format!("{err:#}"),
            "no project 'nope' in space artcraft (projects: a, b) → projectash ls"
        );
    }
}
