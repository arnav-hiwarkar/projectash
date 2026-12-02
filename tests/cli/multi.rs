//! `run` (SPEC §8.1). Workspaces are set up by hand: detached worktrees from the space's mirrors.

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;

struct Fx {
    env: Env,
    ws: PathBuf,
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// Space `demo` with `libs` and `app` (app depends on libs), and workspace `project` holding a
/// detached worktree of each. Any project other than `main` also gets a project.toml.
fn setup(project: &str) -> Fx {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[]), ("app", &["libs"])]);
    let ws = code.join("work").join(project);
    for r in ["app", "libs"] {
        let mirror = code.join("repos").join(format!("{r}.git"));
        let dir = ws.join(r).display().to_string();
        env.git(
            &mirror,
            &["worktree", "add", "-q", "--detach", &dir, "origin/main"],
        );
    }
    write(
        &ws.join(".projectash/workspace.toml"),
        &format!("instance = \"main\"\nspace = \"demo\"\nproject = \"{project}\"\n"),
    );
    if project != "main" {
        let brain = env.home.join("projectash");
        write(
            &brain.join(format!("spaces/demo/projects/{project}/project.toml")),
            &format!(
                "name = \"{project}\"\ncreated = \"2026-03-01\"\nblueprint = \"fix\"\n\n\
                 [repos.app]\nbase = \"main\"\nbranch = \"{project}\"\n\n\
                 [repos.libs]\nbase = \"main\"\nbranch = \"{project}\"\n"
            ),
        );
    }
    Fx { env, ws }
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Fx {
    fn run(&self, args: &[&str]) -> Run {
        let out = self
            .env
            .cmd()
            .current_dir(&self.ws)
            .arg("run")
            .args(args)
            .output()
            .unwrap();
        Run {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    /// Make `cmd` (below) fail in `repo`.
    fn mark_failing(&self, repo: &str) {
        fs::write(self.ws.join(repo).join("FAIL"), "").unwrap();
    }
}

/// Prints the repo's folder name (shell builtins only: PATH holds just git and gh), then fails if a FAIL file is there.
const CMD: &[&str] = &[
    "--",
    "/bin/sh",
    "-c",
    "echo \"${PWD##*/}\"; echo \"err-${PWD##*/}\" >&2; test ! -e FAIL",
];

/// The summary row for `repo`, split on whitespace: [repo, exit, time, ...].
fn row(stdout: &str, repo: &str) -> Option<Vec<String>> {
    stdout
        .lines()
        .map(|l| l.split_whitespace().map(String::from).collect::<Vec<_>>())
        .find(|w| w.len() >= 3 && w[0] == repo && w[2].ends_with('s'))
}

fn exit_of(stdout: &str, repo: &str) -> Option<String> {
    row(stdout, repo).map(|w| w[1].clone())
}

#[test]
fn run_sequential_stops_on_failure() {
    let fx = setup("fix-x");
    fx.mark_failing("libs");
    let r = fx.run(CMD);
    assert_eq!(r.code, Some(1), "{}\n{}", r.stdout, r.stderr);
    // libs goes first (app depends on it) and its failure stops the run.
    assert!(r.stdout.starts_with("== libs ==\nlibs\n"), "{}", r.stdout);
    assert!(!r.stdout.contains("== app =="), "{}", r.stdout);
    assert!(r.stdout.contains("repo  exit  time"), "{}", r.stdout);
    assert_eq!(exit_of(&r.stdout, "libs").as_deref(), Some("1"));
    assert_eq!(exit_of(&r.stdout, "app"), None);
    assert!(
        r.stderr.contains("failed in libs; 1 not run"),
        "{}",
        r.stderr
    );
}

#[test]
fn run_keep_going_and_summary() {
    let fx = setup("fix-x");
    fx.mark_failing("libs");
    let mut args = vec!["--keep-going"];
    args.extend(CMD);
    let r = fx.run(&args);
    assert_eq!(r.code, Some(1), "{}\n{}", r.stdout, r.stderr);
    assert!(
        r.stdout
            .starts_with("== libs ==\nlibs\n== app ==\napp\n\nrepo  exit  time\n"),
        "{}",
        r.stdout
    );
    assert_eq!(exit_of(&r.stdout, "libs").as_deref(), Some("1"));
    assert_eq!(exit_of(&r.stdout, "app").as_deref(), Some("0"));
    assert!(r.stderr.contains("failed in libs"), "{}", r.stderr);

    // All passing: exit 0.
    fs::remove_file(fx.ws.join("libs/FAIL")).unwrap();
    let r = fx.run(CMD);
    assert_eq!(r.code, Some(0), "{}\n{}", r.stdout, r.stderr);
    assert_eq!(exit_of(&r.stdout, "libs").as_deref(), Some("0"));
    assert_eq!(exit_of(&r.stdout, "app").as_deref(), Some("0"));
}

#[test]
fn run_parallel_groups_output() {
    let fx = setup("fix-x");
    fx.mark_failing("app");
    let mut args = vec!["--parallel"];
    args.extend(CMD);
    let r = fx.run(&args);
    assert_eq!(r.code, Some(1), "{}\n{}", r.stdout, r.stderr);
    // Buffered per repo, printed in dependency order; a failure doesn't stop the others.
    assert!(
        r.stdout
            .starts_with("== libs ==\nlibs\n== app ==\napp\n\nrepo  exit  time\n"),
        "{}",
        r.stdout
    );
    let libs = r.stderr.find("err-libs").unwrap();
    let app = r.stderr.find("err-app").unwrap();
    assert!(libs < app, "{}", r.stderr);
    assert_eq!(exit_of(&r.stdout, "libs").as_deref(), Some("0"));
    assert_eq!(exit_of(&r.stdout, "app").as_deref(), Some("1"));
}

#[test]
fn run_in_main_workspace() {
    let fx = setup("main");
    let r = fx.run(CMD);
    assert_eq!(r.code, Some(0), "{}\n{}", r.stdout, r.stderr);
    // The overview has no project.toml: its subfolders, in name order.
    assert!(
        r.stdout.starts_with("== app ==\napp\n== libs ==\nlibs\n"),
        "{}",
        r.stdout
    );
}

#[test]
fn run_repos_filter() {
    let fx = setup("fix-x");
    let mut args = vec!["--repos", "app"];
    args.extend(CMD);
    let r = fx.run(&args);
    assert_eq!(r.code, Some(0), "{}\n{}", r.stdout, r.stderr);
    assert!(r.stdout.starts_with("== app ==\napp\n"), "{}", r.stdout);
    assert!(!r.stdout.contains("libs"), "{}", r.stdout);

    let mut args = vec!["--repos", "app,nope"];
    args.extend(CMD);
    let r = fx.run(&args);
    assert_eq!(r.code, Some(2), "{}\n{}", r.stdout, r.stderr);
    assert!(
        r.stderr
            .contains("no repo 'nope' in this workspace (repos: libs, app)"),
        "{}",
        r.stderr
    );
    assert!(r.stdout.is_empty(), "{}", r.stdout);
}

#[test]
fn run_spawn_error_is_127() {
    let fx = setup("fix-x");
    let r = fx.run(&["--", "/no/such/cmd", "x"]);
    assert_eq!(r.code, Some(1), "{}\n{}", r.stdout, r.stderr);
    let libs = row(&r.stdout, "libs").unwrap();
    assert_eq!(libs[1], "127");
    assert!(
        libs.len() > 3,
        "the error message follows the time: {}",
        r.stdout
    );
    assert!(r.stderr.contains("/no/such/cmd: "), "{}", r.stderr);
    // Sequential: the spawn error stops the run like any failure.
    assert_eq!(exit_of(&r.stdout, "app"), None);
}

#[test]
fn run_never_uses_a_shell() {
    let fx = setup("fix-x");
    let r = fx.run(&["--", "/bin/echo", "$HOME", "a;b", "*"]);
    assert_eq!(r.code, Some(0), "{}\n{}", r.stdout, r.stderr);
    assert!(
        r.stdout
            .starts_with("== libs ==\n$HOME a;b *\n== app ==\n$HOME a;b *\n"),
        "{}",
        r.stdout
    );
}
