//! Generated workspace files (SPEC §4.6, §10.2, §10.3) and the `context` and `path` commands.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use super::Project;
use crate::brain::{self, Topic};
use crate::cli::{ContextArgs, PathArgs};
use crate::config::{Name, WorkspaceToml};
use crate::context::{self, ContextInput, Rendered, RepoRow};
use crate::locate::{App, Instance, Space};
use crate::lock;
use crate::out;
use crate::paths;
use crate::{error, git};

/// Write every generated file of `p`'s workspace: `.projectash/workspace.toml`, the `notes.md` and `brain`
/// symlinks, AGENTS.md, `CLAUDE.md -> AGENTS.md` and the workflow skill links. The caller holds the
/// workspace lock. Real files where a link belongs are warned about and left alone.
pub fn refresh(app: &App, inst: &Instance, space: &Space, p: &Project) -> Result<()> {
    let notes = p.dir.join("notes.md");
    let rendered = render(inst, space, p, None)?;
    files(app, inst, space, &p.ws, &p.name, Some(&notes), &rendered)
}

/// The overview's generated files (SPEC §7.3): as `refresh`, for project `main`, without a notes link.
/// The caller holds the workspace lock.
pub fn refresh_main(app: &App, inst: &Instance, space: &Space, main: &Name) -> Result<()> {
    let rendered = render_main(inst, space, None)?;
    files(
        app,
        inst,
        space,
        &space.workspace(main),
        main,
        None,
        &rendered,
    )
}

fn files(
    app: &App,
    inst: &Instance,
    space: &Space,
    ws: &Path,
    project: &Name,
    notes: Option<&Path>,
    rendered: &Rendered,
) -> Result<()> {
    guard(ws)?;
    let meta = ws.join(".projectash");
    std::fs::create_dir_all(&meta).with_context(|| format!("cannot create {}", meta.display()))?;
    let wt = WorkspaceToml {
        instance: inst.name.clone(),
        space: space.name.clone(),
        project: project.clone(),
    };
    let text = toml::to_string(&wt).context("cannot serialize workspace.toml")?;
    write(&meta.join("workspace.toml"), &text)?;
    if let Some(notes) = notes {
        link(app, notes, &meta.join("notes.md"))?;
    }
    link(app, &inst.root, &meta.join("brain"))?;

    let agents = ws.join("AGENTS.md");
    write(&agents, &rendered.text)?;
    link(app, &agents, &ws.join("CLAUDE.md"))?;

    let wanted: BTreeMap<&str, &Path> = rendered
        .workflows
        .iter()
        .map(|w| (w.wf.name.as_str(), w.wf.dir.as_path()))
        .collect();
    for dir in &inst.cfg.agents.skills_dirs {
        let at = ws.join(dir);
        if !plain_relative(dir) || !inside(ws, &at) {
            app.out.warn(&format!(
                "agents.skills_dirs entry '{dir}' is not a relative path inside the workspace; skipped \
                 (fix it in {})",
                paths::contract(&inst.root.join("projectash.toml"))
            ));
            continue;
        }
        skills(app, inst, &at, &wanted)?;
    }
    Ok(())
}

/// Refuse to write into workspace `ws` when it or its `.projectash` is a symlink (the writes would land
/// elsewhere) or when it lies inside a git work tree (they would land in someone's repo). The caller holds
/// the workspace lock; call before the first write.
pub fn guard(ws: &Path) -> Result<()> {
    for at in [ws.to_path_buf(), ws.join(".projectash")] {
        if at
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(error::safety(format!(
                "{} is a symlink; projectash writes workspaces only into real folders: move the link away, \
                 then run the command again",
                at.display()
            )));
        }
    }
    let Some(probe) = ws.ancestors().find(|a| a.symlink_metadata().is_ok()) else {
        return Ok(());
    };
    let out = git::raw(probe, ["rev-parse", "--is-inside-work-tree"])?;
    if out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "true" {
        let top = git::run(probe, ["rev-parse", "--show-toplevel"]).unwrap_or_default();
        return Err(error::safety(format!(
            "{} is inside the git work tree {top}; move the space's code root (root in space.toml) out of \
             that repo, then run the command again",
            ws.display()
        )));
    }
    Ok(())
}

