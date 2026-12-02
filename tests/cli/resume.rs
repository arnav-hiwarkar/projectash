//! `resume [NAME]` (SPEC §10.6): the session brief over a real `new` workspace.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::common::{Env, redact_ages};

/// A space `demo` with repo `app` and a project `fix-x` made by `new`. Returns (env, workspace).
fn setup() -> (Env, PathBuf) {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    (env, code.join("work/fix-x"))
}

/// One local commit on the project branch and a note in Status.
fn work(env: &Env, ws: &Path) {
    let app = ws.join("app");
    fs::write(app.join("fix.txt"), "fixed\n").unwrap();
    env.git(&app, &["add", "fix.txt"]);
    env.git(&app, &["commit", "-q", "-m", "fix the crash"]);
    env.run_in(ws, &["note", "--section", "status", "crash reproduced"]);
}

#[test]
fn resume_snapshot() {
    let (env, ws) = setup();
    work(&env, &ws);
    let out = env.run_in(&ws, &["--no-fetch", "resume"]);
    insta::assert_snapshot!(redact_ages(&env.redact(&out)));
}

#[test]
fn resume_json() {
    let (env, ws) = setup();
    work(&env, &ws);
    let out = env.run_in(&ws, &["--json", "--no-fetch", "resume"]);
    let v: Value = serde_json::from_str(&out).expect("resume --json");
    let r = &v["resume"];
    assert_eq!(r["project"]["name"], "fix-x");
    assert_eq!(r["project"]["repos"][0]["ahead"], 1);
    assert!(
        r["status"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().contains("crash reproduced")),
        "{v}"
    );
    assert_eq!(r["commits"]["app"], serde_json::json!(["fix the crash"]));
    assert!(r["next_steps"].is_array() && r["inbox"].is_array() && r["warnings"].is_array());
    assert!(
        v["next"].as_str().unwrap().starts_with("projectash "),
        "{v}"
    );
}

#[test]
fn resume_by_name_from_outside() {
    let (env, ws) = setup();
    work(&env, &ws);
    env.run_in(
        &ws,
        &[
            "learn",
            "--to",
            "space",
            "the cache key must include the arch",
        ],
    );
    let out = env.run(&["-s", "demo", "--no-fetch", "resume", "fix-x"]);
    assert!(out.starts_with("# fix-x · demo\n"), "{out}");
    assert!(out.contains("- fix the crash"), "{out}");
    assert!(
        out.contains("## Inbox from this project") && out.contains("from=fix-x"),
        "{out}"
    );
}

#[test]
fn resume_warns_behind_base() {
    let (env, ws) = setup();
    env.commit_to("app", "main", "other.txt", "upstream\n");
    // Make the last fetch stale so resume fetches the mirror.
    fs::remove_file(env.home.join(".local/state/projectash/fetch.toml")).ok();
    let out = env.run_in(&ws, &["resume"]);
    assert!(out.contains("## Warnings"), "{out}");
    assert!(
        out.contains("- app is 1 behind main → projectash update"),
        "{out}"
    );
}

#[test]
fn resume_no_fetch_makes_no_gh_calls() {
    let (env, ws) = setup();
    let before = env.gh_calls().len();
    env.run_in(&ws, &["--no-fetch", "resume"]);
    assert_eq!(env.gh_calls().len(), before, "{:?}", env.gh_calls());
}

/// gh installed but not logged in: `resume` prints its brief and one short warning.
#[test]
fn resume_without_gh_login_warns_once() {
    let env = Env::new();
    let code = env.github_space("demo", &[("app", &[]), ("lib", &[])]);
    env.run(&["new", "fix-x", "app", "lib"]);
    let ws = code.join("work/fix-x");
    work(&env, &ws);
    env.gh_logged_out();
    let out = env.cmd().current_dir(&ws).arg("resume").output().unwrap();
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(!env.gh_calls().is_empty());
    let warnings: Vec<&str> = stderr.lines().filter(|l| l.contains("warning")).collect();
    assert_eq!(
        warnings,
        ["warning: gh isn't logged in; PR info skipped → gh auth login"],
        "{stderr}"
    );
    assert!(!stderr.contains("To get started"), "{stderr}");
    assert!(stdout.contains("crash reproduced"), "{stdout}");
}
