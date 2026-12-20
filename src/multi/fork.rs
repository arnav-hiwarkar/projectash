//! `fork [NEW] [--open]` (SPEC §8.5) and `review REPO PR [--open]` (SPEC §8.4): both make a project
//! with `workspace::spawn`, from the parent's local heads or from a PR's head.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::Local;
use serde_json::Value;

use super::fmt::{fork_name, review_name};
use crate::cli::{ForkArgs, ReviewArgs};
use crate::config::Name;
use crate::context::repo_slug;
use crate::locate::App;
use crate::memory::brief::fork_notes;
use crate::workspace::{NewSpec, Project, Start, Via, launch, name_taken, refresh, spawn};
use crate::{blueprint, brain, error, gh, git, lock, paths};

/// `fork [NEW] [--open]`: a sibling of the current project, its branches started from the parent's.
pub fn fork(app: &App, a: &ForkArgs) -> Result<()> {
    let inst = app.instance()?;
    let space = app.space()?;
    let parent = app.loc()?.project.clone().ok_or_else(|| {
        error::usage("fork needs a project: run it inside a project's workspace, or pass -C DIR")
    })?;
    let pp = Project::load(space, &parent)?;
    let repos: Vec<Name> = pp.cfg.repos.keys().cloned().collect();
    let name = match &a.new {
        Some(n) => n.clone(),
        None => fork_name(&parent, |n| name_taken(space, &repos, n))
            .parse()
            .map_err(error::usage)?,
    };
    let mut starts = BTreeMap::new();
    for (r, x) in &pp.cfg.repos {
        let mirror = space.mirror(r);
        let head = git::rev(&mirror, &format!("refs/heads/{}", x.branch))?.with_context(|| {
            format!(
                "{r}: {parent}'s branch {} is not in {}; rebuild it first → projectash open {parent}",
                x.branch,
                paths::contract(&mirror)
            )
        })?;
        starts.insert(r.clone(), Start::At(head));
    }
    let spec = NewSpec {
        name: name.clone(),
        repos,
        deps: false,
        blueprint: blueprint::find(inst, Some(space), &pp.cfg.blueprint)?,
        branch: Some(name.to_string()),
        bases: pp
            .cfg
            .repos
            .iter()
            .map(|(r, x)| (r.clone(), x.base.clone()))
            .collect(),
        starts,
        forked_from: Some(parent.clone()),
        extra_vars: Vec::new(),
        reuse_branch: false,
        via: Via::Fork,
    };
    let p = spawn(app, inst, space, &spec)?;

    let l = lock::brain(&inst.root)?;
    let space = inst.space(&space.name)?;
    let ws_lock = lock::workspace(&space.name, &p.name)?;
    let date = Local::now().format("%Y-%m-%d").to_string();
    let parent_notes = pp.dir.join("notes.md");
    let notes = match std::fs::read_to_string(&parent_notes) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(e).with_context(|| {
                format!(
                    "cannot read {}; check its permissions",
                    paths::contract(&parent_notes)
                )
            });
        }
    };
    let history = parent_notes
        .strip_prefix(&inst.root)
        .unwrap_or(&parent_notes)
        .display()
        .to_string();
    brain::write(
        &l,
        &p.dir.join("notes.md"),
        &fork_notes(&name, &parent, &date, &notes, &history, &ws_forms(&pp.ws)),
    )?;
    let rules = pp.dir.join("rules.md");
    if rules.is_file() {
        let text = std::fs::read_to_string(&rules)
            .with_context(|| format!("cannot read {}", rules.display()))?;
        brain::write(&l, &p.dir.join("rules.md"), &text)?;
    }
    copy_workflows(&l, &pp.dir.join("workflows"), &p.dir.join("workflows"))?;
    blueprint::copy_knowledge(&l, &pp.dir, &p.dir)?;
    refresh(app, inst, &space, &p)?;
    brain::commit(&l, inst, &format!("fork({name}): from {parent}"))?;
    drop(ws_lock);
    drop(l);

    let branch = p
        .cfg
        .repos
        .values()
        .next()
        .map_or(&*name, |x| x.branch.as_str());
    app.out.say(&format!(
        "to keep this attempt, in a repo folder of {parent}: git merge {branch}"
    ));
    if a.open {
        return launch(app, inst, &p.ws, None);
    }
    app.out.next(&format!("projectash open {name}"));
    Ok(())
}

/// The ways notes may spell `ws`: as stored, canonical (`/private/var/…` on macOS) and `~/…`.
fn ws_forms(ws: &Path) -> Vec<String> {
    let mut forms = vec![ws.display().to_string(), paths::contract(ws)];
    if let Ok(c) = ws.canonicalize() {
        forms.push(c.display().to_string());
        forms.push(paths::contract(&c));
    }
    forms.sort();
    forms.dedup();
    forms
}

/// Make the child's project workflows the parent's: the blueprint's copies are replaced by the
/// parent's current ones, edits and deletions included (exec bits kept).
fn copy_workflows(l: &lock::BrainLock, from: &Path, to: &Path) -> Result<()> {
    if to.is_dir() {
        std::fs::remove_dir_all(to)
            .with_context(|| format!("cannot replace {}; check its permissions", to.display()))?;
    }
    if !from.is_dir() {
        return Ok(());
    }
    let (files, exec) = blueprint::read_tree(from)?;
    for (rel, text) in files {
        let path = to.join(&rel);
        brain::write(l, &path, &text)?;
        if exec.contains(&rel) {
            blueprint::set_exec(&path)?;
        }
    }
    Ok(())
}

