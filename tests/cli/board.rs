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
    ws::merge_pr(&env, &alpha, &app, "app");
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

/// Write `body` as the `## Assignment` of `project`'s notes.md in `space`.
fn assign(env: &Env, space: &str, project: &str, body: &str) {
    let notes = brain(env).join(format!("spaces/{space}/projects/{project}/notes.md"));
    fs::write(
        notes,
        format!("# {project}\n\n## Status\n- started\n\n## Assignment\n{body}\n## Next steps\n"),
    )
    .unwrap();
}

/// Space `alpha` (repos app, lib) with five projects, space `beta` reusing repo name `app`.
fn assigned_spaces() -> Env {
    let env = Env::new();
    let alpha = env.space("alpha", &[("app", &[]), ("lib", &[])]);
    let beta = env.space("beta", &[("app", &[])]);
    for p in ["enc", "dec", "sib", "plain", "bad"] {
        hand_workspace(&env, &alpha, "alpha", p, &["app"]);
    }
    hand_workspace(&env, &beta, "beta", "other", &["app"]);
    fs::create_dir_all(brain(&env).join("spaces/alpha/projects/_archive/2026-01-02-old")).unwrap();
    assign(
        &env,
        "alpha",
        "enc",
        "- Owner: ash\n- Paths: app:src/encode/, lib:docs\n- Depends on: dec, old, typo\n\
         - Acceptance:\n  - cargo test -p app\n  - VT smoke test\n",
    );
    // Nested under enc's app path; lib:src is a sibling of lib:docs.
    assign(
        &env,
        "alpha",
        "dec",
        "- Owner: bo\n- Paths: app:src/encode/vt.rs, lib:src\n",
    );
    // A sibling prefix, not a parent.
    assign(&env, "alpha", "sib", "- Paths: app:src/enc\n");
    assign(
        &env,
        "alpha",
        "bad",
        "- Paths: src/x, nope:y\n- Reviewer: bob\n",
    );
    // Same repo name and path in another space: a different repo.
    assign(&env, "beta", "other", "- Paths: app:src/encode\n");
    env
}

#[test]
fn board_shows_assignments_and_overlaps() {
    let env = assigned_spaces();
    let out = env.run(&["board", "--no-fetch"]);
    let line = |needle: &str| {
        out.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no line with {needle:?} in\n{out}"))
            .to_string()
    };
    assert_eq!(
        line("owner ash").trim(),
        "owner ash · app:src/encode, lib:docs · after dec, old (done), typo (missing)"
    );
    assert_eq!(
        line("accept:").trim(),
        "accept: cargo test -p app; VT smoke test"
    );
    assert_eq!(
        line("overlap").trim(),
        "overlap in app: dec (src/encode/vt.rs) and enc (src/encode)"
    );
    assert_eq!(out.matches("overlap").count(), 1, "{out}");
    assert!(line("names no repo").contains("\"src/x\""), "{out}");
    assert!(
        line("isn't a repo of this space").contains("\"nope\""),
        "{out}"
    );
    assert!(line("unknown field").contains("Reviewer"), "{out}");
    // A project without the section adds no line under its row.
    let plain = out
        .lines()
        .position(|l| l.trim_start().starts_with("plain "))
        .unwrap();
    let next = out.lines().nth(plain + 1).unwrap();
    assert!(
        next.starts_with("  ") && !next.starts_with("      "),
        "{out}"
    );
    assert!(
        out.trim_end().lines().last().unwrap().starts_with("→ "),
        "{out}"
    );
}

