//! Projects and workspaces (SPEC §7.2-§7.6, §10.2). Owner: M2.

mod cmdline;
mod overview;
mod refresh;
mod spawn;

pub use overview::{main_name, refresh_overview, report as report_overview};
pub use refresh::refresh;
#[allow(unused_imports)] // fork and review (M5) call these
pub use spawn::{Made, NewSpec, Start, create, launch, spawn};

use std::path::PathBuf;

use anyhow::{Result, bail};

use crate::cli::{
    AddArgs, ContextArgs, DoneArgs, DropArgs, NewArgs, OpenArgs, PathArgs, RenameArgs,
};
use crate::config::{self, Name, ProjectConfig};
use crate::locate::{App, Space};
use crate::space::plural;
use crate::sync::fetch_if_stale;
use crate::{error, paths};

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

/// `main`: create or refresh the overview workspace (SPEC §7.3).
pub fn overview(app: &App) -> Result<()> {
    build_overview(app)?;
    app.out.next("cd $(projectash path main)");
    Ok(())
}

/// `open main`: the overview, then launch.
pub fn open_overview(app: &App, with: Option<&str>) -> Result<()> {
    let ws = build_overview(app)?;
    launch(app, app.instance()?, &ws, with)
}

fn build_overview(app: &App) -> Result<PathBuf> {
    let inst = app.instance()?;
    let space = app.space()?;
    let repos: Vec<Name> = space.cfg.repos.keys().cloned().collect();
    if repos.is_empty() {
        return Err(error::usage(format!(
            "space {} has no repos → projectash repo add URL",
            space.name
        )));
    }
    fetch_if_stale(app, space, &repos)?;
    let rows = overview::refresh_overview(app, inst, space, true)?.unwrap_or_default();
    let failed = overview::report(app, space, &rows);
    let ws = space.workspace(&overview::main_name()?);
    app.out.say(&format!("workspace {}", paths::contract(&ws)));
    if failed > 0 {
        app.out.next("fix the errors above, then: projectash main");
        bail!("{} failed", plural(failed, "repo"));
    }
    Ok(ws)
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
