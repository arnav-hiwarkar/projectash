//! `update` and `push` (SPEC §7.5, §8.2): rebase/merge in dependency order, pause/continue/skip/abort,
//! leases and force-with-lease.

use std::fs;
use std::path::PathBuf;

use crate::common::{Env, ws};

struct Fx {
    env: Env,
    code: PathBuf,
    ws: PathBuf,
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Space `demo` with `libs` and `app` (app depends on libs), and project `fix-x` over both, made by `new`.
fn setup() -> Fx {
    let env = Env::new();
    let code = env.space("demo", &[("libs", &[]), ("app", &["libs"])]);
    env.run(&["new", "fix-x", "app", "libs"]);
    let ws = code.join("work/fix-x");
    Fx { env, code, ws }
}

impl Fx {
    fn run(&self, args: &[&str]) -> Run {
        let out = self
            .env
            .cmd()
            .current_dir(&self.ws)
            .args(args)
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
            "{args:?}\nstdout:\n{}\nstderr:\n{}",
            r.stdout,
            r.stderr
        );
        r
    }

    fn exits(&self, args: &[&str], code: i32) -> Run {
        let r = self.run(args);
        assert_eq!(
            r.code,
            Some(code),
            "{args:?}\nstdout:\n{}\nstderr:\n{}",
            r.stdout,
            r.stderr
        );
        r
    }

    fn repo(&self, r: &str) -> PathBuf {
        self.ws.join(r)
    }

    fn head(&self, r: &str) -> String {
        self.env.git(&self.repo(r), &["rev-parse", "HEAD"])
    }

    /// Move `main` on remote `r` with a commit to `file`.
    fn move_base(&self, r: &str, file: &str, text: &str) -> String {
        self.env.commit_to(r, "main", file, text)
    }

    fn contains(&self, r: &str, commit: &str) -> bool {
        ws::git_status(
            &self.env,
            &self.repo(r),
            &["merge-base", "--is-ancestor", commit, "HEAD"],
        )
    }

    fn update_toml(&self) -> PathBuf {
        self.ws.join(".projectash/update.toml")
    }

    fn leases(&self) -> String {
        fs::read_to_string(self.env.home.join(".local/state/projectash/leases.toml"))
            .unwrap_or_default()
    }

    fn remote_branch(&self, r: &str, b: &str) -> Option<String> {
        let dir = self.env.root.join("remotes").join(format!("{r}.git"));
        let out = self.env.git(
            &dir,
            &[
                "for-each-ref",
                "--format=%(objectname)",
                &format!("refs/heads/{b}"),
            ],
        );
        (!out.is_empty()).then_some(out)
    }

    /// Commit in app a README change, and move app's main with a different README: they conflict.
    fn conflict_in_app(&self) {
        ws::commit(&self.env, &self.repo("app"), "README.md", "ours\n");
        self.move_base("app", "README.md", "theirs\n");
    }
}

fn pos(hay: &str, needle: &str) -> usize {
    hay.find(needle)
        .unwrap_or_else(|| panic!("{needle:?} missing in:\n{hay}"))
}

