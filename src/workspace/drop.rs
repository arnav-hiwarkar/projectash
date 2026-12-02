//! `drop REPO [--force]`: take one repo out of the current project (SPEC §7.2). Locks: brain, then
//! workspace, both held through the removal, the project.toml edit and the refresh. No hook runs.
//! Safety (§7.6, without the review exception): gather, check, recheck, preserve, then remove the
//! worktree. The branch stays in the mirror: drop never deletes branches.

use anyhow::{Result, anyhow};

use super::{Project, refresh};
use crate::cli::DropArgs;
use crate::config::{self, Name};
use crate::locate::App;
use crate::model::{self, Cleanup};
use crate::{brain, error, git, lock, paths};

pub fn drop(app: &App, a: &DropArgs) -> Result<()> {
    let name = app.project_name(None)?;
    let inst = app.instance()?;
    let brain_lock = lock::brain(&inst.root)?;
    let space = inst.space(&app.space()?.name)?;
    let mut p = Project::load(&space, &name)?;
    let r = &a.repo;
    if !p.cfg.repos.contains_key(r) {
        return Err(error::usage(format!(
            "{r} is not in {name} (repos: {}) → projectash status",
            repo_list(&p)
        )));
    }
    if p.cfg.repos.len() == 1 {
        return Err(error::usage(format!(
            "{r} is the last repo of {name}; to finish the project: projectash done {name}"
        )));
    }
    let ws_lock = lock::workspace(&space.name, &p.name)?;
    refresh::guard(&p.ws)?;

    let s = model::repo_state(&space, &p, r, None)?;
    if let Err(why) = model::is_safe_to_remove(&s, Cleanup::Drop) {
        let list = why
            .iter()
            .map(|w| format!("  {r}: {w}"))
            .collect::<Vec<_>>()
            .join("\n");
        if !a.force {
            return Err(error::safety(format!(
                "drop refused; nothing was removed:\n{list}\n→ push first, or projectash drop {r} --force"
            )));
        }
        app.out.say(&format!("drop --force will remove:\n{list}"));
        if app.ask.interactive
            && !app
                .ask
                .confirm(&format!("Remove {r} anyway?"), Some(false), "--force")?
        {
            app.out.say("nothing was removed");
            return Ok(());
        }
    }

    model::recheck(&s)?;
    let mirror = space.mirror(r);
    let kept = model::preserve(&mirror, &p.name, r, &s.path)?;
    if s.present {
        let path = s.path.display().to_string();
        git::run(&mirror, ["worktree", "remove", "--force", &path])?;
    } else {
        git::run(&mirror, ["worktree", "prune"])?;
    }

    let file = p.dir.join("project.toml");
    config::edit(&file, |doc| {
        doc.get_mut("repos")
            .and_then(|t| t.as_table_like_mut())
            .ok_or_else(|| {
                anyhow!(
                    "repos in {} is not a table; fix the file by hand",
                    file.display()
                )
            })?
            .remove(r);
        Ok(())
    })?;
    p.cfg.repos.remove(r);
    refresh(app, inst, &space, &p)?;
    brain::commit(&brain_lock, inst, &format!("drop({}): {r}", p.name))?;
    std::mem::drop(ws_lock);
    std::mem::drop(brain_lock);

    let branch = s.branch.as_deref().unwrap_or("(detached)");
    app.out.say(&format!(
        "dropped {r} from {name}; removed {}",
        paths::contract(&s.path)
    ));
    match kept {
        Some(at) => app.out.say(&format!(
            "branch {branch} kept in the mirror; HEAD kept as {at}"
        )),
        None => app.out.say(&format!("branch {branch} kept in the mirror")),
    }
    app.out.next("projectash status");
    Ok(())
}

fn repo_list(p: &Project) -> String {
    p.cfg
        .repos
        .keys()
        .map(Name::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
