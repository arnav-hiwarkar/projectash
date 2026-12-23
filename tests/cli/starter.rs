//! Starter files: new brains get the brain AGENTS.md and the starter workflows; `init` restores missing ones.

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;

const WORKFLOWS: [&str; 10] = [
    "extract-to-shared",
    "review-pr",
    "start-session",
    "triage",
    "wrap-up",
    "preflight",
    "research-round",
    "optimize",
    "pr-factory",
    "teach-workflow",
];

fn brain(env: &Env) -> PathBuf {
    env.run(&["init"]);
    env.home.join("projectash").canonicalize().unwrap()
}

fn skill(brain: &Path, wf: &str) -> PathBuf {
    brain.join("global/workflows").join(wf).join("SKILL.md")
}

fn commits(env: &Env, brain: &Path) -> usize {
    env.git(brain, &["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap()
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn new_brain_has_workflows() {
    let env = Env::new();
    let b = brain(&env);
    for wf in WORKFLOWS {
        let t = fs::read_to_string(skill(&b, wf)).unwrap();
        assert!(t.starts_with(&format!("---\nname: {wf}\n")), "{wf}: {t}");
    }
    assert!(b.join("AGENTS.md").is_file());
    assert_eq!(env.git(&b, &["status", "--porcelain"]), "");
}

#[test]
fn init_adds_missing_starter_files() {
    let env = Env::new();
    let b = brain(&env);
    let others: Vec<String> = WORKFLOWS
        .iter()
        .filter(|wf| **wf != "wrap-up")
        .copied()
        .collect::<Vec<_>>()
        .iter()
        .map(|wf| fs::read_to_string(skill(&b, wf)).unwrap())
        .collect();
    fs::remove_dir_all(skill(&b, "wrap-up").parent().unwrap()).unwrap();
    env.git(&b, &["commit", "-qam", "drop wrap-up"]);
    let before = commits(&env, &b);
    // An unrelated uncommitted edit stays uncommitted.
    write(&b.join("inbox.md"), "# Inbox\n- mine\n");

    let out = env.run(&["init"]);
    assert!(
        out.contains("added 1 starter files to ~/projectash"),
        "{out}"
    );
    assert!(skill(&b, "wrap-up").is_file());
    for (wf, t) in WORKFLOWS
        .iter()
        .filter(|wf| **wf != "wrap-up")
        .copied()
        .collect::<Vec<_>>()
        .iter()
        .zip(&others)
    {
        assert_eq!(&fs::read_to_string(skill(&b, wf)).unwrap(), t);
    }
    assert_eq!(commits(&env, &b), before + 1);
    let log = env.git(&b, &["log", "-1", "--format=%s", "--name-only"]);
    assert_eq!(
        log.trim(),
        "init(main): add starter files\n\nglobal/workflows/wrap-up/SKILL.md"
    );
    assert_eq!(env.git(&b, &["status", "--porcelain"]), "M inbox.md");

    // Nothing missing: the old message, no commit.
    let out = env.run(&["init"]);
    assert!(out.contains("already registered as main"), "{out}");
    assert_eq!(commits(&env, &b), before + 1);
}

#[test]
fn init_never_overwrites_edited_files() {
    let env = Env::new();
    let b = brain(&env);
    write(&skill(&b, "triage"), "mine\n");
    write(&b.join("AGENTS.md"), "my brain\n");
    let out = env.run(&["init"]);
    assert!(out.contains("already registered"), "{out}");
    assert_eq!(fs::read_to_string(skill(&b, "triage")).unwrap(), "mine\n");
    assert_eq!(
        fs::read_to_string(b.join("AGENTS.md")).unwrap(),
        "my brain\n"
    );
}

#[test]
fn upgrade_adds_factory_workflows_and_preserves_custom_content() {
    let env = Env::new();
    let b = brain(&env);
    for wf in ["preflight", "research-round", "optimize", "pr-factory"] {
        fs::remove_dir_all(skill(&b, wf).parent().unwrap()).unwrap();
    }
    write(&skill(&b, "custom"), "custom workflow\n");
    write(&skill(&b, "triage"), "edited workflow\n");
    env.git(&b, &["add", "."]);
    env.git(&b, &["commit", "-m", "old starter with custom workflows"]);

    env.run(&["init"]);
    for wf in ["preflight", "research-round", "optimize", "pr-factory"] {
        assert!(skill(&b, wf).is_file(), "{wf}");
    }
    assert_eq!(
        fs::read_to_string(skill(&b, "custom")).unwrap(),
        "custom workflow\n"
    );
    assert_eq!(
        fs::read_to_string(skill(&b, "triage")).unwrap(),
        "edited workflow\n"
    );
}

#[test]
fn context_lists_builtin_workflows() {
    let env = Env::new();
    let b = brain(&env);
    let code = env.root.join("code/demo");
    fs::create_dir_all(&code).unwrap();
    let space = b.join("spaces/demo");
    write(
        &space.join("space.toml"),
        &format!(
            "root = \"{}\"\nowner = \"me\"\n\n[repos.libs]\nurl = \"git@github.com:me/libs.git\"\ndefault = \"main\"\n",
            code.display()
        ),
    );
    let p = space.join("projects/fix-x");
    write(
        &p.join("project.toml"),
        "name = \"fix-x\"\ncreated = \"2026-03-01\"\nblueprint = \"fix\"\n\n[repos.libs]\nbase = \"main\"\nbranch = \"fix-x\"\n",
    );
    write(&p.join("notes.md"), "# fix-x\n\n## Status\nstarted\n");
    let ws = code.join("work/fix-x");
    write(
        &ws.join(".projectash/workspace.toml"),
        "instance = \"main\"\nspace = \"demo\"\nproject = \"fix-x\"\n",
    );
    env.run(&["-C", ws.to_str().unwrap(), "context"]);
    let t = fs::read_to_string(ws.join("AGENTS.md")).unwrap();
    for wf in WORKFLOWS {
        assert!(t.contains(&format!("- `{wf}`: ")), "{wf}: {t}");
        assert_eq!(
            fs::read_link(ws.join(".claude/skills").join(wf)).unwrap(),
            b.join("global/workflows").join(wf)
        );
    }
    assert!(t.contains("- `wrap-up`: "), "{t}");
    assert!(t.contains("(skill: .claude/skills/wrap-up)"), "{t}");
    assert_eq!(
        fs::read_link(ws.join(".claude/skills/wrap-up")).unwrap(),
        b.join("global/workflows/wrap-up")
    );
}

#[test]
fn brain_agents_md_short() {
    let env = Env::new();
    let b = brain(&env);
    let t = fs::read_to_string(b.join("AGENTS.md")).unwrap();
    assert!(t.lines().count() <= 40, "{t}");
    assert!(t.contains("global/workflows/"), "{t}");
}
