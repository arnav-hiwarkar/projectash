//! M0: init, instance, exit codes, prompt, -C, config location, ASCII output.

use std::fs;

use crate::common::Env;

fn config(env: &Env) -> String {
    fs::read_to_string(env.home.join(".config/projectash/config.toml")).unwrap_or_default()
}

#[test]
fn init_creates_brain() {
    let env = Env::new();
    let out = env.run(&["init"]);
    assert_eq!(
        out,
        "created brain ~/projectash (instance main)\n→ projectash space new NAME --root DIR\n"
    );
    let b = env.home.join("projectash");
    for f in [
        "projectash.toml",
        ".gitattributes",
        "AGENTS.md",
        "inbox.md",
        "global/rules.md",
    ] {
        assert!(b.join(f).is_file(), "{f}");
    }
    assert_eq!(
        fs::read_to_string(b.join("inbox.md")).unwrap(),
        "# Inbox\n\n"
    );
    assert!(
        fs::read_to_string(b.join("projectash.toml"))
            .unwrap()
            .contains("name = \"main\"")
    );
    assert!(
        !fs::read_to_string(b.join("projectash.toml"))
            .unwrap()
            .contains("default_space")
    );
    assert!(
        fs::read_to_string(b.join(".gitattributes"))
            .unwrap()
            .contains("inbox.md merge=union")
    );
    assert_eq!(
        fs::read_link(b.join("CLAUDE.md")).unwrap().to_str(),
        Some("AGENTS.md")
    );
    assert_eq!(env.git(&b, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(
        env.git(&b, &["log", "-1", "--format=%s"]),
        "init(main): create brain"
    );
    assert_eq!(env.git(&b, &["status", "--porcelain"]), "");
    let cfg = config(&env);
    assert!(cfg.contains("default = \"main\""), "{cfg}");
    assert!(cfg.contains("main = \"~/projectash\""), "{cfg}");
}

#[test]
fn init_is_idempotent() {
    let env = Env::new();
    env.run(&["init"]);
    let out = env.run(&["init"]);
    assert_eq!(out, "brain ~/projectash already registered as main\n");
    let b = env.home.join("projectash");
    assert_eq!(env.git(&b, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn init_finishes_a_partial_brain() {
    let env = Env::new();
    let b = env.home.join("half");
    fs::create_dir_all(&b).unwrap();
    fs::write(b.join("projectash.toml"), "name = \"half\"\n").unwrap();
    let out = env.run(&["init", "~/half"]);
    assert!(
        out.starts_with("created brain ~/half (instance half)\n"),
        "{out}"
    );
    assert_eq!(
        fs::read_to_string(b.join("projectash.toml")).unwrap(),
        "name = \"half\"\n"
    );
    assert!(b.join("AGENTS.md").is_file());
    assert_eq!(env.git(&b, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn init_refuses_nonempty_folder() {
    let env = Env::new();
    let d = env.home.join("stuff");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("notes.txt"), "mine").unwrap();
    let err = env.fail(&["init", "~/stuff"], 1);
    assert!(
        err.contains("~/stuff exists and is not a projectash brain; pick an empty folder"),
        "{err}"
    );
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
}

#[test]
fn init_second_brain_needs_name() {
    let env = Env::new();
    env.run(&["init"]);
    let err = env.fail(&["init", "~/team"], 2);
    assert!(
        err.contains("instance name 'main' is already used by ~/projectash; pass --name"),
        "{err}"
    );
    assert!(!env.home.join("team").exists());
    let out = env.run(&["init", "~/team", "--name", "team"]);
    assert!(
        out.starts_with("created brain ~/team (instance team)"),
        "{out}"
    );
    assert!(config(&env).contains("default = \"main\""));
}

#[test]
fn instance_add_use_ls() {
    let env = Env::new();
    env.run(&["init"]);
    env.run(&["init", "~/team", "--name", "team"]);
    // Register the team brain again under another name, from a fresh config.
    fs::remove_file(env.home.join(".config/projectash/config.toml")).unwrap();
    let out = env.run(&["instance", "add", "work", "~/team"]);
    assert_eq!(out, "added instance work  ~/team\n");
    env.run(&["instance", "add", "main", "~/projectash"]);
    let out = env.run(&["instance", "ls"]);
    assert_eq!(
        out,
        "  main  ~/projectash\n* work  ~/team\n→ projectash instance use NAME\n"
    );
    assert_eq!(
        env.run(&["instance", "use", "main"]),
        "default instance: main\n"
    );
    let out = env.run(&["instance", "ls"]);
    assert!(
        out.starts_with("* main  ~/projectash\n  work  ~/team\n"),
        "{out}"
    );
    let err = env.fail(&["instance", "use", "nope"], 1);
    assert!(
        err.contains("unknown instance 'nope' (known: main, work)"),
        "{err}"
    );
    let err = env.fail(&["instance", "add", "work", "~/projectash"], 2);
    assert!(err.contains("instance 'work' already exists"), "{err}");

    fs::rename(env.home.join("team"), env.home.join("team-moved")).unwrap();
    let out = env.run(&["instance", "ls"]);
    assert!(out.contains("  work  ~/team        missing\n"), "{out}");
}

#[test]
fn instance_ls_json() {
    let env = Env::new();
    let v: serde_json::Value =
        serde_json::from_str(&env.run(&["instance", "ls", "--json"])).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"instances": [], "next": "projectash setup"})
    );
    env.run(&["init"]);
    let v: serde_json::Value =
        serde_json::from_str(&env.run(&["instance", "ls", "--json"])).unwrap();
    assert_eq!(
        v,
        serde_json::json!({
            "instances": [{"name": "main", "path": "~/projectash", "default": true, "exists": true}],
            "next": "projectash instance use NAME"
        })
    );
}

#[test]
fn instance_add_rejects_non_brain() {
    let env = Env::new();
    fs::create_dir_all(env.home.join("empty")).unwrap();
    let err = env.fail(&["instance", "add", "x", "~/empty"], 1);
    assert!(
        err.contains("~/empty is not a brain → projectash init ~/empty"),
        "{err}"
    );
}

#[test]
fn unimplemented_command_exits_1() {
    // `ui` is the last command implemented (M8), so this test stays valid while earlier milestones land.
    let env = Env::new();
    let err = env.fail(&["ui"], 1);
    assert_eq!(err, "error: `projectash ui` is not yet implemented\n");
}

#[test]
fn usage_error_exits_2() {
    let env = Env::new();
    env.fail(&["--bogus"], 2);
    env.fail(&["update", "--continue", "--abort"], 2);
    env.fail(&["run"], 2);
    env.fail(&["review", "effectcraft", "notanumber"], 2);
}

#[test]
fn invalid_name_exits_2_with_slug() {
    let env = Env::new();
    let err = env.fail(&["new", "Blur Edge"], 2);
    assert!(
        err.contains(
            "invalid name 'Blur Edge': use a-z 0-9 . _ - and start with a letter or digit (try 'blur-edge')"
        ),
        "{err}"
    );
}

#[test]
fn bare_command_suggests_setup() {
    let env = Env::new();
    assert_eq!(
        env.run(&[]),
        "Projectash isn't set up yet.\n→ projectash setup\n"
    );
}

#[test]
fn help_lists_every_command() {
    // rename (M5) and schedule (M7) are left out: those milestones remove them (SPEC §20, §15.3).
    let env = Env::new();
    let out = env.run(&["--help"]);
    for c in [
        "setup",
        "init",
        "instance",
        "space",
        "repo",
        "blueprint",
        "new",
        "open",
        "add",
        "drop",
        "review",
        "fork",
        "main",
        "path",
        "done",
        "sync",
        "update",
        "run",
        "push",
        "pr",
        "learn",
        "recall",
        "resume",
        "note",
        "triage",
        "context",
        "save",
        "status",
        "ls",
        "board",
        "log",
        "ui",
        "shell-init",
        "completions",
        "prompt",
        "guide",
        "doctor",
        "gc",
    ] {
        assert!(
            out.lines()
                .any(|l| l.trim_start().starts_with(&format!("{c} "))),
            "{c}"
        );
    }
}

fn workspace(env: &Env) -> std::path::PathBuf {
    let ws = env.root.join("code/work/blur");
    fs::create_dir_all(ws.join(".projectash")).unwrap();
    fs::create_dir_all(ws.join("effectcraft/src")).unwrap();
    fs::write(
        ws.join(".projectash/workspace.toml"),
        "instance = \"main\"\nspace = \"artcraft\"\nproject = \"blur\"\n",
    )
    .unwrap();
    ws
}

#[test]
fn prompt_inside_workspace() {
    let env = Env::new();
    let ws = workspace(&env);
    assert_eq!(
        env.run_in(&ws.join("effectcraft/src"), &["prompt"]),
        "artcraft/blur\n"
    );
}

#[test]
fn prompt_outside_is_silent() {
    let env = Env::new();
    assert_eq!(env.run(&["prompt"]), "");
    let bad = env.root.join("bad");
    fs::create_dir_all(bad.join(".projectash")).unwrap();
    fs::write(bad.join(".projectash/workspace.toml"), "not toml [").unwrap();
    assert_eq!(env.run_in(&bad, &["prompt"]), "");
}

#[test]
fn dash_c_changes_dir() {
    let env = Env::new();
    let ws = workspace(&env);
    assert_eq!(
        env.run(&["-C", &ws.display().to_string(), "prompt"]),
        "artcraft/blur\n"
    );
    let err = env.fail(&["-C", "/does/not/exist", "status"], 1);
    assert!(err.contains("cannot use -C /does/not/exist"), "{err}");
}

#[test]
fn xdg_config_used_without_override() {
    let env = Env::new();
    let xdg = env.root.join("xdg");
    env.cmd()
        .env_remove("PROJECTASH_CONFIG")
        .env("XDG_CONFIG_HOME", &xdg)
        .arg("init")
        .assert()
        .success();
    let cfg = fs::read_to_string(xdg.join("projectash/config.toml")).unwrap();
    assert!(cfg.contains("main = \"~/projectash\""), "{cfg}");
}

#[test]
fn ascii_next_line() {
    let env = Env::new();
    let out = env.cmd().env("PROJECTASH_ASCII", "1").assert().success();
    let stdout = String::from_utf8_lossy(&out.get_output().stdout).into_owned();
    assert_eq!(
        stdout,
        "Projectash isn't set up yet.\n-> projectash setup\n"
    );
}

#[test]
fn harness_remotes_and_gh_stub() {
    let env = Env::new();
    let url = env.remote("effectcraft");
    assert!(url.starts_with("file://"));
    let bare = env.root.join("remotes/effectcraft.git");
    assert_eq!(env.git(&bare, &["rev-list", "--count", "main"]), "1");
    let sha = env.commit_to("effectcraft", "feature", "src/a.rs", "fn a() {}\n");
    assert_eq!(env.git(&bare, &["rev-parse", "feature"]), sha);
    assert_eq!(env.git(&bare, &["rev-list", "--count", "feature"]), "2");

    env.gh("pr view", "{\"number\":7}", 0);
    env.gh("pr", "", 3);
    let gh = env.root.join("bin/gh");
    let stub = |args: &[&str]| {
        std::process::Command::new(&gh)
            .env("GH_STUB_DIR", env.root.join("gh"))
            .args(args)
            .output()
            .unwrap()
    };
    let out = stub(&["pr", "view", "--json", "number"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "{\"number\":7}");
    assert_eq!(stub(&["pr", "create"]).status.code(), Some(3));
    assert_eq!(stub(&["repo", "list"]).status.code(), Some(1));
    assert_eq!(
        env.gh_calls(),
        vec!["pr view --json number", "pr create", "repo list"]
    );
    env.no_gh();
    assert!(!gh.exists());
    assert_eq!(env.redact(&format!("{}/x", env.root.display())), "<ROOT>/x");
}
