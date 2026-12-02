//! `done`: refuse (exit 3) whenever work would be lost, else remove the worktrees and archive the notes
//! (SPEC §7.6, §7.7).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::common::Env;
use crate::common::ws::{self, brain};

/// Space `demo` over `app`, then `new fix-x app`. Returns (env, code root, workspace).
fn setup() -> (Env, PathBuf, PathBuf) {
    let env = Env::new();
    let code = env.github_space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    let ws = code.join("work/fix-x");
    (env, code, ws)
}

fn project_dir(env: &Env, name: &str) -> PathBuf {
    brain(env).join("spaces/demo/projects").join(name)
}

fn archived_notes(env: &Env, name: &str) -> String {
    let today = chrono::Local::now().format("%Y-%m-%d");
    let dir = brain(env).join(format!("spaces/demo/projects/_archive/{today}-{name}"));
    fs::read_to_string(dir.join("notes.md")).expect("archived notes.md")
}

fn has_branch(env: &Env, code: &Path, branch: &str) -> bool {
    let mirror = code.join("repos/app.git");
    !env.git(&mirror, &["branch", "--list", branch]).is_empty()
}

/// The commits archived for repo `app` of `fix-x` (`refs/projectash/archive/fix-x/app/*`).
fn archived(env: &Env, code: &Path) -> Vec<String> {
    let mirror = code.join("repos/app.git");
    env.git(
        &mirror,
        &[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/projectash/archive/fix-x/app/",
        ],
    )
    .lines()
    .map(str::to_string)
    .collect()
}

/// Set space `demo`'s before_done hook to `script` and trust it.
fn before_done_hook(env: &Env, script: &str) {
    let dir = env.home.join("projectash/spaces/demo");
    let toml = dir.join("space.toml");
    let text = fs::read_to_string(&toml).unwrap();
    assert!(text.contains("before_done = \"\""), "{text}");
    fs::write(
        &toml,
        text.replacen("before_done = \"\"", "before_done = \"hooks/d.sh\"", 1),
    )
    .unwrap();
    let hook = dir.join("hooks/d.sh");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, script).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let cfg = env.home.join(".config/projectash/config.toml");
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(&cfg).unwrap().parse().unwrap();
    let sha: String = Sha256::digest(fs::read(&hook).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    doc.entry("trust")
        .or_insert(toml_edit::table())
        .as_table_like_mut()
        .unwrap()
        .insert(&hook.display().to_string(), toml_edit::value(sha));
    fs::write(&cfg, doc.to_string()).unwrap();
}

fn pr_json(state: &str, head: &str) -> String {
    format!(
        r#"[{{"number":88,"url":"https://github.com/o/app/pull/88","state":"{state}","isDraft":false,
        "statusCheckRollup":[],"headRefOid":"{head}","baseRefName":"main","isCrossRepository":false}}]"#
    )
}

/// Refused: exit 3, the reason listed, and nothing removed.
fn assert_refused(env: &Env, code: &Path, ws: &Path, args: &[&str], reason: &str) -> String {
    let err = env.fail(args, 3);
    assert!(err.contains(&format!("  app: {reason}")), "{err}");
    assert!(
        err.contains("→ push them, or projectash done fix-x --force"),
        "{err}"
    );
    assert!(ws.join("app/.git").exists(), "worktree removed:\n{err}");
    assert!(project_dir(env, "fix-x").join("project.toml").is_file());
    assert!(has_branch(env, code, "fix-x"));
    err
}

fn assert_archived(env: &Env, ws: &Path, out: &str) {
    assert!(out.contains("archived fix-x"), "{out}");
    assert!(!ws.exists(), "workspace folder still there");
    assert!(!project_dir(env, "fix-x").exists(), "project dir not moved");
    let log = env.git(&brain(env), &["log", "-1", "--format=%s"]);
    assert_eq!(log, "done(fix-x): archived");
    assert!(env.git(&brain(env), &["status", "--porcelain"]).is_empty());
}

