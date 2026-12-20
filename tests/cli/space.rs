//! M1: space new/ls, repo add/ls/rm, sync, save.

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

/// Run in HOME; return (exit code, stdout, stderr).
fn out(env: &Env, args: &[&str]) -> (i32, String, String) {
    let o = env.cmd().args(args).output().expect("run projectash");
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn refs(env: &Env, mirror: &Path) -> String {
    env.git(mirror, &["for-each-ref", "--format=%(refname)"])
}

fn space_toml(env: &Env, space: &str) -> String {
    fs::read_to_string(brain(env).join("spaces").join(space).join("space.toml")).unwrap()
}

fn root_str(p: &Path) -> String {
    p.display().to_string()
}

// ---- space new / ls ----

#[test]
fn space_new_creates_layout() {
    let env = Env::new();
    env.run(&["init"]);
    let code = env.home.join("code");
    let o = env.run(&["space", "new", "demo", "--root", "~/code", "--owner", "me"]);
    assert_eq!(
        o,
        "created space demo (root ~/code)\n→ projectash repo add URL|NAME\n"
    );
    assert!(code.join("repos").is_dir() && code.join("work").is_dir());
    let dir = brain(&env).join("spaces/demo");
    assert!(dir.join("rules.md").is_file());
    assert!(!dir.join("blueprint.toml").exists());
    let toml = space_toml(&env, "demo");
    assert!(toml.contains("root = \"~/code\""), "{toml}");
    assert!(toml.contains("owner = \"me\""), "{toml}");
    assert!(toml.starts_with("# Space demo."), "{toml}");
    assert_eq!(
        env.git(&brain(&env), &["log", "-1", "--format=%s"]),
        "space(demo): new"
    );
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");
}

#[test]
fn space_new_sets_default_space() {
    let env = Env::new();
    env.run(&["init"]);
    env.run(&["space", "new", "a", "--root", "~/a"]);
    env.run(&["space", "new", "b", "--root", "~/b"]);
    let cfg = fs::read_to_string(brain(&env).join("projectash.toml")).unwrap();
    assert!(cfg.contains("default_space = \"a\""), "{cfg}");
    assert!(!cfg.contains("default_space = \"b\""), "{cfg}");
    assert!(cfg.contains("# projectash instance"), "{cfg}");
}

#[test]
fn space_new_rejects_duplicate() {
    let env = Env::new();
    env.run(&["init"]);
    env.run(&["space", "new", "a", "--root", "~/a"]);
    let e = env.fail(&["space", "new", "a", "--root", "~/other"], 1);
    assert!(e.contains("space 'a' already exists"), "{e}");
}

#[test]
fn space_new_rejects_overlapping_root() {
    let env = Env::new();
    env.run(&["init"]);
    env.run(&["space", "new", "a", "--root", "~/code/a"]);
    for (root, what) in [
        ("~/code/a", "space 'a'"),
        ("~/code/a/sub", "space 'a'"),
        ("~", "the brain of instance 'main'"),
        ("~/projectash/x", "the brain of instance 'main'"),
    ] {
        let e = env.fail(&["space", "new", "b", "--root", root], 1);
        assert!(e.contains("overlaps") && e.contains(what), "{root}: {e}");
    }
    assert!(!brain(&env).join("spaces/b").exists());
}

#[test]
fn space_new_checks_overlap_against_the_registry_under_the_config_lock() {
    let env = Env::new();
    env.run(&["init"]);
    env.run(&["init", "~/team", "--name", "team"]);
    env.run(&["-i", "team", "space", "new", "t", "--root", "~/code/x"]);
    let cfg = env.home.join(".config/projectash/config.toml");
    let full = fs::read_to_string(&cfg).unwrap();
    let without = full.replace("team = \"~/team\"\n", "");
    assert_ne!(without, full, "{full}");
    fs::write(&cfg, &without).unwrap();

    // Hold the config lock while `space new` starts with a registry that lacks team, then register team.
    let held = fs::File::create(cfg.with_file_name("config.lock")).unwrap();
    held.lock().unwrap();
    let c = env.cmd();
    let mut std_cmd = std::process::Command::new(c.get_program());
    std_cmd.env_clear().args(c.get_args());
    for (k, v) in c.get_envs() {
        if let Some(v) = v {
            std_cmd.env(k, v);
        }
    }
    let mut child = std_cmd
        .current_dir(c.get_current_dir().unwrap())
        .args(["space", "new", "m", "--root", "~/code/x"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = std::io::BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    std::io::BufRead::read_line(&mut stderr, &mut line).unwrap();
    assert!(line.contains("waiting for another projectash"), "{line}");
    fs::write(&cfg, &full).unwrap();
    drop(held);
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut stderr, &mut rest).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(1), "{rest}");
    assert!(
        rest.contains("overlaps the root of space 't' (instance 'team')"),
        "{rest}"
    );
    assert!(!brain(&env).join("spaces/m").exists());
}

#[test]
fn space_new_root_with_a_quote() {
    let env = Env::new();
    env.run(&["init"]);
    let root = env.home.join("co\"de");
    env.run(&["space", "new", "demo", "--root", &root_str(&root)]);
    assert!(root.join("repos").is_dir());
    let toml = space_toml(&env, "demo");
    assert!(toml.contains(r#"root = '~/co"de'"#), "{toml}");
    assert!(
        toml.contains("owner = \"\"            # default GitHub owner"),
        "{toml}"
    );
    assert!(env.run(&["space", "ls"]).contains("demo"));
}

#[test]
fn space_new_unknown_blueprint() {
    let env = Env::new();
    env.run(&["init"]);
    let e = env.fail(
        &["space", "new", "a", "--root", "~/a", "--blueprint", "nope"],
        2,
    );
    assert!(e.contains("unknown blueprint 'nope'"), "{e}");
    assert!(!brain(&env).join("spaces/a").exists());
}

#[test]
fn space_ls_json() {
    let env = Env::new();
    env.run(&["init"]);
    assert_eq!(
        env.run(&["space", "ls"]),
        "no spaces yet\n→ projectash space new NAME --root DIR\n"
    );
    env.space("demo", &[("libs", &[])]);
    fs::create_dir_all(brain(&env).join("spaces/demo/projects/p1")).unwrap();
    fs::create_dir_all(brain(&env).join("spaces/demo/projects/_archive")).unwrap();
    let text = env.run(&["space", "ls"]);
    assert!(text.starts_with("* demo  "), "{text}");
    assert!(text.contains("1 repo  1 project"), "{text}");
    let v: serde_json::Value = serde_json::from_str(&env.run(&["space", "ls", "--json"])).unwrap();
    let s = &v["spaces"][0];
    assert_eq!(s["name"], "demo");
    assert_eq!(s["default"], true);
    assert_eq!(s["repos"], 1);
    assert_eq!(s["projects"], 1);
    assert_eq!(s["root"], root_str(&env.root.join("code/demo")));
    assert_eq!(v["next"], "projectash new NAME REPO");
}

// ---- repo add ----

#[test]
fn repo_add_creates_mirror() {
    let env = Env::new();
    let code = env.space("demo", &[]);
    let url = env.remote("libs");
    let o = env.run(&["repo", "add", &url]);
    let mirror = code.join("repos/libs.git");
    assert_eq!(
        o,
        format!(
            "libs  main  {}\n→ projectash new NAME libs\n",
            mirror.display()
        )
    );
    assert_eq!(
        env.git(&mirror, &["rev-parse", "--is-bare-repository"]),
        "true"
    );
    assert_eq!(
        env.git(&mirror, &["config", "remote.origin.fetch"]),
        "+refs/heads/*:refs/remotes/origin/*"
    );
    assert_eq!(env.git(&mirror, &["config", "fetch.prune"]), "true");
    assert_eq!(
        env.git(&mirror, &["config", "core.logAllRefUpdates"]),
        "true"
    );
    let r = refs(&env, &mirror);
    assert!(r.contains("refs/remotes/origin/main"), "{r}");
    assert!(!r.contains("refs/heads/"), "{r}");
    let leftovers: Vec<_> = fs::read_dir(code.join("repos"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(leftovers, vec!["libs.git"]);
    let toml = space_toml(&env, "demo");
    assert!(
        toml.contains(&format!(
            "\n[repos.libs]\nurl = \"{url}\"\ndefault = \"main\"\n"
        )),
        "{toml}"
    );
    assert!(!toml.contains("[repos]\n"), "{toml}");
    let fetch = fs::read_to_string(env.home.join(".local/state/projectash/fetch.toml")).unwrap();
    assert!(
        fetch.contains("[fetched]") && fetch.contains("libs.git"),
        "{fetch}"
    );
}

#[test]
fn repo_add_detects_default_branch() {
    let env = Env::new();
    env.space("demo", &[]);
    let url = env.remote_on("x", "trunk");
    let o = env.run(&["repo", "add", &url]);
    assert!(o.starts_with("x  trunk  "), "{o}");
    assert!(space_toml(&env, "demo").contains("default = \"trunk\""));
}

#[test]
fn repo_add_deps() {
    let env = Env::new();
    env.space("demo", &[("libs", &[]), ("app", &["libs"])]);
    let toml = space_toml(&env, "demo");
    assert!(toml.contains("deps = [\"libs\"]"), "{toml}");
    let ls = env.run(&["repo", "ls"]);
    assert!(ls.contains("deps:libs"), "{ls}");
}

#[test]
fn repo_add_rejects_unknown_and_self_dep() {
    let env = Env::new();
    let code = env.space("demo", &[]);
    let url = env.remote("libs");
    let e = env.fail(&["repo", "add", &url, "--deps", "nope"], 2);
    assert!(e.contains("unknown dep 'nope'"), "{e}");
    let e = env.fail(&["repo", "add", &url, "--deps", "libs"], 2);
    assert!(e.contains("cannot depend on itself"), "{e}");
    assert!(!code.join("repos/libs.git").exists());
    assert!(!space_toml(&env, "demo").contains("[repos.libs]"));
}

#[test]
fn repo_add_existing_mirror_keeps_local_branches() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    let mirror = code.join("repos/libs.git");
    env.git(
        &mirror,
        &["update-ref", "refs/heads/keep", "refs/remotes/origin/main"],
    );
    let file = brain(&env).join("spaces/demo/space.toml");
    let toml = fs::read_to_string(&file).unwrap();
    let cut = toml.find("\n[repos.libs]").unwrap();
    fs::write(&file, &toml[..cut + 1]).unwrap();
    let url = env.commit_to("libs", "main", "b.txt", "b");
    env.run(&[
        "repo",
        "add",
        &format!("file://{}", env.root.join("remotes/libs.git").display()),
    ]);
    let r = refs(&env, &mirror);
    assert!(r.contains("refs/heads/keep"), "{r}");
    assert_eq!(
        env.git(&mirror, &["rev-parse", "refs/remotes/origin/main"]),
        url
    );
    assert!(space_toml(&env, "demo").contains("[repos.libs]"));
}

#[test]
fn repo_add_rejects_mirror_of_another_url() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    // A different remote that is also named libs.
    env.remote("other");
    fs::create_dir_all(env.root.join("elsewhere")).unwrap();
    let moved = env.root.join("elsewhere/libs.git");
    fs::rename(env.root.join("remotes/other.git"), &moved).unwrap();
    let file = brain(&env).join("spaces/demo/space.toml");
    let toml = fs::read_to_string(&file).unwrap();
    fs::write(&file, &toml[..toml.find("\n[repos.libs]").unwrap() + 1]).unwrap();
    let (code_, stdout, _) = out(
        &env,
        &["repo", "add", &format!("file://{}", moved.display())],
    );
    assert_eq!(code_, 1);
    assert!(stdout.contains("libs  failed: "), "{stdout}");
    assert!(code.join("repos/libs.git").exists());
}

#[test]
fn repo_add_partial() {
    let env = Env::new();
    let code = env.space("demo", &[]);
    let url = env.remote("big");
    env.run(&["repo", "add", &url, "--partial"]);
    let mirror = code.join("repos/big.git");
    assert_eq!(
        env.git(&mirror, &["config", "remote.origin.partialclonefilter"]),
        "blob:none"
    );
    assert!(space_toml(&env, "demo").contains("partial = true"));
}

#[test]
fn repo_add_is_idempotent() {
    let env = Env::new();
    env.space("demo", &[("libs", &[])]);
    let url = format!("file://{}", env.root.join("remotes/libs.git").display());
    let before = env.git(&brain(&env), &["rev-list", "--count", "HEAD"]);
    let o = env.run(&["repo", "add", &url]);
    assert_eq!(o, "libs already registered\n→ projectash new NAME libs\n");
    assert_eq!(
        env.git(&brain(&env), &["rev-list", "--count", "HEAD"]),
        before
    );
}

#[test]
fn repo_add_name_without_owner_fails() {
    let env = Env::new();
    env.space("demo", &[]);
    let e = env.fail(&["repo", "add", "craft-libs"], 2);
    assert!(
        e.contains("space demo has no owner; pass a full URL or set owner in space.toml"),
        "{e}"
    );
}

// ---- repo ls / rm ----

#[test]
fn repo_ls_names() {
    let env = Env::new();
    env.space("demo", &[("b", &[]), ("a", &[])]);
    assert_eq!(env.run(&["repo", "ls", "--names"]), "a\nb\n");
    let ls = env.run(&["repo", "ls"]);
    assert!(ls.starts_with("a  main  "), "{ls}");
    assert!(ls.contains("  ok  file://"), "{ls}");
    let v: serde_json::Value = serde_json::from_str(&env.run(&["repo", "ls", "--json"])).unwrap();
    assert_eq!(v["repos"][1]["name"], "b");
    assert_eq!(v["repos"][1]["mirror"], true);
    assert_eq!(v["repos"][1]["submodules"], true);
}

#[test]
fn repo_rm_removes() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    let e = env.fail(&["repo", "rm", "nope"], 1);
    assert!(
        e.contains("unknown repo 'nope'") && e.contains("known: libs"),
        "{e}"
    );
    let o = env.run(&["repo", "rm", "libs"]);
    assert_eq!(o, "removed libs from demo\n→ projectash repo ls\n");
    assert!(!code.join("repos/libs.git").exists());
    assert!(!space_toml(&env, "demo").contains("libs"));
}

#[test]
fn repo_rm_keeps_mirror_with_local_branches_and_refuses_deps() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[]), ("app", &["libs"])]);
    let e = env.fail(&["repo", "rm", "libs"], 1);
    assert!(e.contains("app depend on libs"), "{e}");
    let mirror = code.join("repos/app.git");
    env.git(
        &mirror,
        &["update-ref", "refs/heads/wip", "refs/remotes/origin/main"],
    );
    let o = env.run(&["repo", "rm", "app"]);
    assert!(o.contains("it holds local branches wip"), "{o}");
    assert!(mirror.exists());
}

