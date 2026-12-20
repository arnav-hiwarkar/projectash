//! setup: the guided first run (SPEC §9.1, M4 §4).

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

/// Every path under HOME outside projectash's own folders (brain, code root, config, state), with its
/// mode and, for files and symlinks, its bytes or target. Folder mtimes, and the parents of those
/// folders, are left out: creating projectash's folders touches them.
fn home_snapshot(env: &Env) -> Vec<String> {
    let skip: Vec<PathBuf> = [
        "projectash",
        "code",
        ".config/projectash",
        ".local/state/projectash",
    ]
    .iter()
    .map(|p| env.home.join(p))
    .collect();
    fn walk(dir: &Path, skip: &[PathBuf], out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if skip.contains(&p) {
                continue;
            }
            let m = fs::symlink_metadata(&p).unwrap();
            let head = format!("{} mode={:o}", p.display(), m.mode());
            if m.file_type().is_symlink() {
                out.push(format!(
                    "{head} -> {}",
                    fs::read_link(&p).unwrap().display()
                ));
            } else if m.is_dir() {
                // The parents of projectash's folders (~/.config, ~/.local/state) may be created.
                if !skip.iter().any(|s| s.starts_with(&p)) {
                    out.push(format!("{head} dir"));
                }
                walk(&p, skip, out);
            } else {
                out.push(format!(
                    "{head} mtime={}.{} {:?}",
                    m.mtime(),
                    m.mtime_nsec(),
                    fs::read(&p).unwrap()
                ));
            }
        }
    }
    let mut out = Vec::new();
    walk(&env.home, &skip, &mut out);
    out.sort();
    out
}

/// `setup -y` for space demo (root ~/code/demo) with `extra` args; returns stdout.
fn setup(env: &Env, extra: &[&str]) -> String {
    let b = brain(env).display().to_string();
    let root = env.home.join("code/demo").display().to_string();
    let mut args = vec![
        "setup",
        "-y",
        "--brain",
        &b,
        "-s",
        "demo",
        "--root",
        &root,
        "--owner",
        "tester",
        "--open-cmd",
        "/usr/bin/true {path}",
    ];
    args.extend(extra);
    env.run(&args)
}

fn commits(env: &Env) -> String {
    env.git(&brain(env), &["rev-list", "--count", "HEAD"])
}

