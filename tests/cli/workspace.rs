//! `new`, `open`, `add`: worktree lifecycle and locks (SPEC §7.2, §9.3, §14).

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash").canonicalize().unwrap()
}

fn project_toml(env: &Env, space: &str, p: &str) -> toml::Table {
    let f = brain(env).join(format!("spaces/{space}/projects/{p}/project.toml"));
    toml::from_str(&fs::read_to_string(f).unwrap()).unwrap()
}

fn repo_field(t: &toml::Table, repo: &str, key: &str) -> String {
    t["repos"][repo][key].as_str().unwrap().to_string()
}

fn head_branch(env: &Env, wt: &Path) -> String {
    env.git(wt, &["symbolic-ref", "--short", "HEAD"])
}

fn brain_log(env: &Env) -> String {
    env.git(&brain(env), &["log", "--format=%s"])
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// A hand-written project `name` (no workspace yet) with the given project.toml body after the header.
fn hand_project(env: &Env, space: &str, name: &str, extra: &str, repos: &str) {
    let dir = brain(env).join(format!("spaces/{space}/projects/{name}"));
    write(
        &dir.join("project.toml"),
        &format!(
            "name = \"{name}\"\ncreated = \"2026-03-01\"\nblueprint = \"review\"\n{extra}\n{repos}"
        ),
    );
    write(&dir.join("notes.md"), &format!("# {name}\n"));
}

fn fail_in(env: &Env, dir: &Path, args: &[&str], code: i32) -> String {
    let out = env.cmd().current_dir(dir).args(args).output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "projectash {args:?}\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn new_creates_workspace() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    let out = env.run(&["new", "fix-x", "app"]);
    assert!(out.contains("app  fix-x  new from origin/main"), "{out}");
    assert!(out.contains("workspace "), "{out}");
    let ws = code.join("work/fix-x");
    assert!(
        out.contains(&format!("→ cd -- '{}'", ws.display())),
        "{out}"
    );
    assert_eq!(head_branch(&env, &ws.join("app")), "fix-x");
    let mirror = code.join("repos/app.git");
    assert_eq!(
        env.git(&mirror, &["config", "branch.fix-x.merge"]),
        "refs/heads/fix-x"
    );
    assert_eq!(
        env.git(&mirror, &["config", "branch.fix-x.remote"]),
        "origin"
    );
    let wt = fs::read_to_string(ws.join(".projectash/workspace.toml")).unwrap();
    assert!(wt.contains("project = \"fix-x\""), "{wt}");
    let b = brain(&env);
    assert_eq!(
        fs::read_link(ws.join(".projectash/notes.md")).unwrap(),
        b.join("spaces/demo/projects/fix-x/notes.md")
    );
    assert_eq!(fs::read_link(ws.join(".projectash/brain")).unwrap(), b);
    assert_eq!(
        fs::read_link(ws.join("CLAUDE.md")).unwrap(),
        ws.join("AGENTS.md")
    );
    let agents = fs::read_to_string(ws.join("AGENTS.md")).unwrap();
    assert!(agents.contains("# fix-x · demo"), "{agents}");
    assert!(
        agents
            .lines()
            .any(|l| l.contains("app") && l.contains("fix-x")),
        "{agents}"
    );

    let t = project_toml(&env, "demo", "fix-x");
    assert_eq!(t["blueprint"].as_str(), Some("fix"));
    assert_eq!(t["branch"].as_str(), Some("fix-x"));
    assert_eq!(repo_field(&t, "app", "base"), "main");
    assert_eq!(repo_field(&t, "app", "branch"), "fix-x");
    let notes = fs::read_to_string(b.join("spaces/demo/projects/fix-x/notes.md")).unwrap();
    assert!(notes.starts_with("# fix-x\n"), "{notes}");
    for h in ["## Status", "## Problem", "## Next steps", "## Learnings"] {
        assert!(notes.contains(h), "{h} missing:\n{notes}");
    }
    assert!(notes.contains("Fix in app · branch fix-x"), "{notes}");
    assert!(
        b.join("spaces/demo/projects/fix-x/rules.md").is_file(),
        "fix rules.md"
    );
    assert_eq!(
        brain_log(&env).lines().next(),
        Some("new(fix-x): fix, 1 repo")
    );
    assert!(env.git(&b, &["status", "--porcelain"]).is_empty());
}

#[test]
fn new_with_deps() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[]), ("app", &["libs"])]);
    let out = env.run(&["new", "fix-x", "app", "--deps"]);
    assert!(out.contains("libs  fix-x  new from origin/main"), "{out}");
    for r in ["app", "libs"] {
        assert_eq!(head_branch(&env, &code.join("work/fix-x").join(r)), "fix-x");
    }
    let t = project_toml(&env, "demo", "fix-x");
    assert_eq!(repo_field(&t, "libs", "branch"), "fix-x");
    assert_eq!(
        brain_log(&env).lines().next(),
        Some("new(fix-x): fix, 2 repos")
    );
}

