//! docs/json.md: every documented `--json` output parses as one object with the documented top-level keys.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::common::Env;
use crate::common::ws::{brain, hand_workspace};

/// Space `demo` over repo `app`, project `fix-x`, a global learning and a brain commit. Returns (env, workspace).
fn setup() -> (Env, PathBuf) {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    let ws = hand_workspace(&env, &code, "demo", "fix-x", &["app"]);
    let b = brain(&env);
    fs::write(
        b.join("global/learnings.md"),
        "- run cargo test before pushing\n",
    )
    .expect("write learnings");
    env.git(&b, &["add", "-A"]);
    env.git(&b, &["commit", "-q", "-m", "learn(global): run cargo test"]);
    (env, ws)
}

fn json(env: &Env, dir: &Path, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend(args);
    let out = env.run_in(dir, &all);
    if std::env::var_os("PROJECTASH_PRINT_JSON").is_some() {
        eprintln!("== {args:?}\n{out}");
    }
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?} --json: {e}\n{out}"))
}

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v
        .as_object()
        .expect("one object per output")
        .keys()
        .map(String::as_str)
        .collect();
    k.sort_unstable();
    k
}

#[test]
fn json_documented_top_level_keys() {
    let (env, ws) = setup();
    let cases: &[(&[&str], &[&str])] = &[
        (&["instance", "ls"], &["instances", "next"]),
        (&["space", "ls"], &["next", "spaces"]),
        (&["-s", "demo", "repo", "ls"], &["next", "repos"]),
        (&["blueprint", "ls"], &["blueprints", "next"]),
        (&["status", "--no-fetch"], &["next", "project"]),
        (&["ls"], &["next", "projects"]),
        (&["ls", "--names"], &["projects"]),
        (&["ls", "--archived"], &["archived", "next"]),
        (&["log"], &["entries"]),
        (&["recall", "cargo"], &["hits"]),
        (&["doctor"], &["checks", "next"]),
    ];
    for (args, want) in cases {
        let v = json(&env, &ws, args);
        assert_eq!(keys(&v), *want, "{args:?}");
    }
}

#[test]
fn json_documented_row_keys() {
    let (env, ws) = setup();
    let first = |args: &[&str], list: &str| -> Vec<String> {
        let v = json(&env, &ws, args);
        let row = &v[list][0];
        let mut k: Vec<String> = row
            .as_object()
            .unwrap_or_else(|| panic!("{args:?}: no {list}[0] in {v}"))
            .keys()
            .cloned()
            .collect();
        k.sort_unstable();
        k
    };
    let cases: &[(&[&str], &str, &[&str])] = &[
        (
            &["instance", "ls"],
            "instances",
            &["default", "exists", "name", "path"],
        ),
        (
            &["space", "ls"],
            "spaces",
            &["default", "name", "projects", "repos", "root"],
        ),
        (
            &["-s", "demo", "repo", "ls"],
            "repos",
            &[
                "default",
                "deps",
                "mirror",
                "name",
                "partial",
                "submodules",
                "url",
            ],
        ),
        (
            &["blueprint", "ls"],
            "blueprints",
            &["description", "kind", "name", "origin", "shadowed"],
        ),
        (&["log"], "entries", &["date", "kind", "scope", "summary"]),
        (
            &["recall", "cargo"],
            "hits",
            &["layer", "line", "path", "text"],
        ),
    ];
    for (args, list, want) in cases {
        assert_eq!(first(args, list), *want, "{args:?} {list}[0]");
    }
}

#[test]
fn json_documented_project_keys() {
    let (env, ws) = setup();
    let project = [
        "blueprint",
        "created",
        "inbox",
        "issues",
        "merged",
        "name",
        "notes_updated",
        "repos",
        "space",
        "stale",
        "touched",
        "update_paused",
    ];
    let repo = [
        "ahead",
        "base",
        "behind",
        "branch",
        "dirty",
        "diverged",
        "local_only",
        "merged",
        "op",
        "path",
        "pr",
        "present",
        "repo",
        "tip",
        "unpushed",
    ];
    let v = json(&env, &ws, &["status", "--no-fetch"]);
    assert_eq!(keys(&v["project"]), project);
    assert_eq!(keys(&v["project"]["repos"][0]), repo);
    let ls = json(&env, &ws, &["ls"]);
    assert_eq!(keys(&ls["projects"][0]), project);
}
