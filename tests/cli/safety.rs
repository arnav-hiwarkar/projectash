//! Removal safety (SPEC §7.6–7.7, §22). Each test reproduces one way the old rules let
//! `is_safe_to_remove` pass (or `merged` authorize a branch delete) while work existed nowhere else,
//! through what `status --json` reports: the fields `is_safe_to_remove` judges. `preserve`, `recheck`
//! and `delete_merged_branch` have no command of their own yet; their scenarios (a detached HEAD or
//! reset-away commit kept only by the reflog, a commit made mid-scan) are tested in
//! src/model/safety.rs.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::common::Env;
use crate::common::ws::{self, brain, hand_workspace};

/// A space `demo` over `repos` and a project `fix-x` in it. Returns (env, code root, workspace).
fn setup(repos: &[&str]) -> (Env, PathBuf, PathBuf) {
    let env = Env::new();
    let specs: Vec<(&str, &[&str])> = repos.iter().map(|r| (*r, &[][..])).collect();
    let code = env.github_space("demo", &specs);
    let ws = hand_workspace(&env, &code, "demo", "fix-x", repos);
    (env, code, ws)
}

/// `status --json` in `ws`, plus `extra`.
fn status(env: &Env, ws: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["--json", "status"];
    args.extend(extra);
    serde_json::from_str(&env.run_in(ws, &args)).expect("status --json")
}

fn pr_list(items: &[(&str, &str, &str, bool)]) -> String {
    let items: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, (state, base, head, fork))| {
            json!({
                "number": 80 + i, "url": format!("https://github.com/o/app/pull/{}", 80 + i),
                "state": state, "isDraft": false, "statusCheckRollup": [],
                "headRefOid": head, "baseRefName": base, "isCrossRepository": fork,
            })
        })
        .collect();
    Value::Array(items).to_string()
}

