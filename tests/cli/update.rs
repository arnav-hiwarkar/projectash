//! `update` and `push` (SPEC §7.5, §8.2): rebase/merge in dependency order, pause/continue/skip/abort,
//! leases and force-with-lease.

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Stdio;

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

    fn git_in(&self, r: &str, args: &[&str]) -> String {
        self.env.git(&self.repo(r), args)
    }

    /// Replace `bin/git` with a sh wrapper that runs `body` (with `$REAL` = the real git) before handing
    /// the call to the real git. Lets a test race or crash projectash at an exact git call.
    fn wrap_git(&self, body: &str) {
        let bin = self.env.root.join("bin/git");
        let real = fs::read_link(&bin).expect("bin/git is a symlink to the real git");
        fs::remove_file(&bin).unwrap();
        fs::write(
            &bin,
            format!(
                "#!/bin/sh\nREAL='{}'\n{body}\nexec \"$REAL\" \"$@\"\n",
                real.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A marker file the git wrapper consumes, so its trick runs once.
    fn marker(&self) -> PathBuf {
        let m = self.env.root.join("marker");
        fs::write(&m, "").unwrap();
        m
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
        r.stdout
            .contains("→ projectash update --continue   (or --skip this repo, or --abort)"),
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
        fx.leases().contains(&format!(
            "[\"{}#fix-x\"]\nexpect = \"{pushed}\"\ntip = \"{}\"",
            mirror.display(),
            fx.head("app")
        )),
        "{}",
        fx.leases()
    );
    // status and resume know the divergence is update's rewrite: push, not reconcile.
    let r = fx.ok(&["--no-fetch", "status"]);
    assert!(
        r.stdout
            .ends_with("→ app was rewritten by update: projectash push\n"),
        "{}",
        r.stdout
    );
    let r = fx.ok(&["--no-fetch", "resume"]);
    assert!(
        r.stdout
            .contains("- app was rewritten by update → projectash push\n"),
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("reconcile"), "{}", r.stdout);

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
    let r = fx.ok(&["--no-fetch", "status"]);
    assert!(
        r.stdout.ends_with(
            "→ app has diverged from origin/fix-x: reconcile it, then projectash push\n"
        ),
        "{}",
        r.stdout
    );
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
        r.stderr.contains(&format!(
            "pushing app (fix-x) to file://{}",
            fx.env.root.join("remotes/app.git").display()
        )),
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

// ---- Regressions: update and push never overwrite a teammate's work, push to the wrong place, or
// act on the wrong branch. ----

#[test]
fn update_reads_the_tracking_ref_once_for_the_lease() {
    let fx = setup();
    let mine = ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    fx.ok(&["push", "--repos", "app"]);
    // A teammate builds on our pushed commit; update's fetch brings it in.
    let theirs = fx.env.commit_to("app", "fix-x", "theirs.txt", "t\n");
    fx.move_base("app", "base.txt", "b\n");
    // While update checks ancestry, origin/fix-x moves back to our commit (a concurrent fetch).
    let m = fx.marker();
    fx.wrap_git(&format!(
        "if [ \"$1\" = merge-base ] && [ \"$2\" = --is-ancestor ] && [ -e '{m}' ]; then\n  \
         PATH=/usr/bin:/bin rm -f '{m}'\n  \
         \"$REAL\" --git-dir='{mirror}' update-ref refs/remotes/origin/fix-x {mine}\nfi",
        m = m.display(),
        mirror = fx.code.join("repos/app.git").display(),
    ));
    fx.ok(&["update"]);
    assert!(!m.exists(), "the race ran");
    assert!(!fx.leases().contains(&theirs), "{}", fx.leases());
    let r = fx.exits(&["push"], 1);
    assert!(r.stdout.contains("app   refused:"), "{}", r.stdout);
    assert_eq!(
        fx.remote_branch("app", "fix-x"),
        Some(theirs),
        "theirs kept"
    );
}

#[test]
fn push_goes_to_the_registered_url_not_a_pushurl() {
    let fx = setup();
    let decoy = fx.env.bare("decoy");
    fx.env.git(
        &fx.code.join("repos/app.git"),
        &["config", "remote.origin.pushurl", &decoy],
    );
    let mine = ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    let r = fx.ok(&["push", "--repos", "app"]);
    assert!(r.stdout.contains("app  pushed"), "{}", r.stdout);
    assert_eq!(fx.remote_branch("app", "fix-x"), Some(mine));
    assert_eq!(
        fx.remote_branch("decoy", "fix-x"),
        None,
        "nothing at the pushurl"
    );
}

#[test]
fn push_refuses_a_worktree_not_from_the_mirror() {
    let fx = setup();
    let other = fx.env.remote("other");
    fs::remove_dir_all(fx.repo("app")).unwrap();
    fx.env.git(&fx.ws, &["clone", "-q", &other, "app"]);
    fx.git_in("app", &["checkout", "-q", "-b", "fix-x"]);
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    let r = fx.exits(&["push", "--repos", "app"], 1);
    assert!(r.stdout.contains("is not a worktree of"), "{}", r.stdout);
    assert_eq!(fx.remote_branch("other", "fix-x"), None);
    assert_eq!(fx.remote_branch("app", "fix-x"), None);
}

#[test]
fn push_refuses_the_remote_default_branch() {
    let fx = setup();
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    fx.ok(&["push", "--repos", "app"]);
    let before = fx.remote_branch("app", "fix-x");
    // The remote's default branch is now the project branch.
    let remote = fx.env.root.join("remotes/app.git");
    fx.env
        .git(&remote, &["symbolic-ref", "HEAD", "refs/heads/fix-x"]);
    ws::commit(&fx.env, &fx.repo("app"), "more.txt", "m\n");
    let r = fx.exits(&["push", "--repos", "app"], 1);
    assert!(
        r.stdout
            .contains("refused: fix-x is the default branch of file://"),
        "{}",
        r.stdout
    );
    assert_eq!(fx.remote_branch("app", "fix-x"), before, "remote untouched");
}

#[test]
fn push_refuses_when_the_remote_default_is_unreadable() {
    let fx = setup();
    let remote = fx.env.root.join("remotes/app.git");
    fx.env
        .git(&remote, &["symbolic-ref", "HEAD", "refs/heads/gone"]);
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    let r = fx.exits(&["push", "--repos", "app"], 1);
    assert!(
        r.stdout
            .contains("advertises no default branch (HEAD); set one on the remote"),
        "{}",
        r.stdout
    );
    assert_eq!(fx.remote_branch("app", "fix-x"), None);
}

#[test]
fn update_abort_drops_the_pending_lease() {
    let fx = setup();
    fx.conflict_in_app();
    fx.ok(&["push", "--repos", "app"]);
    let pushed = fx.remote_branch("app", "fix-x").expect("pushed");
    fx.exits(&["update"], 4);
    fx.ok(&["update", "--abort"]);
    assert!(!fx.leases().contains(&pushed), "{}", fx.leases());
    // Later the branch is rewritten by hand, without the pushed commit: no lease may cover that.
    fx.git_in("app", &["reset", "-q", "--hard", "origin/main"]);
    ws::commit(&fx.env, &fx.repo("app"), "other.txt", "o\n");
    let r = fx.exits(&["push"], 1);
    assert!(r.stdout.contains("app   refused:"), "{}", r.stdout);
    assert_eq!(fx.remote_branch("app", "fix-x"), Some(pushed));
}

#[test]
fn update_twice_before_push_keeps_the_lease() {
    let fx = setup();
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    fx.ok(&["push", "--repos", "app"]);
    let pushed = fx.remote_branch("app", "fix-x").expect("pushed");
    fx.move_base("app", "base1.txt", "b\n");
    fx.ok(&["update"]);
    fx.move_base("app", "base2.txt", "b\n");
    let r = fx.ok(&["update"]);
    assert!(r.stdout.contains("→ projectash push"), "{}", r.stdout);
    assert!(
        fx.leases().contains(&format!(
            "expect = \"{pushed}\"\ntip = \"{}\"",
            fx.head("app")
        )),
        "{}",
        fx.leases()
    );
    let r = fx.ok(&["push"]);
    assert!(r.stdout.contains("app   pushed"), "{}", r.stdout);
    assert_eq!(fx.remote_branch("app", "fix-x"), Some(fx.head("app")));
}

#[test]
fn push_uses_a_lease_only_from_the_rewritten_tip() {
    let fx = setup();
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    fx.ok(&["push", "--repos", "app"]);
    let pushed = fx.remote_branch("app", "fix-x").expect("pushed");
    fx.move_base("app", "base.txt", "b\n");
    fx.ok(&["update"]);
    assert!(fx.leases().contains(&pushed), "{}", fx.leases());
    // Rewritten again by hand, not on top of what update produced.
    fx.git_in("app", &["reset", "-q", "--hard", "origin/main"]);
    ws::commit(&fx.env, &fx.repo("app"), "other.txt", "o\n");
    let r = fx.exits(&["push"], 1);
    assert!(r.stdout.contains("app   refused:"), "{}", r.stdout);
    assert_eq!(fx.remote_branch("app", "fix-x"), Some(pushed));
}

#[test]
fn update_refuses_a_repo_on_another_branch() {
    let fx = setup();
    fx.move_base("app", "base.txt", "b\n");
    fx.git_in("app", &["checkout", "-q", "-b", "other"]);
    let before = fx.head("app");
    let r = fx.exits(&["update"], 3);
    assert!(
        r.stderr.contains("app: on branch other, not fix-x"),
        "{}",
        r.stderr
    );
    assert_eq!(fx.head("app"), before);
    assert!(!fx.update_toml().exists());
}

#[test]
fn update_continue_refuses_another_branch() {
    let fx = setup();
    fx.conflict_in_app();
    fx.exits(&["update"], 4);
    fx.git_in("app", &["rebase", "--abort"]);
    fx.git_in("app", &["checkout", "-q", "-b", "other", "origin/main~1"]);
    let before = fx.head("app");
    let r = fx.exits(&["update", "--continue"], 3);
    assert!(
        r.stderr.contains("app: on branch other, not fix-x"),
        "{}",
        r.stderr
    );
    assert_eq!(fx.head("app"), before, "other was not rebased");
    assert!(fx.update_toml().exists(), "still paused");
}

#[test]
fn update_abort_refuses_an_operation_it_did_not_start() {
    let fx = setup();
    fx.conflict_in_app();
    fx.exits(&["update"], 4);
    // By hand: abort update's rebase, start a merge of one's own.
    fx.git_in("app", &["rebase", "--abort"]);
    assert!(!ws::git_status(
        &fx.env,
        &fx.repo("app"),
        &["merge", "origin/main"]
    ));
    let r = fx.exits(&["update", "--abort"], 3);
    assert!(
        r.stderr
            .contains("app: a merge is in progress, but update started a rebase"),
        "{}",
        r.stderr
    );
    assert!(
        ws::git_status(
            &fx.env,
            &fx.repo("app"),
            &["rev-parse", "-q", "--verify", "MERGE_HEAD"]
        ),
        "the merge is still there"
    );
}

#[test]
fn update_continue_after_a_crash() {
    let fx = setup();
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    let base = fx.move_base("app", "base.txt", "b\n");
    // projectash dies right after git finished the rebase, before it recorded anything.
    let m = fx.marker();
    fx.wrap_git(&format!(
        "if [ \"$1\" = rebase ] && [ -e '{m}' ]; then\n  \
         PATH=/usr/bin:/bin rm -f '{m}'\n  \
         \"$REAL\" \"$@\"\n  kill -9 $PPID\n  exit 0\nfi",
        m = m.display()
    ));
    let r = fx.run(&["update"]);
    assert_eq!(r.code, None, "killed\n{}\n{}", r.stdout, r.stderr);
    assert!(fx.contains("app", &base), "the rebase itself finished");
    let r = fx.ok(&["update", "--continue"]);
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    assert!(!fx.update_toml().exists());
}

#[test]
fn update_autostash_conflict_pauses() {
    let fx = setup();
    fx.move_base("app", "README.md", "theirs\n");
    fs::write(fx.repo("app").join("README.md"), "edited\n").unwrap();
    let r = fx.exits(&["update", "--autostash"], 4);
    assert!(
        r.stdout.contains(
            "app: git rebase finished, but restoring the autostash left conflicts in README.md"
        ),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("stash"), "git's reason: {}", r.stdout);
    assert!(
        r.stdout.contains("→ projectash update --continue"),
        "{}",
        r.stdout
    );
    assert!(fx.update_toml().exists());

    fs::write(fx.repo("app").join("README.md"), "both\n").unwrap();
    fx.git_in("app", &["add", "README.md"]);
    fx.git_in("app", &["stash", "drop", "-q"]);
    let r = fx.ok(&["update", "--continue"]);
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    assert!(!fx.update_toml().exists());
}

#[test]
fn update_abort_ignores_repos_not_reached() {
    let fx = setup();
    // libs (first in order) conflicts; app, not reached yet, is detached.
    ws::commit(&fx.env, &fx.repo("libs"), "README.md", "ours\n");
    fx.move_base("libs", "README.md", "theirs\n");
    let mine = fx.head("libs");
    fx.exits(&["update"], 4);
    fx.git_in("app", &["checkout", "-q", "--detach", "HEAD"]);
    let r = fx.ok(&["update", "--abort"]);
    assert!(r.stdout.contains("no repo was updated"), "{}", r.stdout);
    assert_eq!(fx.head("libs"), mine, "libs' rebase was aborted");
    assert!(!fx.update_toml().exists());
}

#[test]
fn update_waits_for_the_lease_lock() {
    let fx = setup();
    let state = fx.env.home.join(".local/state/projectash");
    fs::create_dir_all(&state).unwrap();
    let held = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.join("leases.lock"))
        .unwrap();
    held.lock().unwrap();
    let mut child = fx
        .env
        .std_cmd()
        .current_dir(&fx.ws)
        .arg("update")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut err = BufReader::new(child.stderr.take().unwrap());
    let mut seen = String::new();
    loop {
        let mut line = String::new();
        if err.read_line(&mut line).unwrap() == 0 {
            break;
        }
        seen.push_str(&line);
        if line.contains("waiting for another projectash") && line.contains("leases.lock") {
            break;
        }
    }
    drop(held);
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut err, &mut rest).unwrap();
    let status = child.wait().unwrap();
    assert!(
        seen.contains("leases.lock"),
        "update never waited for the lease lock:\n{seen}{rest}"
    );
    assert!(status.success(), "{seen}{rest}");
}

#[test]
fn update_git_failure_pauses_exit_4() {
    let fx = setup();
    ws::commit(&fx.env, &fx.repo("app"), "app.txt", "a\n");
    fx.move_base("app", "new.txt", "base\n");
    // An untracked file in the way: git stops without a conflict and without an operation left.
    fs::write(fx.repo("app").join("new.txt"), "mine\n").unwrap();
    let r = fx.exits(&["update", "--autostash"], 4);
    assert!(r.stdout.contains("app: git rebase stopped"), "{}", r.stdout);
    assert!(
        r.stdout
            .contains("untracked working tree files would be overwritten"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("→ projectash update --continue"),
        "{}",
        r.stdout
    );
    assert!(
        r.stderr
            .contains("update paused in app: git rebase stopped"),
        "{}",
        r.stderr
    );
    fs::remove_file(fx.repo("app").join("new.txt")).unwrap();
    let r = fx.ok(&["update", "--continue"]);
    assert!(r.stdout.contains("app   updated"), "{}", r.stdout);
    assert!(!fx.update_toml().exists());
}