#[test]
fn new_tracks_existing_remote_branch() {
    let env = Env::new();
    env.remote("app");
    let sha = env.commit_to("app", "fix-x", "fix.txt", "wip\n");
    let code = env.space("demo", &[("app", &[])]);
    let out = env.run(&["new", "fix-x", "app"]);
    assert!(out.contains("app  fix-x  tracking origin/fix-x"), "{out}");
    let wt = code.join("work/fix-x/app");
    assert_eq!(env.git(&wt, &["rev-parse", "HEAD"]), sha);
    assert_eq!(
        env.git(&wt, &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/fix-x"
    );
}

#[test]
fn new_refuses_local_branch_then_reuse() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    let mirror = code.join("repos/app.git");
    env.git(&mirror, &["branch", "fix-x", "origin/main"]);
    let err = env.fail(&["new", "fix-x", "app"], 3);
    assert!(
        err.contains("branch fix-x already exists in")
            && err.contains("pass --reuse-branch or choose --branch"),
        "{err}"
    );
    assert!(!brain(&env).join("spaces/demo/projects/fix-x").exists());
    assert!(!code.join("work/fix-x").exists());
    let out = env.run(&["new", "fix-x", "app", "--reuse-branch"]);
    assert!(out.contains("app  fix-x  reused local branch"), "{out}");
    assert_eq!(head_branch(&env, &code.join("work/fix-x/app")), "fix-x");
}

#[test]
fn new_rejects_main_and_duplicate() {
    let env = Env::new();
    env.space("demo", &[("app", &[])]);
    let err = env.fail(&["new", "main", "app"], 2);
    assert!(err.contains("'main' is the overview workspace"), "{err}");
    env.run(&["new", "fix-x", "app"]);
    let err = env.fail(&["new", "fix-x", "app"], 2);
    assert!(err.contains("project 'fix-x' already exists"), "{err}");
}

#[test]
fn new_without_repos_noninteractive_exits_2() {
    let env = Env::new();
    env.space("demo", &[("app", &[])]);
    let err = env.fail(&["new", "fix-x"], 2);
    assert!(err.contains("no repos; pass REPO…"), "{err}");
    let err = env.fail(&["new", "fix-x", "nope"], 2);
    assert!(
        err.contains("unknown repo 'nope'") && err.contains("known: app"),
        "{err}"
    );
    let err = env.fail(&["new", "fix-x", "app", "--blueprint", "default"], 2);
    assert!(
        err.contains("blueprint 'default' is a space blueprint; this needs a project blueprint"),
        "{err}"
    );
}