#[test]
fn done_archives_merged_project() {
    let (env, code, ws) = setup();
    let app = ws.join("app");
    let tip = ws::commit(&env, &app, "a.txt", "1");
    ws::merge_pr(&env, &code, &app, "app");
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
    // Its tip is in origin/main: the branch goes, and HEAD was archived first.
    assert!(!has_branch(&env, &code, "fix-x"), "merged branch kept");
    assert_eq!(archived(&env, &code), vec![tip]);
    let notes = archived_notes(&env, "fix-x");
    assert!(notes.starts_with("# fix-x\n"), "{notes}");
    let today = chrono::Local::now().format("%Y-%m-%d");
    assert!(
        notes.ends_with(&format!("\n## Closed\n- {today}: merged; no PRs\n")),
        "{notes}"
    );
    assert!(out.contains("→ projectash ls"), "{out}");
    let ls = env.run(&["ls", "--archived"]);
    assert!(ls.contains(&format!("{today}-fix-x")), "{ls}");
}

#[test]
fn done_archives_rebase_merged_project_and_keeps_branch() {
    let (env, code, ws) = setup();
    let app = ws.join("app");
    let tip = ws::commit(&env, &app, "feature.txt", "f\n");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/tmp"]);
    env.commit_to("app", "main", "other.txt", "x\n");
    let url = format!("file://{}", env.root.join("remotes/app.git").display());
    let scratch = env.root.join("rebase-merge");
    env.git(
        &env.root,
        &["clone", "-q", &url, &scratch.display().to_string()],
    );
    env.git(&scratch, &["cherry-pick", "origin/tmp"]);
    env.git(&scratch, &["push", "-q", "origin", "main", ":tmp"]);
    // An equivalent patch on main is not evidence (no git cherry): with no merged PR, done refuses.
    assert_refused(
        &env,
        &code,
        &ws,
        &["done", "fix-x"],
        "1 commits exist only here",
    );
    env.gh("pr list", &pr_json("MERGED", &tip), 0);
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
    // Merged per gh, but its tip is not in origin/main: only ancestry deletes a branch.
    assert!(
        has_branch(&env, &code, "fix-x"),
        "rebase-merged branch deleted"
    );
    assert_eq!(archived(&env, &code), vec![tip]);
}

#[test]
fn done_archives_gh_squash_merged_project_and_keeps_branch() {
    let (env, code, ws) = setup();
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    env.gh("pr list", &pr_json("MERGED", &tip), 0);
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
    // gh evidence lets done proceed, but never deletes a ref.
    assert!(
        has_branch(&env, &code, "fix-x"),
        "squash-merged branch deleted"
    );
    assert_eq!(archived(&env, &code), vec![tip]);
    assert!(
        archived_notes(&env, "fix-x").contains(": merged; PRs #88\n"),
        "{}",
        archived_notes(&env, "fix-x")
    );
}

#[test]
fn merged_pr_with_new_local_commits_is_unsafe() {
    let (env, code, ws) = setup();
    let app = ws.join("app");
    let old = ws::commit(&env, &app, "a.txt", "1");
    ws::commit(&env, &app, "b.txt", "2");
    env.gh("pr list", &pr_json("MERGED", &old), 0);
    assert_refused(
        &env,
        &code,
        &ws,
        &["done", "fix-x"],
        "2 commits exist only here",
    );
}

#[test]
fn done_refuses_unpushed_exit_3() {
    let (env, code, ws) = setup();
    ws::commit(&env, &ws.join("app"), "a.txt", "1");
    assert_refused(
        &env,
        &code,
        &ws,
        &["done", "fix-x"],
        "1 commits exist only here",
    );
}

