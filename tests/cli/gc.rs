//! `gc [--apply]` (SPEC §15.2): the report, and the only safe cleanups `--apply` makes.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::common::Env;
use crate::common::ws::{commit, merge_pr};

/// Space demo over app, project fix-x made with `new`. Returns (code root, fix-x's app worktree, mirror).
fn setup(env: &Env) -> (PathBuf, PathBuf, PathBuf) {
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let app = code.join("work/fix-x/app");
    (code.clone(), app, code.join("repos/app.git"))
}

fn gc(env: &Env, args: &[&str]) -> String {
    let mut all = vec!["-s", "demo", "gc"];
    all.extend(args);
    env.run(&all)
}

/// A branch in the mirror at `rev`.
fn branch(env: &Env, mirror: &Path, name: &str, rev: &str) {
    env.git(mirror, &["update-ref", &format!("refs/heads/{name}"), rev]);
}

/// A commit on top of origin/main that origin doesn't have.
fn unmerged(env: &Env, mirror: &Path) -> String {
    env.git(
        mirror,
        &[
            "commit-tree",
            "origin/main^{tree}",
            "-p",
            "origin/main",
            "-m",
            "wip",
        ],
    )
}

fn has_ref(env: &Env, mirror: &Path, rf: &str) -> bool {
    !env.git(mirror, &["for-each-ref", "--format=%(refname)", rf])
        .is_empty()
}

#[test]
fn gc_reports_merged_and_branches() {
    let env = Env::new();
    let (code, app, mirror) = setup(&env);
    commit(&env, &app, "x.txt", "x");
    merge_pr(&env, &code, &app, "app");
    branch(&env, &mirror, "old", "origin/main");
    let wip = unmerged(&env, &mirror);
    branch(&env, &mirror, "wip", &wip);

    let out = gc(&env, &[]);
    assert!(out.starts_with("merged\n  fix-x\nbranches\n"), "{out}");
    assert!(out.contains("  app  old  in origin/main\n"), "{out}");
    // A live project's branch is left to `done`; an unmerged branch is never listed.
    assert!(!out.contains("  app  fix-x"), "{out}");
    assert!(!out.contains("wip"), "{out}");
    assert!(out.ends_with("→ projectash done fix-x\n"), "{out}");
    // The report changes nothing.
    assert!(has_ref(&env, &mirror, "refs/heads/old"));
}

#[test]
fn gc_apply_deletes_merged_branch_only() {
    let env = Env::new();
    let (_, _, mirror) = setup(&env);
    branch(&env, &mirror, "old", "origin/main");
    let wip = unmerged(&env, &mirror);
    branch(&env, &mirror, "wip", &wip);

    let out = gc(&env, &["--apply"]);
    assert!(out.contains("deleted branch old in app\n"), "{out}");
    assert!(out.contains("ran git gc --auto in 1 mirror\n"), "{out}");
    assert!(out.ends_with("→ projectash ls\n"), "{out}");
    assert!(!has_ref(&env, &mirror, "refs/heads/old"));
    assert_eq!(env.git(&mirror, &["rev-parse", "refs/heads/wip"]), wip);
    assert!(has_ref(&env, &mirror, "refs/heads/fix-x"));

    // Nothing left to delete.
    let again = gc(&env, &[]);
    assert!(!again.contains("branches"), "{again}");
}

#[test]
fn gc_never_removes_workspace() {
    let env = Env::new();
    let (code, app, mirror) = setup(&env);
    // Archive the project by hand: its worktree stays, holding unpushed work.
    let tip = commit(&env, &app, "x.txt", "x");
    let projects = env.home.join("projectash/spaces/demo/projects");
    fs::create_dir_all(projects.join("_archive")).unwrap();
    fs::rename(
        projects.join("fix-x"),
        projects.join("_archive/2026-01-01-fix-x"),
    )
    .unwrap();
    // A merged project's workspace stays too.
    env.run(&["new", "shipped", "app"]);
    let shipped = code.join("work/shipped/app");
    commit(&env, &shipped, "y.txt", "y");
    merge_pr(&env, &code, &shipped, "app");

    let out = gc(&env, &["--apply"]);
    assert!(
        out.contains(&format!("worktrees\n  {}\n", app.display())),
        "{out}"
    );
    assert!(out.contains("merged\n  shipped\n"), "{out}");
    assert!(app.join("x.txt").is_file());
    assert!(shipped.join("y.txt").is_file());
    assert_eq!(env.git(&mirror, &["rev-parse", "refs/heads/fix-x"]), tip);
    assert!(has_ref(&env, &mirror, "refs/heads/shipped"));
    let list = env.git(&mirror, &["worktree", "list"]);
    assert!(list.contains("work/fix-x/app"), "{list}");
}

