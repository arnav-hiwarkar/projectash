//! `pr` (SPEC §8.3): push, then linked PRs in merge order with a managed block.

use std::fs;
use std::path::PathBuf;

use crate::common::{Env, ws};

struct Fx {
    env: Env,
    ws: PathBuf,
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Space `demo` with `libs` and `app` (app depends on libs), project `fix-x` over both, and a gh stub
/// that is signed in. `pr list --state all` (the cache refresh) finds nothing.
fn setup() -> Fx {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[]), ("app", &["libs"])]);
    env.run(&["new", "fix-x", "app", "libs"]);
    env.gh("auth status", "", 0);
    Fx {
        env,
        ws: code.join("work/fix-x"),
    }
}

/// The managed block line for the given chain.
fn chain_line(chain: &str) -> String {
    format!("Part of **fix-x** · merge in order: {chain}")
}

impl Fx {
    fn run(&self, args: &[&str]) -> Run {
        let out = self
            .env
            .cmd()
            .current_dir(&self.ws)
            .args(args)
            .write_stdin("")
            .output()
            .unwrap();
        Run {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn ok(&self, args: &[&str]) -> Run {
        let r = self.run(args);
        assert_eq!(
            r.code,
            Some(0),
            "{args:?}\nstdout:\n{}\nstderr:\n{}\ngh:\n{}",
            r.stdout,
            r.stderr,
            self.calls()
        );
        r
    }

    fn commit(&self, r: &str) {
        ws::commit(&self.env, &self.ws.join(r), &format!("{r}.txt"), "x\n");
    }

    /// No open PR for fix-x, created PRs answer with `url` per title prefix, edits and ready succeed.
    fn github(&self, creates: &[(&str, &str)]) {
        self.env
            .gh("pr list --head fix-x --base main --state open", "[]", 0);
        self.stub_rest(creates);
    }

    fn stub_rest(&self, creates: &[(&str, &str)]) {
        for (title, url) in creates {
            self.env.gh(
                &format!("pr create --head fix-x --base main --title {title}"),
                &format!("Creating pull request\n{url}\n"),
                0,
            );
        }
        self.env
            .gh("pr list --head fix-x --base main --state all", "[]", 0);
        self.env.gh("pr edit", "", 0);
        self.env.gh("pr ready", "", 0);
    }

    /// calls.log as one string: multi-line bodies span several lines.
    fn calls(&self) -> String {
        self.env.gh_calls().join("\n")
    }

    fn remote_branch(&self, r: &str) -> String {
        let dir = self.env.root.join("remotes").join(format!("{r}.git"));
        self.env.git(
            &dir,
            &["for-each-ref", "--format=%(objectname)", "refs/heads/fix-x"],
        )
    }
}

fn pos(hay: &str, needle: &str) -> usize {
    hay.find(needle)
        .unwrap_or_else(|| panic!("{needle:?} missing in:\n{hay}"))
}

#[test]
fn pr_creates_in_order_with_block() {
    let fx = setup();
    fx.commit("app");
    fx.commit("libs");
    fx.github(&[
        ("change libs.txt", "https://github.com/o/libs/pull/1"),
        ("change app.txt", "https://github.com/o/app/pull/2"),
    ]);
    let r = fx.ok(&["-y", "pr"]);
    let calls = fx.calls();
    let libs = pos(
        &calls,
        "pr create --head fix-x --base main --title change libs.txt",
    );
    let app = pos(
        &calls,
        "pr create --head fix-x --base main --title change app.txt",
    );
    let edit = pos(&calls, "pr edit");
    assert!(libs < app && app < edit, "{calls}");
    // libs' first body knows no numbers yet; app's knows libs#1.
    assert!(
        calls.contains(&chain_line("remotes/libs → remotes/app")),
        "{calls}"
    );
    assert!(
        calls.contains(&chain_line("remotes/libs#1 → remotes/app")),
        "{calls}"
    );
    let full = chain_line("remotes/libs#1 → remotes/app#2");
    assert!(pos(&calls, &full) > edit, "{calls}");
    assert!(calls.contains("pr edit 1 --body"), "{calls}");
    assert!(calls.contains("pr edit 2 --body"), "{calls}");
    assert!(
        calls.contains("--draft"),
        "pr.draft defaults to true: {calls}"
    );
    assert!(
        calls.contains("- change libs.txt"),
        "body lists commits: {calls}"
    );
    assert!(
        pos(
            &r.stdout,
            "libs  #1  created  https://github.com/o/libs/pull/1"
        ) < pos(
            &r.stdout,
            "app   #2  created  https://github.com/o/app/pull/2"
        ),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("→ projectash status"), "{}", r.stdout);
    for repo in ["libs", "app"] {
        assert_eq!(
            fx.remote_branch(repo),
            fx.env.git(&fx.ws.join(repo), &["rev-parse", "HEAD"]),
            "{repo} pushed first"
        );
    }
}

#[test]
fn pr_updates_only_block() {
    let fx = setup();
    fx.commit("libs");
    fx.env.gh(
        "pr list --head fix-x --base main --state open",
        r#"[{"number":7,"url":"https://github.com/o/libs/pull/7","isDraft":false,"baseRefName":"main","headRefName":"fix-x","isCrossRepository":false,
"body":"intro text\n<!-- projectash:begin -->\nold block\n<!-- projectash:end -->\ntail text"}]"#,
        0,
    );
    fx.stub_rest(&[]);
    let r = fx.ok(&["-y", "pr"]);
    let calls = fx.calls();
    assert!(!calls.contains("pr create"), "{calls}");
    let want = format!(
        "pr edit 7 --body intro text\n<!-- projectash:begin -->\n{}\n<!-- projectash:end -->\ntail text",
        chain_line("remotes/libs#7")
    );
    assert!(calls.contains(&want), "{calls}");
    assert!(
        r.stdout
            .contains("libs  #7  updated  https://github.com/o/libs/pull/7"),
        "{}",
        r.stdout
    );
}