#[test]
fn done_force_with_yes_still_needs_force() {
    let (env, code, ws) = setup();
    ws::commit(&env, &ws.join("app"), "a.txt", "1");
    assert_refused(
        &env,
        &code,
        &ws,
        &["-y", "done", "fix-x"],
        "1 commits exist only here",
    );
}

#[test]
fn done_refuses_dirty_then_force() {
    let (env, _code, ws) = setup();
    fs::write(ws.join("app/scratch.txt"), "wip\n").unwrap();
    let err = env.fail(&["done", "fix-x"], 3);
    assert!(err.contains("  app: 1 dirty files"), "{err}");
    assert!(ws.join("app/scratch.txt").is_file());

    let out = env
        .cmd()
        .args(["done", "fix-x", "--force"])
        .output()
        .unwrap();
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(out.status.success(), "{stdout}\n{stderr}");
    // The list is shown before forcing past it.
    assert!(stderr.contains("  app: 1 dirty files"), "{stderr}");
    assert_archived(&env, &ws, &stdout);
    assert!(archived_notes(&env, "fix-x").contains(": no changes; no PRs\n"));
}

#[test]
fn done_keeps_unmerged_branch_with_force() {
    let (env, code, ws) = setup();
    let tip = ws::commit(&env, &ws.join("app"), "a.txt", "1");
    let out = env.run(&["-y", "done", "fix-x", "--force"]);
    assert_archived(&env, &ws, &out);
    assert!(has_branch(&env, &code, "fix-x"), "unmerged branch deleted");
    let mirror = code.join("repos/app.git");
    assert_eq!(env.git(&mirror, &["rev-parse", "refs/heads/fix-x"]), tip);
    assert!(env.git(&mirror, &["worktree", "list"]).lines().count() == 1);
}

#[test]
fn done_safe_when_commits_on_origin() {
    let (env, code, ws) = setup();
    let app = ws.join("app");
    ws::commit(&env, &app, "a.txt", "1");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/fix-x"]);
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
    // Pushed but not merged: the local branch stays.
    assert!(has_branch(&env, &code, "fix-x"));
    assert!(archived_notes(&env, "fix-x").contains(": not merged; no PRs\n"));
}

#[test]
fn done_deletes_fast_forwarded_branch() {
    let (env, code, ws) = setup();
    let app = ws.join("app");
    let tip = ws::commit(&env, &app, "a.txt", "1");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
    // Its tip is origin/main itself: "no changes" (§7.7), and the branch goes by ancestry.
    assert!(
        !has_branch(&env, &code, "fix-x"),
        "fast-forwarded branch kept"
    );
    assert_eq!(archived(&env, &code), vec![tip]);
    assert!(archived_notes(&env, "fix-x").contains(": no changes; no PRs\n"));
}

#[test]
fn done_review_ref_counts_as_origin() {
    let env = Env::new();
    let code = env.github_space("demo", &[("app", &[])]);
    let sha = env.commit_to("app", "pr-src", "pr.txt", "pr\n");
    let remote = env.root.join("remotes/app.git");
    env.git(&remote, &["update-ref", "refs/pull/7/head", &sha]);
    env.git(&remote, &["update-ref", "-d", "refs/heads/pr-src"]);
    let dir = project_dir(&env, "review-app-7");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("project.toml"),
        "name = \"review-app-7\"\ncreated = \"2026-03-01\"\nblueprint = \"review\"\n\n\
         [repos.app]\nbase = \"main\"\nbranch = \"review-app-7\"\npr = 7\n",
    )
    .unwrap();
    fs::write(dir.join("notes.md"), "# review-app-7\n").unwrap();
    env.run(&["open", "review-app-7"]);
    let ws = code.join("work/review-app-7");
    assert!(ws.join("app/pr.txt").is_file());
    let out = env.run(&["done", "review-app-7"]);
    assert!(out.contains("archived review-app-7"), "{out}");
    assert!(!ws.exists());
}

