//! docs/json.md: every documented `--json` output parses as one object with the documented keys.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::common::Env;
use crate::common::ws::{brain, hand_workspace};

/// Space `demo` over repo `app`, project `fix-x`, a global learning and a brain commit.
/// Returns (env, the space's code root, fix-x's workspace).
fn setup() -> (Env, PathBuf, PathBuf) {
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
    (env, code, ws)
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
        .unwrap_or_else(|| panic!("not an object: {v}"))
        .keys()
        .map(String::as_str)
        .collect();
    k.sort_unstable();
    k
}

/// Every documented read command, run in fix-x's workspace, with its top-level keys. Each has `next`.
#[test]
fn json_documented_top_level_keys() {
    let (env, _, ws) = setup();
    let cases: &[(&[&str], &[&str])] = &[
        (&["instance", "ls"], &["instances", "next"]),
        (&["space", "ls"], &["next", "spaces"]),
        (&["-s", "demo", "repo", "ls"], &["next", "repos"]),
        (&["-s", "demo", "repo", "ls", "--names"], &["next", "repos"]),
        (&["blueprint", "ls"], &["blueprints", "next"]),
        (&["status", "--no-fetch"], &["next", "project"]),
        (&["ls"], &["next", "projects"]),
        (&["ls", "--stale"], &["next", "projects"]),
        (&["ls", "--names"], &["next", "projects"]),
        (&["ls", "--archived"], &["archived", "next"]),
        (&["log"], &["entries", "next"]),
        (&["recall", "cargo"], &["hits", "next", "topics"]),
        (
            &["context", "--explain"],
            &[
                "budget_kb",
                "files",
                "next",
                "over_budget_bytes",
                "section_bytes",
                "size",
                "topics",
                "workflows",
            ],
        ),
        (&["board"], &["board", "next"]),
        (&["board", "--all"], &["boards", "next"]),
        (&["--no-fetch"], &["next", "project"]),
        (&["--no-fetch", "resume"], &["next", "resume"]),
        (&["doctor"], &["checks", "next"]),
        (&["gc"], &["applied", "gc", "next"]),
        (&["triage"], &["next", "prompt"]),
    ];
    for (args, want) in cases {
        let v = json(&env, &ws, args);
        assert_eq!(keys(&v), *want, "{args:?}");
    }
}

/// Nothing set up: no boards, and `next` is setup.
#[test]
fn json_summary_before_setup() {
    let env = Env::new();
    let v = json(&env, &env.home, &[]);
    assert_eq!(
        v,
        serde_json::json!({ "boards": [], "next": "projectash setup" })
    );
}

/// triage's prompt is the text view's, and `next` names the brain by its absolute path.
#[test]
fn json_triage() {
    let (env, _, ws) = setup();
    let v = json(&env, &ws, &["triage"]);
    let text = env.run_in(&ws, &["triage"]);
    let prompt = v["prompt"].as_str().unwrap();
    assert!(text.starts_with(prompt), "{v}\n{text}");
    assert_eq!(
        v["next"],
        format!(
            "open {} in your agent tool and paste this",
            brain(&env).canonicalize().unwrap().display()
        )
    );
}

/// The no-argument summary outside a workspace: the space's board in its root, else the instance's.
#[test]
fn json_summary_outside_a_workspace_is_a_board() {
    let (env, code, _) = setup();
    for dir in [&code, &env.home] {
        let v = json(&env, dir, &[]);
        assert_eq!(keys(&v), ["board", "next"], "{}", dir.display());
    }
}

#[test]
fn json_documented_row_keys() {
    let (env, _, ws) = setup();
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
        (
            &["context", "--explain"],
            "files",
            &["inlined", "layer", "part", "path", "size"],
        ),
    ];
    for (args, list, want) in cases {
        assert_eq!(first(args, list), *want, "{args:?} {list}[0]");
    }
}