#[test]
fn pr_ready_marks_drafts() {
    let fx = setup();
    fx.commit("libs");
    // An existing draft whose block is already current: no edit, only ready.
    let body = format!(
        "<!-- projectash:begin -->\\n{}\\n<!-- projectash:end -->\\n\\nmine",
        chain_line("remotes/libs#7")
    );
    fx.env.gh(
        "pr list --head fix-x --base main --state open",
        &format!(r#"[{{"number":7,"url":"https://github.com/o/libs/pull/7","isDraft":true,"baseRefName":"main","headRefName":"fix-x","isCrossRepository":false,"body":"{body}"}}]"#),
        0,
    );
    fx.stub_rest(&[]);
    let r = fx.ok(&["-y", "pr", "--ready"]);
    let calls = fx.calls();
    assert!(!calls.contains("pr edit"), "{calls}");
    assert!(calls.contains("pr ready 7"), "{calls}");
    assert!(r.stdout.contains("#7  unchanged, ready"), "{}", r.stdout);
}

/// gh lists a fork's PR from a same-named branch, and one into another base, before anything of
/// ours: neither is touched, a new PR is opened, and every gh PR call names the registered repo.
#[test]
fn pr_ignores_fork_and_other_base_prs() {
    let fx = setup();
    fx.commit("libs");
    fx.env
        .gh("pr list --head fix-x --base main --state all", "[]", 0);
    fx.env.gh(
        "pr list --head fix-x",
        r#"[{"number":66,"url":"https://github.com/mallory/libs/pull/66","isDraft":true,"body":"",
"baseRefName":"main","headRefName":"fix-x","isCrossRepository":true,"headRepositoryOwner":{"login":"mallory"}},
{"number":67,"url":"https://github.com/o/libs/pull/67","isDraft":true,"body":"",
"baseRefName":"release","headRefName":"fix-x","isCrossRepository":false}]"#,
        0,
    );
    fx.stub_rest(&[("change libs.txt", "https://github.com/o/libs/pull/8")]);
    let r = fx.ok(&["-y", "pr", "--ready"]);
    let calls = fx.calls();
    for n in ["66", "67"] {
        assert!(!calls.contains(&format!("pr edit {n}")), "{calls}");
        assert!(!calls.contains(&format!("pr ready {n}")), "{calls}");
    }
    assert!(calls.contains("pr ready 8"), "{calls}");
    assert!(
        r.stdout.contains("libs  #8  created, ready"),
        "{}",
        r.stdout
    );
    assert!(
        calls.contains("pr list --head fix-x --base main --state open"),
        "{calls}"
    );
    // Multi-line bodies split calls.log lines: count the pinned calls instead.
    let pinned = calls.matches("--repo remotes/libs").count();
    let pr_calls = ["pr list", "pr create", "pr edit", "pr ready"]
        .iter()
        .map(|p| calls.matches(p).count())
        .sum::<usize>();
    assert_eq!(pinned, pr_calls, "{calls}");
}