#[test]
fn board_json_assignments() {
    let env = assigned_spaces();
    let v = json_in(&env, &env.home, &["board", "--no-fetch"]);
    let alpha = &v["board"]["spaces"][0];
    let project = |name: &str| {
        alpha["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()
            .clone()
    };
    let enc = project("enc");
    assert_eq!(
        enc["assignment"],
        serde_json::json!({
            "owner": "ash",
            "paths": [
                { "repo": "app", "path": "src/encode" },
                { "repo": "lib", "path": "docs" }
            ],
            "depends_on": [
                { "project": "dec", "state": "open" },
                { "project": "old", "state": "done" },
                { "project": "typo", "state": "missing" }
            ],
            "acceptance": ["cargo test -p app", "VT smoke test"],
            "problems": []
        })
    );
    assert_eq!(project("plain")["assignment"], Value::Null);
    assert_eq!(
        project("bad")["assignment"]["problems"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        alpha["overlaps"],
        serde_json::json!([{
            "repo": "app",
            "a": { "project": "dec", "path": "src/encode/vt.rs" },
            "b": { "project": "enc", "path": "src/encode" }
        }])
    );
    assert_eq!(v["board"]["spaces"][1]["overlaps"], serde_json::json!([]));
    // status carries the same assignment.
    let ws = env.root.join("code/alpha/work/enc");
    let s = json_in(&env, &ws, &["status", "--no-fetch"]);
    assert_eq!(s["project"]["assignment"], enc["assignment"]);
}

#[test]
fn merged_and_stale_assignments() {
    let env = assigned_spaces();
    let alpha = env.root.join("code/alpha");
    // dec merges: its work is finished, so it no longer overlaps.
    let app = alpha.join("work/dec/app");
    ws::commit(&env, &app, "d.txt", "1");
    ws::merge_pr(&env, &alpha, &app, "app");
    let out = env.run(&["board", "--no-fetch"]);
    assert!(!out.contains("overlap"), "{out}");

    // Stale projects (stale_days = 0 makes every project stale) keep their assignment and overlaps.
    assign(&env, "alpha", "sib", "- Paths: app:src\n");
    let cfg = brain(&env).join("projectash.toml");
    let text = fs::read_to_string(&cfg).unwrap();
    assert!(text.contains("stale_days = 14"), "{text}");
    fs::write(&cfg, text.replace("stale_days = 14", "stale_days = 0")).unwrap();
    let out = env.run(&["board", "--no-fetch"]);
    let sib = out
        .lines()
        .find(|l| l.trim_start().starts_with("sib "))
        .unwrap();
    assert!(sib.contains("stale"), "{out}");
    assert!(out.contains("owner ash"), "{out}");
    assert!(
        out.contains("overlap in app: enc (src/encode) and sib (src)"),
        "{out}"
    );
}

#[test]
fn unreadable_notes_is_a_problem_not_an_error() {
    let env = assigned_spaces();
    let notes = brain(&env).join("spaces/alpha/projects/plain/notes.md");
    fs::write(&notes, [0xff, 0xfe, b'\n']).unwrap();
    let out = env.run(&["board", "--no-fetch"]);
    assert!(out.contains("cannot read notes.md"), "{out}");
}

#[test]
fn host_assignment_metadata_text_and_json() {
    let env = assigned_spaces();
    assign(
        &env,
        "alpha",
        "sib",
        "- Owner: ash\n- Paths: app:src/enc\n- Host: workstation-a\n- Job ID: job-42\n\
         - Last verified revision: abc1234\n- Outcome: passed\n\
         - Checks:\n  - cargo test -p app\n  - clippy clean\n\
         - Effort: medium\n- Retry: 1 after timeout\n",
    );
    let out = env.run(&["board", "--no-fetch"]);
    assert!(out.contains("owner ash · app:src/enc"), "{out}");
    assert!(
        out.contains(
            "host workstation-a · job job-42 · verified abc1234 · outcome passed · effort medium · retry 1 after timeout"
        ),
        "{out}"
    );
    assert!(
        out.contains("checks: cargo test -p app; clippy clean"),
        "{out}"
    );

    let v = json_in(&env, &env.home, &["board", "--no-fetch"]);
    let alpha = &v["board"]["spaces"][0];
    let project = |name: &str| {
        alpha["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        project("sib")["assignment"],
        serde_json::json!({
            "owner": "ash",
            "paths": [{ "repo": "app", "path": "src/enc" }],
            "depends_on": [],
            "acceptance": [],
            "host": "workstation-a",
            "job_id": "job-42",
            "last_verified_revision": "abc1234",
            "outcome": "passed",
            "checks": ["cargo test -p app", "clippy clean"],
            "effort": "medium",
            "retry": "1 after timeout",
            "problems": []
        })
    );

    // Older notes keep their exact JSON shape: absent metadata keys are omitted.
    let enc = project("enc")["assignment"].as_object().unwrap().clone();
    for key in [
        "host",
        "job_id",
        "last_verified_revision",
        "outcome",
        "checks",
        "effort",
        "retry",
    ] {
        assert!(!enc.contains_key(key), "unexpected {key} in {enc:?}");
    }
}

#[test]
fn shared_brain_without_worktrees_still_shows_assignments_and_overlaps() {
    let env = assigned_spaces();
    // A second client shares the brain but has no local worktrees to read.
    fs::remove_dir_all(env.root.join("code/alpha/work")).unwrap();
    fs::remove_dir_all(env.root.join("code/beta/work")).unwrap();
    let other = Env::new();
    let shared = brain(&env);
    other.run(&["init", &shared.display().to_string(), "--name", "main"]);

    for client in [&env, &other] {
        let out = client.run(&["board", "--no-fetch"]);
        assert!(out.contains("  enc "), "{out}");
        assert!(out.contains("owner ash"), "{out}");
        assert!(out.contains("owner bo"), "{out}");
        assert!(
            out.contains("overlap in app: dec (src/encode/vt.rs) and enc (src/encode)"),
            "{out}"
        );
    }

    let v = json_in(&other, &other.home, &["board", "--no-fetch"]);
    let alpha = &v["board"]["spaces"][0];
    let enc = alpha["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "enc")
        .unwrap();
    assert_eq!(enc["repos"][0]["present"], false);
    assert_eq!(enc["assignment"]["owner"], "ash");
    assert_eq!(
        alpha["overlaps"][0],
        serde_json::json!({
            "repo": "app",
            "a": { "project": "dec", "path": "src/encode/vt.rs" },
            "b": { "project": "enc", "path": "src/encode" }
        })
    );
}
