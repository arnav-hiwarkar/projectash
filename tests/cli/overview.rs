//! `main` and `open main` (the overview workspace, SPEC §7.3) and sync's refresh and reports (§7.4).

use std::fs;
use std::path::Path;

use crate::common::Env;
use crate::common::ws::{brain, commit, hand_workspace};

fn head(env: &Env, wt: &Path) -> String {
    env.git(wt, &["rev-parse", "HEAD"])
}

fn origin_main(env: &Env, code: &Path, repo: &str) -> String {
    env.git(
        &code.join(format!("repos/{repo}.git")),
        &["rev-parse", "refs/remotes/origin/main"],
    )
}

fn detached(env: &Env, wt: &Path) -> bool {
    env.git(wt, &["rev-parse", "--abbrev-ref", "HEAD"]) == "HEAD"
}

/// Run sync; (exit code, stdout, stderr).
fn sync(env: &Env) -> (i32, String, String) {
    let o = env.cmd().arg("sync").output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn main_creates_detached_overview() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("web", &[])]);
    let out = env.run(&["main"]);
    assert!(out.contains("app  added at origin/main"), "{out}");
    assert!(out.contains("web  added at origin/main"), "{out}");
    let ws = code.join("work/main");
    for r in ["app", "web"] {
        assert!(detached(&env, &ws.join(r)), "{r} is on a branch");
        assert_eq!(head(&env, &ws.join(r)), origin_main(&env, &code, r));
    }
    let agents = fs::read_to_string(ws.join("AGENTS.md")).unwrap();
    assert!(agents.contains("# main · demo (overview)"), "{agents}");
    assert!(agents.contains("| (detached) |"), "{agents}");
    assert!(agents.contains("Read-only overview"), "{agents}");
    let wt = fs::read_to_string(ws.join(".projectash/workspace.toml")).unwrap();
    assert!(wt.contains("project = \"main\""), "{wt}");
    assert_eq!(
        fs::read_link(ws.join("CLAUDE.md")).unwrap(),
        ws.join("AGENTS.md")
    );
    assert!(!ws.join(".projectash/notes.md").exists());
    // `context` inside work/main regenerates the overview.
    let ctx = env.run_in(&ws, &["context", "--print"]);
    assert_eq!(ctx, agents);
}

#[test]
fn main_is_idempotent() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["main"]);
    let agents = fs::read_to_string(code.join("work/main/AGENTS.md")).unwrap();
    let out = env.run(&["main"]);
    assert!(out.contains("app  up to date"), "{out}");
    assert_eq!(
        fs::read_to_string(code.join("work/main/AGENTS.md")).unwrap(),
        agents
    );
}

#[test]
fn open_main_launches() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["open", "main", "--with", "/usr/bin/touch {path}/opened"]);
    assert!(code.join("work/main/opened").is_file());
    assert!(code.join("work/main/app/README.md").is_file());
}

#[test]
fn sync_moves_clean_main_skips_dirty() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("web", &[])]);
    env.run(&["main"]);
    let ws = code.join("work/main");
    let web_before = head(&env, &ws.join("web"));
    fs::write(ws.join("web/README.md"), "local edit\n").unwrap();
    let app_new = env.commit_to("app", "main", "a.txt", "a\n");
    env.commit_to("web", "main", "w.txt", "w\n");

    let (code_, out, err) = sync(&env);
    assert_eq!(code_, 0, "{out}\n{err}");
    assert!(out.contains("app  moved to origin/main (+1)"), "{out}");
    assert!(out.contains("web  kept (1 dirty files)"), "{out}");
    assert!(
        err.contains("work/main/web: 1 dirty files; left alone"),
        "{err}"
    );
    assert_eq!(head(&env, &ws.join("app")), app_new);
    assert!(detached(&env, &ws.join("app")));
    assert_eq!(head(&env, &ws.join("web")), web_before);
    assert_eq!(
        fs::read_to_string(ws.join("web/README.md")).unwrap(),
        "local edit\n"
    );
}

/// A clone of app's remote made outside projectash at `at`: on main one commit behind origin/main,
/// with that commit's objects. Returns its HEAD.
fn behind_clone(env: &Env, at: &Path) -> String {
    let url = format!("file://{}", env.root.join("remotes/app.git").display());
    env.git(&env.root, &["clone", "-q", &url, &at.display().to_string()]);
    env.git(at, &["reset", "-q", "--hard", "HEAD~1"]);
    head(env, at)
}

/// Finding: sync ran `checkout` in whatever sat at work/main/<repo>, so someone's own clone there
/// was moved. Only worktrees of the repo's mirror are touched now.
#[test]
fn sync_skips_a_checkout_it_did_not_make() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["main"]);
    let app = code.join("work/main/app");
    env.commit_to("app", "main", "a.txt", "a\n");
    fs::remove_dir_all(&app).unwrap();
    let before = behind_clone(&env, &app);

    let (c, out, err) = sync(&env);
    assert_eq!(c, 0, "{out}\n{err}");
    assert!(out.contains("app  skipped (not a worktree of "), "{out}");
    assert!(err.contains("work/main/app is not a worktree of "), "{err}");
    assert_eq!(head(&env, &app), before);
    assert_eq!(env.git(&app, &["symbolic-ref", "--short", "HEAD"]), "main");
}

