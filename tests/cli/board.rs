//! M6: `board [--all]` and the no-argument summary (SPEC §6, §11.4).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::common::ws::{self, brain, hand_workspace};
use crate::common::{Env, redact_ages};

/// Space `alpha` (repo app) with project `fix-x` merged into main, space `beta` (repo lib) with project
/// `wip` one commit ahead and one dirty file. Returns (env, alpha's code root, fix-x's workspace).
fn two_spaces() -> (Env, PathBuf, PathBuf) {
    let env = Env::new();
    let alpha = env.space("alpha", &[("app", &[])]);
    let beta = env.space("beta", &[("lib", &[])]);
    let fix = hand_workspace(&env, &alpha, "alpha", "fix-x", &["app"]);
    let app = fix.join("app");
    ws::commit(&env, &app, "a.txt", "1");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    ws::fetch(&env, &alpha, "app");
    let wip = hand_workspace(&env, &beta, "beta", "wip", &["lib"]);
    ws::commit(&env, &wip.join("lib"), "b.txt", "1");
    fs::write(wip.join("lib/scratch.txt"), "x").unwrap();
    (env, alpha, fix)
}

/// An inbox line dated `days_ago` days before today (UTC, as the brain line counts).
fn inbox(env: &Env, days_ago: i64, text: &str) {
    let d = chrono::Utc::now().date_naive() - chrono::Duration::days(days_ago);
    let path = brain(env).join("inbox.md");
    let mut s = fs::read_to_string(&path).unwrap_or_default();
    s.push_str(&format!(
        "- [{}] to=global · {text}\n",
        d.format("%Y-%m-%d")
    ));
    fs::write(path, s).unwrap();
}

fn json_in(env: &Env, dir: &Path, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend(args);
    serde_json::from_str(&env.run_in(dir, &all)).expect("--json output")
}

