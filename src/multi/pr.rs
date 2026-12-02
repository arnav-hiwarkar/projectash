//! `pr` (SPEC §8.3): push, then open or update one PR per repo ahead of its base, in dependency
//! order, each carrying the managed block that links the set in merge order.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use super::prblock;
use super::push::{PushResult, picked, push_repos};
use crate::cli::PrArgs;
use crate::config::Name;
use crate::gh::{self, GhRepo, OpenPr};
use crate::locate::App;
use crate::workspace::Project;
use crate::{context, git, lock, model, out};

/// A repo `pr` will open or update a PR for.
struct Planned {
    repo: Name,
    path: PathBuf,
    branch: String,
    base: String,
    /// `owner/repo`, for the managed block.
    slug: String,
    /// What every gh call for this repo is pinned to.
    gh_repo: GhRepo,
    /// Verified: same repo, this branch, into this base.
    open: Option<OpenPr>,
}

/// One repo's PR once it exists.
struct Done {
    number: u64,
    url: String,
    body: String,
    draft: bool,
    created: bool,
}

pub fn pr(app: &App, a: &PrArgs) -> Result<()> {
    let name = app.project_name(None)?;
    let space = app.space()?;
    let p = Project::load(space, &name)?;
    if !gh::available() || !gh::authed(&p.ws) {
        bail!("projectash pr needs gh, installed and signed in → gh auth login");
    }
    let _lock = lock::workspace(&space.name, &p.name)?;

    let mut plan = Vec::new();
    for r in picked(space, &p, &a.repos)? {
        let s = model::repo_state(space, &p, &r, None)?;
        if !s.present || s.ahead == 0 {
            continue;
        }
        let branch = model::branch_of(&p, &r);
        let url = &space
            .cfg
            .repos
            .get(&r)
            .with_context(|| {
                format!(
                    "{r} is not in space {}'s space.toml → projectash repo add",
                    space.name
                )
            })?
            .url;
        let gh_repo = gh::GhRepo::from_url(url);
        app.out.step(&format!(
            "looking up the open PR for {r} ({branch} into {}) in {}…",
            s.base, gh_repo.arg
        ));
        let open = gh::pr_open_for(&s.path, &gh_repo, &branch, &s.base)?;
        plan.push(Planned {
            repo: r,
            path: s.path,
            branch,
            base: s.base,
            slug: context::repo_slug(url),
            gh_repo,
            open,
        });
    }
    if plan.is_empty() {
        app.out
            .say("no repo has commits ahead of its base; no PR to open");
        app.out.next("projectash status");
        return Ok(());
    }
    if app.ask.interactive {
        let rows: Vec<Vec<String>> = plan
            .iter()
            .map(|x| {
                let what = if x.open.is_some() { "update" } else { "create" };
                vec![x.repo.to_string(), what.into(), x.base.clone()]
            })
            .collect();
        for line in out::table(&rows) {
            app.out.say(&line);
        }
        if !app
            .ask
            .confirm("Push and open or update these PRs?", Some(true), "-y")?
        {
            app.out.say("stopped; nothing pushed");
            return Ok(());
        }
    }

    let names: Vec<Name> = plan.iter().map(|x| x.repo.clone()).collect();
    let bad: Vec<String> = push_repos(app, space, &p, &names)?
        .into_iter()
        .filter(|(_, r)| !matches!(r, PushResult::Pushed | PushResult::UpToDate))
        .map(|(n, r)| format!("{n}: {}", r.describe()))
        .collect();
    if !bad.is_empty() {
        app.out
            .next("fix the repos above by hand, then: projectash pr");
        bail!(
            "push did not finish, so no PR was touched ({})",
            bad.join("; ")
        );
    }

    // First pass: create the missing PRs in order; each body links the numbers known so far.
    let notes = fs::read_to_string(p.dir.join("notes.md")).unwrap_or_default();
    let mut chain: Vec<(String, Option<u64>)> = plan
        .iter()
        .map(|x| (x.slug.clone(), x.open.as_ref().map(|o| o.number)))
        .collect();
    let mut done = Vec::new();
    for (i, x) in plan.iter().enumerate() {
        let d = match &x.open {
            Some(o) => Done {
                number: o.number,
                url: o.url.clone(),
                body: o.body.clone(),
                draft: o.draft,
                created: false,
            },
            None => {
                let range = format!("origin/{}..HEAD", x.base);
                let log = git::run(&x.path, ["log", "--reverse", "--format=%s", &range])?;
                let subjects: Vec<String> = log.lines().map(String::from).collect();
                let last = subjects.last().map_or("", String::as_str);
                let title = prblock::title(&notes, &p.name, last);
                let body = prblock::body(&prblock::block(&p.name, &chain), &subjects);
                let draft = app.instance()?.cfg.pr.draft;
                app.out.step(&format!(
                    "opening a PR for {} ({} into {})…",
                    x.repo, x.branch, x.base
                ));
                let (number, url) = gh::pr_create(
                    &x.path, &x.gh_repo, &x.branch, &x.base, &title, &body, draft,
                )?;
                chain[i].1 = Some(number);
                Done {
                    number,
                    url,
                    body,
                    draft,
                    created: true,
                }
            }
        };
        done.push(d);
    }

    // Second pass: every number is known; rewrite each managed block, and nothing else.
    let block = prblock::block(&p.name, &chain);
    let mut rows = Vec::new();
    let mut cache = Vec::new();
    for (x, d) in plan.iter().zip(&done) {
        let mut status = if d.created { "created" } else { "unchanged" }.to_string();
        match prblock::with_block(&d.body, &block) {
            Ok(body) if body != d.body => {
                app.out
                    .step(&format!("updating the block in {} #{}…", x.repo, d.number));
                gh::pr_edit_body(&x.path, &x.gh_repo, d.number, &body)?;
                if !d.created {
                    status = "updated".into();
                }
            }
            Ok(_) => {}
            Err(e) => app.out.warn(&format!("{} #{}: {e:#}", x.repo, d.number)),
        }
        if a.ready && d.draft {
            app.out.step(&format!(
                "marking {} #{} ready for review…",
                x.repo, d.number
            ));
            gh::pr_ready(&x.path, &x.gh_repo, d.number)?;
            status.push_str(", ready");
        }
        rows.push(vec![
            x.repo.to_string(),
            format!("#{}", d.number),
            status,
            d.url.clone(),
        ]);
        let pr = gh::pr_for_branch(&app.out, &x.path, &x.gh_repo, &x.branch, &x.base)?;
        cache.push((
            gh::cache_key(&space.mirror(&x.repo), &x.branch, &x.base),
            pr,
        ));
    }
    gh::store(&cache)?;
    for line in out::table(&rows) {
        app.out.say(&line);
    }
    app.out.next("projectash status");
    Ok(())
}