#[test]
fn repo_rm_refuses_used_by_project() {
    let env = Env::new();
    env.space("demo", &[("libs", &[])]);
    let p = brain(&env).join("spaces/demo/projects/p1");
    fs::create_dir_all(&p).unwrap();
    fs::write(
        p.join("project.toml"),
        "name = \"p1\"\ncreated = \"2026-12-02\"\n[repos]\nlibs = { base = \"main\" }\n",
    )
    .unwrap();
    let e = env.fail(&["repo", "rm", "libs"], 3);
    assert!(e.contains("used by: p1"), "{e}");
    assert!(space_toml(&env, "demo").contains("[repos.libs]"));
}

#[test]
fn repo_rm_refuses_linked_worktree() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    let mirror = code.join("repos/libs.git");
    let wt = code.join("work/x/libs");
    env.git(
        &mirror,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &root_str(&wt),
            "refs/remotes/origin/main",
        ],
    );
    let e = env.fail(&["repo", "rm", "libs"], 3);
    assert!(
        e.contains("still has worktrees") && e.contains("work/x/libs"),
        "{e}"
    );
    assert!(mirror.exists());
}

// ---- sync ----

#[test]
fn sync_reports_new_commits() {
    let env = Env::new();
    env.space("demo", &[("libs", &[]), ("app", &[])]);
    env.commit_to("libs", "main", "a.txt", "a");
    env.commit_to("libs", "main", "b.txt", "b");
    let o = env.run(&["sync"]);
    assert_eq!(
        o,
        "demo\n  app   up to date\n  libs  +2 on main\n→ projectash ls\n"
    );
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");
}