fn space_names(board: &Value) -> Vec<&str> {
    board["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect()
}

#[test]
fn board_snapshot() {
    let (env, _, _) = two_spaces();
    inbox(&env, 3, "prefer small PRs");
    let out = env.run(&["board"]);
    insta::assert_snapshot!(redact_ages(&env.redact(&out)));
}

#[test]
fn board_json() {
    let (env, _, _) = two_spaces();
    let v = json_in(&env, &env.home, &["board"]);
    let b = &v["board"];
    assert_eq!(b["instance"], "main");
    assert_eq!(space_names(b), ["alpha", "beta"]);
    let alpha = &b["spaces"][0];
    assert_eq!(alpha["repos"], 1);
    assert!(alpha["synced"].is_string(), "{alpha}");
    assert_eq!(alpha["projects"][0]["name"], "fix-x");
    assert_eq!(alpha["projects"][0]["merged"], true);
    assert_eq!(b["spaces"][1]["projects"][0]["merged"], false);
    assert_eq!(b["brain"]["inbox"], 0);
    assert_eq!(b["brain"]["unpushed"], 0);
    assert_eq!(v["next"], "projectash done fix-x -s alpha");
}

#[test]
fn board_brain_line_parts() {
    let env = Env::new();
    env.space("alpha", &[]);
    let b = brain(&env);
    let bare = env.bare("brain");
    env.git(&b, &["add", "-A"]);
    env.git(&b, &["commit", "-q", "--allow-empty", "-m", "setup"]);
    env.git(&b, &["remote", "add", "origin", &bare]);
    env.git(&b, &["push", "-q", "-u", "origin", "HEAD"]);
    let out = env.run(&["board"]);
    assert!(out.contains("brain ~/projectash: ok\n"), "{out}");

    inbox(&env, 5, "one");
    inbox(&env, 1, "two");
    let batch = b.join("spaces/alpha/imported/2026-01-01");
    fs::create_dir_all(&batch).unwrap();
    fs::write(batch.join("CLAUDE.md"), "# imported\n").unwrap();
    fs::write(b.join("rules.md"), "x".repeat(5 * 1024)).unwrap();
    env.git(&b, &["add", "-A"]);
    env.git(&b, &["commit", "-q", "-m", "work"]);
    let out = env.run(&["board"]);
    assert!(
        out.contains(
            "brain ~/projectash: inbox 2 (oldest 5d) · 1 import batch · 1 file over budget · 1 commit unpushed\n"
        ),
        "{out}"
    );
    assert!(out.ends_with("→ projectash triage\n"), "{out}");
    let v = json_in(&env, &env.home, &["board"]);
    let h = &v["board"]["brain"];
    assert_eq!(
        (h["inbox"].as_u64(), h["import_batches"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(h["unpushed"], 1);
    assert_eq!(h["over_budget"].as_array().unwrap().len(), 1);
}

#[test]
fn board_all_instances() {
    let (env, _, _) = two_spaces();
    env.run(&["init", "~/team", "--name", "team"]);
    let ops = env.root.join("code/ops");
    env.run(&[
        "-i",
        "team",
        "space",
        "new",
        "ops",
        "--root",
        &ops.display().to_string(),
    ]);
    let out = env.run(&["board", "--all"]);
    let heads: Vec<&str> = out
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(' '))
        .collect();
    assert_eq!(
        heads,
        ["main", "team", "→ projectash done fix-x -s alpha -i main"],
        "{out}"
    );
    assert!(out.contains("\n  ops "), "{out}");

    let v = json_in(&env, &env.home, &["board", "--all"]);
    let bs = v["boards"].as_array().unwrap();
    assert_eq!(bs.len(), 2);
    assert_eq!(bs[1]["instance"], "team");
    assert_eq!(space_names(&bs[1]), ["ops"]);

    // Without --all, only the located instance.
    let v = json_in(&env, &env.home, &["board"]);
    assert_eq!(v["board"]["instance"], "main");
}

#[test]
fn board_makes_no_gh_calls() {
    let (env, alpha, _) = two_spaces();
    env.run(&["board"]);
    env.run(&["board", "--all"]);
    env.run_in(&alpha, &[]);
    env.run(&[]);
    assert_eq!(env.gh_calls(), Vec::<String>::new());
}

#[test]
fn summary_in_workspace_is_status() {
    let (env, _, fix) = two_spaces();
    let dir = fix.join("app");
    let summary = env.run_in(&dir, &["--no-fetch"]);
    let status = env.run_in(&dir, &["status", "--no-fetch"]);
    assert_eq!(summary, status);
    let v = json_in(&env, &dir, &["--no-fetch"]);
    assert_eq!(v["project"]["name"], "fix-x");
}

#[test]
fn summary_in_space_root_is_space_board() {
    let (env, alpha, _) = two_spaces();
    let out = env.run_in(&alpha, &[]);
    assert!(out.starts_with("alpha "), "{out}");
    assert!(!out.contains("beta"), "{out}");
    assert!(out.ends_with("→ projectash done fix-x -s alpha\n"), "{out}");
    let v = json_in(&env, &alpha, &[]);
    assert_eq!(space_names(&v["board"]), ["alpha"]);

    // The overview workspace work/main counts as the space root.
    let main = alpha.join("work/main");
    fs::create_dir_all(&main).unwrap();
    let v = json_in(&env, &main, &[]);
    assert_eq!(space_names(&v["board"]), ["alpha"]);
}

#[test]
fn summary_elsewhere_is_board() {
    let (env, _, _) = two_spaces();
    let summary = env.run(&[]);
    let board = env.run(&["board"]);
    assert_eq!(summary, board);
    let v = json_in(&env, &env.home, &[]);
    assert_eq!(space_names(&v["board"]), ["alpha", "beta"]);
}

#[test]
fn summary_without_setup_unchanged() {
    let env = Env::new();
    let out = env.run(&[]);
    assert_eq!(out, "Projectash isn't set up yet.\n→ projectash setup\n");
}
