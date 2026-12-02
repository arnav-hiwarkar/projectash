//! Views: status, ls, board and the no-argument summary (SPEC §11). Owners: M2, M6.

pub mod board;
pub mod fmt;
pub mod render;

use anyhow::{Context, Result, bail};
use chrono::Utc;
use serde_json::json;

use crate::cli::{BoardArgs, LsArgs};
use crate::error;
use crate::locate::App;
use crate::model;
use crate::workspace::Project;

/// `projectash` with no subcommand, once an instance exists.
pub fn summary(_app: &App) -> Result<()> {
    bail!("the no-argument summary is not yet implemented → projectash instance ls")
}

/// `status` (SPEC §11.2): the current project's repos, PRs (gh unless `--no-fetch`) and one next step.
pub fn status(app: &App) -> Result<()> {
    let space = app.space()?;
    let name = app.project_name(None)?;
    let p = Project::load(space, &name)?;
    let s = model::project(app, space, &p, !app.g.no_fetch)?;
    let next = render::next_for(&s);
    if app.g.json {
        return app.out.json(&json!({ "project": s, "next": next }));
    }
    for line in render::render_status(&s, Utc::now(), &app.out) {
        app.out.say(&line);
    }
    app.out.next(&next);
    Ok(())
}

/// `ls` (SPEC §11.3): projects in the space from local state and the PR cache; never the network.
pub fn ls(app: &App, a: &LsArgs) -> Result<()> {
    let space = app.space()?;
    if a.names {
        let names = space.projects()?;
        if app.g.json {
            return app.out.json(&json!({ "projects": names }));
        }
        for n in names {
            app.out.say(&n);
        }
        return Ok(());
    }
    if a.archived {
        let dir = space.dir.join("projects/_archive");
        let mut names: Vec<String> = match std::fs::read_dir(&dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                return Err(e).with_context(|| format!("cannot list {}", dir.display()));
            }
        };
        // `<YYYY-MM-DD>-<name>`: newest first.
        names.sort_by(|x, y| y.cmp(x));
        let next = "projectash ls";
        if app.g.json {
            return app.out.json(&json!({ "archived": names, "next": next }));
        }
        if names.is_empty() {
            app.out
                .say(&format!("no archived projects in {}", space.name));
        }
        for n in &names {
            app.out.say(n);
        }
        app.out.next(next);
        return Ok(());
    }
    let mut ps = model::projects(app, space, false)?;
    if a.stale {
        ps.retain(|p| p.stale || p.merged);
    }
    let next = if a.stale && ps.is_empty() {
        "projectash ls".to_string()
    } else {
        render::next_for_ls(&ps)
    };
    if app.g.json {
        return app.out.json(&json!({ "projects": ps, "next": next }));
    }
    if ps.is_empty() {
        let what = if a.stale {
            "no stale projects"
        } else {
            "no projects"
        };
        app.out.say(&format!("{what} in {}", space.name));
    }
    for line in render::render_ls(&ps, Utc::now(), &app.out) {
        app.out.say(&line);
    }
    app.out.next(&next);
    Ok(())
}

pub fn board(_app: &App, _a: &BoardArgs) -> Result<()> {
    error::todo("board")
}