/// `Env::git` with the usual tools on PATH (git's submodule command is a shell script).
fn git_with_tools(env: &Env, dir: &Path, args: &[&str]) {
    let out = std::process::Command::new(env.root.join("bin/git"))
        .env_clear()
        .env("HOME", &env.home)
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", env.root.join("bin").display()),
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn project_toml(env: &Env) -> PathBuf {
    brain(env).join("spaces/demo/projects/fix-x/project.toml")
}

/// Finding: `git cherry` matched patches whitespace-blind, so a branch whose change differs from
/// main's only in indentation counted as merged, and merged overrode "commits exist only here".
#[test]
fn cherry_equivalent_patch_is_not_merged() {
    let (env, code, ws) = setup(&["app"]);
    let app = ws.join("app");
    ws::commit(&env, &app, "f.py", "def f():\n    return 1\n");
    env.commit_to("app", "main", "f.py", "def f():\n  return 1\n");
    ws::fetch(&env, &code, "app");
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(
        (r["ahead"].as_u64(), r["behind"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(r["local_only"], 1);
    assert_eq!(r["merged"], false, "{v:#}");
    assert_ne!(v["next"], "projectash done fix-x");
}

/// Finding: commits made in an initialized submodule and never pushed live in the worktree's git
/// dir and die with it; and `submodule.<name>.ignore = all` hid a dirty submodule from status.
#[test]
fn submodule_work_blocks_removal() {
    let env = Env::new();
    let lib = env.remote("lib");
    let lib_sha = env.git(&env.root.join("remotes/lib.git"), &["rev-parse", "main"]);
    let app_url = env.remote("app");
    // A gitlink + .gitmodules through plumbing (`git submodule add` is a shell script needing sed).
    let scratch = env.root.join("add-submodule");
    env.git(
        &env.root,
        &["clone", "-q", &app_url, &scratch.display().to_string()],
    );
    fs::write(
        scratch.join(".gitmodules"),
        format!("[submodule \"lib\"]\n\tpath = lib\n\turl = {lib}\n"),
    )
    .unwrap();
    env.git(
        &scratch,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{lib_sha},lib"),
        ],
    );
    env.git(&scratch, &["add", ".gitmodules"]);
    env.git(&scratch, &["commit", "-q", "-m", "add lib"]);
    env.git(&scratch, &["push", "-q", "origin", "HEAD:main"]);
    let code = env.github_space("demo", &[("app", &[])]);
    let ws = hand_workspace(&env, &code, "demo", "fix-x", &["app"]);
    let app = ws.join("app");
    git_with_tools(&env, &app, &["submodule", "update", "--init", "-q"]);

    // A commit in the submodule, recorded and pushed in the superproject, but not on lib's remote.
    ws::commit(&env, &app.join("lib"), "lib.txt", "mine\n");
    env.git(&app, &["add", "lib"]);
    env.git(&app, &["commit", "-q", "-m", "bump lib"]);
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/fix-x"]);
    ws::fetch(&env, &code, "app");
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(
        (r["dirty"].as_u64(), r["local_only"].as_u64()),
        (Some(0), Some(0))
    );
    assert_eq!(
        r["blockers"],
        json!(["submodule lib: 1 commits not on its remote"]),
        "{v:#}"
    );

    // Config that tells status to ignore the submodule doesn't hide its new file.
    env.git(&app, &["config", "submodule.lib.ignore", "all"]);
    fs::write(app.join("lib/scratch.txt"), "x").unwrap();
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["dirty"], 1, "{v:#}");
    assert_eq!(
        r["blockers"],
        json!([
            "submodule lib: 1 dirty files",
            "submodule lib: 1 commits not on its remote"
        ]),
        "{v:#}"
    );
}

/// Finding: user git config (status.showUntrackedFiles = no) and index flags (assume-unchanged,
/// skip-worktree) hid changed files from the dirty check.
#[test]
fn git_config_cannot_hide_dirty_files() {
    let (env, _code, ws) = setup(&["app"]);
    let app = ws.join("app");
    env.git(&app, &["config", "status.showUntrackedFiles", "no"]);
    fs::write(app.join("new.txt"), "n").unwrap();
    let v = status(&env, &ws, &["--no-fetch"]);
    assert_eq!(v["project"]["repos"][0]["dirty"], 1, "{v:#}");

    ws::commit(&env, &app, "b.txt", "b\n");
    env.git(&app, &["update-index", "--assume-unchanged", "README.md"]);
    env.git(&app, &["update-index", "--skip-worktree", "b.txt"]);
    fs::write(app.join("README.md"), "changed\n").unwrap();
    fs::write(app.join("b.txt"), "changed\n").unwrap();
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    // Status can't see these changes; the index flags say they're hidden.
    assert_eq!(r["dirty"], 0, "{v:#}");
    assert_eq!(
        r["blockers"],
        json!([
            "1 files marked assume-unchanged",
            "1 files marked skip-worktree"
        ]),
        "{v:#}"
    );
}

/// Finding: a detached HEAD was judged against the project branch's remote, and status suggested a
/// plain push (which pushes nothing from a detached HEAD). Keeping its commits is `preserve`'s job.
#[test]
fn detached_head_is_judged_as_detached() {
    let (env, _code, ws) = setup(&["app"]);
    let app = ws.join("app");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/fix-x"]);
    env.git(&app, &["checkout", "-q", "--detach"]);
    ws::commit(&env, &app, "d.txt", "d\n");
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["branch"], Value::Null);
    assert_eq!(r["unpushed"], Value::Null, "{v:#}");
    assert_eq!(r["local_only"], 1);
    assert_eq!(
        v["next"],
        "app has commits on a detached HEAD: switch it to a branch, then projectash status"
    );
}

/// Status compares against the branch actually checked out, and shows ⇅ when it diverged.
#[test]
fn diverged_branch_shows_and_gets_no_plain_push() {
    let (env, code, ws) = setup(&["app"]);
    let app = ws.join("app");
    ws::commit(&env, &app, "a.txt", "1");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/fix-x"]);
    env.commit_to("app", "fix-x", "theirs.txt", "t");
    ws::commit(&env, &app, "b.txt", "2");
    ws::fetch(&env, &code, "app");
    let out = env.run_in(&ws, &["status", "--no-fetch"]);
    let row: Vec<&str> = out
        .lines()
        .find(|l| l.trim_start().starts_with("app "))
        .unwrap()
        .split_whitespace()
        .collect();
    assert_eq!(row[..4], ["app", "fix-x", "2", "⇅"], "{out}");
    assert!(
        out.contains("→ app has diverged from origin/fix-x: reconcile it, then projectash push"),
        "{out}"
    );

    // On another branch: judged against that branch's remote (none), not fix-x's.
    env.git(&app, &["checkout", "-q", "-b", "side"]);
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["branch"], "side");
    assert_eq!(
        (r["unpushed"].clone(), r["diverged"].clone()),
        (Value::Null, json!(false)),
        "{v:#}"
    );
}