#[test]
fn json_documented_project_keys() {
    let (env, _, ws) = setup();
    let project = [
        "assignment",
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
        "blockers",
        "branch",
        "dirty",
        "diverged",
        "in_review_ref",
        "local_only",
        "merged",
        "op",
        "path",
        "pr",
        "present",
        "repo",
        "rewritten",
        "tip",
        "unpushed",
    ];
    let v = json(&env, &ws, &["status", "--no-fetch"]);
    assert_eq!(keys(&v["project"]), project);
    assert_eq!(keys(&v["project"]["repos"][0]), repo);
    let ls = json(&env, &ws, &["ls"]);
    assert_eq!(keys(&ls["projects"][0]), project);

    let board = ["brain", "instance", "spaces"];
    let b = json(&env, &ws, &["board"]);
    assert_eq!(keys(&b["board"]), board);
    let space = &b["board"]["spaces"][0];
    assert_eq!(
        keys(space),
        ["name", "overlaps", "projects", "repos", "root", "synced"]
    );
    assert_eq!(keys(&space["projects"][0]), project);
    assert_eq!(
        keys(&b["board"]["brain"]),
        [
            "import_batches",
            "inbox",
            "inbox_oldest",
            "over_budget",
            "root",
            "unpushed"
        ]
    );
    let all = json(&env, &ws, &["board", "--all"]);
    assert_eq!(keys(&all["boards"][0]), board);

    let r = json(&env, &ws, &["--no-fetch", "resume"]);
    assert_eq!(
        keys(&r["resume"]),
        [
            "commits",
            "earlier",
            "handoff",
            "inbox",
            "next_steps",
            "notes_file",
            "project",
            "status",
            "warnings"
        ]
    );
    assert_eq!(keys(&r["resume"]["project"]), project);
}

#[test]
fn json_names_lists_are_plain_strings() {
    let (env, _, ws) = setup();
    let v = json(&env, &ws, &["-s", "demo", "repo", "ls", "--names"]);
    assert_eq!(v["repos"], serde_json::json!(["app"]));
    assert!(v["next"].is_null(), "{v}");
    let v = json(&env, &ws, &["ls", "--names"]);
    assert_eq!(v["projects"], serde_json::json!(["fix-x"]));
    assert!(v["next"].is_null(), "{v}");
}

#[test]
fn json_log_scope_is_null_when_absent() {
    let (env, _, ws) = setup();
    let b = brain(&env);
    fs::write(b.join("global/rules.md"), "- be kind\n").expect("write rules");
    env.git(&b, &["add", "-A"]);
    env.git(&b, &["commit", "-q", "-m", "save: sync"]);
    let v = json(&env, &ws, &["log"]);
    assert!(v["entries"][0]["scope"].is_null(), "{v}");
    assert_eq!(v["entries"][1]["scope"], "global");
}

#[test]
fn json_paths_are_absolute() {
    let (env, _, ws) = setup();
    let abs = |v: &Value, what: &str| {
        let s = v
            .as_str()
            .unwrap_or_else(|| panic!("{what}: not a string: {v}"));
        assert!(Path::new(s).is_absolute(), "{what}: {s}");
    };
    let v = json(&env, &ws, &["instance", "ls"]);
    abs(&v["instances"][0]["path"], "instance ls");
    let v = json(&env, &ws, &["space", "ls"]);
    abs(&v["spaces"][0]["root"], "space ls");
    let v = json(&env, &ws, &["status", "--no-fetch"]);
    abs(&v["project"]["repos"][0]["path"], "status");
    let v = json(&env, &ws, &["board"]);
    abs(&v["board"]["spaces"][0]["root"], "board space");
    abs(&v["board"]["brain"]["root"], "board brain");
    let v = json(&env, &ws, &["--no-fetch", "resume"]);
    abs(&v["resume"]["project"]["repos"][0]["path"], "resume");
    let v = json(&env, &ws, &["context", "--explain"]);
    abs(&v["files"][0]["path"], "context --explain");
}