#[test]
fn update_rebases_in_dep_order() {
    let fx = setup();
    let mine_app = ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    ws::commit(&fx.env, &fx.repo("libs"), "libs.txt", "l\n");
    let base_app = fx.move_base("app", "base.txt", "b\n");
    let base_libs = fx.move_base("libs", "base.txt", "b\n");
    let r = fx.ok(&["update"]);
    assert!(
        pos(&r.stderr, "libs: rebasing fix-x onto origin/main") < pos(&r.stderr, "app: rebasing"),
        "{}",
        r.stderr
    );
    assert!(
        pos(&r.stdout, "libs  updated") < pos(&r.stdout, "app   updated"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("→ projectash status"), "{}", r.stdout);
    assert!(fx.contains("app", &base_app) && fx.contains("libs", &base_libs));
    assert_ne!(fx.head("app"), mine_app, "rebased");
    assert!(!fx.update_toml().exists());
    assert!(fx.leases().is_empty(), "nothing was pushed: no lease");
}

#[test]
fn update_already_current() {
    let fx = setup();
    let before = fx.head("app");
    let r = fx.ok(&["update"]);
    assert!(r.stdout.contains("libs  already current"), "{}", r.stdout);
    assert!(r.stdout.contains("app   already current"), "{}", r.stdout);
    assert_eq!(fx.head("app"), before);
}

#[test]
fn update_refuses_dirty_exit_3() {
    let fx = setup();
    fx.move_base("app", "base.txt", "b\n");
    fs::write(fx.repo("app").join("wip.txt"), "wip\n").unwrap();
    let r = fx.exits(&["update"], 3);
    assert!(r.stderr.contains("app: wip.txt"), "{}", r.stderr);
    assert!(r.stderr.contains("--autostash"), "{}", r.stderr);
    assert!(!fx.update_toml().exists());
}

#[test]
fn update_preflight_touches_nothing() {
    let fx = setup();
    let libs_before = fx.head("libs");
    let app_before = fx.head("app");
    fx.move_base("libs", "base.txt", "b\n");
    fx.move_base("app", "base.txt", "b\n");
    fs::write(fx.repo("app").join("README.md"), "edited\n").unwrap();
    let r = fx.exits(&["update"], 3);
    assert!(r.stderr.contains("app: README.md"), "{}", r.stderr);
    assert!(r.stderr.contains("nothing was changed"), "{}", r.stderr);
    assert_eq!(fx.head("libs"), libs_before, "libs was not rebased");
    assert_eq!(fx.head("app"), app_before);
}

#[test]
fn update_refuses_detached_head() {
    let fx = setup();
    fx.env
        .git(&fx.repo("libs"), &["checkout", "-q", "--detach", "HEAD"]);
    let r = fx.exits(&["update"], 3);
    assert!(r.stderr.contains("libs: detached HEAD"), "{}", r.stderr);
}

#[test]
fn update_autostash() {
    let fx = setup();
    let base = fx.move_base("app", "base.txt", "b\n");
    fs::write(fx.repo("app").join("README.md"), "edited\n").unwrap();
    let r = fx.ok(&["update", "--autostash"]);
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    assert!(fx.contains("app", &base));
    assert_eq!(
        fs::read_to_string(fx.repo("app").join("README.md")).unwrap(),
        "edited\n",
        "the stash came back"
    );
}

#[test]
fn update_conflict_pauses_exit_4_then_continue() {
    let fx = setup();
    let base_libs = fx.move_base("libs", "base.txt", "b\n");
    fx.conflict_in_app();
    let r = fx.exits(&["update"], 4);
    assert!(
        r.stdout.contains("app: conflict in README.md"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains(
            "fix it, then: projectash update --continue   (or --skip this repo, or --abort)"
        ),
        "{}",
        r.stdout
    );
    assert!(r.stderr.contains("update paused in app"), "{}", r.stderr);
    let st = fs::read_to_string(fx.update_toml()).unwrap();
    assert!(st.contains("current = \"app\""), "{st}");
    assert!(st.contains("done = [\"libs\"]"), "{st}");

    // Still unresolved: --continue pauses again.
    let r = fx.exits(&["update", "--continue"], 4);
    assert!(
        r.stdout.contains("app: conflict in README.md"),
        "{}",
        r.stdout
    );

    fs::write(fx.repo("app").join("README.md"), "both\n").unwrap();
    fx.env.git(&fx.repo("app"), &["add", "README.md"]);
    let r = fx.ok(&["update", "--continue"]);
    assert!(r.stdout.contains("libs  updated"), "{}", r.stdout);
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    assert!(!fx.update_toml().exists());
    assert!(fx.contains("libs", &base_libs));
    assert_eq!(
        fx.env
            .git(&fx.repo("app"), &["symbolic-ref", "--short", "HEAD"]),
        "fix-x",
        "rebase finished"
    );
    assert_eq!(
        fs::read_to_string(fx.repo("app").join("README.md")).unwrap(),
        "both\n"
    );
}

#[test]
fn update_paused_without_flag_exits_4() {
    let fx = setup();
    fx.conflict_in_app();
    fx.exits(&["update"], 4);
    let r = fx.exits(&["update"], 4);
    assert!(
        r.stderr
            .contains("update paused in app → projectash update --continue (or --skip, --abort)"),
        "{}",
        r.stderr
    );
}

#[test]
fn update_flag_without_pause_exits_2() {
    let fx = setup();
    for flag in ["--continue", "--skip", "--abort"] {
        let r = fx.exits(&["update", flag], 2);
        assert!(
            r.stderr.contains("no paused update in fix-x"),
            "{}",
            r.stderr
        );
    }
}

#[test]
fn update_skip() {
    let fx = setup();
    fx.conflict_in_app();
    let mine = fx.head("app");
    fx.exits(&["update"], 4);
    let r = fx.ok(&["update", "--skip"]);
    assert!(r.stdout.contains("app   skipped"), "{}", r.stdout);
    assert!(r.stdout.contains("libs  already current"), "{}", r.stdout);
    assert_eq!(fx.head("app"), mine, "the rebase was aborted");
    assert!(!fx.update_toml().exists());
}

#[test]
fn update_abort_keeps_done_repos() {
    let fx = setup();
    let base_libs = fx.move_base("libs", "base.txt", "b\n");
    fx.conflict_in_app();
    let mine = fx.head("app");
    fx.exits(&["update"], 4);
    let r = fx.ok(&["update", "--abort"]);
    assert!(r.stdout.contains("kept updates in: libs"), "{}", r.stdout);
    assert!(fx.contains("libs", &base_libs), "libs stays updated");
    assert_eq!(fx.head("app"), mine);
    assert_eq!(
        fx.env
            .git(&fx.repo("app"), &["symbolic-ref", "--short", "HEAD"]),
        "fix-x"
    );
    assert!(!fx.update_toml().exists());
}

#[test]
fn update_merge_strategy() {
    let fx = setup();
    let mine = ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    let base = fx.move_base("app", "base.txt", "b\n");
    let r = fx.ok(&["update", "--merge"]);
    assert!(
        r.stderr.contains("app: merging fix-x onto origin/main"),
        "{}",
        r.stderr
    );
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    let parents = fx.env.git(
        &fx.repo("app"),
        &["rev-list", "--parents", "-n", "1", "HEAD"],
    );
    assert_eq!(
        parents.split_whitespace().count(),
        3,
        "a merge commit: {parents}"
    );
    assert!(fx.contains("app", &mine), "history kept");
    assert!(fx.contains("app", &base));
}

#[test]
fn update_cycle_errors() {
    let fx = setup();
    let file = fx.env.home.join("projectash/spaces/demo/space.toml");
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(&file).unwrap().parse().unwrap();
    let mut deps = toml_edit::Array::new();
    deps.push("app");
    doc["repos"]["libs"]["deps"] = toml_edit::value(deps);
    fs::write(&file, doc.to_string()).unwrap();
    let r = fx.exits(&["update"], 1);
    assert!(r.stderr.contains("dependency cycle"), "{}", r.stderr);
}

#[test]
fn update_records_lease_then_push_force_with_lease() {
    let fx = setup();
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    let r = fx.ok(&["push", "--repos", "app"]);
    assert!(r.stdout.contains("app  pushed"), "{}", r.stdout);
    let pushed = fx.remote_branch("app", "fix-x").expect("pushed");
    assert_eq!(pushed, fx.head("app"));

    fx.move_base("app", "base.txt", "b\n");
    let r = fx.ok(&["update"]);
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    assert!(r.stdout.contains("→ projectash push"), "{}", r.stdout);
    let mirror = fx.code.join("repos/app.git");
    assert!(
        fx.leases()
            .contains(&format!("\"{}#fix-x\" = \"{pushed}\"", mirror.display())),
        "{}",
        fx.leases()
    );

    let r = fx.ok(&["push"]);
    assert!(r.stdout.contains("app   pushed"), "{}", r.stdout);
    assert_eq!(fx.remote_branch("app", "fix-x"), Some(fx.head("app")));
    assert!(!fx.leases().contains("app.git#fix-x"), "{}", fx.leases());
    let r = fx.ok(&["push"]);
    assert!(r.stdout.contains("app   up to date"), "{}", r.stdout);
}

#[test]
fn push_refuses_remote_rewrite_without_lease() {
    let fx = setup();
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    fx.ok(&["push"]);
    // A teammate pushes to the branch, we commit locally: diverged, and no lease of ours.
    let theirs = fx.env.commit_to("app", "fix-x", "theirs.txt", "t\n");
    ws::commit(&fx.env, &fx.repo("app"), "mine.txt", "m\n");
    ws::fetch(&fx.env, &fx.code, "app");
    let r = fx.exits(&["push"], 1);
    assert!(
        r.stdout
            .contains("refused: origin/fix-x was rewritten by someone else; resolve by hand"),
        "{}",
        r.stdout
    );
    assert_eq!(
        fx.remote_branch("app", "fix-x"),
        Some(theirs),
        "remote untouched"
    );
}

#[test]
fn push_sets_upstream_and_skips_base() {
    let fx = setup();
    // libs works directly on its base branch: push must never touch it.
    let pt = fx
        .env
        .home
        .join("projectash/spaces/demo/projects/fix-x/project.toml");
    let text = fs::read_to_string(&pt).unwrap();
    let mut doc: toml_edit::DocumentMut = text.parse().unwrap();
    doc["repos"]["libs"]["branch"] = toml_edit::value("main");
    fs::write(&pt, doc.to_string()).unwrap();
    let libs = fx.repo("libs");
    fx.env
        .git(&libs, &["checkout", "-q", "-b", "main", "origin/main"]);
    ws::commit(&fx.env, &libs, "x.txt", "x\n");
    let libs_main = fx.remote_branch("libs", "main");

    let mine = ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    let r = fx.ok(&["push"]);
    assert!(
        r.stdout
            .contains("libs  skipped: main is a base branch; never pushed"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("app   pushed"), "{}", r.stdout);
    assert!(
        pos(&r.stdout, "libs") < pos(&r.stdout, "app "),
        "dependency order"
    );
    assert!(
        r.stderr.contains("pushing app (fix-x) to origin"),
        "{}",
        r.stderr
    );
    assert_eq!(
        fx.remote_branch("libs", "main"),
        libs_main,
        "base untouched"
    );
    assert_eq!(fx.remote_branch("app", "fix-x"), Some(mine));
    assert_eq!(
        fx.env.git(
            &fx.repo("app"),
            &["rev-parse", "--abbrev-ref", "fix-x@{upstream}"]
        ),
        "origin/fix-x"
    );
}

#[test]
fn update_merge_conflict_continue_commits() {
    let fx = setup();
    fx.conflict_in_app();
    let mine = fx.head("app");
    let r = fx.exits(&["update", "--merge"], 4);
    assert!(
        r.stdout.contains("app: conflict in README.md"),
        "{}",
        r.stdout
    );
    let st = fs::read_to_string(fx.update_toml()).unwrap();
    assert!(st.contains("strategy = \"merge\""), "{st}");
    fs::write(fx.repo("app").join("README.md"), "both\n").unwrap();
    fx.env.git(&fx.repo("app"), &["add", "README.md"]);
    let r = fx.ok(&["update", "--continue"]);
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    let parents = fx.env.git(
        &fx.repo("app"),
        &["rev-list", "--parents", "-n", "1", "HEAD"],
    );
    assert!(
        parents.contains(&mine),
        "merge commit on top of ours: {parents}"
    );
    assert!(!fx.update_toml().exists());
}
