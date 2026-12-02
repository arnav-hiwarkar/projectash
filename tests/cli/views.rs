//! M2b: status and ls over hand-built workspaces (tests/common/ws.rs), merged detection (SPEC §7.7).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::common::ws::{self, hand_workspace};
use crate::common::{Env, redact_ages};

/// A space `demo` over `repos` and a project `fix-x` in it. Returns (env, code root, workspace).
fn setup(repos: &[&str]) -> (Env, PathBuf, PathBuf) {
    let env = Env::new();
    let specs: Vec<(&str, &[&str])> = repos.iter().map(|r| (*r, &[][..])).collect();
    let code = env.github_space("demo", &specs);
    let ws = hand_workspace(&env, &code, "demo", "fix-x", repos);
    (env, code, ws)
}

fn status(env: &Env, ws: &Path, extra: &[&str]) -> String {
    let mut args = vec!["status"];
    args.extend(extra);
    env.run_in(ws, &args)
}

fn json_of(env: &Env, ws: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["--json"];
    args.extend(extra);
    serde_json::from_str(&status(env, ws, &args)).expect("status --json")
}

/// The cells of the table row for `first`.
fn row<'a>(out: &'a str, first: &str) -> Vec<&'a str> {
    out.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|cells| cells.first() == Some(&first))
        .unwrap_or_else(|| panic!("no row for {first} in:\n{out}"))
}

fn pr_json(state: &str, head: &str) -> String {
    format!(
        r#"[{{"number":88,"url":"https://github.com/o/app/pull/88","state":"{state}","isDraft":false,"baseRefName":"main",
        "statusCheckRollup":[{{"conclusion":"SUCCESS","status":"COMPLETED"}}],"headRefOid":"{head}"}}]"#
    )
}

#[test]
fn status_clean_snapshot() {
    let (env, _code, ws) = setup(&["app", "lib"]);
    let out = status(&env, &ws, &["--no-fetch"]);
    insta::assert_snapshot!(redact_ages(&env.redact(&out)));
}

#[test]
fn status_counts_ahead_behind_dirty() {
    let (env, code, ws) = setup(&["app"]);
    let app = ws.join("app");
    ws::commit(&env, &app, "a.txt", "1");
    ws::commit(&env, &app, "b.txt", "2");
    env.commit_to("app", "main", "other.txt", "x");
    ws::fetch(&env, &code, "app");
    fs::write(app.join("untracked.txt"), "u").unwrap();
    let out = status(&env, &ws, &["--no-fetch"]);
    assert_eq!(
        row(&out, "app"),
        ["app", "fix-x", "2", "1", "●", "1", "—"],
        "{out}"
    );
    assert!(
        out.contains("→ app is 1 behind main: projectash update"),
        "{out}"
    );
}