#[test]
fn new_applies_branch_prefix_and_base() {
    let env = Env::new();
    env.remote("app");
    let sha = env.commit_to("app", "release", "r.txt", "r\n");
    let code = env.space("demo", &[("app", &[])]);
    let st = brain(&env).join("spaces/demo/space.toml");
    let text = fs::read_to_string(&st).unwrap();
    let text = text
        .lines()
        .map(|l| {
            if l.starts_with("branch_prefix") {
                "branch_prefix = \"me/\""
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&st, text).unwrap();
    env.run(&["save"]);
    let out = env.run(&["new", "fix-x", "app", "--base", "release"]);
    assert!(
        out.contains("app  me/fix-x  new from origin/release"),
        "{out}"
    );
    let wt = code.join("work/fix-x/app");
    assert_eq!(head_branch(&env, &wt), "me/fix-x");
    assert_eq!(env.git(&wt, &["rev-parse", "HEAD"]), sha);
    let t = project_toml(&env, "demo", "fix-x");
    assert_eq!(t["branch"].as_str(), Some("fix-x"));
    assert_eq!(repo_field(&t, "app", "base"), "release");
    assert_eq!(repo_field(&t, "app", "branch"), "me/fix-x");

    let out = env.run(&["new", "other", "app", "--branch", "custom"]);
    assert!(
        out.contains("app  me/custom  new from origin/main"),
        "{out}"
    );
}

#[test]
fn new_rejects_unknown_base() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    let err = env.fail(&["new", "fix-x", "app", "--base", "nope"], 1);
    assert!(
        err.contains("app: no branch origin/nope") && err.contains("projectash sync"),
        "{err}"
    );
    assert!(!code.join("work/fix-x").exists());
    assert!(!brain(&env).join("spaces/demo/projects/fix-x").exists());
}

/// Remote `app` whose main has a submodule `vendor/sub` (remote `sub`). Returns the submodule's sha.
fn app_with_submodule(env: &Env) -> String {
    let sub = env.remote("sub");
    let sub_sha = env.git(&env.root.join("remotes/sub.git"), &["rev-parse", "main"]);
    env.remote("app");
    // A gitlink + .gitmodules through plumbing (`git submodule add` is a shell script needing sed).
    let work = env.root.join("scratch-sub");
    env.git(
        &env.root,
        &[
            "clone",
            "-q",
            &format!("file://{}", env.root.join("remotes/app.git").display()),
            &work.display().to_string(),
        ],
    );
    fs::write(
        work.join(".gitmodules"),
        format!("[submodule \"vendor/sub\"]\n\tpath = vendor/sub\n\turl = {sub}\n"),
    )
    .unwrap();
    env.git(
        &work,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{sub_sha},vendor/sub"),
        ],
    );
    env.git(&work, &["add", ".gitmodules"]);
    env.git(&work, &["commit", "-q", "-m", "add submodule"]);
    env.git(&work, &["push", "-q", "origin", "HEAD:main"]);
    fs::remove_dir_all(&work).unwrap();
    sub_sha
}

/// projectash with the usual tools on PATH (git's submodule command needs them).
fn with_tools(env: &Env, args: &[&str]) -> std::process::Output {
    let path = format!("{}:/usr/bin:/bin", env.root.join("bin").display());
    env.cmd().env("PATH", path).args(args).output().unwrap()
}