#[test]
fn done_reports_inbox_entries() {
    let (env, _code, ws) = setup();
    fs::write(
        brain(&env).join("inbox.md"),
        "# Inbox\n\n- [2026-12-01] to=global from=fix-x · use the cache\n\
         - [2026-12-01] to=repo:app from=other · not ours\n\
         - [2026-12-02] to=space from=fix-x · run tests twice\n",
    )
    .unwrap();
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
    assert!(out.contains("inbox: 2 entries from fix-x"), "{out}");
    assert!(out.contains("→ projectash triage"), "{out}");
}

#[test]
fn done_rebase_in_progress_refuses() {
    let (env, code, ws) = setup();
    let app = ws.join("app");
    ws::commit(&env, &app, "README.md", "mine\n");
    env.git(&app, &["push", "-q", "origin", "HEAD:refs/heads/fix-x"]);
    env.commit_to("app", "main", "README.md", "theirs\n");
    ws::fetch(&env, &code, "app");
    assert!(!ws::git_status(&env, &app, &["rebase", "origin/main"]));
    let err = assert_refused(&env, &code, &ws, &["done", "fix-x"], "rebase in progress");
    assert!(!err.contains("exist only here"), "{err}");
}

/// Refused before anything is removed: exit 3, every foreign repo listed, the worktree kept.
fn assert_foreign_refused(env: &Env, ws: &Path, args: &[&str], repos: &[&Path]) -> String {
    let err = env.fail(args, 3);
    assert!(
        err.contains("holds git repos that projectash doesn't own"),
        "{err}"
    );
    assert!(
        err.contains("→ move them out, then projectash done fix-x"),
        "{err}"
    );
    for r in repos {
        assert!(err.contains(&format!("  {}\n", r.display())), "{err}");
        assert!(r.join(".git").exists(), "{} removed", r.display());
    }
    assert!(ws.join("app/.git").exists(), "worktree removed:\n{err}");
    assert!(project_dir(env, "fix-x").join("project.toml").is_file());
    err
}

#[test]
fn done_refuses_stray_checkout_in_workspace() {
    let (env, _code, ws) = setup();
    let stray = ws.join("scratch");
    fs::create_dir_all(&stray).unwrap();
    env.git(&stray, &["init", "-q"]);
    assert_foreign_refused(&env, &ws, &["done", "fix-x"], &[&stray]);
}

/// Finding: only the workspace's direct children were checked, and --force overrode even that, so a
/// clone nested deeper (or inside a project worktree) was deleted with the folder.
#[test]
fn done_refuses_nested_foreign_repos_even_with_force() {
    let (env, _code, ws) = setup();
    let deep = ws.join("tools/vendor/lib");
    let inner = ws.join("app/third_party/dep");
    for r in [&deep, &inner] {
        fs::create_dir_all(r).unwrap();
        env.git(r, &["init", "-q"]);
    }
    let both: [&Path; 2] = [&inner, &deep];
    assert_foreign_refused(&env, &ws, &["done", "fix-x"], &both);
    assert_foreign_refused(&env, &ws, &["-y", "done", "fix-x", "--force"], &both);
}

/// A submodule of a project worktree belongs to the project: done removes it with the worktree.
#[test]
fn done_removes_worktree_with_its_submodule() {
    let env = Env::new();
    let lib = env.remote("lib");
    let lib_sha = env.git(&env.root.join("remotes/lib.git"), &["rev-parse", "main"]);
    let app_url = env.remote("app");
    // A gitlink + .gitmodules through plumbing (`git submodule add` is a shell script needing sed).
    let scratch = env.root.join("add-submodule");
    env.git(
        &env.root,
        &["clone", "-q", &app_url, &scratch.display().to_string()],
    );
    fs::write(
        scratch.join(".gitmodules"),
        format!("[submodule \"lib\"]\n\tpath = lib\n\turl = {lib}\n"),
    )
    .unwrap();
    env.git(
        &scratch,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{lib_sha},lib"),
        ],
    );
    env.git(&scratch, &["add", ".gitmodules"]);
    env.git(&scratch, &["commit", "-q", "-m", "add lib"]);
    env.git(&scratch, &["push", "-q", "origin", "HEAD:main"]);
    let code = env.github_space("demo", &[("app", &[])]);
    let ws = ws::hand_workspace(&env, &code, "demo", "fix-x", &["app"]);
    let out = std::process::Command::new(env.root.join("bin/git"))
        .env_clear()
        .env("HOME", &env.home)
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", env.root.join("bin").display()),
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(ws.join("app"))
        .args(["submodule", "update", "--init", "-q"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        ws.join("app/lib/.git").is_file(),
        "submodule not initialised"
    );
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
}

