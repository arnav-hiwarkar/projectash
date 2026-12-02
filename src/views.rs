//! Views: status, ls, board and the no-argument summary (SPEC §11). Owners: M2, M6.

pub mod board;
pub mod fmt;
pub mod render;

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::json;

use crate::cli::{BoardArgs, LsArgs};
use crate::locate::{App, Instance};
use crate::workspace::Project;
use crate::{model, paths};

/// `projectash` with no subcommand, once an instance exists (SPEC §6): in a project's workspace its
/// status; in a space root (or `work/main`, or with `-s`) that space's board; else the instance's
/// board, or every instance's when none is located.
pub fn summary(app: &App) -> Result<()> {
    let loc = app.loc()?;
    let Some(inst) = &loc.instance else {
        return show(app, all_boards(app), true);
    };
    if let Some(space) = &loc.space {
        if let Some(p) = &loc.project
            && &**p != "main"
            && space.project_dir(p).is_dir()
        {
            return status(app);
        }
        let cwd = app.cwd.canonicalize().unwrap_or_else(|_| app.cwd.clone());
        if loc.project.is_some()
            || app.g.space.is_some()
            || cwd.starts_with(&space.root)
            || cwd.starts_with(&space.dir)
        {
            let b = model::board(app, inst, std::slice::from_ref(space))?;
            return show(app, vec![b], false);
        }
    }
    show(app, vec![instance_board(app, inst)?], false)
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
            return app.out.json(&json!({ "projects": names, "next": null }));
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

/// `board [--all]` (SPEC §11.4): every space of the located instance, or of every registered one.
pub fn board(app: &App, a: &BoardArgs) -> Result<()> {
    if a.all {
        return show(app, all_boards(app), true);
    }
    show(app, vec![instance_board(app, app.instance()?)?], false)
}

/// Every space of `inst`; a space that can't be read is skipped with a warning.
fn instance_board(app: &App, inst: &Instance) -> Result<model::Board> {
    let mut spaces = Vec::new();
    for n in inst.space_names()? {
        match inst.space(&n) {
            Ok(s) => spaces.push(s),
            Err(e) => app.out.warn(&format!("skipping space {n}: {e:#}")),
        }
    }
    model::board(app, inst, &spaces)
}

/// One board per registered instance; one that can't be read is skipped with a warning.
fn all_boards(app: &App) -> Vec<model::Board> {
    let mut out = Vec::new();
    for (name, path) in &app.user.instances {
        let b = paths::expand(path)
            .and_then(|root| Instance::load(name.clone(), root))
            .and_then(|inst| instance_board(app, &inst));
        match b {
            Ok(b) => out.push(b),
            Err(e) => app.out.warn(&format!("skipping instance {name}: {e:#}")),
        }
    }
    out
}

/// Print one board plainly (`{"board"}`), or `many` as instance blocks (`{"boards"}`).
fn show(app: &App, bs: Vec<model::Board>, many: bool) -> Result<()> {
    let next = next_for_boards(&bs);
    let one = bs.first().filter(|_| !many);
    if app.g.json {
        return match one {
            Some(b) => app.out.json(&json!({ "board": b, "next": next })),
            None => app.out.json(&json!({ "boards": bs, "next": next })),
        };
    }
    let now = Utc::now();
    let lines = match one {
        Some(b) => board::render_board(b, now, &app.out),
        None => board::render_boards(&bs, now, &app.out),
    };
    for line in lines {
        app.out.say(&line);
    }
    app.out.next(&next);
    Ok(())
}

/// The `→` command over several boards: the first that needs attention (triage, done, save), else
/// opening the most recently touched project anywhere. Commands name `-i` when more than one board
/// is shown.
fn next_for_boards(bs: &[model::Board]) -> String {
    let many = bs.len() > 1;
    let calm = |n: &str| n.starts_with("projectash open ") || n.starts_with("projectash new ");
    let nexts: Vec<String> = bs.iter().map(|b| board::next_for_board(b, many)).collect();
    if let Some(n) = nexts.iter().find(|n| !calm(n)) {
        return n.clone();
    }
    let newest = |b: &model::Board| {
        b.spaces
            .iter()
            .flat_map(|s| s.projects.iter().map(|p| p.touched))
            .max()
    };
    let fallback = if bs.is_empty() {
        "projectash instance ls"
    } else {
        "projectash new NAME REPO"
    };
    bs.iter()
        .zip(nexts)
        .filter_map(|(b, n)| newest(b).map(|t| (t, n)))
        .max_by_key(|(t, _)| *t)
        .map_or_else(|| fallback.to_string(), |(_, n)| n)
}
