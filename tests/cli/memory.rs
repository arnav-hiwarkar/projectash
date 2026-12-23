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
    env.git(&brain, &["add", "-A"]);
    env.git(&brain, &["commit", "-q", "-m", "fixture"]);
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

    fn git(&self, args: &[&str]) -> String {
        self.env.git(&self.brain, args)
    }

    /// `learn` to the project, `learn` to the inbox and `note` all exit `code` with `want` in stderr, and
    /// change neither file, HEAD nor the index.
    fn refuses_all(&self, code: i32, want: &str) {
        let state = || {
            (
                self.notes(),
                self.inbox(),
                self.git(&["rev-parse", "HEAD"]),
                self.git(&["status", "--porcelain"]),
            )
        };
        let before = state();
        for args in [
            &["learn", "a fresh fact"][..],
            &["learn", "--to", "global", "a fresh fact"],
            &["note", "a fresh fact"],
        ] {
            let err = self.fail(args, code);
            assert!(err.contains(want), "{args:?}: {err}");
            assert_eq!(state(), before, "{args:?}");
        }
    }

    fn autocommit_off(&self) {
        let file = self.brain.join("projectash.toml");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("autocommit = true"));
        write(
            &file,
            &text.replace("autocommit = true", "autocommit = false"),
        );
        self.git(&["commit", "-qam", "autocommit off"]);
    }
}

const NOTES: &str = "spaces/demo/projects/fix-x/notes.md";

/// Git can't fall back to a guessed identity.
fn drop_identity(fx: &Fx) {
    let cfg = fx.env.home.join(".gitconfig");
    let text = fs::read_to_string(&cfg).unwrap();
    let text = text.replace(
        "\tname = Test\n\temail = test@example.com\n",
        "\tuseConfigOnly = true\n",
    );
    assert!(text.contains("useConfigOnly"));
    write(&cfg, &text);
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

#[test]
fn missing_identity_refuses_before_writing() {
    let fx = setup();
    drop_identity(&fx);
    fx.refuses_all(1, "git config --global user.email");
}

#[test]
fn author_without_committer_refuses_and_env_identity_works() {
    let fx = setup();
    drop_identity(&fx);
    let run = |vars: &[(&str, &str)]| {
        fx.env
            .cmd()
            .current_dir(&fx.ws)
            .envs(vars.iter().copied())
            .args(["note", "from env"])
            .output()
            .unwrap()
    };
    let author = [("GIT_AUTHOR_NAME", "A"), ("GIT_AUTHOR_EMAIL", "a@x")];
    let before = fx.notes();
    let out = run(&author);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("committer"));
    assert_eq!(fx.notes(), before);

    let both = [
        author[0],
        author[1],
        ("GIT_COMMITTER_NAME", "C"),
        ("GIT_COMMITTER_EMAIL", "c@x"),
    ];
    assert!(run(&both).status.success());
    assert_eq!(fx.git(&["log", "-1", "--format=%an %cn"]), "A C");
}

#[test]
fn operation_in_progress_refuses_before_writing() {
    let fx = setup();
    let head = fx.git(&["rev-parse", "HEAD"]);
    for (marker, op) in [
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
    ] {
        let file = fx.brain.join(".git").join(marker);
        write(&file, &format!("{head}\n"));
        fx.refuses_all(1, &format!("{op} in progress"));
        fs::remove_file(file).unwrap();
    }
    let dir = fx.brain.join(".git/rebase-merge");
    fs::create_dir(&dir).unwrap();
    fx.refuses_all(1, "rebase in progress");
}

#[test]
fn unmerged_files_refuse_before_writing() {
    let fx = setup();
    // A conflicted `stash apply` leaves unmerged entries and no MERGE_HEAD.
    let rules = fx.brain.join("global/rules.md");
    write(&rules, "mine\n");
    fx.git(&["stash", "-q"]);
    write(&rules, "theirs\n");
    fx.git(&["commit", "-qam", "theirs"]);
    let out = std::process::Command::new("git")
        .args(["stash", "apply", "-q"])
        .current_dir(&fx.brain)
        .env("HOME", &fx.env.home)
        .output()
        .unwrap();
    assert!(!out.status.success());
    fx.refuses_all(1, "unresolved conflicts");
}

#[test]
fn commits_only_its_file_and_keeps_other_edits() {
    let fx = setup();
    let rules = fx.brain.join("global/rules.md");
    write(&rules, "staged\n");
    fx.git(&["add", "global/rules.md"]);
    write(&rules, "staged\nunstaged\n");
    write(&fx.brain.join("global/learnings.md"), "unstaged\n");
    write(&fx.brain.join("staged-new.md"), "x\n");
    fx.git(&["add", "staged-new.md"]);
    write(&fx.brain.join("untracked.md"), "x\n");
    let state = || {
        (
            fx.git(&["status", "--porcelain"]),
            fx.git(&["diff", "--cached"]),
            fx.git(&["diff"]),
        )
    };
    let before = state();
    for (args, file) in [
        (&["learn", "one"][..], NOTES),
        (&["learn", "--to", "global", "two"], "inbox.md"),
        (&["note", "three"], NOTES),
    ] {
        fx.ok(args);
        assert_eq!(fx.git(&["show", "--format=", "--name-only", "HEAD"]), file);
        assert_eq!(state(), before, "{args:?}");
    }
    // An explicit save still takes everything.
    fx.env.run(&["save"]);
    assert_eq!(fx.git(&["status", "--porcelain"]), "");
}