#[test]
fn before_done_hook_adding_a_repo_stops_done() {
    let (env, _code, ws) = setup();
    before_done_hook(
        &env,
        "#!/bin/sh\nPATH=$PATH:/usr/bin:/bin\nmkdir -p out/clone && cd out/clone && git init -q\n",
    );
    let clone = ws.join("out/clone");
    let err = assert_foreign_refused(&env, &ws, &["done", "fix-x"], &[&clone]);
    assert!(err.contains("(added during before_done)"), "{err}");
}

/// Finding: the hook was hashed, then run by its path, so a file swapped in between ran untrusted.
/// What runs now is a private 0700 copy of the hashed bytes, removed afterwards.
#[test]
fn hook_runs_a_private_copy_of_the_trusted_bytes() {
    let (env, _code, ws) = setup();
    let log = env.root.join("hook.log");
    before_done_hook(
        &env,
        &format!(
            "#!/bin/sh\nPATH=$PATH:/usr/bin:/bin\nprintf '%s\\n' \"$0\" > '{0}'\nls -l \"$0\" | cut -c1-10 >> '{0}'\npwd -P >> '{0}'\n",
            log.display()
        ),
    );
    let out = env.run(&["done", "fix-x"]);
    assert_archived(&env, &ws, &out);
    let text = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let ran = Path::new(lines[0]);
    assert_ne!(
        ran,
        env.home.join("projectash/spaces/demo/hooks/d.sh"),
        "{text}"
    );
    assert!(
        ran.starts_with(env.home.join(".local/state/projectash/hooks")),
        "{text}"
    );
    assert_eq!(lines[1], "-rwx------", "{text}");
    assert_eq!(Path::new(lines[2]), ws, "{text}");
    assert!(!ran.exists(), "copy left behind");
}

#[test]
fn before_done_hook_can_call_projectash() {
    let (env, _code, ws) = setup();
    let bin = env!("CARGO_BIN_EXE_projectash");
    before_done_hook(
        &env,
        &format!("#!/bin/sh\nexec '{bin}' note from the hook\n"),
    );
    // If done still held the brain lock, the hook's note would wait forever.
    let out = env
        .cmd()
        .args(["done", "fix-x"])
        .timeout(Duration::from_secs(60))
        .output()
        .unwrap();
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert_archived(&env, &ws, &stdout);
    let notes = archived_notes(&env, "fix-x");
    assert!(notes.contains("from the hook"), "{notes}");
}

#[test]
fn before_done_hook_moving_a_repo_stops_done() {
    let (env, code, ws) = setup();
    before_done_hook(
        &env,
        "#!/bin/sh\ncd app && echo late > late.txt && git add late.txt && git commit -qm late\n",
    );
    let err = env.fail(&["done", "fix-x"], 3);
    assert!(err.contains("app changed since the safety check"), "{err}");
    assert!(err.contains("HEAD moved"), "{err}");
    assert!(
        ws.join("app/late.txt").is_file(),
        "worktree removed:\n{err}"
    );
    assert!(project_dir(&env, "fix-x").join("project.toml").is_file());
    assert!(archived(&env, &code).is_empty());
}
