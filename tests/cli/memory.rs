//! `learn` and `note`: a hand-written space, project and workspace (no `new` needed).

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;

struct Fx {
    env: Env,
    brain: PathBuf,
    ws: PathBuf,
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// `init`, a hand-written space `demo` with repo `libs`, and project `fix-x` with its workspace.toml.
fn setup() -> Fx {
    let env = Env::new();
    env.run(&["init"]);
    let brain = env.home.join("projectash").canonicalize().unwrap();
    let code = env.root.join("code/demo");
    fs::create_dir_all(&code).unwrap();
    let space = brain.join("spaces/demo");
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
    Fx { env, brain, ws }
}

impl Fx {
    /// Run in the workspace; assert success; return stdout.
    fn ok(&self, args: &[&str]) -> String {
        self.env.run_in(&self.ws, args)
    }

    /// Run in the workspace; assert exit `code`; return stderr.
    fn fail(&self, args: &[&str], code: i32) -> String {
        let ws = self.ws.display().to_string();
        let mut all = vec!["-C", ws.as_str()];
        all.extend(args);
        self.env.fail(&all, code)
    }

    fn notes(&self) -> String {
        fs::read_to_string(self.brain.join("spaces/demo/projects/fix-x/notes.md")).unwrap()
    }

    fn inbox(&self) -> String {
        fs::read_to_string(self.brain.join("inbox.md")).unwrap_or_default()
    }