#[test]
fn creates_and_commits_a_missing_target() {
    let fx = setup();
    fx.git(&["rm", "-q", NOTES, "inbox.md"]);
    fx.git(&["commit", "-qm", "no notes, no inbox"]);
    fx.ok(&["note", "one"]);
    fx.ok(&["learn", "--to", "global", "two"]);
    assert_eq!(fx.git(&["status", "--porcelain"]), "");
    assert_eq!(
        fx.git(&["show", "--format=", "--name-only", "HEAD"]),
        "inbox.md"
    );
}

#[test]
fn pending_edits_on_the_target_refuse_until_saved() {
    let fx = setup();
    let notes = fx.brain.join(NOTES);
    let clean = fx.notes();
    let refused = || {
        let before = (fx.notes(), fx.git(&["status", "--porcelain"]));
        for args in [["learn", "a fact"], ["note", "a fact"]] {
            let err = fx.fail(&args, 3);
            assert!(
                err.contains(NOTES) && err.contains("projectash save"),
                "{err}"
            );
        }
        assert_eq!((fx.notes(), fx.git(&["status", "--porcelain"])), before);
    };
    write(&notes, &format!("{clean}by hand\n"));
    refused();
    // The other target is clean, so it still works.
    fx.ok(&["learn", "--to", "global", "elsewhere"]);
    fx.git(&["add", NOTES]);
    refused();
    // Staged, then put back in the worktree: the index still holds an edit.
    write(&notes, &clean);
    refused();
    write(&notes, &format!("{clean}by hand\n"));
    fx.env.run(&["save"]);
    fx.ok(&["note", "a fact"]);
    assert!(fx.notes().contains("by hand"));
}

#[test]
fn untracked_or_deleted_target_refuses() {
    let fx = setup();
    fx.git(&["rm", "-q", "--cached", NOTES]);
    fx.git(&["commit", "-qm", "untrack"]);
    assert!(fx.fail(&["note", "a fact"], 3).contains(NOTES));
    fx.env.run(&["save"]);
    fs::remove_file(fx.brain.join(NOTES)).unwrap();
    assert!(fx.fail(&["note", "a fact"], 3).contains(NOTES));
    assert!(!fx.brain.join(NOTES).exists());
}

#[test]
fn ignored_target_is_written_without_a_commit() {
    let fx = setup();
    fx.git(&["rm", "-q", "--cached", NOTES]);
    write(&fx.brain.join(".gitignore"), "notes.md\n");
    fx.git(&["add", ".gitignore"]);
    fx.git(&["commit", "-qm", "ignore notes"]);
    let head = fx.git(&["rev-parse", "HEAD"]);
    fx.ok(&["note", "private"]);
    assert!(fx.notes().contains("private"));
    assert_eq!(fx.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn autocommit_off_writes_without_git_checks() {
    let fx = setup();
    fx.autocommit_off();
    drop_identity(&fx);
    write(&fx.brain.join(".git/MERGE_HEAD"), "");
    let head = fx.git(&["rev-parse", "HEAD"]);
    fx.ok(&["learn", "one"]);
    fx.ok(&["note", "two"]);
    fx.ok(&["learn", "--to", "global", "three"]);
    assert!(fx.notes().contains("one") && fx.notes().contains("two"));
    assert!(fx.inbox().contains("three"));
    assert_eq!(fx.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fx.git(&["diff", "--cached", "--name-only"]), "");
}

#[test]
fn duplicate_is_a_no_op_even_when_a_commit_could_not_be_made() {
    let fx = setup();
    fx.ok(&["learn", "known fact"]);
    write(&fx.brain.join(NOTES), &format!("{}by hand\n", fx.notes()));
    drop_identity(&fx);
    let before = (
        fx.notes(),
        fx.git(&["rev-parse", "HEAD"]),
        fx.git(&["status", "--porcelain"]),
    );
    let out = fx.ok(&["learn", "Known  FACT"]);
    assert_eq!(out, format!("already known (in {NOTES})\n"));
    let after = (
        fx.notes(),
        fx.git(&["rev-parse", "HEAD"]),
        fx.git(&["status", "--porcelain"]),
    );
    assert_eq!(after, before);
}

#[test]
fn failed_commit_says_the_text_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let fx = setup();
    let hook = fx.brain.join(".git/hooks/pre-commit");
    write(&hook, "#!/bin/sh\nexit 1\n");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let err = fx.fail(&["note", "a fact"], 1);
    assert!(err.contains("is written but not committed"), "{err}");
    assert!(err.contains("projectash save"), "{err}");
    assert!(fx.notes().contains("a fact"));
}
