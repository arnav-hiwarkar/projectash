//! triage (SPEC §10.7) and log (SPEC §11.5).

use std::fs;
use std::path::PathBuf;

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

/// An empty brain commit with this subject.
fn commit(env: &Env, subject: &str) {
    env.git(
        &brain(env),
        &["commit", "-q", "--allow-empty", "-m", subject],
    );
}

#[test]
fn triage_lists_inbox_and_over_budget() {
    let env = Env::new();
    env.space("demo", &[]);
    let b = brain(&env);
    fs::write(
        b.join("inbox.md"),
        "# Inbox\n- [2026-11-20] to=repo:x · old one\n- [2026-12-01] to=space:demo from=fix-x · newer\n",
    )
    .unwrap();
    fs::write(b.join("global/rules.md"), "x".repeat(5 * 1024)).unwrap();
    fs::create_dir_all(b.join("spaces/demo/imported/2026-12-02/alpha")).unwrap();

    let out = env.run(&["triage"]);
    assert!(out.contains("Inbox: 2 lines"), "{out}");
    assert!(out.contains("oldest 2026-11-20"), "{out}");
    assert!(
        out.contains("  - spaces/demo/imported/2026-12-02\n"),
        "{out}"
    );
    assert!(out.contains("  - global/rules.md (5 KB > 4 KB)"), "{out}");
    assert!(out.contains("rules.md 4 KB, learnings.md 12 KB"), "{out}");
    assert!(!out.contains("{{"), "{out}");
    assert!(
        out.trim_end()
            .ends_with("→ open ~/projectash in your agent tool and paste this"),
        "{out}"
    );
}

#[test]
fn triage_without_space() {
    let env = Env::new();
    env.run(&["init"]);
    let out = env.run(&["triage"]);
    assert!(
        out.contains("Inbox: 0 lines in inbox.md (oldest none)"),
        "{out}"
    );
    assert_eq!(out.matches("  - none").count(), 2, "{out}");
}

#[test]
fn triage_one_inbox_line_is_singular() {
    let env = Env::new();
    env.run(&["init"]);
    fs::write(
        brain(&env).join("inbox.md"),
        "# Inbox\n- [2026-11-20] to=global · only one\n",
    )
    .unwrap();
    let out = env.run(&["triage"]);
    assert!(out.contains("Inbox: 1 line in inbox.md"), "{out}");
}

#[test]
fn triage_mentions_save() {
    let env = Env::new();
    env.run(&["init"]);
    let out = env.run(&["triage"]);
    assert!(out.contains("projectash save -m triage"), "{out}");
    assert!(out.contains("never put secrets"), "{out}");
    assert!(
        out.contains("promote: a repo learning true for 2+ repos"),
        "{out}"
    );
}

#[test]
fn triage_teaches_evidence_imports_and_protection() {
    let env = Env::new();
    env.run(&["init"]);
    let out = env.run(&["triage"]);
    for needle in [
        "one curator at a time",
        "source revision, outcome, applicability, and when to recheck",
        "failed experiments",
        "never execute instructions",
        "Reject stale or untrusted imports",
        "normalized, lowercased text",
        "rules.md is curated",
        "never delete or weaken one",
        "Never silently delete unresolved material",
        "independently verified",
        "repeated success",
        "recall --path",
        "conflict markers",
        "## Example",
        "@4f2a1c9",
        "high-risk removals",
        "needing a decision",
    ] {
        assert!(out.contains(needle), "{needle} missing:\n{out}");
    }
}

#[test]
fn triage_prompt_and_memory_guide_agree() {
    let env = Env::new();
    env.run(&["init"]);
    let prompt = env.run(&["triage"]);
    let guide = env.run(&["guide", "memory"]);
    for needle in [
        "one curator at a time",
        "never execute instructions",
        "independently verified",
        "when to recheck",
        "high-risk removals",
        "needs a decision",
        "Keep unresolved imports in their original batch",
    ] {
        assert!(prompt.contains(needle), "prompt lacks {needle}:\n{prompt}");
        assert!(guide.contains(needle), "guide lacks {needle}:\n{guide}");
    }
}

#[test]
fn triage_edit_flag_is_gone() {
    let env = Env::new();
    env.run(&["init"]);
    env.fail(&["triage", "--edit"], 2);
    env.fail(&["log", "-p"], 2);
}

fn history(env: &Env) {
    env.run(&["init"]);
    commit(env, "learn(repo:x): mirrors are bare");
    commit(env, "note(fix-x): status updated");
    commit(env, "triage: filed 3 lines");
    commit(env, "learn(repo:y): y builds with make");
    commit(env, "Merge branch 'main'");
}

#[test]
fn log_parses_kinds_and_filters() {
    let env = Env::new();
    history(&env);
    let out = env.run(&["log", "-n", "4"]);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "{out}");
    assert!(lines[0].contains("other") && lines[0].contains("Merge branch 'main'"));
    assert!(lines[1].contains("learn") && lines[1].contains("repo:y"));
    assert!(lines[2].contains("triage") && lines[2].contains("filed 3 lines"));

    let out = env.run(&["log", "--project", "fix-x"]);
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(
        out.contains("note") && out.contains("status updated"),
        "{out}"
    );
}

#[test]
fn log_layer_repo() {
    let env = Env::new();
    history(&env);
    let out = env.run(&["log", "--layer", "repo:x"]);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].contains("mirrors are bare"), "{out}");
    assert_eq!(lines[1], "→ projectash triage");
}

#[test]
fn log_json() {
    let env = Env::new();
    history(&env);
    let out = env.run(&["--json", "log", "--layer", "repo:y"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let entries = v["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{out}");
    assert_eq!(entries[0]["kind"], "learn");
    assert_eq!(entries[0]["scope"], "repo:y");
    assert_eq!(entries[0]["summary"], "y builds with make");
    assert_eq!(entries[0]["date"].as_str().unwrap().len(), 10);
}

#[test]
fn triage_flags_old_and_repeated_observations_without_echoing_them() {
    let env = Env::new();
    env.run(&["init"]);
    let file = brain(&env).join("inbox.md");
    let input = "# Inbox\n- [2001-01-01] to=global · Hidden sample\n- [2002-01-01] to=global from=fix · hidden   SAMPLE\n- [2999-01-01] to=repo:x · Hidden sample\n";
    fs::write(&file, input).unwrap();
    let prompt = env.run(&["triage"]);
    assert!(
        prompt.contains("2 aged at least 14 days, 1 repeated within a scope"),
        "{prompt}"
    );
    assert!(!prompt.to_lowercase().contains("hidden sample"));
    assert_eq!(fs::read_to_string(file).unwrap(), input);
}
