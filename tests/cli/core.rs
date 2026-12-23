//! M0: init, instance, exit codes, prompt, -C, config location, ASCII output.

use std::fs;
use std::path::Path;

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

/// Every file under `dir` with its bytes, to prove a command changed nothing.
fn snapshot(dir: &Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(snapshot(&p));
        } else {
            out.insert(p.clone(), fs::read(&p).unwrap());
        }
    }
    out
}

#[test]
fn instance_add_default_registers_and_selects_without_touching_the_brain() {
    let env = Env::new();
    env.run(&["init"]);
    env.run(&["init", "~/team", "--name", "team"]);
    let main_only = "default = \"main\"\n\n[instances]\nmain = \"~/projectash\"\n";
    fs::write(env.home.join(".config/projectash/config.toml"), main_only).unwrap();
    let before = snapshot(&env.home.join("team"));
    let gitconfig = fs::read(env.home.join(".gitconfig")).unwrap();

    let add = ["instance", "add", "work", "~/team", "--default"];
    assert_eq!(env.run(&add), "added instance work  ~/team (default)\n");
    assert!(config(&env).contains("default = \"work\""));
    // A provisioning script can run it again, also after another default was picked.
    env.run(&["instance", "use", "main"]);
    assert_eq!(env.run(&add), "default instance: work\n");
    assert!(config(&env).contains("default = \"work\""));

    // The name can't be moved to another brain, and a refusal leaves the default alone.
    let err = env.fail(&["instance", "add", "main", "~/team", "--default"], 2);
    assert!(err.contains("instance 'main' already exists"), "{err}");
    assert!(config(&env).contains("default = \"work\""));

    assert_eq!(snapshot(&env.home.join("team")), before);
    assert_eq!(fs::read(env.home.join(".gitconfig")).unwrap(), gitconfig);
}

#[test]
fn instance_add_reports_a_brain_git_refuses_to_read() {
    let env = Env::new();
    env.run(&["init"]);
    // What git does when another user owns the clone, e.g. a brain mounted into a container.
    let out = env
        .cmd()
        .current_dir(&env.home)
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .args(["instance", "add", "x", "~/projectash"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("safe.directory"), "{err}");
    assert!(!err.contains("projectash init"), "{err}");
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
            "instances": [{
                "name": "main",
                "path": env.home.join("projectash").display().to_string(),
                "default": true,
                "exists": true
            }],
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
fn rename_is_not_a_command() {
    // Deferred past v1 (SPEC §20): not in --help, not in completions, a usage error.
    let env = Env::new();
    env.fail(&["rename", "x"], 2);
    let help = env.run(&["--help"]);
    assert!(!help.contains("rename"), "{help}");
    for shell in ["bash", "zsh", "fish"] {
        let out = env.run(&["completions", shell]);
        assert!(!out.contains("rename"), "{shell}: {out}");
    }
    let rules = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/builtin/brain/global/rules.md"),
    )
    .unwrap();
    assert!(!rules.contains("rename"), "{rules}");
}

#[test]
fn ui_without_a_terminal_exits_1() {
    let env = Env::new();
    let err = env.fail(&["ui"], 1);
    assert_eq!(
        err,
        "error: ui needs a terminal; for plain output: projectash board\n"
    );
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
    // schedule (M7) is left out: that milestone removes it (SPEC §20, §15.3).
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

#[test]
fn a_brain_must_be_its_own_repo() {
    let env = Env::new();
    let outer = env.home.join("outer");
    fs::create_dir_all(outer.join("brain")).unwrap();
    fs::write(outer.join("brain/projectash.toml"), "name = \"main\"\n").unwrap();
    env.git(&outer, &["init", "-q", "-b", "main"]);
    env.git(&outer, &["add", "-A"]);
    env.git(&outer, &["commit", "-q", "-m", "x"]);
    for args in [
        &["init", "~/outer/brain"][..],
        &["instance", "add", "x", "~/outer/brain"],
    ] {
        let err = env.fail(args, 1);
        assert!(
            err.contains("~/outer/brain is inside the git repo ~/outer; a brain must be the top of its own repo"),
            "{err}"
        );
    }
    assert!(!outer.join("brain/.git").exists());
    assert_eq!(config(&env), "");
}

#[test]
fn instance_add_rejects_an_unparsable_brain() {
    let env = Env::new();
    env.run(&["init"]);
    let b = env.home.join("projectash");
    fs::write(b.join("projectash.toml"), "not toml [").unwrap();
    env.git(&b, &["commit", "-q", "-am", "break"]);
    let err = env.fail(&["instance", "add", "x", "~/projectash"], 1);
    assert!(
        err.contains("invalid ") && err.contains("fix the file by hand"),
        "{err}"
    );
}

#[test]
fn init_resumes_after_git_init() {
    let env = Env::new();
    let b = env.home.join("fresh");
    fs::create_dir_all(&b).unwrap();
    env.git(&b, &["init", "-q", "-b", "main"]);
    let out = env.run(&["init", "~/fresh"]);
    assert!(
        out.starts_with("created brain ~/fresh (instance main)\n"),
        "{out}"
    );
    assert_eq!(env.git(&b, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn init_makes_the_first_commit_even_without_autocommit() {
    let env = Env::new();
    let b = env.home.join("quiet");
    fs::create_dir_all(&b).unwrap();
    fs::write(
        b.join("projectash.toml"),
        "name = \"quiet\"\n[git]\nautocommit = false\n",
    )
    .unwrap();
    env.run(&["init", "~/quiet"]);
    assert_eq!(env.git(&b, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(env.git(&b, &["status", "--porcelain"]), "");
    // A re-run sees a complete brain.
    assert_eq!(
        env.run(&["init", "~/quiet"]),
        "brain ~/quiet already registered as quiet\n"
    );
}

#[test]
fn a_symlinked_config_is_edited_in_place() {
    let env = Env::new();
    let real = env.home.join("dotfiles/projectash.toml");
    fs::create_dir_all(real.parent().unwrap()).unwrap();
    fs::write(&real, "# mine\n").unwrap();
    let link = env.home.join(".config/projectash/config.toml");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    env.run(&["init"]);
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    let text = fs::read_to_string(&real).unwrap();
    assert!(
        text.contains("# mine") && text.contains("main = \"~/projectash\""),
        "{text}"
    );
    assert!(env.home.join("dotfiles/config.lock").is_file());
}

#[test]
fn git_config_from_the_environment_is_ignored() {
    let env = Env::new();
    env.cmd()
        .env(
            "GIT_CONFIG_PARAMETERS",
            "'user.email'='injected@example.com'",
        )
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "user.name")
        .env("GIT_CONFIG_VALUE_0", "Injected")
        .arg("init")
        .assert()
        .success();
    let b = env.home.join("projectash");
    assert_eq!(
        env.git(&b, &["log", "-1", "--format=%an <%ae>"]),
        "Test <test@example.com>"
    );
}

#[test]
fn relative_xdg_dirs_are_ignored() {
    let env = Env::new();
    env.cmd()
        .env_remove("PROJECTASH_CONFIG")
        .env("XDG_CONFIG_HOME", "rel")
        .arg("init")
        .assert()
        .success();
    assert!(config(&env).contains("main = \"~/projectash\""));
    assert!(!env.home.join("rel").exists());
}