#[test]
fn gc_stale_review_ref_removed() {
    let env = Env::new();
    let (_, _, mirror) = setup(&env);
    // fix-x reviews PR 8; nothing reviews PR 7 any more.
    let toml = env
        .home
        .join("projectash/spaces/demo/projects/fix-x/project.toml");
    let text = fs::read_to_string(&toml).unwrap();
    fs::write(
        &toml,
        text.replace("[repos.app]\n", "[repos.app]\npr = 8\n"),
    )
    .unwrap();
    for n in ["7", "8"] {
        env.git(
            &mirror,
            &[
                "update-ref",
                &format!("refs/projectash/pr/{n}"),
                "origin/main",
            ],
        );
    }

    let out = gc(&env, &[]);
    assert!(
        out.contains("  app  refs/projectash/pr/7  no project reviews it\n"),
        "{out}"
    );
    assert!(!out.contains("pr/8"), "{out}");

    let out = gc(&env, &["--apply"]);
    assert!(
        out.contains("deleted refs/projectash/pr/7 in app\n"),
        "{out}"
    );
    assert!(!has_ref(&env, &mirror, "refs/projectash/pr/7"));
    assert!(has_ref(&env, &mirror, "refs/projectash/pr/8"));
}

#[test]
fn gc_json() {
    let env = Env::new();
    let (code, _, mirror) = setup(&env);
    branch(&env, &mirror, "old", "origin/main");
    let v: Value = serde_json::from_str(&gc(&env, &["--json"])).unwrap();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["applied", "gc", "next"]);
    assert_eq!(v["next"], "projectash gc --apply");
    assert_eq!(v["applied"], serde_json::json!([]));
    let r = &v["gc"];
    assert_eq!(r["merged"], serde_json::json!([]));
    assert_eq!(
        r["branches"],
        serde_json::json!([{ "mirror": "app", "branch": "old", "reason": "in origin/main" }])
    );
    let paths: Vec<&str> = r["disk"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["path"].as_str().unwrap())
        .collect();
    assert!(
        paths.contains(&code.join("work/fix-x").to_str().unwrap()),
        "{paths:?}"
    );
    assert!(paths.contains(&mirror.to_str().unwrap()), "{paths:?}");

    let v: Value = serde_json::from_str(&gc(&env, &["--json", "--apply"])).unwrap();
    assert_eq!(v["applied"][0], "deleted branch old in app");
    assert_eq!(v["next"], "projectash ls");
}

#[test]
fn gc_disk_section_lists_workspace() {
    let env = Env::new();
    let (code, app, mirror) = setup(&env);
    // Sparse: counted by length, costs no disk.
    fs::create_dir(app.join("target")).unwrap();
    let f = fs::File::create(app.join("target/big")).unwrap();
    f.set_len(120 * 1024 * 1024).unwrap();

    let out = gc(&env, &[]);
    let ws = code.join("work/fix-x");
    assert!(
        out.contains(&format!(
            "disk\n   120 MB  {}\n     120 MB  app/target\n",
            ws.display()
        )),
        "{out}"
    );
    assert!(out.contains(&format!("  {}\n", mirror.display())), "{out}");
}

/// Finding: a failed fetch only warned, and --apply then deleted branches judged against stale refs.
/// Now nothing in that mirror changes and gc exits nonzero.
#[test]
fn gc_apply_skips_a_mirror_it_cannot_fetch() {
    let env = Env::new();
    let (code, _, mirror) = setup(&env);
    branch(&env, &mirror, "old", "origin/main");
    let gone = code.join("gone");
    env.git(
        &mirror,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &gone.display().to_string(),
            "origin/main",
        ],
    );
    fs::remove_dir_all(&gone).unwrap();
    let remote = env.root.join("remotes/app.git");
    fs::rename(&remote, env.root.join("remotes/app.git.away")).unwrap();

    let o = env
        .cmd()
        .args(["-s", "demo", "gc", "--apply"])
        .output()
        .unwrap();
    let (out, err) = (
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr),
    );
    assert_eq!(o.status.code(), Some(1), "{out}\n{err}");
    assert!(out.contains("skipped app: its fetch failed\n"), "{out}");
    assert!(!out.contains("deleted"), "{out}");
    assert!(
        err.contains("could not fetch app; nothing was cleaned up there"),
        "{err}"
    );
    assert!(has_ref(&env, &mirror, "refs/heads/old"));
    let list = env.git(&mirror, &["worktree", "list", "--porcelain"]);
    assert!(list.contains(&gone.display().to_string()), "{list}");
}
