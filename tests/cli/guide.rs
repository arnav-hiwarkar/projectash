use std::fs;
use std::path::Path;

use crate::common::Env;

const TOPICS: &[&str] = &[
    "concepts",
    "worktrees",
    "memory",
    "blueprints",
    "agents",
    "views",
];

#[test]
fn guide_lists_topics() {
    let env = Env::new();
    let out = env.run(&["guide"]);
    for t in TOPICS {
        assert!(out.lines().any(|l| l.starts_with(t)), "{t} missing:\n{out}");
    }
    assert!(out.contains("concepts    Concepts\n"), "{out}");
    assert!(
        out.trim_end().ends_with("→ projectash guide concepts"),
        "{out}"
    );
}

#[test]
fn guide_help_names_every_topic() {
    let env = Env::new();
    let out = env.run(&["guide", "--help"]);
    let about = out.lines().next().unwrap_or_default();
    for t in TOPICS {
        assert!(about.contains(t), "{t} missing from {about:?}");
    }
}

#[test]
fn guide_prints_concepts() {
    let env = Env::new();
    let out = env.run(&["guide", "concepts"]);
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/guide/concepts.md");
    assert_eq!(out, fs::read_to_string(docs).unwrap());
}

#[test]
fn guide_unknown_topic_exit_2() {
    let env = Env::new();
    let err = env.fail(&["guide", "nope"], 2);
    assert!(err.contains("unknown guide 'nope'"), "{err}");
    for t in TOPICS {
        assert!(err.contains(t), "{t} missing:\n{err}");
    }
}

#[test]
fn guide_works_without_setup() {
    let env = Env::new();
    env.run(&["guide", "agents"]);
    assert!(!env.home.join(".config/projectash").exists());
}

#[test]
fn embedded_guides_match_docs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let names = |dir: &str| {
        let mut v: Vec<String> = fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md"))
            .collect();
        v.sort();
        v
    };
    let docs = names("docs/guide");
    assert_eq!(docs, names("src/builtin/guides"), "guide file sets differ");
    for n in &docs {
        assert_eq!(
            fs::read(root.join("docs/guide").join(n)).unwrap(),
            fs::read(root.join("src/builtin/guides").join(n)).unwrap(),
            "src/builtin/guides/{n} differs from docs/guide/{n}; copy one over the other"
        );
    }
}

#[test]
fn agents_guide_includes_host_bootstrap_and_safe_memory_workflow() {
    let env = Env::new();
    let out = env.run(&["guide", "agents"]);
    for text in [
        "Muse, Dot, or any host",
        "projectash prompt",
        "projectash context --print",
        "instance ls",
        "space ls",
        "setup --yes",
        "repo import",
        "recall --path",
        "board",
        "--json",
        "paired-workspace",
        "git rev-parse HEAD",
        "never as a startup",
        "preflight",
        "research-round",
        "optimize",
        "pr-factory",
        "teach-workflow",
        "customized starters are preserved",
    ] {
        assert!(out.contains(text), "agents guide missing {text:?}");
    }
}