#[test]
fn setup_noninteractive_full() {
    let env = Env::new();
    let libs = env.remote("libs");
    let before = home_snapshot(&env);
    let out = setup(
        &env,
        &[
            "--repos",
            &libs,
            "--skills-dirs",
            ".claude/skills,.agents/skills",
        ],
    );
    assert_eq!(
        home_snapshot(&env),
        before,
        "setup changed a file outside its folders"
    );

    let b = brain(&env);
    assert!(b.join("projectash.toml").is_file());
    let toml = fs::read_to_string(b.join("projectash.toml")).unwrap();
    assert!(toml.contains(r#"open = "/usr/bin/true {path}""#), "{toml}");
    assert!(
        toml.contains(r#"skills_dirs = [".claude/skills", ".agents/skills"]"#),
        "{toml}"
    );
    assert!(toml.contains("push = false"), "{toml}");
    let space = fs::read_to_string(b.join("spaces/demo/space.toml")).unwrap();
    assert!(space.contains("root = \"~/code/demo\""), "{space}");
    assert!(space.contains("owner = \"tester\""), "{space}");
    assert!(space.contains("[repos.libs]"), "{space}");
    let code = env.home.join("code/demo");
    assert!(code.join("repos/libs.git").is_dir());
    assert!(code.join("work/main/libs/README.md").is_file());
    assert!(env.run(&["instance", "ls"]).contains("main"));
    // The brain is committed clean.
    assert_eq!(env.git(&b, &["status", "--porcelain"]), "");

    for want in [
        "created ~/projectash (instance main)",
        "created demo (root ~/code/demo, owner tester)",
        "projectash shell-init",
        "sync --all --quiet >> ",
        "projectash new NAME libs --open",
        "projectash board",
        "projectash open main",
    ] {
        assert!(out.contains(want), "missing {want:?} in:\n{out}");
    }
    // Child commands (repo add, main) print no `→` lines of their own; only setup's last line has one.
    let hints: Vec<&str> = out.lines().filter(|l| l.starts_with('→')).collect();
    assert_eq!(hints, ["→ projectash new NAME libs --open"], "{out}");
    // No gh call without --remote github or a missing --owner.
    assert!(env.gh_calls().is_empty(), "{:?}", env.gh_calls());
}

#[test]
fn setup_is_idempotent() {
    let env = Env::new();
    let libs = env.remote("libs");
    setup(&env, &["--repos", &libs]);
    let n = commits(&env);
    let space = fs::read_to_string(brain(&env).join("spaces/demo/space.toml")).unwrap();
    let out = setup(&env, &["--repos", &libs]);
    assert_eq!(commits(&env), n, "a re-run committed again:\n{out}");
    assert_eq!(
        fs::read_to_string(brain(&env).join("spaces/demo/space.toml")).unwrap(),
        space
    );
    for want in [
        "~/projectash (instance main)",
        "demo (root ~/code/demo, already set up)",
        "libs already registered",
    ] {
        assert!(out.contains(want), "missing {want:?} in:\n{out}");
    }
    // Without --repos, a re-run says what's registered.
    let out = setup(&env, &[]);
    assert!(out.contains("libs (already registered)"), "{out}");
    assert_eq!(commits(&env), n);
}

#[test]
fn setup_from_existing_brain() {
    let a = Env::new();
    let libs = a.remote("libs");
    setup(&a, &["--repos", &libs]);
    a.run(&["-s", "demo", "new", "feat", "libs"]);
    let remote = a.bare("brain");
    a.git(&brain(&a), &["push", "-q", &remote, "HEAD:refs/heads/main"]);

    let b = Env::new();
    let dest = brain(&b).display().to_string();
    let before = home_snapshot(&b);
    let out = b.run(&["setup", "-y", "--from", &remote, "--brain", &dest]);
    assert_eq!(home_snapshot(&b), before);
    assert!(brain(&b).join("spaces/demo/projects/feat").is_dir());
    assert!(b.run(&["instance", "ls"]).contains("main"));
    let code = b.home.join("code/demo");
    assert!(code.join("repos/libs.git").is_dir(), "{out}");
    assert!(code.join("work/main/libs/README.md").is_file(), "{out}");
    assert!(out.contains("→ projectash -s demo open feat"), "{out}");
    // Opening the project rebuilds its workspace from the cloned brain.
    b.run(&["-s", "demo", "open", "feat"]);
    assert!(code.join("work/feat/libs/README.md").is_file());

    // Re-running reuses the brain instead of cloning over it.
    let out = b.run(&["setup", "-y", "--from", &remote, "--brain", &dest]);
    assert!(out.contains("exists; not cloning"), "{out}");
}

#[test]
fn setup_from_never_saves_local_edits_in_either_instance() {
    let source = Env::new();
    source.run(&["init"]);
    let remote = source.bare("brain");
    source.git(
        &brain(&source),
        &["push", "-q", &remote, "HEAD:refs/heads/main"],
    );

    let env = Env::new();
    env.run(&["init"]);
    let local = brain(&env);
    let restored = env.home.join("shared");
    let args = [
        "setup",
        "-y",
        "--from",
        &remote,
        "--brain",
        restored.to_str().unwrap(),
    ];
    fs::write(local.join("inbox.md"), "# Inbox\n- pending\n").unwrap();
    env.run(&args);
    assert_eq!(
        env.git(&local, &["status", "--porcelain"]).trim(),
        "M inbox.md"
    );

    fs::write(restored.join("inbox.md"), "# Inbox\n- review first\n").unwrap();
    env.run(&args);
    for dir in [local, restored] {
        assert_eq!(
            env.git(&dir, &["status", "--porcelain"]).trim(),
            "M inbox.md"
        );
    }
}

/// The cloned brain's name (`main`) is already taken on this machine: it is registered as `main-2`
/// (or as `-i NAME`), and the printed commands name it.
#[test]
fn setup_from_picks_free_instance_name() {
    let a = Env::new();
    let libs = a.remote("libs");
    setup(&a, &["--repos", &libs]);
    a.run(&["-s", "demo", "new", "feat", "libs"]);
    let remote = a.bare("brain");
    a.git(&brain(&a), &["push", "-q", &remote, "HEAD:refs/heads/main"]);

    let b = Env::new();
    let mine = b.home.join("mine").display().to_string();
    b.run(&["init", &mine]);
    let dest = brain(&b).display().to_string();
    let out = b.run(&["setup", "-y", "--from", &remote, "--brain", &dest]);
    assert!(out.contains("(instance main-2)"), "{out}");
    assert!(
        out.contains("→ projectash -i main-2 -s demo open feat"),
        "{out}"
    );
    assert!(out.contains("→ projectash -i main-2 board"), "{out}");
    let ls = b.run(&["instance", "ls"]);
    assert!(ls.contains("main-2"), "{ls}");
    b.run(&["-i", "main-2", "-s", "demo", "open", "feat"]);

    let dest = b.home.join("work-brain").display().to_string();
    let out = b.run(&[
        "-i", "work", "setup", "-y", "--from", &remote, "--brain", &dest,
    ]);
    assert!(out.contains("(instance work)"), "{out}");
    assert!(
        out.contains("→ projectash -i work -s demo open feat"),
        "{out}"
    );
    let dest = b.home.join("third").display().to_string();
    let err = b.fail(
        &[
            "-i", "work", "setup", "-y", "--from", &remote, "--brain", &dest,
        ],
        2,
    );
    assert!(err.contains("-i NAME"), "{err}");
    assert!(!b.home.join("third").exists(), "cloned before refusing");
}

#[test]
fn setup_prints_global_rules_line_when_file_exists() {
    let env = Env::new();
    for (f, text) in [
        (".claude/CLAUDE.md", "# my claude rules\n"),
        (".codex/AGENTS.md", "# my codex rules\n"),
        (".zshrc", "# my rc\n"),
    ] {
        let p = env.home.join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
    }
    let before = home_snapshot(&env);
    let out = setup(&env, &[]);
    assert_eq!(home_snapshot(&env), before, "setup edited a user file");
    assert_eq!(
        fs::read_to_string(env.home.join(".claude/CLAUDE.md")).unwrap(),
        "# my claude rules\n"
    );
    assert!(
        out.contains("add this line to ~/.claude/CLAUDE.md:"),
        "{out}"
    );
    assert!(out.contains("@~/projectash/global/rules.md"), "{out}");
    assert!(
        out.contains("Read ~/projectash/global/rules.md before starting work."),
        "{out}"
    );
    // Both tools found: both skills folders by default.
    let toml = fs::read_to_string(brain(&env).join("projectash.toml")).unwrap();
    assert!(
        toml.contains(r#"skills_dirs = [".claude/skills", ".agents/skills"]"#),
        "{toml}"
    );
}

#[test]
fn setup_symlinks_missing_claude_md() {
    let env = Env::new();
    fs::create_dir_all(env.home.join(".claude")).unwrap();
    let out = setup(&env, &[]);
    let link = env.home.join(".claude/CLAUDE.md");
    assert_eq!(
        fs::read_link(&link).unwrap(),
        brain(&env).join("global/rules.md")
    );
    assert!(out.contains("linked ~/.claude/CLAUDE.md"), "{out}");
    let out = setup(&env, &[]);
    assert!(out.contains("links to the global rules"), "{out}");
}

#[test]
fn setup_import_dir() {
    let env = Env::new();
    let old = env.root.join("old");
    fs::create_dir_all(&old).unwrap();
    let url = env.remote("alpha");
    env.git(&old, &["clone", "-q", &url, "alpha"]);
    fs::write(old.join("AGENTS.md"), "# old agents\n").unwrap();
    let out = setup(&env, &["--import", &old.display().to_string()]);
    let space = fs::read_to_string(brain(&env).join("spaces/demo/space.toml")).unwrap();
    assert!(space.contains("[repos.alpha]"), "{space}\n{out}");
    assert!(env.home.join("code/demo/work/main/alpha").is_dir());
    assert!(out.contains("1 memory file"), "{out}");
}

#[test]
fn setup_remote_github_with_stub() {
    let env = Env::new();
    env.gh("api user", "tester\n", 0);
    env.gh("repo create", "", 0);
    setup(&env, &["--remote", "github", "--push"]);
    let calls = env.gh_calls();
    assert!(
        calls.iter().any(|c| c.starts_with(&format!(
            "repo create tester/projectash-brain --private --source {} --push",
            brain(&env).display()
        ))),
        "{calls:?}"
    );
    let toml = fs::read_to_string(brain(&env).join("projectash.toml")).unwrap();
    assert!(toml.contains("push = true"), "{toml}");
}

#[test]
fn setup_remote_url() {
    let env = Env::new();
    let url = env.bare("brain");
    let out = setup(&env, &["--remote", &url]);
    assert_eq!(env.git(&brain(&env), &["remote", "get-url", "origin"]), url);
    assert!(out.contains("push        off"), "{out}");
    let out = setup(&env, &[]);
    assert!(out.contains("(already set)"), "{out}");
}

#[test]
fn setup_noninteractive_needs_space_exit_2() {
    let env = Env::new();
    let b = brain(&env).display().to_string();
    let err = env.fail(&["setup", "-y", "--brain", &b], 2);
    assert!(err.contains("space name: pass -s NAME"), "{err}");
    assert!(
        !brain(&env).exists(),
        "the brain was made before the usage error"
    );
}

#[test]
fn setup_rerun_without_space_uses_default_space() {
    let env = Env::new();
    setup(&env, &[]);
    let b = brain(&env).display().to_string();
    let out = env.run(&["setup", "-y", "--brain", &b]);
    assert!(out.contains("ready: instance main, space demo"), "{out}");
}

#[test]
fn setup_removed_flags_exit_2() {
    let env = Env::new();
    for flag in [&["--shell-rc"][..], &["--schedule", "30m"], &["--no-clone"]] {
        let mut args = vec!["setup", "-y", "-s", "demo"];
        args.extend(flag);
        env.fail(&args, 2);
    }
}