    fn subject(&self) -> String {
        self.env.git(&self.brain, &["log", "-1", "--format=%s"])
    }
}

#[test]
fn learn_project_appends_to_notes_learnings() {
    let fx = setup();
    let out = fx.ok(&["learn", "run", "cargo", "test", "first"]);
    assert_eq!(out, "learned → project\n");
    assert_eq!(
        fx.notes(),
        format!(
            "# fix-x\n\n## Status\nstarted\n\n## Learnings\n\n- [{}] run cargo test first\n",
            today()
        )
    );
    assert!(!fx.inbox().contains("run cargo test first"));
}

#[test]
fn learn_repo_goes_to_inbox() {
    let fx = setup();
    let out = fx.ok(&["learn", "--to", "repo:libs", "the linker is slow"]);
    assert_eq!(out, "learned → repo:libs\n");
    let line = format!(
        "- [{}] to=repo:libs from=fix-x · the linker is slow",
        today()
    );
    assert!(
        fx.inbox().lines().any(|l| l == line),
        "inbox:\n{}",
        fx.inbox()
    );
    assert!(!fx.notes().contains("linker"));
}

#[test]
fn contributor_is_optional_and_does_not_distinguish_duplicate_observations() {
    let fx = setup();
    fx.ok(&[
        "learn",
        "--by",
        "muse",
        "--to",
        "repo:libs",
        "sample evidence",
    ]);
    assert!(
        fx.inbox()
            .contains("to=repo:libs from=fix-x by=muse · sample evidence")
    );
    let before = fx.inbox();
    let out = fx.ok(&[
        "learn",
        "--by",
        "dot",
        "--to",
        "repo:libs",
        "Sample evidence",
    ]);
    assert!(out.contains("already known"));
    fx.fail(&["learn", "--by", "dot", "only a note"], 2);
    assert_eq!(fx.inbox(), before);
}

#[test]
fn learn_global_and_space_go_to_inbox() {
    let fx = setup();
    fx.ok(&["learn", "--to", "global", "prefer rebase"]);
    // Outside any project: no from=.
    fx.env
        .run(&["-s", "demo", "learn", "--to", "space", "mirrors are bare"]);
    let inbox = fx.inbox();
    let d = today();
    assert!(inbox.contains(&format!("- [{d}] to=global from=fix-x · prefer rebase\n")));
    assert!(inbox.contains(&format!("- [{d}] to=space:demo · mirrors are bare\n")));
}

#[test]
fn learn_dedupes_case_and_space() {
    let fx = setup();
    fx.ok(&["learn", "Run cargo test first"]);
    let before = fx.notes();
    let head = fx.env.git(&fx.brain, &["rev-parse", "HEAD"]);
    let out = fx.ok(&["learn", "run  CARGO test   first"]);
    assert_eq!(
        out,
        "already known (in spaces/demo/projects/fix-x/notes.md)\n"
    );
    assert_eq!(fx.notes(), before);
    assert_eq!(fx.env.git(&fx.brain, &["rev-parse", "HEAD"]), head);
}

#[test]
fn learn_dedupes_against_inbox() {
    let fx = setup();
    fx.ok(&["learn", "--to", "repo:libs", "the linker is slow"]);
    let before = fx.notes();
    let out = fx.ok(&["learn", "The linker is SLOW"]);
    assert_eq!(out, "already known (in inbox.md)\n");
    assert_eq!(fx.notes(), before);
}

#[test]
fn learn_refuses_secret() {
    let fx = setup();
    let token = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8s9T0";
    for text in [
        "use ghp_abcdef123 for ci".to_string(),
        format!("api key={token}"),
    ] {
        let err = fx.fail(&["learn", &text], 1);
        assert!(err.contains("that looks like a credential; rephrase without it"));
        let err = fx.fail(&["learn", "--to", "global", &text], 1);
        assert!(err.contains("looks like a credential"));
    }
    assert!(!fx.notes().contains("Learnings"));
    assert!(!fx.inbox().contains("- ["), "inbox:\n{}", fx.inbox());
}

#[test]
fn learn_refuses_long_and_multiline() {
    let fx = setup();
    let long = "a".repeat(301);
    let err = fx.fail(&["learn", &long], 1);
    assert!(err.contains("too long; put details in notes: projectash note …"));
    let err = fx.fail(&["learn", "one\ntwo"], 1);
    assert!(err.contains("too long"));
    assert!(!fx.notes().contains("Learnings"));
}

#[test]
fn learn_outside_project_needs_to_exit_2() {
    let fx = setup();
    let err = fx.env.fail(&["-s", "demo", "learn", "something"], 2);
    assert!(err.contains("no project here; pass --to repo:<r>|space|global"));
    assert!(!fx.inbox().contains("- ["), "inbox:\n{}", fx.inbox());
}

#[test]
fn learn_unknown_repo_scope_errors() {
    let fx = setup();
    let err = fx.fail(&["learn", "--to", "repo:nope", "something"], 2);
    assert!(err.contains("unknown repo 'nope' in space demo (known: libs)"));
    assert!(!fx.inbox().contains("- ["), "inbox:\n{}", fx.inbox());
}

#[test]
fn learn_commits_brain() {
    let fx = setup();
    let long = format!("{} tail", "x".repeat(60));
    fx.ok(&["learn", &long]);
    assert_eq!(fx.subject(), format!("learn(fix-x): {}", "x".repeat(60)));
    fx.ok(&["learn", "--to", "repo:libs", "short one"]);
    assert_eq!(fx.subject(), "learn(repo:libs): short one");
    assert_eq!(fx.env.git(&fx.brain, &["status", "--porcelain"]), "");
}

#[test]
fn note_appends_to_section_and_creates_missing() {
    let fx = setup();
    let out = fx.ok(&["note", "--section", "status", "halfway"]);
    assert_eq!(out, "noted → Status\n");
    fx.ok(&["note", "--section", "open-questions", "why slow?"]);
    let d = today();
    assert_eq!(
        fx.notes(),
        format!(
            "# fix-x\n\n## Status\nstarted\n- [{d}] halfway\n\n## Open questions\n\n- [{d}] why slow?\n"
        )
    );
    assert_eq!(fx.subject(), "note(fix-x): Open questions");
}

#[test]
fn note_refuses_secret() {
    let fx = setup();
    let before = fx.notes();
    let err = fx.fail(&["note", "token", "is", "xoxb-123-456"], 1);
    assert!(err.contains("that looks like a credential; rephrase without it"));
    assert_eq!(fx.notes(), before);
}

#[test]
fn note_default_section_is_next_steps() {
    let fx = setup();
    let out = fx.ok(&["note", "write", "the", "tests"]);
    assert_eq!(out, "noted → Next steps\n");
    assert!(fx.notes().ends_with(&format!(
        "## Next steps\n\n- [{}] write the tests\n",
        today()
    )));
    assert_eq!(fx.subject(), "note(fix-x): Next steps");
}

#[test]
fn note_outside_project_exits_2() {
    let fx = setup();
    let err = fx.env.fail(&["-s", "demo", "note", "something"], 2);
    assert!(err.contains("no project here"));
}