#[test]
fn sync_reclones_missing_mirror() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    fs::remove_dir_all(code.join("repos/libs.git")).unwrap();
    let o = env.run(&["sync"]);
    assert!(o.contains("  libs  cloned"), "{o}");
    let r = refs(&env, &code.join("repos/libs.git"));
    assert!(
        r.contains("refs/remotes/origin/main") && !r.contains("refs/heads/"),
        "{r}"
    );
}

#[test]
fn sync_collects_failures() {
    let env = Env::new();
    env.space("demo", &[("libs", &[]), ("app", &[])]);
    fs::rename(
        env.root.join("remotes/app.git"),
        env.root.join("remotes/gone.git"),
    )
    .unwrap();
    let (code, stdout, stderr) = out(&env, &["sync"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stdout.contains("  app   failed: "), "{stdout}");
    assert!(stdout.contains("  libs  up to date"), "{stdout}");
    assert!(
        stdout.contains("→ fix the errors above, then: projectash sync"),
        "{stdout}"
    );
}

#[test]
fn sync_prunes_deleted_remote_branch() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    env.commit_to("libs", "feature", "f.txt", "f");
    env.run(&["sync"]);
    let mirror = code.join("repos/libs.git");
    assert!(refs(&env, &mirror).contains("refs/remotes/origin/feature"));
    env.git(
        &env.root.join("remotes/libs.git"),
        &["branch", "-D", "feature"],
    );
    env.run(&["sync"]);
    assert!(!refs(&env, &mirror).contains("feature"));
}