/// A non-empty relative path without `..`: the only shape an `agents.skills_dirs` entry may have.
fn plain_relative(entry: &str) -> bool {
    !entry.is_empty()
        && Path::new(entry)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// `dir`'s deepest existing ancestor (itself included), resolved through symlinks, lies under `ws`.
/// A dangling symlink on the way counts as outside.
fn inside(ws: &Path, dir: &Path) -> bool {
    let Ok(root) = ws.canonicalize() else {
        return false;
    };
    let mut probe = dir;
    loop {
        if probe.symlink_metadata().is_ok() {
            return probe
                .canonicalize()
                .is_ok_and(|real| real.starts_with(&root));
        }
        match probe.parent() {
            Some(up) => probe = up,
            None => return false,
        }
    }
}

/// Gather the layers and repo rows of `p` and render its AGENTS.md.
fn render(
    inst: &Instance,
    space: &Space,
    p: &Project,
    briefing: Option<String>,
) -> Result<Rendered> {
    let names: Vec<_> = p.cfg.repos.keys().cloned().collect();
    let layers = brain::layers(inst, space, &names, Some(p))?;
    let repos = p
        .cfg
        .repos
        .iter()
        .map(|(name, r)| row(space, name, &r.branch, &r.base))
        .collect();
    Ok(compose(
        inst, space, &p.ws, &p.name, repos, layers, false, briefing,
    ))
}

/// The overview's AGENTS.md: every space repo at its default branch, every repo's layers, no project layer.
fn render_main(inst: &Instance, space: &Space, briefing: Option<String>) -> Result<Rendered> {
    let names: Vec<_> = space.cfg.repos.keys().cloned().collect();
    let layers = brain::layers(inst, space, &names, None)?;
    let repos = space
        .cfg
        .repos
        .iter()
        .map(|(name, c)| row(space, name, "", &c.default))
        .collect();
    Ok(compose(
        inst,
        space,
        &space.workspace(&super::main_name()?),
        "main",
        repos,
        layers,
        true,
        briefing,
    ))
}

fn row(space: &Space, name: &Name, branch: &str, base: &str) -> RepoRow {
    RepoRow {
        folder: name.to_string(),
        slug: space
            .cfg
            .repos
            .get(name)
            .map_or_else(|| name.to_string(), |c| context::repo_slug(&c.url)),
        branch: branch.to_string(),
        base: base.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn compose(
    inst: &Instance,
    space: &Space,
    ws: &Path,
    project: &str,
    repos: Vec<RepoRow>,
    layers: Vec<brain::Layer>,
    overview: bool,
    briefing: Option<String>,
) -> Rendered {
    let skills_dir = inst
        .cfg
        .agents
        .skills_dirs
        .iter()
        .find(|d| plain_relative(d) && inside(ws, &ws.join(d)))
        .cloned()
        .unwrap_or_else(|| ".claude/skills".into());
    context::render(&ContextInput {
        project: project.to_string(),
        space: space.name.to_string(),
        brain: paths::contract(&inst.root),
        repos,
        space_repos: space.cfg.repos.keys().cloned().collect(),
        layers,
        skills_dir,
        budget_bytes: inst.cfg.budget.context_kb as usize * 1024,
        overview,
        briefing,
    })
}

fn write(path: &Path, text: &str) -> Result<()> {
    craft_atomic::atomic_write(path, text.as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))
}

/// Make `at` a symlink to `target`, replacing a symlink that points elsewhere. A real file or folder
/// at `at` is never touched: warn and skip.
fn link(app: &App, target: &Path, at: &Path) -> Result<()> {
    match std::fs::read_link(at) {
        Ok(cur) if cur == target => return Ok(()),
        Ok(_) => std::fs::remove_file(at)
            .with_context(|| format!("cannot replace the symlink {}", at.display()))?,
        Err(_) if at.symlink_metadata().is_ok() => {
            app.out.warn(&format!(
                "{} is a real file, not a link to {}; left alone (move it away and run projectash context)",
                paths::contract(at),
                paths::contract(target)
            ));
            return Ok(());
        }
        Err(_) => {}
    }
    if let Some(dir) = at.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    std::os::unix::fs::symlink(target, at)
        .with_context(|| format!("cannot link {} -> {}", at.display(), target.display()))
}

/// Link `<dir>/<name>` to each wanted workflow folder, then drop links in `dir` that point into the
/// brain but are no longer wanted. Other entries are not ours and stay.
fn skills(app: &App, inst: &Instance, dir: &Path, wanted: &BTreeMap<&str, &Path>) -> Result<()> {
    for (name, target) in wanted {
        if name.is_empty() || name.starts_with('.') || name.contains('/') {
            app.out.warn(&format!(
                "workflow name '{name}' in {} can't be a folder name; not linked (fix its SKILL.md name:)",
                paths::contract(target)
            ));
            continue;
        }
        link(app, target, &dir.join(name))?;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", dir.display())),
    };
    let roots = [
        inst.root.clone(),
        inst.root.canonicalize().unwrap_or_default(),
    ];
    for entry in entries {
        let entry = entry.with_context(|| format!("cannot read {}", dir.display()))?;
        let Ok(target) = std::fs::read_link(entry.path()) else {
            continue;
        };
        let name = entry.file_name();
        let ours = roots
            .iter()
            .any(|r| !r.as_os_str().is_empty() && target.starts_with(r));
        if ours && !name.to_str().is_some_and(|n| wanted.contains_key(n)) {
            std::fs::remove_file(entry.path())
                .with_context(|| format!("cannot remove {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// `projectash context [--print|--explain] [--project P]` (SPEC §10.2). With `--project` it reads the brain
/// only: no workspace, code root, lock or git.
pub fn context(app: &App, a: &ContextArgs) -> Result<()> {
    let loc = app.loc()?;
    let name = match (&a.project, &loc.workspace, &loc.project) {
        (Some(n), _, _) | (None, Some(_), Some(n)) => n.clone(),
        _ => {
            return Err(anyhow!(
                "no workspace here; cd into one or pass -C (to read a project without one: \
                 projectash -s SPACE context --project NAME --print)"
            ));
        }
    };
    let inst = app.instance()?;
    let space = app.space()?;
    // work/main has no project folder: render the overview instead.
    let p = if &*name == "main" {
        None
    } else {
        Some(Project::load(space, &name)?)
    };
    let briefing = a
        .project
        .as_ref()
        .map(|_| format!("projectash -i {} -s {}", inst.name, space.name));
    let rendered = || match &p {
        Some(p) => render(inst, space, p, briefing.clone()),
        None => render_main(inst, space, briefing.clone()),
    };
    if a.print {
        print!("{}", rendered()?.text);
        return Ok(());
    }
    if a.explain {
        let repos: Vec<Name> = match &p {
            Some(p) => p.cfg.repos.keys().cloned().collect(),
            None => space.cfg.repos.keys().cloned().collect(),
        };
        let r = rendered()?;
        return match &briefing {
            Some(cmd) => {
                let next = format!("{cmd} context --project {name} --print");
                explain(app, inst, &r, None, &repos, &next)
            }
            None => {
                let ws = space.workspace(&name);
                explain(app, inst, &r, Some(&ws), &repos, "projectash context")
            }
        };
    }
    let _lock = lock::workspace(&space.name, &name)?;
    match &p {
        Some(p) => refresh(app, inst, space, p)?,
        None => refresh_main(app, inst, space, &name)?,
    }
    let agents = space.workspace(&name).join("AGENTS.md");
    let len = std::fs::metadata(&agents).map_or(0, |m| m.len());
    app.out
        .say(&format!("wrote {} ({})", paths::contract(&agents), kb(len)));
    Ok(())
}

/// A topic's metadata problems, plus each covered path that exists in none of the workspace's repos
/// it could belong to (renamed away, or not created yet). Covers bound to a repo outside the
/// workspace can't be checked here and are skipped.
fn topic_problems(t: &Topic, ws: &Path, repos: &[Name]) -> Vec<String> {
    let mut out = t.problems.clone();
    for c in &t.covers {
        let candidates: Vec<&Name> = match &c.repo {
            Some(r) => repos.iter().filter(|n| ***n == **r).collect(),
            None => repos.iter().collect(),
        };
        if candidates.is_empty() {
            continue;
        }
        let found = candidates.iter().any(|r| {
            let mut at = ws.join(&***r);
            at.extend(&c.prefix);
            at.symlink_metadata().is_ok()
        });
        if !found {
            out.push(format!(
                "covers {}, which is not in this workspace; fix `paths:` if it moved (fine if it is about to be created)",
                c.text
            ));
        }
    }
    out
}

/// `ws` is None for a briefing: covered paths can't be checked, and workflows show their source instead.
fn explain(
    app: &App,
    inst: &Instance,
    r: &Rendered,
    ws: Option<&Path>,
    repos: &[Name],
    next: &str,
) -> Result<()> {
    let excess = r
        .text
        .len()
        .saturating_sub(inst.cfg.budget.context_kb as usize * 1024);
    let problems: Vec<Vec<String>> = r
        .topics
        .iter()
        .map(|(_, t)| match ws {
            Some(ws) => topic_problems(t, ws, repos),
            None => t.problems.clone(),
        })
        .collect();
    if app.out.json {
        let topics: Vec<serde_json::Value> = r
            .topics
            .iter()
            .zip(&problems)
            .map(|((layer, t), problems)| {
                let covers: Vec<&str> = t.covers.iter().map(|c| c.text.as_str()).collect();
                serde_json::json!({
                    "layer": layer.label(),
                    "path": t.path,
                    "title": t.title,
                    "description": t.description,
                    "covers": covers,
                    "size": t.size,
                    "problems": problems,
                })
            })
            .collect();
        let files: Vec<serde_json::Value> = r
            .report
            .iter()
            .map(|e| {
                serde_json::json!({
                    "layer": e.layer.label(),
                    "part": e.part,
                    "path": e.path,
                    "size": e.size,
                    "inlined": e.inlined,
                })
            })
            .collect();
        let workflows: Vec<serde_json::Value> = r
            .workflows
            .iter()
            .map(|w| {
                let overrides: Vec<String> = w.overrides.iter().map(|l| l.label()).collect();
                serde_json::json!({
                    "name": w.wf.name,
                    "layer": w.layer.label(),
                    "overrides": overrides,
                    "path": w.wf.dir.join("SKILL.md"),
                })
            })
            .collect();
        return app.out.json(&serde_json::json!({
            "files": files,
            "workflows": workflows,
            "topics": topics,
            "size": r.text.len(),
            "budget_kb": inst.cfg.budget.context_kb,
            "section_bytes": r.section_bytes,
            "over_budget_bytes": excess,
            "next": next,
        }));
    }
    let mut rows: Vec<Vec<String>> = r
        .report
        .iter()
        .map(|e| {
            vec![
                e.layer.heading(),
                e.part.clone(),
                paths::contract(&e.path),
                kb(e.size),
                if e.inlined { "inlined" } else { "referenced" }.into(),
            ]
        })
        .collect();
    rows.extend(r.topics.iter().map(|(layer, t)| {
        vec![
            layer.heading(),
            "topic".into(),
            paths::contract(&t.path),
            kb(t.size),
            "indexed".into(),
        ]
    }));
    if rows.is_empty() {
        app.out.row("no rules or learnings files yet");
    }
    for line in out::table(&rows) {
        app.out.row(&line);
    }
    rows = r
        .topics
        .iter()
        .zip(&problems)
        .flat_map(|((_, t), ps)| {
            ps.iter()
                .map(|p| vec!["problem".into(), paths::contract(&t.path), p.clone()])
        })
        .collect();
    for line in out::table(&rows) {
        app.out.row(&line);
    }
    rows = r
        .workflows
        .iter()
        .map(|w| {
            let mut row = vec!["workflow".into(), w.wf.name.clone(), w.layer.heading()];
            if ws.is_none() {
                row.push(paths::contract(&w.wf.dir.join("SKILL.md")));
            }
            if !w.overrides.is_empty() {
                let beaten: Vec<String> = w.overrides.iter().map(|l| l.heading()).collect();
                row.push(format!("(overrides {})", beaten.join(", ")));
            }
            row
        })
        .collect();
    for line in out::table(&rows) {
        app.out.row(&line);
    }
    let parts = r
        .section_bytes
        .iter()
        .map(|(k, v)| format!("{k} {v}"))
        .collect::<Vec<_>>();
    app.out
        .row(&format!("rendered bytes  {}", parts.join("  ")));
    if excess > 0 {
        app.out.row(&format!("over budget by {excess} bytes. Keep mandatory rules. Move detail into topics and shorten index descriptions."));
    }
    app.out.row(&format!(
        "total {} of {} KB",
        kb(r.text.len() as u64),
        inst.cfg.budget.context_kb
    ));
    app.out.next(next);
    Ok(())
}

/// Bytes as whole KB, rounded up (`0 KB` only for an empty file).
fn kb(bytes: u64) -> String {
    format!("{} KB", bytes.div_ceil(1024))
}

/// `projectash path [NAME]`: stdout only. NAME's workspace, else the current project's, else the space root.
pub fn path(app: &App, a: &PathArgs) -> Result<()> {
    let space = app.space()?;
    let name = a.name.clone().or_else(|| app.loc().ok()?.project.clone());
    let dir: PathBuf = match &name {
        Some(n) => space.workspace(n),
        None => space.root.clone(),
    };
    if !dir.exists() {
        let fix = match &name {
            Some(n) => format!("projectash open {n}"),
            None => "projectash doctor".into(),
        };
        app.out
            .warn(&format!("{} does not exist → {fix}", paths::contract(&dir)));
    }
    println!("{}", dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kb_rounds_up() {
        assert_eq!(kb(0), "0 KB");
        assert_eq!(kb(1), "1 KB");
        assert_eq!(kb(1024), "1 KB");
        assert_eq!(kb(1025), "2 KB");
    }

    #[test]
    fn skills_dir_entries_confined() {
        for ok in [".claude/skills", "./skills", "a/b"] {
            assert!(plain_relative(ok), "{ok}");
        }
        for bad in ["", "/etc/skills", "../x", "a/../../b", ".claude/.."] {
            assert!(!plain_relative(bad), "{bad}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("ws");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        assert!(inside(&ws, &ws.join(".claude/skills")));
        std::os::unix::fs::symlink(&outside, ws.join(".agents")).unwrap();
        assert!(!inside(&ws, &ws.join(".agents/skills")));
        std::os::unix::fs::symlink(tmp.path().join("nowhere"), ws.join(".dangling")).unwrap();
        assert!(!inside(&ws, &ws.join(".dangling/skills")));
    }
}