#[test]
fn status_shows_pr_from_gh() {
    let (env, _code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh("pr list", &pr_json("OPEN", &tip), 0);
    let out = status(&env, &ws, &[]);
    assert_eq!(
        row(&out, "app"),
        [
            "app", "fix-x", "1", "0", "clean", "#88", "open", "✓", "checks"
        ],
        "{out}"
    );
    let calls = env.gh_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(
        calls[0].starts_with("pr list --head fix-x --base main --state all --limit 100 --json "),
        "{calls:?}"
    );
    assert!(calls[0].ends_with(" --repo acme/app"), "{calls:?}");
}

#[test]
fn status_json() {
    let (env, _code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    let v = json_of(&env, &ws, &["--no-fetch"]);
    let p = &v["project"];
    assert_eq!(p["name"], "fix-x");
    assert_eq!(p["space"], "demo");
    assert_eq!(p["blueprint"], "fix");
    assert_eq!(p["merged"], false);
    let r = &p["repos"][0];
    assert_eq!(r["repo"], "app");
    assert_eq!(r["present"], true);
    assert_eq!(r["branch"], "fix-x");
    assert_eq!(r["tip"], tip.as_str());
    assert_eq!(r["base"], "main");
    assert_eq!(
        (r["ahead"].as_u64(), r["behind"].as_u64()),
        (Some(1), Some(0))
    );
    assert_eq!(r["unpushed"], Value::Null);
    assert_eq!(r["local_only"], 1);
    assert_eq!(r["dirty"], 0);
    assert_eq!(r["pr"], Value::Null);
    assert_eq!(v["next"], "projectash push");
}

#[test]
fn status_rebase_in_progress() {
    let (env, code, ws) = setup(&["app"]);
    let app = ws.join("app");
    ws::commit(&env, &app, "README.md", "mine\n");
    env.commit_to("app", "main", "README.md", "theirs\n");
    ws::fetch(&env, &code, "app");
    assert!(!ws::git_status(&env, &app, &["rebase", "origin/main"]));
    let out = status(&env, &ws, &["--no-fetch"]);
    assert!(out.contains("rebase in progress"), "{out}");
    assert!(
        out.contains("→ finish the rebase in app, then: projectash status"),
        "{out}"
    );
    let v = json_of(&env, &ws, &["--no-fetch"]);
    assert_eq!(v["project"]["repos"][0]["op"], "rebase");
}

#[test]
fn status_missing_worktree_next_open() {
    let (env, _code, ws) = setup(&["app", "lib"]);
    fs::remove_dir_all(ws.join("lib")).unwrap();
    let out = status(&env, &ws, &["--no-fetch"]);
    assert!(row(&out, "lib").contains(&"missing"), "{out}");
    assert_eq!(row(&out, "app")[4], "clean", "{out}");
    assert!(out.contains("→ projectash open fix-x"), "{out}");
}

#[test]
fn merged_by_merge() {
    let (env, code, ws) = setup(&["app"]);
    let app = ws.join("app");
    ws::commit(&env, &app, "a.txt", "1");
    ws::merge_pr(&env, &code, &app, "app");
    let v = json_of(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(
        (r["ahead"].as_u64(), r["merged"].as_bool()),
        (Some(0), Some(true))
    );
    assert_eq!(v["project"]["merged"], true);
    assert_eq!(v["next"], "projectash done fix-x");
}

/// A rebase merge leaves no ancestry, and `git cherry` is no evidence (SPEC §22): merged only by the PR.
#[test]
fn merged_by_rebase_needs_the_pr() {
    let (env, code, ws) = setup(&["app"]);
    let app = ws.join("app");
    ws::commit(&env, &app, "feature.txt", "f\n");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/tmp"]);
    env.commit_to("app", "main", "other.txt", "x\n");
    // Rebase-merge on the remote: cherry-pick onto main, then delete the PR branch.
    let url = format!("file://{}", env.root.join("remotes/app.git").display());
    let scratch = env.root.join("rebase-merge");
    env.git(
        &env.root,
        &["clone", "-q", &url, &scratch.display().to_string()],
    );
    env.git(&scratch, &["cherry-pick", "origin/tmp"]);
    env.git(&scratch, &["push", "-q", "origin", "main", ":tmp"]);
    ws::fetch(&env, &code, "app");
    let v = json_of(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(
        (r["ahead"].as_u64(), r["behind"].as_u64()),
        (Some(1), Some(2))
    );
    // The local commit exists nowhere on origin; its patch in main proves nothing.
    assert_eq!(r["local_only"], 1);
    assert_eq!(r["merged"], false, "{v:#}");
    let tip = r["tip"].as_str().unwrap().to_string();
    env.gh("pr list", &pr_json("MERGED", &tip), 0);
    let v = json_of(&env, &ws, &[]);
    assert_eq!(v["project"]["repos"][0]["merged"], true, "{v:#}");
    assert_eq!(v["next"], "projectash done fix-x");
}

#[test]
fn merged_by_gh_squash() {
    let (env, _code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh("pr list", &pr_json("MERGED", &tip), 0);
    let v = json_of(&env, &ws, &[]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["pr"]["state"], "merged");
    assert_eq!(
        (r["local_only"].as_u64(), r["merged"].as_bool()),
        (Some(1), Some(true))
    );
    assert_eq!(v["next"], "projectash done fix-x");
}

#[test]
fn merged_pr_with_new_local_commits_is_unsafe() {
    let (env, _code, ws) = setup(&["app"]);
    let app = ws.join("app");
    let old = ws::commit(&env, &app, "a.txt", "1");
    ws::commit(&env, &app, "b.txt", "2");
    env.gh("pr list", &pr_json("MERGED", &old), 0);
    let v = json_of(&env, &ws, &[]);
    let r = &v["project"]["repos"][0];
    assert_eq!(r["pr"]["state"], "merged");
    // The PR merged an older tip: no evidence for the new commit, so not merged and not safe.
    assert_eq!(r["merged"], false, "{v:#}");
    assert_eq!(r["local_only"], 2);
    assert_eq!(v["project"]["merged"], false);
    assert_ne!(v["next"], "projectash done fix-x");
}

#[test]
fn fresh_branch_not_merged() {
    let (env, _code, ws) = setup(&["app"]);
    let v = json_of(&env, &ws, &["--no-fetch"]);
    let r = &v["project"]["repos"][0];
    assert_eq!(
        (r["ahead"].as_u64(), r["merged"].as_bool()),
        (Some(0), Some(false))
    );
    assert_eq!(v["project"]["merged"], false);
    assert_eq!(v["next"], "projectash resume");
}

#[test]
fn status_no_fetch_uses_cache() {
    let (env, _code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh("pr list", &pr_json("OPEN", &tip), 0);
    status(&env, &ws, &[]);
    assert_eq!(env.gh_calls().len(), 1);
    let out = status(&env, &ws, &["--no-fetch"]);
    assert_eq!(env.gh_calls().len(), 1, "--no-fetch called gh");
    assert!(row(&out, "app").contains(&"#88"), "{out}");
    assert!(env.home.join(".local/state/projectash/prs.json").is_file());
}

fn set_stale_days(env: &Env, days: u32) {
    let file = ws::brain(env).join("projectash.toml");
    let text = fs::read_to_string(&file).unwrap();
    let text = text
        .lines()
        .map(|l| {
            if l.starts_with("stale_days") {
                format!("stale_days = {days}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&file, text).unwrap();
}

#[test]
fn ls_columns_names_archived_stale() {
    let (env, code, _ws) = setup(&["app"]);
    let done = hand_workspace(&env, &code, "demo", "done-y", &["app"]);
    ws::commit(&env, &done.join("app"), "d.txt", "1");
    ws::merge_pr(&env, &code, &done.join("app"), "app");
    let archive = ws::brain(&env).join("spaces/demo/projects/_archive");
    fs::create_dir_all(archive.join("2026-01-02-gone")).unwrap();
    fs::create_dir_all(archive.join("2026-03-04-later")).unwrap();

    let out = env.run(&["-s", "demo", "ls"]);
    assert_eq!(
        row(&out, "project"),
        [
            "project",
            "blueprint",
            "repos",
            "↑",
            "local",
            "PRs",
            "touched"
        ],
        "{out}"
    );
    let d = row(&out, "done-y");
    assert_eq!(d[..6], ["done-y", "fix", "1", "0", "clean", "✓"], "{out}");
    assert!(out.contains("→ done"), "{out}");
    // A fresh branch has no changes; it is never "merged" (SPEC §7.7).
    assert_eq!(
        row(&out, "fix-x")[..7],
        ["fix-x", "fix", "1", "0", "clean", "no", "changes"]
    );
    assert!(out.ends_with("→ projectash done done-y\n"), "{out}");

    assert_eq!(env.run(&["-s", "demo", "ls", "--names"]), "done-y\nfix-x\n");
    let arch = env.run(&["-s", "demo", "ls", "--archived"]);
    assert!(
        arch.starts_with("2026-03-04-later\n2026-01-02-gone\n"),
        "{arch}"
    );

    // --stale keeps merged rows, and stale ones once stale_days says so.
    let stale = env.run(&["-s", "demo", "ls", "--stale"]);
    assert!(
        stale.contains("done-y") && !stale.contains("fix-x"),
        "{stale}"
    );
    set_stale_days(&env, 0);
    let stale = env.run(&["-s", "demo", "ls", "--stale"]);
    assert!(row(&stale, "fix-x").contains(&"stale"), "{stale}");
    assert!(stale.contains("done-y"), "{stale}");
}

#[test]
fn ls_makes_no_gh_calls() {
    let (env, _code, ws) = setup(&["app"]);
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh("pr list", &pr_json("OPEN", &tip), 0);
    env.run(&["-s", "demo", "ls"]);
    env.run(&["-s", "demo", "ls", "--json"]);
    assert!(env.gh_calls().is_empty(), "{:?}", env.gh_calls());
}

#[test]
fn ls_json() {
    let (env, _code, ws) = setup(&["app"]);
    ws::commit(&env, &ws.join("app"), "a.txt", "1");
    let v: Value = serde_json::from_str(&env.run(&["-s", "demo", "ls", "--json"])).unwrap();
    assert_eq!(v["projects"].as_array().map(Vec::len), Some(1));
    assert_eq!(v["projects"][0]["name"], "fix-x");
    assert_eq!(v["projects"][0]["repos"][0]["ahead"], 1);
    assert_eq!(v["next"], "projectash open fix-x");
}

#[test]
fn ls_names_without_gathering() {
    let (env, _code, ws) = setup(&["app"]);
    // Not a git checkout: gathering this repo fails, so a plain ls skips the project with a warning.
    fs::remove_dir_all(ws.join("app")).unwrap();
    fs::create_dir_all(ws.join("app")).unwrap();
    assert_eq!(env.run(&["-s", "demo", "ls", "--names"]), "fix-x\n");
    let out = env.cmd().args(["-s", "demo", "ls"]).output().unwrap();
    assert!(out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("skipping project fix-x"), "{err}");
}

#[test]
fn ls_empty_next_suggests_new() {
    let env = Env::new();
    env.space("demo", &[("app", &[])]);
    let out = env.run(&["-s", "demo", "ls"]);
    assert_eq!(out, "no projects in demo\n→ projectash new NAME REPO\n");
    let v: Value = serde_json::from_str(&env.run(&["-s", "demo", "ls", "--json"])).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"projects": [], "next": "projectash new NAME REPO"})
    );
}

/// Median wall time of `projectash <args>` in `dir` over 7 runs.
fn median_ms(env: &Env, dir: &Path, args: &[&str]) -> u128 {
    let mut t: Vec<u128> = (0..7)
        .map(|_| {
            let start = std::time::Instant::now();
            env.run_in(dir, args);
            start.elapsed().as_millis()
        })
        .collect();
    t.sort();
    t[3]
}

/// Targets: status over 5 repos without gh < 150 ms; ls over 50 projects < 300 ms.
/// `cargo test --release --test cli perf_status_ls -- --ignored --nocapture`
#[test]
#[ignore]
fn perf_status_ls() {
    let repos = ["r1", "r2", "r3", "r4", "r5"];
    let (env, code, ws) = setup(&repos);
    for r in repos {
        ws::commit(&env, &ws.join(r), "a.txt", "1");
    }
    let status = median_ms(&env, &ws, &["status", "--no-fetch"]);
    for i in 0..49 {
        let p = format!("p{i:02}");
        let w = hand_workspace(&env, &code, "demo", &p, &["r1"]);
        if i % 2 == 0 {
            ws::commit(&env, &w.join("r1"), "b.txt", "2");
        }
    }
    let ls = median_ms(&env, &env.home, &["-s", "demo", "ls"]);
    eprintln!("status (5 repos, --no-fetch): {status} ms; ls (50 projects): {ls} ms");
}

/// Where the mirror of `repo` has `origin/main`.
fn mirror_main(env: &Env, code: &Path, repo: &str) -> String {
    env.git(
        &code.join(format!("repos/{repo}.git")),
        &["rev-parse", "refs/remotes/origin/main"],
    )
}

#[test]
fn status_and_board_fetch_stale_mirrors_ls_does_not() {
    let (env, code, ws) = setup(&["app"]);
    let before = mirror_main(&env, &code, "app");
    let upstream = env.commit_to("app", "main", "other.txt", "x");
    let stale = || fs::remove_file(env.home.join(".local/state/projectash/fetch.toml")).ok();

    stale();
    env.run(&["-s", "demo", "ls"]);
    status(&env, &ws, &["--no-fetch"]);
    env.run(&["--no-fetch", "board"]);
    assert_eq!(mirror_main(&env, &code, "app"), before, "fetched anyway");

    let out = status(&env, &ws, &[]);
    assert_eq!(mirror_main(&env, &code, "app"), upstream);
    assert_eq!(row(&out, "app")[3], "1", "{out}");

    let next = env.commit_to("app", "main", "more.txt", "y");
    stale();
    env.run(&["board"]);
    assert_eq!(mirror_main(&env, &code, "app"), next);
}

#[test]
fn quiet_keeps_view_rows() {
    let (env, _code, ws) = setup(&["app"]);
    let out = status(&env, &ws, &["-q", "--no-fetch"]);
    assert_eq!(row(&out, "app")[..2], ["app", "fix-x"], "{out}");
    assert!(!out.contains('→'), "{out}");
    let out = env.run(&["-q", "-s", "demo", "ls"]);
    assert_eq!(row(&out, "fix-x")[0], "fix-x", "{out}");
    assert!(!out.contains('→'), "{out}");
    let out = env.run(&["-q", "--no-fetch", "board"]);
    assert!(out.contains("fix-x"), "{out}");
    assert!(!out.contains('→'), "{out}");
    let v = json_of(&env, &ws, &["-q", "--no-fetch"]);
    assert_eq!(v["project"]["name"], "fix-x");
    assert!(v["next"].is_string());
}

/// stdout and stderr of a successful run in `dir`.
fn run_both(env: &Env, dir: &Path, args: &[&str]) -> (String, String) {
    let out = env.cmd().current_dir(dir).args(args).output().unwrap();
    let (o, e) = (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    assert!(out.status.success(), "{args:?}\n{o}\n{e}");
    (o, e)
}

/// A repo that isn't on github.com (here file://) has no PRs to ask gh about.
#[test]
fn status_never_asks_gh_about_non_github_repos() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    let ws = hand_workspace(&env, &code, "demo", "fix-x", &["app"]);
    ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh("pr list", &pr_json("OPEN", "x"), 0);
    let (out, err) = run_both(&env, &ws, &["status"]);
    assert_eq!(env.gh_calls(), Vec::<String>::new());
    assert_eq!(row(&out, "app")[5], "—", "{out}");
    assert!(!err.contains("gh"), "{err}");
}

/// gh installed but not logged in: one short warning for the whole view, rows still printed.
#[test]
fn status_without_gh_login_warns_once() {
    let (env, _code, ws) = setup(&["app", "lib"]);
    ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh_logged_out();
    let (out, err) = run_both(&env, &ws, &["status"]);
    assert_eq!(env.gh_calls().len(), 2);
    let warnings: Vec<&str> = err.lines().filter(|l| l.contains("warning")).collect();
    assert_eq!(
        warnings,
        ["warning: gh isn't logged in; PR info skipped → gh auth login"],
        "{err}"
    );
    assert!(
        !err.contains("To get started") && !err.contains("pr list"),
        "{err}"
    );
    assert_eq!(row(&out, "app")[..4], ["app", "fix-x", "1", "0"], "{out}");
    assert!(row(&out, "lib").len() > 1, "{out}");
}

/// Any other gh failure: one line with gh's first stderr line, never the command.
#[test]
fn status_gh_failure_warns_one_line() {
    let (env, _code, ws) = setup(&["app", "lib"]);
    fs::write(
        env.root.join("bin/gh"),
        "#!/bin/sh\necho 'HTTP 502: Bad Gateway' >&2\necho 'more detail' >&2\nexit 1\n",
    )
    .unwrap();
    let (_out, err) = run_both(&env, &ws, &["status"]);
    let warnings: Vec<&str> = err.lines().filter(|l| l.contains("warning")).collect();
    assert_eq!(
        warnings,
        ["warning: gh failed (HTTP 502: Bad Gateway); PR info may be stale"],
        "{err}"
    );
    assert!(
        !err.contains("more detail") && !err.contains("pr list"),
        "{err}"
    );
}