#[test]
fn sync_keeps_local_branches_whatever_the_mirror_refspec() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    let mirror = code.join("repos/libs.git");
    env.git(
        &mirror,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    env.git(
        &mirror,
        &["branch", "local-only", "refs/remotes/origin/main"],
    );
    env.commit_to("libs", "main", "a.txt", "a");
    let o = env.run(&["sync"]);
    assert!(o.contains("  libs  +1 on main"), "{o}");
    let r = refs(&env, &mirror);
    assert!(r.contains("refs/heads/local-only"), "{r}");
    assert!(!r.contains("refs/heads/main"), "{r}");
}

#[test]
fn sync_warns_when_default_branch_changes() {
    let env = Env::new();
    env.space("demo", &[("libs", &[])]);
    let remote = env.root.join("remotes/libs.git");
    env.commit_to("libs", "trunk", "t.txt", "t");
    env.git(&remote, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    let (code, _, stderr) = out(&env, &["sync"]);
    assert_eq!(code, 0);
    assert!(
        stderr.contains("libs: default branch is now 'trunk' (space.toml says 'main')"),
        "{stderr}"
    );
    assert!(space_toml(&env, "demo").contains("default = \"main\""));
}

#[test]
fn sync_all_covers_every_space() {
    let env = Env::new();
    env.space("a", &[("x", &[])]);
    env.space("b", &[("y", &[])]);
    let o = env.run(&["sync"]);
    assert!(o.starts_with("a\n") && !o.contains("\nb\n"), "{o}");
    let o = env.run(&["sync", "--all"]);
    assert!(o.contains("a\n  x  up to date\n"), "{o}");
    assert!(o.contains("b\n  y  up to date\n"), "{o}");
}

// ---- save ----

fn publishable(env: &Env, url: &str) {
    let b = brain(env);
    let cfg = b.join("projectash.toml");
    let text = fs::read_to_string(&cfg)
        .unwrap()
        .replace("push = false", "push = true");
    fs::write(&cfg, text).unwrap();
    env.git(&b, &["remote", "add", "origin", url]);
}

#[test]
fn save_nothing_to_save() {
    let env = Env::new();
    env.run(&["init"]);
    assert_eq!(env.run(&["save"]), "nothing to save\n");
}

#[test]
fn save_pushes_to_remote() {
    let env = Env::new();
    env.run(&["init"]);
    let url = env.bare("brain");
    publishable(&env, &url);
    assert_eq!(
        env.run(&["save"]),
        "saved brain (committed)\npushed to origin\n"
    );
    let remote = env.root.join("remotes/brain.git");
    assert_eq!(
        env.git(&remote, &["log", "-1", "--format=%s", "main"]),
        "save: projectash save"
    );
    assert_eq!(env.run(&["save"]), "nothing to save\n");
    fs::write(brain(&env).join("global/rules.md"), "# Rules\n- x\n").unwrap();
    assert_eq!(
        env.run(&["save", "-m", "rules"]),
        "saved brain (committed)\npushed to origin\n"
    );
    assert_eq!(
        env.git(&remote, &["log", "-1", "--format=%s", "main"]),
        "save: rules"
    );
}

#[test]
fn save_first_publish_rebases_onto_existing() {
    let env = Env::new();
    env.run(&["init"]);
    let url = env.remote("brain");
    publishable(&env, &url);
    assert_eq!(
        env.run(&["save"]),
        "saved brain (committed)\npushed to origin\n"
    );
    let remote = env.root.join("remotes/brain.git");
    let subjects = env.git(&remote, &["log", "--format=%s", "main"]);
    assert_eq!(
        subjects,
        "save: projectash save\ninit(main): create brain\nupdate README.md"
    );
    assert!(brain(&env).join("README.md").is_file());
}

#[test]
fn save_pushes_to_origin_whatever_push_default_says() {
    let env = Env::new();
    env.run(&["init"]);
    let url = env.bare("brain");
    let other = env.bare("other");
    publishable(&env, &url);
    let b = brain(&env);
    env.git(&b, &["remote", "add", "other", &other]);
    env.git(&b, &["config", "remote.pushDefault", "other"]);
    env.run(&["save"]);
    assert_eq!(env.git(&b, &["config", "branch.main.remote"]), "origin");
    fs::write(b.join("global/rules.md"), "# Rules\n- x\n").unwrap();
    assert_eq!(
        env.run(&["save", "-m", "rules"]),
        "saved brain (committed)\npushed to origin\n"
    );
    let remote = env.root.join("remotes/brain.git");
    assert_eq!(
        env.git(&remote, &["log", "-1", "--format=%s", "main"]),
        "save: rules"
    );
    let other = env.root.join("remotes/other.git");
    assert_eq!(env.git(&other, &["for-each-ref"]), "");
}

#[test]
fn save_ignores_a_tag_named_like_the_remote_branch() {
    let env = Env::new();
    env.run(&["init"]);
    let url = env.remote("brain");
    publishable(&env, &url);
    env.git(&brain(&env), &["tag", "origin/main"]);
    assert_eq!(
        env.run(&["save"]),
        "saved brain (committed)\npushed to origin\n"
    );
    assert!(brain(&env).join("README.md").is_file());
}

#[test]
fn save_refuses_a_detached_head_before_staging() {
    let env = Env::new();
    env.run(&["init"]);
    let b = brain(&env);
    env.git(&b, &["checkout", "-q", "--detach"]);
    fs::write(b.join("inbox.md"), "# Inbox\n- x\n").unwrap();
    let e = env.fail(&["save"], 1);
    assert!(
        e.contains("the brain is on a detached HEAD; check out its branch in ~/projectash"),
        "{e}"
    );
    assert_eq!(env.git(&b, &["diff", "--cached", "--name-only"]), "");
}

#[test]
fn save_reports_rebase_conflicts() {
    let env = Env::new();
    env.run(&["init"]);
    let url = env.remote("brain");
    env.commit_to("brain", "main", "global/rules.md", "# theirs\n");
    publishable(&env, &url);
    for _ in 0..2 {
        let e = env.fail(&["save"], 3);
        assert!(
            e.contains("the brain and origin both changed global/rules.md"),
            "{e}"
        );
        assert!(
            e.contains(
                "git rebase --continue (git rebase --abort backs out), then: projectash save"
            ),
            "{e}"
        );
        assert!(!brain(&env).join(".git/rebase-merge").exists());
    }
}

#[test]
fn save_refuses_during_rebase() {
    let env = Env::new();
    env.run(&["init"]);
    fs::create_dir_all(brain(&env).join(".git/rebase-merge")).unwrap();
    fs::write(brain(&env).join("inbox.md"), "# Inbox\n- x\n").unwrap();
    let e = env.fail(&["save"], 1);
    assert!(
        e.contains("the brain has a rebase in progress; finish it in ~/projectash (git status), then: projectash save"),
        "{e}"
    );
    assert_eq!(
        env.git(&brain(&env), &["diff", "--cached", "--name-only"]),
        ""
    );
}

#[test]
fn brain_commit_subjects() {
    let env = Env::new();
    env.space("demo", &[("libs", &[]), ("app", &[])]);
    env.run(&["repo", "rm", "app"]);
    fs::write(brain(&env).join("inbox.md"), "# Inbox\n- x\n").unwrap();
    env.run(&["save", "-m", "notes"]);
    let log = env.git(&brain(&env), &["log", "--format=%s"]);
    assert_eq!(
        log,
        "save: notes\nrepo(demo): rm app\nrepo(demo): add app\nrepo(demo): add libs\nspace(demo): new\ninit(main): create brain"
    );
}