/// PR metadata for the review blueprint: (title, author login, url).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PrMeta {
    pub title: String,
    pub author: String,
    pub url: String,
}

/// `gh pr view --json title,author,url` output; missing fields are empty.
pub fn parse_pr_view(json: &str) -> Result<PrMeta> {
    let v: Value = serde_json::from_str(json)
        .context("could not parse `gh pr view --json` output; check that gh is up to date")?;
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Ok(PrMeta {
        title: s(&v["title"]),
        author: s(&v["author"]["login"]),
        url: s(&v["url"]),
    })
}

/// The review blueprint's PR variables. Without gh's details the title falls back to `<repo>#<pr>` and
/// `pr_line` leaves out the missing author and URL.
pub fn pr_vars(repo: &Name, pr: u64, meta: PrMeta) -> Vec<(String, String)> {
    let mut line = format!("{repo}#{pr}");
    if !meta.author.is_empty() {
        line.push_str(&format!(" by {}", meta.author));
    }
    if !meta.url.is_empty() {
        line.push_str(&format!(" · {}", meta.url));
    }
    let title = if meta.title.is_empty() {
        format!("{repo}#{pr}")
    } else {
        meta.title
    };
    vec![
        ("pr".into(), pr.to_string()),
        ("pr_title".into(), title),
        ("pr_author".into(), meta.author),
        ("pr_url".into(), meta.url),
        ("pr_line".into(), line),
    ]
}

/// `review REPO PR [--open]`: project `review-<repo>-<pr>` on the PR's head; `-2`, `-3`… when that name,
/// or its branch, is taken (a review made again after `done` keeps its unmerged local branch).
pub fn review(app: &App, a: &ReviewArgs) -> Result<()> {
    let inst = app.instance()?;
    let space = app.space()?;
    let Some(rc) = space.cfg.repos.get(&a.repo) else {
        return Err(error::usage(format!(
            "unknown repo '{}' in space {} → projectash repo ls",
            a.repo, space.name
        )));
    };
    let repos = [a.repo.clone()];
    let first = review_name(&a.repo, a.pr);
    let taken = |n: &str| name_taken(space, &repos, n);
    let name: Name = if taken(&first) {
        fork_name(&first, taken)
    } else {
        first
    }
    .parse()
    .map_err(error::usage)?;
    let meta = if gh::available() {
        app.out.step(&format!("reading PR #{} from GitHub…", a.pr));
        let slug = repo_slug(&rc.url);
        let pr = a.pr.to_string();
        let args = [
            "pr",
            "view",
            &pr,
            "--repo",
            &slug,
            "--json",
            "title,author,url",
        ];
        match gh::run(&space.dir, args).and_then(|o| parse_pr_view(&o.unwrap_or_default())) {
            Ok(m) => m,
            Err(e) => {
                app.out.warn(&format!(
                    "{}; the notes start without the PR's details",
                    git::first_line(&e)
                ));
                PrMeta::default()
            }
        }
    } else {
        PrMeta::default()
    };
    let spec = NewSpec {
        name: name.clone(),
        repos: repos.to_vec(),
        deps: false,
        blueprint: blueprint::find(inst, Some(space), "review")?,
        branch: None,
        bases: BTreeMap::new(),
        starts: BTreeMap::from([(a.repo.clone(), Start::Pr(a.pr))]),
        forked_from: None,
        extra_vars: pr_vars(&a.repo, a.pr, meta),
        reuse_branch: false,
        via: Via::Review,
    };
    let p = spawn(app, inst, space, &spec)?;
    if a.open {
        return launch(app, inst, &p.ws, None);
    }
    app.out.next(&format!("projectash open {name}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pr_view_fields() {
        let m = parse_pr_view(
            r#"{"title":"Speed up","author":{"login":"alice"},"url":"https://github.com/o/r/pull/7"}"#,
        )
        .unwrap();
        assert_eq!(
            m,
            PrMeta {
                title: "Speed up".into(),
                author: "alice".into(),
                url: "https://github.com/o/r/pull/7".into(),
            }
        );
        assert_eq!(parse_pr_view("{}").unwrap(), PrMeta::default());
        assert!(parse_pr_view("nope").is_err());
    }

    #[test]
    fn pr_vars_fall_back_without_details() {
        let app: Name = "app".parse().unwrap();
        let get = |vars: &[(String, String)], k: &str| {
            vars.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        let full = pr_vars(
            &app,
            7,
            PrMeta {
                title: "Speed up".into(),
                author: "alice".into(),
                url: "https://github.com/o/app/pull/7".into(),
            },
        );
        assert_eq!(get(&full, "pr_title"), "Speed up");
        assert_eq!(
            get(&full, "pr_line"),
            "app#7 by alice · https://github.com/o/app/pull/7"
        );
        let bare = pr_vars(&app, 7, PrMeta::default());
        assert_eq!(get(&bare, "pr_title"), "app#7");
        assert_eq!(get(&bare, "pr_line"), "app#7");
        assert_eq!(get(&bare, "pr_author"), "");
    }
}