#[test]
fn pr_without_gh_errors() {
    let fx = setup();
    fx.commit("libs");
    fx.env.no_gh();
    let r = fx.run(&["-y", "pr"]);
    assert_eq!(r.code, Some(1), "{}", r.stderr);
    assert!(r.stderr.contains("gh auth login"), "{}", r.stderr);
    assert!(fx.remote_branch("libs").is_empty(), "nothing pushed");
}

#[test]
fn pr_signed_out_errors() {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[])]);
    env.run(&["new", "fix-x", "libs"]);
    env.gh("auth status", "", 1);
    let fx = Fx {
        env,
        ws: code.join("work/fix-x"),
    };
    fx.commit("libs");
    let r = fx.run(&["-y", "pr"]);
    assert_eq!(r.code, Some(1), "{}", r.stderr);
    assert!(r.stderr.contains("gh auth login"), "{}", r.stderr);
    assert!(!fx.calls().contains("pr "), "{}", fx.calls());
}

#[test]
fn pr_noninteractive_does_not_prompt() {
    let fx = setup();
    fx.commit("libs");
    fx.github(&[("change libs.txt", "https://github.com/o/libs/pull/3")]);
    let r = fx.ok(&["pr"]);
    assert!(!r.stderr.contains("Push and open"), "{}", r.stderr);
    assert!(r.stdout.contains("libs  #3  created"), "{}", r.stdout);
}

#[test]
fn pr_skips_repos_without_commits() {
    let fx = setup();
    let r = fx.ok(&["-y", "pr"]);
    assert!(
        r.stdout.contains("no repo has commits ahead"),
        "{}",
        r.stdout
    );
    assert!(!fx.calls().contains("pr "), "{}", fx.calls());

    fx.commit("app");
    fx.github(&[("change app.txt", "https://github.com/o/app/pull/4")]);
    let r = fx.ok(&["-y", "pr"]);
    let calls = fx.calls();
    assert_eq!(calls.matches("pr create").count(), 1, "{calls}");
    assert!(calls.contains(&chain_line("remotes/app#4")), "{calls}");
    assert!(!r.stdout.contains("libs"), "{}", r.stdout);
    assert!(fx.remote_branch("libs").is_empty(), "libs not pushed");
}

#[test]
fn pr_title_from_notes() {
    let fx = setup();
    fx.commit("libs");
    fs::write(
        fx.env
            .home
            .join("projectash/spaces/demo/projects/fix-x/notes.md"),
        "# Faster encode\n\nbody\n",
    )
    .unwrap();
    fx.github(&[("Faster encode", "https://github.com/o/libs/pull/5")]);
    fx.ok(&["-y", "pr"]);
    let calls = fx.calls();
    assert!(
        calls.contains("pr create --head fix-x --base main --title Faster encode --body"),
        "{calls}"
    );
}