#[test]
fn new_inits_submodules() {
    let env = Env::new();
    let sub_sha = app_with_submodule(&env);
    let code = env.space("demo", &[("app", &[])]);
    let out = with_tools(&env, &["new", "fix-x", "app"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let sub_wt = code.join("work/fix-x/app/vendor/sub");
    assert!(
        sub_wt.join("README.md").is_file(),
        "submodule not initialised"
    );
    assert_eq!(env.git(&sub_wt, &["rev-parse", "HEAD"]), sub_sha);
}

#[test]
fn add_from_inside_workspace() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let ws = code.join("work/fix-x");
    let out = env.run_in(&ws.join("app"), &["add", "libs"]);
    assert!(out.contains("libs  fix-x  new from origin/main"), "{out}");
    assert_eq!(head_branch(&env, &ws.join("libs")), "fix-x");
    let t = project_toml(&env, "demo", "fix-x");
    assert_eq!(repo_field(&t, "libs", "base"), "main");
    assert_eq!(repo_field(&t, "libs", "branch"), "fix-x");
    assert_eq!(repo_field(&t, "app", "branch"), "fix-x");
    let agents = fs::read_to_string(ws.join("AGENTS.md")).unwrap();
    assert!(agents.lines().any(|l| l.contains("libs")), "{agents}");
    assert_eq!(brain_log(&env).lines().next(), Some("add(fix-x): libs"));
    // Again: already there, nothing to do.
    let out = env.run_in(&ws, &["add", "libs"]);
    assert!(out.contains("libs is already in fix-x"), "{out}");
}

#[test]
fn add_refuses_existing_local_branch() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    env.run(&["new", "fix-x", "app"]);
    env.git(
        &code.join("repos/libs.git"),
        &["branch", "fix-x", "origin/main"],
    );
    let ws = code.join("work/fix-x");
    let err = fail_in(&env, &ws, &["add", "libs"], 3);
    assert!(err.contains("branch fix-x already exists"), "{err}");
    assert!(
        !project_toml(&env, "demo", "fix-x")["repos"]
            .as_table()
            .unwrap()
            .contains_key("libs")
    );
    let out = env.run_in(&ws, &["add", "libs", "--reuse-branch"]);
    assert!(out.contains("libs  fix-x  reused local branch"), "{out}");
}

#[test]
fn add_deps_pulls_transitive() {
    let env = Env::new();
    let code = env.space(
        "demo",
        &[
            ("core", &[]),
            ("libs", &["core"]),
            ("app", &["libs"]),
            ("tool", &[]),
        ],
    );
    env.run(&["new", "fix-x", "tool"]);
    let ws = code.join("work/fix-x");
    env.run_in(&ws, &["add", "app", "--deps"]);
    for r in ["app", "libs", "core", "tool"] {
        assert!(ws.join(r).join("README.md").is_file(), "{r} missing");
    }
    assert_eq!(
        brain_log(&env).lines().next(),
        Some("add(fix-x): app, libs, core")
    );
}

#[test]
fn open_rebuilds_deleted_worktree() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    env.run(&["new", "fix-x", "app", "libs"]);
    let ws = code.join("work/fix-x");
    fs::write(ws.join("libs/keep.txt"), "mine\n").unwrap();
    fs::remove_dir_all(ws.join("app")).unwrap();
    let out = env.run(&["open", "fix-x"]);
    assert!(out.contains("app  fix-x  reused local branch"), "{out}");
    assert!(!out.contains("libs  fix-x"), "{out}");
    assert_eq!(head_branch(&env, &ws.join("app")), "fix-x");
    assert_eq!(
        fs::read_to_string(ws.join("libs/keep.txt")).unwrap(),
        "mine\n"
    );
}

#[test]
fn open_reuses_existing_local_branch() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let ws = code.join("work/fix-x");
    fs::write(ws.join("app/work.txt"), "w\n").unwrap();
    env.git(&ws.join("app"), &["add", "-A"]);
    env.git(&ws.join("app"), &["commit", "-q", "-m", "work"]);
    let sha = env.git(&ws.join("app"), &["rev-parse", "HEAD"]);
    fs::remove_dir_all(&ws).unwrap();
    let out = env.run(&["open", "fix-x"]);
    assert!(out.contains("app  fix-x  reused local branch"), "{out}");
    assert_eq!(env.git(&ws.join("app"), &["rev-parse", "HEAD"]), sha);
    assert!(ws.join("AGENTS.md").is_file());
}

