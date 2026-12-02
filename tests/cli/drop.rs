//! `drop REPO [--force]`: shrink a project only when no work would be lost (SPEC §7.2, §7.6).

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;
use crate::common::ws::commit;

/// Project fix-x over app + libs, made with `new`. Returns (code root, workspace).
fn project(env: &Env) -> (PathBuf, PathBuf) {
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    env.run(&["new", "fix-x", "app", "libs"]);
    let ws = code.join("work/fix-x");
    (code, ws)
}

/// Run in `dir`; assert exit `code`; return (stdout, stderr).
fn run_in(env: &Env, dir: &Path, args: &[&str], code: i32) -> (String, String) {
    let out = env.cmd().current_dir(dir).args(args).output().unwrap();
    let (o, e) = (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    assert_eq!(out.status.code(), Some(code), "{args:?}\n{o}\n{e}");
    (o, e)
}

fn project_toml(env: &Env) -> String {
    let f = env
        .home
        .join("projectash/spaces/demo/projects/fix-x/project.toml");
    fs::read_to_string(f).unwrap()
}

fn brain_log(env: &Env) -> String {
    env.git(&env.home.join("projectash"), &["log", "--format=%s"])
}

fn archived(env: &Env, mirror: &Path) -> String {
    env.git(
        mirror,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/projectash/archive/",
        ],
    )
}

#[test]
fn drop_refuses_unpushed_then_force() {
    let env = Env::new();
    let (code, ws) = project(&env);
    let tip = commit(&env, &ws.join("libs"), "x.txt", "x");
    for args in [&["drop", "libs"][..], &["-y", "drop", "libs"]] {
        let (_, err) = run_in(&env, &ws, args, 3);
        assert!(err.contains("drop refused; nothing was removed"), "{err}");
        assert!(err.contains("libs: 1 commits exist only here"), "{err}");
        assert!(
            err.contains("→ push first, or projectash drop libs --force"),
            "{err}"
        );
    }
    assert!(ws.join("libs/x.txt").is_file());
    assert!(project_toml(&env).contains("[repos.libs]"));

    // --force without a TTY shows the list and never prompts.
    let (out, _) = run_in(&env, &ws, &["drop", "libs", "--force"], 0);
    assert!(out.contains("drop --force will remove:\n  libs: 1 commits exist only here"));
    assert!(
        out.contains("HEAD kept as refs/projectash/archive/fix-x/libs/1"),
        "{out}"
    );
    assert!(!ws.join("libs").exists());
    let mirror = code.join("repos/libs.git");
    assert_eq!(
        archived(&env, &mirror),
        format!("{tip} refs/projectash/archive/fix-x/libs/1")
    );
    assert_eq!(env.git(&mirror, &["rev-parse", "refs/heads/fix-x"]), tip);
    assert!(!project_toml(&env).contains("libs"));
}

#[test]
fn drop_dirty_refuses_exit_3() {
    let env = Env::new();
    let (_, ws) = project(&env);
    fs::write(ws.join("libs/scratch.txt"), "wip").unwrap();
    let (_, err) = run_in(&env, &ws.join("app"), &["-y", "drop", "libs"], 3);
    assert!(err.contains("libs: 1 dirty files"), "{err}");
    assert!(ws.join("libs/scratch.txt").is_file());
    assert!(project_toml(&env).contains("[repos.libs]"));
}

#[test]
fn drop_clean_pushed_repo() {
    let env = Env::new();
    let (code, ws) = project(&env);
    let libs = ws.join("libs");
    let tip = commit(&env, &libs, "x.txt", "x");
    env.git(&libs, &["push", "-q", "origin", "fix-x"]);
    let (out, _) = run_in(&env, &ws, &["drop", "libs"], 0);
    assert!(out.contains("dropped libs from fix-x"), "{out}");
    assert!(out.contains("branch fix-x kept in the mirror"), "{out}");
    assert!(out.ends_with("→ projectash status\n"), "{out}");

    assert!(!libs.exists());
    let mirror = code.join("repos/libs.git");
    assert_eq!(env.git(&mirror, &["rev-parse", "refs/heads/fix-x"]), tip);
    assert_eq!(
        archived(&env, &mirror),
        format!("{tip} refs/projectash/archive/fix-x/libs/1")
    );
    assert!(
        !env.git(&mirror, &["worktree", "list"])
            .contains("fix-x/libs"),
        "worktree still registered"
    );
    let toml = project_toml(&env);
    assert!(
        toml.contains("[repos.app]") && !toml.contains("libs"),
        "{toml}"
    );
    let agents = fs::read_to_string(ws.join("AGENTS.md")).unwrap();
    assert!(
        agents.contains("| app/ |") && !agents.contains("| libs/ |"),
        "{agents}"
    );
    assert!(ws.join("app").is_dir());
    assert_eq!(brain_log(&env).lines().next(), Some("drop(fix-x): libs"));
}

#[test]
fn drop_unknown_repo_errors() {
    let env = Env::new();
    let (_, ws) = project(&env);
    let (_, err) = run_in(&env, &ws, &["drop", "nope"], 2);
    assert!(
        err.contains("nope is not in fix-x (repos: app, libs)"),
        "{err}"
    );
}

#[test]
fn drop_last_repo_suggests_done() {
    let env = Env::new();
    let (_, ws) = project(&env);
    run_in(&env, &ws, &["drop", "libs"], 0);
    let (_, err) = run_in(&env, &ws, &["drop", "app"], 2);
    assert!(
        err.contains("app is the last repo of fix-x; to finish the project: projectash done fix-x"),
        "{err}"
    );
    assert!(ws.join("app").is_dir());
}

#[test]
fn rename_is_gone() {
    let env = Env::new();
    env.fail(&["rename", "x"], 2);
}