/// Finding: gh's PR for a same-named branch into another base, or from a fork, counted as this
/// branch's merge.
#[test]
fn pr_into_another_base_or_from_a_fork_is_not_merged() {
    let (env, _code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh(
        "pr list",
        &pr_list(&[
            ("MERGED", "release", &tip, false),
            ("MERGED", "main", &tip, true),
        ]),
        0,
    );
    let v = status(&env, &ws, &[]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["pr"], Value::Null, "{v:#}");
    assert_eq!(r["merged"], false);
    let calls = env.gh_calls();
    assert!(
        calls[0].starts_with("pr list --head fix-x --base main "),
        "{calls:?}"
    );
}

/// Finding: the PR cache was keyed by branch only, so a merged PR looked up for one base was read
/// back after the base changed.
#[test]
fn cached_pr_for_another_base_is_not_reused() {
    let (env, code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh("pr list", &pr_list(&[("MERGED", "main", &tip, false)]), 0);
    assert_eq!(
        status(&env, &ws, &[])["project"]["repos"][0]["merged"],
        true
    );

    env.commit_to("app", "dev", "d.txt", "d");
    ws::fetch(&env, &code, "app");
    let toml = fs::read_to_string(project_toml(&env)).unwrap();
    fs::write(
        project_toml(&env),
        toml.replace("base = \"main\"", "base = \"dev\""),
    )
    .unwrap();
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["base"], "dev");
    assert_eq!(r["pr"], Value::Null, "{v:#}");
    assert_eq!(r["merged"], false);
}

/// Finding: any `refs/projectash/pr/*` (another project's, or a stale one) counted as "on origin".
/// Now only a review project's own PR ref counts, and only for done (`in_review_ref`).
#[test]
fn review_refs_count_only_for_their_own_review_project() {
    let (env, code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.git(
        &code.join("repos/app.git"),
        &["update-ref", "refs/projectash/pr/7", &tip],
    );
    let r = status(&env, &ws, &["--no-fetch"])["project"]["repos"][0].clone();
    assert_eq!(
        (r["local_only"].as_u64(), r["in_review_ref"].as_bool()),
        (Some(1), Some(false))
    );

    let toml = fs::read_to_string(project_toml(&env)).unwrap();
    fs::write(project_toml(&env), format!("{toml}pr = 8\n")).unwrap();
    let r = status(&env, &ws, &["--no-fetch"])["project"]["repos"][0].clone();
    assert_eq!(r["in_review_ref"], false, "another PR's ref");
    fs::write(project_toml(&env), format!("{toml}pr = 7\n")).unwrap();
    let r = status(&env, &ws, &["--no-fetch"])["project"]["repos"][0].clone();
    assert_eq!(
        (r["local_only"].as_u64(), r["in_review_ref"].as_bool()),
        (Some(1), Some(true))
    );
}

/// Finding: a branch whose reflog had more than one entry and nothing ahead counted as merged, so
/// work reset away (still in the reflog) looked finished and its branch deletable.
#[test]
fn reset_away_work_is_not_merged() {
    let (env, _code, ws) = setup(&["app"]);
    let app = ws.join("app");
    ws::commit(&env, &app, "a.txt", "1");
    env.git(&app, &["reset", "-q", "--hard", "origin/main"]);
    let v = status(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["ahead"], 0);
    assert_eq!(r["merged"], false, "{v:#}");
    assert_eq!(v["project"]["merged"], false);
    assert_eq!(v["next"], "projectash resume");
    let ls = env.run(&["-s", "demo", "ls"]);
    assert!(ls.contains("no changes") && !ls.contains("merged"), "{ls}");
}

/// Finding: concurrent refreshes each read prs.json, merged their own entries and wrote it back,
/// dropping each other's. The cache is now locked across read-merge-write.
#[test]
fn concurrent_refreshes_keep_every_pr_cache_entry() {
    let env = Env::new();
    let code = env.github_space("demo", &[("app", &[])]);
    let names: Vec<String> = (0..8).map(|i| format!("p{i}")).collect();
    let wss: Vec<PathBuf> = names
        .iter()
        .map(|n| hand_workspace(&env, &code, "demo", n, &["app"]))
        .collect();
    // Every gh call takes the same time, so the processes reach the cache write together.
    let gh = env.root.join("bin/gh");
    fs::write(
        &gh,
        "#!/bin/sh\nPATH=/usr/bin:/bin\nsleep 0.3\necho '[{\"number\":1,\"url\":\"u\",\"state\":\"OPEN\",\"baseRefName\":\"main\",\"headRefOid\":\"x\"}]'\n",
    )
    .unwrap();
    for round in 0..3 {
        let cache = env.home.join(".local/state/projectash/prs.json");
        let _ = fs::remove_file(&cache);
        std::thread::scope(|s| {
            for w in &wss {
                s.spawn(|| env.run_in(w, &["status"]));
            }
        });
        let v: Value = serde_json::from_str(&fs::read_to_string(&cache).unwrap()).unwrap();
        let keys = v.as_object().map_or(0, |o| o.len());
        assert_eq!(keys, names.len(), "round {round}: {v:#}");
    }
}