#[test]
fn open_rebuilds_review_from_pr_ref() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    let sha = env.commit_to("app", "pr-src", "pr.txt", "pr\n");
    let remote = env.root.join("remotes/app.git");
    env.git(&remote, &["update-ref", "refs/pull/7/head", &sha]);
    env.git(&remote, &["update-ref", "-d", "refs/heads/pr-src"]);
    hand_project(
        &env,
        "demo",
        "review-app-7",
        "",
        "[repos.app]\nbase = \"main\"\nbranch = \"review-app-7\"\npr = 7\n",
    );
    let out = env.run(&["open", "review-app-7"]);
    assert!(out.contains("app  review-app-7  new from pull/7"), "{out}");
    let wt = code.join("work/review-app-7/app");
    assert_eq!(env.git(&wt, &["rev-parse", "HEAD"]), sha);
    assert_eq!(head_branch(&env, &wt), "review-app-7");
}

#[test]
fn open_fork_missing_source_errors() {
    let env = Env::new();
    env.space("demo", &[("app", &[]), ("libs", &[])]);
    // app was inherited from the parent; libs was added to the fork later.
    hand_project(
        &env,
        "demo",
        "fork-x",
        "forked_from = \"fix-x\"\n",
        "[repos.app]\nbase = \"main\"\nbranch = \"fork-x\"\nstart = \"existing\"\n\
         [repos.libs]\nbase = \"main\"\nbranch = \"fork-x\"\n",
    );
    let out = env.cmd().args(["open", "fork-x"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(
            "app   fork-x  failed: missing source for app: branch fork-x is neither local nor on origin"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("libs  fork-x  new from origin/main"),
        "{stdout}"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("1 repo failed"));
}

#[test]
fn open_with_runs_command() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    env.run(&["open", "fix-x", "--with", "/usr/bin/touch {path}/opened"]);
    assert!(code.join("work/fix-x/opened").is_file());
}

#[test]
fn open_without_opener_prints_path() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let out = env.run(&["open", "fix-x"]);
    let ws = code.join("work/fix-x").display().to_string();
    assert!(out.lines().any(|l| l == ws), "{out}");
    assert!(out.contains("→ set agents.open in"), "{out}");
}

#[test]
fn new_partial_failure_exit_1_then_open_repairs() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    fs::remove_dir_all(code.join("repos/libs.git")).unwrap();
    let out = env
        .cmd()
        .args(["new", "fix-x", "app", "libs"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("app   fix-x  new from origin/main"),
        "{stdout}"
    );
    assert!(
        stdout.contains("libs  fix-x  failed: no mirror at"),
        "{stdout}"
    );
    assert!(
        stdout.contains("→ fix the errors above, then: projectash open fix-x"),
        "{stdout}"
    );
    let t = project_toml(&env, "demo", "fix-x");
    assert_eq!(repo_field(&t, "libs", "branch"), "fix-x");
    assert_eq!(
        brain_log(&env).lines().next(),
        Some("new(fix-x): fix, 2 repos")
    );

    env.run(&["sync"]);
    let out = env.run(&["open", "fix-x"]);
    assert!(out.contains("libs  fix-x  new from origin/main"), "{out}");
    assert_eq!(head_branch(&env, &code.join("work/fix-x/libs")), "fix-x");
}

#[test]
fn create_never_touches_existing_folder() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let ws = code.join("work/fix-x");
    write(&ws.join("libs/mine.txt"), "precious\n");
    let out = env.run_in(&ws, &["add", "libs"]);
    assert!(out.contains("libs  fix-x  already there"), "{out}");
    assert_eq!(
        fs::read_to_string(ws.join("libs/mine.txt")).unwrap(),
        "precious\n"
    );
    assert!(!ws.join("libs/.git").exists());
    let out = env.run(&["open", "fix-x"]);
    assert!(!out.contains("libs"), "{out}");
    assert_eq!(
        fs::read_to_string(ws.join("libs/mine.txt")).unwrap(),
        "precious\n"
    );
}

