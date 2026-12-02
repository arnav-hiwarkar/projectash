//! `run`: one command in each repo of the workspace, spawned directly, never through a shell (SPEC §8.1).

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};

use super::{RunResult, any_failed, header, render_summary, topo};
use crate::cli::RunArgs;
use crate::config::Name;
use crate::error;
use crate::locate::{App, Space};
use crate::workspace::Project;

/// The overview workspace (`work/main`, SPEC §7.3): its repos are its subfolders.
const OVERVIEW: &str = "main";

pub fn run(app: &App, a: &RunArgs) -> Result<()> {
    let loc = app.loc()?;
    let (Some(ws), Some(project)) = (&loc.workspace, &loc.project) else {
        return Err(error::usage(
            "no workspace here; cd into one or pass -C → projectash ls",
        ));
    };
    let all = workspace_repos(app.space()?, ws, project)?;
    let repos = pick(&all, &a.repos)?;
    let Some((prog, args)) = a.cmd.split_first() else {
        return Err(error::usage(
            "no command; pass one after -- (projectash run -- CMD)",
        ));
    };
    let results = if a.parallel {
        parallel(app, ws, &repos, prog, args)?
    } else {
        sequential(app, ws, &repos, prog, args, a.keep_going)?
    };
    app.out.say("");
    for line in render_summary(&results) {
        app.out.say(&line);
    }
    if any_failed(&results) {
        let failed: Vec<&str> = results
            .iter()
            .filter(|r| r.code != 0)
            .map(|r| r.repo.as_str())
            .collect();
        let skipped = repos.len() - results.len();
        let rest = if skipped > 0 {
            format!("; {skipped} not run → fix it, or rerun with --keep-going")
        } else {
            " → see its output above".into()
        };
        bail!("failed in {}{rest}", failed.join(", "));
    }
    Ok(())
}

/// A project's repos in dependency order; the overview's subfolders in name order.
fn workspace_repos(space: &Space, ws: &Path, project: &Name) -> Result<Vec<Name>> {
    if &**project == OVERVIEW {
        return subdirs(ws);
    }
    let p = Project::load(space, project)?;
    let names: Vec<Name> = p.cfg.repos.keys().cloned().collect();
    topo(space, &names)
}

/// Subfolders whose names are valid `Name`s (so `.projectash` drops out), sorted.
fn subdirs(dir: &Path) -> Result<Vec<Name>> {
    let rd = std::fs::read_dir(dir).with_context(|| format!("cannot list {}", dir.display()))?;
    let mut out = Vec::new();
    for entry in rd {
        let entry = entry.with_context(|| format!("cannot list {}", dir.display()))?;
        if entry.path().is_dir()
            && let Some(n) = entry.file_name().to_str().and_then(|s| s.parse().ok())
        {
            out.push(n);
        }
    }
    out.sort();
    Ok(out)
}

/// `all` restricted to `only` (in `all`'s order); empty `only` keeps everything. Unknown names are a usage error.
fn pick(all: &[Name], only: &[Name]) -> Result<Vec<Name>> {
    if let Some(bad) = only.iter().find(|n| !all.contains(n)) {
        let known: Vec<&str> = all.iter().map(|n| &**n).collect();
        return Err(error::usage(format!(
            "no repo '{bad}' in this workspace (repos: {}); fix --repos",
            known.join(", ")
        )));
    }
    Ok(all
        .iter()
        .filter(|n| only.is_empty() || only.contains(n))
        .cloned()
        .collect())
}

fn command(ws: &Path, repo: &Name, prog: &OsString, args: &[OsString]) -> Command {
    let mut c = Command::new(prog);
    c.args(args).current_dir(repo_dir(ws, repo));
    c
}

fn repo_dir(ws: &Path, repo: &Name) -> PathBuf {
    ws.join(&**repo)
}

fn result(repo: &Name, start: Instant, status: std::io::Result<i32>) -> RunResult {
    let secs = start.elapsed().as_secs_f64();
    match status {
        Ok(code) => RunResult {
            repo: repo.to_string(),
            code,
            secs,
            err: None,
        },
        Err(e) => RunResult {
            repo: repo.to_string(),
            code: 127,
            secs,
            err: Some(e.to_string()),
        },
    }
}

/// A status's code; killed by a signal counts as 1 (no code to report).
fn code(s: std::process::ExitStatus) -> i32 {
    s.code().unwrap_or(1)
}

/// One repo at a time with inherited stdio; stops at the first failure unless `keep_going`.
fn sequential(
    app: &App,
    ws: &Path,
    repos: &[Name],
    prog: &OsString,
    args: &[OsString],
    keep_going: bool,
) -> Result<Vec<RunResult>> {
    let mut out = Vec::with_capacity(repos.len());
    for repo in repos {
        app.out.say(&header(repo));
        flush()?;
        let start = Instant::now();
        let status = command(ws, repo, prog, args).status().map(code);
        let r = result(repo, start, status);
        if let Some(e) = &r.err {
            eprintln!("{}: {e}", prog.to_string_lossy());
        }
        let failed = r.code != 0;
        out.push(r);
        if failed && !keep_going {
            break;
        }
    }
    Ok(out)
}

/// Every repo at once (max 8 threads), then each repo's buffered output under its header, in order.
fn parallel(
    app: &App,
    ws: &Path,
    repos: &[Name],
    prog: &OsString,
    args: &[OsString],
) -> Result<Vec<RunResult>> {
    let runs: Vec<(RunResult, Option<Output>)> = crate::git::par_map(repos, |repo| {
        let start = Instant::now();
        match command(ws, repo, prog, args).output() {
            Ok(o) => (result(repo, start, Ok(code(o.status))), Some(o)),
            Err(e) => (result(repo, start, Err(e)), None),
        }
    });
    let mut out = Vec::with_capacity(runs.len());
    for (r, o) in runs {
        app.out.say(&header(&r.repo));
        match &o {
            Some(o) => {
                write_all(&mut std::io::stdout(), &o.stdout)?;
                flush()?;
                write_all(&mut std::io::stderr(), &o.stderr)?;
            }
            None => {
                if let Some(e) = &r.err {
                    eprintln!("{}: {e}", prog.to_string_lossy());
                }
            }
        }
        out.push(r);
    }
    Ok(out)
}

fn write_all(w: &mut impl Write, bytes: &[u8]) -> Result<()> {
    w.write_all(bytes)
        .and_then(|()| w.flush())
        .map_err(|e| anyhow!("cannot write the command's output: {e}"))
}

fn flush() -> Result<()> {
    std::io::stdout()
        .flush()
        .context("cannot write to stdout; check the pipe or terminal")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &[&str]) -> Vec<Name> {
        s.iter().map(|n| n.parse().unwrap()).collect()
    }

    #[test]
    fn pick_keeps_workspace_order() {
        let all = names(&["libs", "app", "web"]);
        assert_eq!(
            pick(&all, &names(&["web", "libs"])).unwrap(),
            names(&["libs", "web"])
        );
        assert_eq!(pick(&all, &[]).unwrap(), all);
    }

    #[test]
    fn pick_unknown_lists_repos() {
        let e = pick(&names(&["libs", "app"]), &names(&["nope"])).unwrap_err();
        assert_eq!(
            e.to_string(),
            "no repo 'nope' in this workspace (repos: libs, app); fix --repos"
        );
        assert_eq!(error::exit_code(&e), 2);
    }
}