#[test]
fn sync_refuses_a_symlinked_repo_path() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["main"]);
    let app = code.join("work/main/app");
    env.commit_to("app", "main", "a.txt", "a\n");
    let elsewhere = env.root.join("elsewhere");
    let before = behind_clone(&env, &elsewhere);
    fs::remove_dir_all(&app).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &app).unwrap();

    let (_, out, err) = sync(&env);
    assert!(out.contains("app  failed: "), "{out}\n{err}");
    assert!(out.contains("is a symlink"), "{out}");
    assert_eq!(head(&env, &elsewhere), before);
}

#[test]
fn main_refuses_a_symlinked_overview_before_any_write() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["main"]);
    let ws = code.join("work/main");
    let real = env.root.join("real-main");
    fs::rename(&ws, &real).unwrap();
    std::os::unix::fs::symlink(&real, &ws).unwrap();
    let before = head(&env, &real.join("app"));
    env.commit_to("app", "main", "a.txt", "a\n");

    let (_, out, err) = sync(&env);
    assert!(err.contains("work/main not refreshed"), "{out}\n{err}");
    assert!(err.contains("is a symlink"), "{err}");
    assert_eq!(head(&env, &real.join("app")), before);
    let err = env.fail(&["main"], 3);
    assert!(err.contains("is a symlink"), "{err}");
    assert_eq!(head(&env, &real.join("app")), before);
}

#[test]
fn sync_never_creates_main() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["sync"]);
    assert!(!code.join("work/main").exists());
}

#[test]
fn sync_regenerates_contexts() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    env.run(&["new", "fix-x", "app"]);
    env.run(&["main"]);
    let rule = "Always run the linter before committing.";
    for ws in ["fix-x", "main"] {
        let agents = fs::read_to_string(code.join("work").join(ws).join("AGENTS.md")).unwrap();
        assert!(!agents.contains(rule), "{agents}");
    }
    fs::write(brain(&env).join("global/rules.md"), format!("{rule}\n")).unwrap();
    env.run(&["sync"]);
    for ws in ["fix-x", "main"] {
        let agents = fs::read_to_string(code.join("work").join(ws).join("AGENTS.md")).unwrap();
        assert!(agents.contains(rule), "{ws}: {agents}");
    }
}

#[test]
fn sync_reports_merged_projects() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    let ws = hand_workspace(&env, &code, "demo", "b", &["app"]);
    commit(&env, &ws.join("app"), "b.txt", "b\n");
    crate::common::ws::merge_pr(&env, &code, &ws.join("app"), "app");
    let (c, out, err) = sync(&env);
    assert_eq!(c, 0, "{out}\n{err}");
    assert!(out.contains("merged: b → projectash done b"), "{out}");
    assert!(!out.contains("behind: b"), "{out}");
}

#[test]
fn sync_reports_behind() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[])]);
    hand_workspace(&env, &code, "demo", "a", &["app"]);
    for i in 0..3 {
        env.commit_to("app", "main", &format!("f{i}.txt"), "x\n");
    }
    let (c, out, err) = sync(&env);
    assert_eq!(c, 0, "{out}\n{err}");
    assert!(out.contains("behind: a (app 3)"), "{out}");
    assert!(!out.contains("merged:"), "{out}");
}

#[test]
fn hook_runs_after_sync_event() {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;

    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("web", &[])]);
    env.run(&["main"]);
    let dir = brain(&env).join("spaces/demo");
    let toml = dir.join("space.toml");
    let text = fs::read_to_string(&toml).unwrap().replacen(
        "after_sync = \"\"",
        "after_sync = \"hooks/s.sh\"",
        1,
    );
    fs::write(&toml, text).unwrap();
    let hook = dir.join("hooks/s.sh");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(
        &hook,
        "#!/bin/sh\nprintf '%s %s\\n' \"$PROJECTASH_EVENT\" \"$PROJECTASH_REPOS\" > hooked\n",
    )
    .unwrap();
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

    let (c, out, err) = sync(&env);
    assert_eq!(c, 0, "{out}\n{err}");
    // cwd = work/main
    assert_eq!(
        fs::read_to_string(code.join("work/main/hooked")).unwrap(),
        "after_sync app web\n"
    );
}

/// `status` and `resume` inside work/main show the overview, not "no project 'main'".
#[test]
fn status_and_resume_in_main_show_the_overview() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("web", &[])]);
    env.run(&["main"]);
    let ws = code.join("work/main");
    let out = env.run_in(&ws, &["--no-fetch", "status"]);
    assert!(
        out.starts_with("main · demo · overview (read-only, not a project)\n"),
        "{out}"
    );
    assert!(out.contains(" app   origin/main  0  clean\n"), "{out}");
    assert!(out.ends_with("→ projectash board\n"), "{out}");

    // Upstream moves; the stale mirror is fetched and app shows 1 behind.
    env.commit_to("app", "main", "up.txt", "x");
    fs::remove_file(env.home.join(".local/state/projectash/fetch.toml")).ok();
    let out = env.run_in(&ws.join("app"), &["resume"]);
    assert!(out.contains(" app   origin/main  1  clean\n"), "{out}");
    assert!(out.ends_with("→ projectash main\n"), "{out}");
    let v: serde_json::Value =
        serde_json::from_str(&env.run_in(&ws, &["--json", "--no-fetch", "status"])).unwrap();
    assert_eq!(v["overview"]["space"], "demo");
    assert_eq!(v["overview"]["repos"][0]["repo"], "app");
    assert_eq!(v["overview"]["repos"][0]["behind"], 1);
    assert_eq!(v["next"], "projectash main");
}