#[test]
fn concurrent_new_two_projects() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    let outs: Vec<std::process::Output> = std::thread::scope(|s| {
        let hs: Vec<_> = [("one", "app"), ("two", "libs")]
            .into_iter()
            .map(|(p, r)| {
                let env = &env;
                s.spawn(move || env.cmd().args(["new", p, r, "app"]).output().unwrap())
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for o in &outs {
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success(), "{err}");
        assert!(!err.contains("error"), "{err}");
    }
    let log = brain_log(&env);
    assert!(log.contains("new(one): fix, 1 repo"), "{log}");
    assert!(log.contains("new(two): fix, 2 repos"), "{log}");
    assert_eq!(head_branch(&env, &code.join("work/one/app")), "one");
    assert_eq!(head_branch(&env, &code.join("work/two/app")), "two");
    assert_eq!(head_branch(&env, &code.join("work/two/libs")), "two");
    assert!(env.git(&brain(&env), &["status", "--porcelain"]).is_empty());
}

// ---- Review fixes (fix-worktree) ----

/// Run projectash and assert exit `code`; return (stdout, stderr).
fn outputs(env: &Env, args: &[&str], code: i32) -> (String, String) {
    let out = env.cmd().args(args).output().unwrap();
    let (so, se) = (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    assert_eq!(
        out.status.code(),
        Some(code),
        "projectash {args:?}\nstdout:\n{so}\nstderr:\n{se}"
    );
    (so, se)
}

#[test]
fn refuses_workspace_inside_git_work_tree() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.git(&code, &["init", "-q"]);
    let err = env.fail(&["new", "fix-x", "app"], 3);
    let ws = code.join("work/fix-x");
    assert!(
        err.contains(&format!("{} is inside the git work tree", ws.display()))
            && err.contains("root in space.toml"),
        "{err}"
    );
    assert!(!brain(&env).join("spaces/demo/projects/fix-x").exists());
    assert!(!ws.exists());
}

#[test]
fn refuses_symlinked_workspace_or_meta() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let ws = code.join("work/fix-x");
    let elsewhere = env.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();

    fs::remove_dir_all(ws.join(".projectash")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, ws.join(".projectash")).unwrap();
    let err = env.fail(&["open", "fix-x"], 3);
    assert!(
        err.contains(&format!(
            "{} is a symlink",
            ws.join(".projectash").display()
        )) && err.contains("move the link away"),
        "{err}"
    );
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);

    env.git(
        &code.join("repos/app.git"),
        &[
            "worktree",
            "remove",
            "--force",
            &ws.join("app").display().to_string(),
        ],
    );
    fs::remove_dir_all(&ws).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &ws).unwrap();
    let err = env.fail(&["open", "fix-x"], 3);
    assert!(
        err.contains(&format!("{} is a symlink", ws.display())),
        "{err}"
    );
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn new_rejects_blueprint_writing_metadata() {
    let env = Env::new();
    env.space("demo", &[("app", &[])]);
    for (file, shown) in [
        ("project.toml", "project.toml"),
        (".projectash/workspace.toml", ".projectash/workspace.toml"),
    ] {
        let bp = env.root.join(format!("bp-{}", file.len()));
        write(&bp.join("blueprint.toml"), "kind = \"project\"\n");
        write(&bp.join(file), "name = \"hijack\"\n");
        let err = env.fail(
            &[
                "new",
                "fix-x",
                "app",
                "--blueprint",
                &bp.display().to_string(),
            ],
            2,
        );
        assert!(
            err.contains(&format!("contains {shown}, which projectash writes itself")),
            "{err}"
        );
        assert!(!brain(&env).join("spaces/demo/projects/fix-x").exists());
    }
}

#[test]
fn open_repairs_upstream_config() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let mirror = code.join("repos/app.git");
    // A first run that stopped between `worktree add` and the upstream config.
    env.git(&mirror, &["config", "--unset", "branch.fix-x.remote"]);
    env.git(&mirror, &["config", "--unset", "branch.fix-x.merge"]);
    env.run(&["open", "fix-x"]);
    assert_eq!(
        env.git(&mirror, &["config", "branch.fix-x.remote"]),
        "origin"
    );
    assert_eq!(
        env.git(&mirror, &["config", "branch.fix-x.merge"]),
        "refs/heads/fix-x"
    );
}

