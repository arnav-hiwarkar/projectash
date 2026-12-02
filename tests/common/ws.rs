//! Workspaces built by hand, the way `new` lays them out, so view and state tests don't depend on `new`.

use std::fs;
use std::path::{Path, PathBuf};

use super::Env;

/// The brain `Env::space` made (`init` with its defaults): `~/projectash`, instance `main`.
pub fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

/// Build project `project` in `space` over `repos` (mirrors from `Env::space`): a worktree per repo on
/// a new branch `<project>` from `origin/main` with its upstream set, `project.toml` (base + branch per
/// repo), `notes.md`, and `.projectash/workspace.toml`. Returns the workspace folder.
pub fn hand_workspace(
    env: &Env,
    code_root: &Path,
    space: &str,
    project: &str,
    repos: &[&str],
) -> PathBuf {
    let ws = code_root.join("work").join(project);
    for r in repos {
        let mirror = code_root.join("repos").join(format!("{r}.git"));
        let dest = ws.join(r);
        env.git(
            &mirror,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                project,
                &dest.display().to_string(),
                "origin/main",
            ],
        );
        env.git(
            &mirror,
            &["config", &format!("branch.{project}.remote"), "origin"],
        );
        env.git(
            &mirror,
            &[
                "config",
                &format!("branch.{project}.merge"),
                &format!("refs/heads/{project}"),
            ],
        );
    }
    let dir = brain(env)
        .join("spaces")
        .join(space)
        .join("projects")
        .join(project);
    fs::create_dir_all(&dir).expect("mkdir project dir");
    let today = chrono::Local::now().format("%Y-%m-%d");
    let mut toml = format!(
        "name = \"{project}\"\ncreated = \"{today}\"\nblueprint = \"fix\"\nbranch = \"{project}\"\n"
    );
    for r in repos {
        toml.push_str(&format!(
            "\n[repos.{r}]\nbase = \"main\"\nbranch = \"{project}\"\n"
        ));
    }
    fs::write(dir.join("project.toml"), toml).expect("write project.toml");
    fs::write(dir.join("notes.md"), format!("# {project}\n")).expect("write notes.md");
    fs::create_dir_all(ws.join(".projectash")).expect("mkdir .projectash");
    fs::write(
        ws.join(".projectash/workspace.toml"),
        format!("instance = \"main\"\nspace = \"{space}\"\nproject = \"{project}\"\n"),
    )
    .expect("write workspace.toml");
    ws
}

/// Commit `file` = `text` in a worktree; returns the new HEAD.
pub fn commit(env: &Env, dir: &Path, file: &str, text: &str) -> String {
    fs::write(dir.join(file), text).expect("write file");
    env.git(dir, &["add", "-A"]);
    env.git(dir, &["commit", "-q", "-m", &format!("change {file}")]);
    env.git(dir, &["rev-parse", "HEAD"])
}

/// `git fetch origin --prune` in a mirror of `code_root`.
pub fn fetch(env: &Env, code_root: &Path, repo: &str) {
    let mirror = code_root.join("repos").join(format!("{repo}.git"));
    env.git(&mirror, &["fetch", "-q", "origin", "--prune"]);
}

/// Run git and report whether it succeeded, for commands a test expects to fail (a conflicting rebase).
pub fn git_status(env: &Env, dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new(env.root.join("bin/git"))
        .env_clear()
        .env("HOME", &env.home)
        .env("PATH", env.root.join("bin"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", "true")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git")
        .status
        .success()
}