#[test]
fn open_repairs_failed_submodule_init() {
    let env = Env::new();
    let sub_sha = app_with_submodule(&env);
    let code = env.space("demo", &[("app", &[])]);
    let sub = env.root.join("remotes/sub.git");
    let away = env.root.join("sub-away.git");
    fs::rename(&sub, &away).unwrap();
    let out = with_tools(&env, &["new", "fix-x", "app"]);
    assert_eq!(out.status.code(), Some(1));
    fs::rename(&away, &sub).unwrap();
    let out = with_tools(&env, &["open", "fix-x"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let sub_wt = code.join("work/fix-x/app/vendor/sub");
    assert_eq!(env.git(&sub_wt, &["rev-parse", "HEAD"]), sub_sha);
}

#[test]
fn open_review_starts_from_pr_not_same_named_branch() {
    let env = Env::new();
    env.remote("app");
    let sha = env.commit_to("app", "pr-src", "pr.txt", "pr\n");
    let remote = env.root.join("remotes/app.git");
    env.git(&remote, &["update-ref", "refs/pull/7/head", &sha]);
    env.git(&remote, &["update-ref", "-d", "refs/heads/pr-src"]);
    let other = env.commit_to("app", "review-app-7", "other.txt", "not the PR\n");
    let code = env.space("demo", &[("app", &[])]);
    assert_eq!(
        env.git(
            &code.join("repos/app.git"),
            &["rev-parse", "refs/remotes/origin/review-app-7"]
        ),
        other
    );
    hand_project(
        &env,
        "demo",
        "review-app-7",
        "",
        "[repos.app]\nbase = \"main\"\nbranch = \"review-app-7\"\npr = 7\n",
    );
    let out = env.run(&["open", "review-app-7"]);
    assert!(out.contains("app  review-app-7  new from pull/7"), "{out}");
    let wt = code.join("work/review-app-7/app");
    assert_eq!(env.git(&wt, &["rev-parse", "HEAD"]), sha);
}

/// projectash as a plain child process (stderr readable while it runs).
fn spawn_cmd(env: &Env, args: &[&str]) -> std::process::Child {
    std::process::Command::new(env!("CARGO_BIN_EXE_projectash"))
        .env_clear()
        .env("HOME", &env.home)
        .env("PATH", env.root.join("bin"))
        .env("XDG_CONFIG_HOME", env.home.join(".config"))
        .env("XDG_STATE_HOME", env.home.join(".local/state"))
        .env(
            "PROJECTASH_CONFIG",
            env.home.join(".config/projectash/config.toml"),
        )
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", "true")
        .env("GH_STUB_DIR", env.root.join("gh"))
        .current_dir(&env.home)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn new_deps_closure_read_under_brain_lock() {
    use std::io::{BufRead, BufReader, Read};
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    fs::remove_dir_all(code.join("repos/libs.git")).unwrap();
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(brain(&env).join(".git/projectash.lock"))
        .unwrap();
    lock.lock().unwrap();
    let mut child = spawn_cmd(&env, &["new", "fix-x", "app", "--deps"]);
    let mut err = BufReader::new(child.stderr.take().unwrap());
    let mut seen = String::new();
    loop {
        let mut line = String::new();
        assert!(
            err.read_line(&mut line).unwrap() > 0,
            "no lock wait:\n{seen}"
        );
        seen.push_str(&line);
        if line.contains("waiting for another projectash") {
            break;
        }
    }
    // While `new` waits: app gains a dep on libs (whose mirror is gone).
    let st = brain(&env).join("spaces/demo/space.toml");
    let mut t: toml::Table = toml::from_str(&fs::read_to_string(&st).unwrap()).unwrap();
    t["repos"]["app"]
        .as_table_mut()
        .unwrap()
        .insert("deps".into(), toml::Value::Array(vec!["libs".into()]));
    fs::write(&st, toml::to_string(&t).unwrap()).unwrap();
    drop(lock);
    err.read_to_string(&mut seen).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{seen}");
    assert_eq!(head_branch(&env, &code.join("work/fix-x/libs")), "fix-x");
    let t = project_toml(&env, "demo", "fix-x");
    assert_eq!(repo_field(&t, "libs", "branch"), "fix-x");
}

#[test]
fn rejects_revision_syntax_in_branch_and_base() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    for b in ["@{-1}", "@"] {
        let err = env.fail(&["new", "fix-x", "app", "--branch", b], 2);
        assert!(err.contains("is not a valid branch name"), "{b}: {err}");
    }
    let err = env.fail(&["new", "fix-x", "app", "--base", "main~0"], 2);
    assert!(
        err.contains("app: base 'main~0' is not a branch name"),
        "{err}"
    );
    assert!(!code.join("work/fix-x").exists());
    // Recorded refs are checked again on rebuild.
    hand_project(
        &env,
        "demo",
        "old",
        "",
        "[repos.app]\nbase = \"main~0\"\nbranch = \"old\"\n",
    );
    let (out, _) = outputs(&env, &["open", "old"], 1);
    assert!(
        out.contains("failed: invalid base 'main~0' recorded for app; fix [repos.app] base in"),
        "{out}"
    );
    assert!(!code.join("work/old/app").exists());
}

#[test]
fn new_tracks_remote_branch_despite_same_named_tag() {
    let env = Env::new();
    env.remote("app");
    let sha = env.commit_to("app", "fix-x", "fix.txt", "wip\n");
    let code = env.space("demo", &[("app", &[])]);
    let mirror = code.join("repos/app.git");
    env.git(
        &mirror,
        &["tag", "origin/fix-x", "refs/remotes/origin/main"],
    );
    let out = env.run(&["new", "fix-x", "app"]);
    assert!(out.contains("app  fix-x  tracking origin/fix-x"), "{out}");
    let wt = code.join("work/fix-x/app");
    assert_eq!(env.git(&wt, &["rev-parse", "HEAD"]), sha);
    assert_eq!(
        env.git(&mirror, &["config", "branch.fix-x.merge"]),
        "refs/heads/fix-x"
    );
}

#[test]
fn open_locked_stale_worktree_prints_unlock() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let mirror = code.join("repos/app.git");
    let wt = code.join("work/fix-x/app");
    env.git(&mirror, &["worktree", "lock", &wt.display().to_string()]);
    fs::remove_dir_all(&wt).unwrap();
    let (out, _) = outputs(&env, &["open", "fix-x"], 1);
    assert!(out.contains("failed: fatal: "), "{out}");
    assert!(
        out.contains(&format!(
            "git -C '{}' worktree unlock '{}'",
            mirror.display(),
            wt.display()
        )),
        "{out}"
    );
    let list = env.git(&mirror, &["worktree", "list", "--porcelain"]);
    assert!(list.lines().any(|l| l.starts_with("locked")), "{list}");
}

#[test]
fn new_cd_hint_quotes_path() {
    let env = Env::new();
    let root = env.root.join("my code/it's");
    env.run(&["init"]);
    env.run(&[
        "space",
        "new",
        "demo",
        "--root",
        &root.display().to_string(),
    ]);
    let url = env.remote("app");
    env.run(&["repo", "add", &url]);
    let out = env.run(&["new", "fix-x", "app"]);
    let ws = root.join("work/fix-x").display().to_string();
    assert!(
        out.contains(&format!("→ cd -- '{}'", ws.replace('\'', r"'\''"))),
        "{out}"
    );
    assert_eq!(head_branch(&env, &root.join("work/fix-x/app")), "fix-x");
}
