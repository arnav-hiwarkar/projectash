//! M10 sharing: two machines with clones of one brain against a local bare remote (SPEC §7.4, §10.8).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

/// Machine A set up a space `demo` with repo `libs` and project `feat`, and published its brain (push =
/// true) to `remotes/brain.git`; machine B set up from that remote and opened `feat`.
struct Two {
    a: Env,
    b: Env,
    remote: PathBuf,
}

fn two() -> Two {
    let a = Env::new();
    let libs = a.remote("libs");
    let root = a.home.join("code/demo").display().to_string();
    let ba = brain(&a).display().to_string();
    a.run(&[
        "setup", "-y", "--brain", &ba, "-s", "demo", "--root", &root, "--owner", "tester",
        "--repos", &libs,
    ]);
    a.run(&["-s", "demo", "new", "feat", "libs"]);
    let url = a.bare("brain");
    let cfg = brain(&a).join("projectash.toml");
    let text = fs::read_to_string(&cfg)
        .unwrap()
        .replace("push = false", "push = true");
    fs::write(&cfg, text).unwrap();
    a.git(&brain(&a), &["remote", "add", "origin", &url]);
    a.run(&["save", "-m", "publish"]);

    let b = Env::new();
    let bb = brain(&b).display().to_string();
    b.run(&["setup", "-y", "--from", &url, "--brain", &bb]);
    b.run(&["-s", "demo", "open", "feat"]);
    let remote = a.root.join("remotes/brain.git");
    Two { a, b, remote }
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

fn learn(env: &Env, text: &str) {
    env.run(&["-s", "demo", "learn", "--to", "global", text]);
}

/// Run projectash; return the whole output, whatever the exit code.
fn output(env: &Env, args: &[&str]) -> Output {
    env.cmd().args(args).output().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Run git in `dir` with the test environment; return its output, whatever the exit code.
fn git_raw(env: &Env, dir: &Path, args: &[&str]) -> Output {
    std::process::Command::new(env.root.join("bin/git"))
        .env_clear()
        .env("HOME", &env.home)
        .env("PATH", env.root.join("bin"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", ":")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn executable(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

fn head(env: &Env) -> String {
    env.git(&brain(env), &["rev-parse", "HEAD"])
}

fn remote_head(t: &Two) -> String {
    t.a.git(&t.remote, &["rev-parse", "main"])
}

fn clean(env: &Env) {
    let b = brain(env);
    assert_eq!(env.git(&b, &["status", "--porcelain"]), "");
    assert!(!b.join(".git/rebase-merge").exists() && !b.join(".git/rebase-apply").exists());
}

#[test]
fn offline_appends_on_both_clones_converge() {
    let t = two();
    learn(&t.a, "alpha learned offline on a");
    learn(&t.b, "beta learned offline on b");
    t.a.run(&["save"]);
    t.b.run(&["save"]);
    t.a.run(&["save"]);
    let inbox = read(&brain(&t.a).join("inbox.md"));
    assert!(
        inbox.contains("alpha learned offline on a") && inbox.contains("beta learned offline on b"),
        "{inbox}"
    );
    assert_eq!(inbox, read(&brain(&t.b).join("inbox.md")));
    assert_eq!(head(&t.a), remote_head(&t));
    assert_eq!(head(&t.b), remote_head(&t));
}

/// Triage on one clone while the other appends: git's union would bring the triaged lines back.
#[test]
fn triage_on_one_clone_sticks_while_the_other_appends() {
    let t = two();
    let start = read(&brain(&t.a).join("inbox.md"));
    learn(&t.a, "first observation");
    learn(&t.a, "second observation");
    t.a.run(&["save"]);
    t.b.run(&["save"]);
    assert!(read(&brain(&t.b).join("inbox.md")).contains("second observation"));

    // A files both lines and empties the inbox; B, offline, learns a third.
    fs::write(brain(&t.a).join("inbox.md"), &start).unwrap();
    fs::write(
        brain(&t.a).join("global/learnings.md"),
        "# Learnings\n- first observation\n- second observation\n",
    )
    .unwrap();
    t.a.run(&["save", "-m", "triage"]);
    learn(&t.b, "third observation");
    t.b.run(&["save"]);
    t.a.run(&["save"]);
    for env in [&t.a, &t.b] {
        let inbox = read(&brain(env).join("inbox.md"));
        assert!(inbox.contains("third observation"), "{inbox}");
        assert!(
            !inbox.contains("first observation") && !inbox.contains("second observation"),
            "triaged lines came back:\n{inbox}"
        );
        clean(env);
    }
    assert_eq!(
        t.b.git(&brain(&t.b), &["log", "-1", "--format=%s"]),
        "save: merge inbox.md"
    );
    assert_eq!(head(&t.a), remote_head(&t));
}

/// One clone rewrites a learning while the other appends next to it: the rewrite wins, the append stays.
#[test]
fn an_edited_learning_is_not_duplicated_by_the_others_append() {
    let t = two();
    let file = "global/learnings.md";
    fs::write(brain(&t.a).join(file), "# Learnings\n- old wording\n").unwrap();
    t.a.run(&["save"]);
    t.b.run(&["save"]);
    fs::write(brain(&t.a).join(file), "# Learnings\n- new wording\n").unwrap();
    t.a.run(&["save"]);
    fs::write(
        brain(&t.b).join(file),
        "# Learnings\n- old wording\n- added on b\n",
    )
    .unwrap();
    t.b.run(&["save"]);
    assert_eq!(
        read(&brain(&t.b).join(file)),
        "# Learnings\n- new wording\n- added on b\n"
    );
}

/// Both clones change a curated file: save keeps the brain usable (no rebase left, no markers), pushes
/// nothing, keeps both sides' commits, and says how to resolve. After resolving, save publishes.
#[test]
fn a_curated_conflict_is_refused_and_resolvable() {
    let t = two();
    let rules = "global/rules.md";
    fs::write(brain(&t.a).join(rules), "# Rules\n- from a\n").unwrap();
    t.a.run(&["save", "-m", "a rules"]);
    let published = remote_head(&t);
    fs::write(brain(&t.b).join(rules), "# Rules\n- from b\n").unwrap();
    let e = t.b.fail(&["save", "-m", "b rules"], 3);
    assert!(
        e.contains(
            "the brain and origin both changed global/rules.md; nothing was pushed and your commits are kept → in ~/projectash: git rebase refs/remotes/origin/main"
        ),
        "{e}"
    );
    assert_eq!(remote_head(&t), published);
    clean(&t.b);
    assert_eq!(read(&brain(&t.b).join(rules)), "# Rules\n- from b\n");
    assert_eq!(
        t.b.git(&brain(&t.b), &["log", "-1", "--format=%s"]),
        "save: b rules"
    );
    // The brain still takes writes, and a retry refuses the same way.
    learn(&t.b, "still learning on b");
    let e = t.b.fail(&["save"], 3);
    assert!(e.contains("global/rules.md"), "{e}");
    clean(&t.b);

    // Resolve with the printed commands.
    let bb = brain(&t.b);
    assert!(
        !git_raw(&t.b, &bb, &["rebase", "refs/remotes/origin/main"])
            .status
            .success()
    );
    fs::write(bb.join(rules), "# Rules\n- from a\n- from b\n").unwrap();
    t.b.git(&bb, &["add", rules]);
    assert!(
        git_raw(&t.b, &bb, &["rebase", "--continue"])
            .status
            .success()
    );
    t.b.run(&["save"]);
    t.a.run(&["save"]);
    assert_eq!(
        read(&brain(&t.a).join(rules)),
        "# Rules\n- from a\n- from b\n"
    );
    assert!(read(&brain(&t.a).join("inbox.md")).contains("still learning on b"));
    assert_eq!(head(&t.a), remote_head(&t));
}

/// Another clone pushes between this save's fetch and its push: save fetches, rebases and pushes again.
#[test]
fn a_push_that_loses_a_race_is_retried() {
    let t = two();
    learn(&t.b, "pushed by b mid-race");
    learn(&t.a, "pushed by a after the race");
    let bb = brain(&t.b);
    let mark = t.a.root.join("race-once");
    fs::write(&mark, "").unwrap();
    let hook = brain(&t.a).join(".git/hooks/pre-push");
    fs::write(
        &hook,
        format!(
            "#!/bin/sh\nif [ -f '{m}' ]; then\n  /bin/rm '{m}'\n  unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE\n  cd '{b}' && HOME='{h}' git push -q origin HEAD:refs/heads/main || exit 1\nfi\n",
            m = mark.display(),
            b = bb.display(),
            h = t.b.home.display(),
        ),
    )
    .unwrap();
    executable(&hook);

    let o = output(&t.a, &["save"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!mark.exists(), "the race hook did not run");
    assert!(
        stderr(&o).contains("another clone pushed first; rebasing and pushing brain again…"),
        "{}",
        stderr(&o)
    );
    assert_eq!(head(&t.a), remote_head(&t));
    let inbox = read(&brain(&t.a).join("inbox.md"));
    assert!(
        inbox.contains("pushed by b mid-race") && inbox.contains("pushed by a after the race"),
        "{inbox}"
    );
}

/// A push origin refuses (not a race) fails once, keeps the commits, and fails sync for automation.
#[test]
fn a_refused_push_fails_save_and_sync() {
    let t = two();
    let hook = t.remote.join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\necho 'denied by policy' >&2\nexit 1\n").unwrap();
    executable(&hook);
    let published = remote_head(&t);

    learn(&t.a, "cannot reach the team yet");
    let o = output(&t.a, &["save"]);
    assert_eq!(o.status.code(), Some(1));
    let e = stderr(&o);
    assert!(
        e.contains("cannot push the brain to origin; your commits are kept"),
        "{e}"
    );
    assert!(e.contains("denied by policy"), "{e}");
    assert!(!e.contains("pushing brain again"), "{e}");
    assert_eq!(remote_head(&t), published);
    let doctor = String::from_utf8_lossy(&output(&t.a, &["doctor"]).stdout).into_owned();
    assert!(
        doctor.contains("brain          1 commit unpushed"),
        "{doctor}"
    );

    let o = output(&t.a, &["sync", "--all", "--quiet"]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let e = stderr(&o);
    assert!(
        e.contains("warning: brain of instance main: cannot push the brain"),
        "{e}"
    );
    assert!(e.contains("1 step failed"), "{e}");
}

/// Without git.push = true, save and sync never fetch or push, even with an origin.
#[test]
fn nothing_is_published_without_opt_in() {
    let env = Env::new();
    env.run(&["init"]);
    let url = env.bare("brain");
    env.git(&brain(&env), &["remote", "add", "origin", &url]);
    fs::write(brain(&env).join("inbox.md"), "# Inbox\n- local only\n").unwrap();
    let o = output(&env, &["save"]);
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "saved brain (committed)\n"
    );
    assert!(!stderr(&o).contains("pushing"), "{}", stderr(&o));
    env.run(&["sync", "--all"]);
    assert_eq!(
        env.git(&env.root.join("remotes/brain.git"), &["for-each-ref"]),
        ""
    );
}

/// One sync on the second machine pulls the brain before regenerating contexts, so a workspace's
/// AGENTS.md shows what the first machine curated, in that same run.
#[test]
fn one_sync_pulls_the_brain_before_regenerating_contexts() {
    let t = two();
    let agents = t.b.home.join("code/demo/work/feat/AGENTS.md");
    assert!(agents.is_file());
    fs::write(
        brain(&t.a).join("spaces/demo/rules.md"),
        "# Rules\n- Verify the shared dependency revision.\n",
    )
    .unwrap();
    learn(&t.a, "an observation from a");
    t.a.run(&["save", "-m", "curated rule"]);
    learn(&t.b, "an observation from b");

    t.b.run(&["-s", "demo", "sync"]);
    assert!(
        read(&agents).contains("Verify the shared dependency revision."),
        "{}",
        read(&agents)
    );
    t.a.run(&["-s", "demo", "sync"]);
    for env in [&t.a, &t.b] {
        let inbox = read(&brain(env).join("inbox.md"));
        assert!(
            inbox.contains("an observation from a") && inbox.contains("an observation from b"),
            "{inbox}"
        );
    }
    assert_eq!(head(&t.a), remote_head(&t));
    assert_eq!(head(&t.b), remote_head(&t));
}

#[test]
fn cloud_lead_contributes_without_a_workspace() {
    let Two { a, remote, .. } = two();
    let cloud = Env::new();
    let clone = brain(&cloud);
    cloud.git(
        &cloud.home,
        &["clone", remote.to_str().unwrap(), "projectash"],
    );
    cloud.run(&["instance", "add", "team", "~/projectash", "--default"]);
    let brief = ["-s", "demo", "context", "--project", "feat", "--print"];
    let original = cloud.run(&brief);
    assert!(original.contains("teach-workflow"));
    let observation = "ScopedSample confirmed on revision 123abc";
    cloud.run(&[
        "-s",
        "demo",
        "learn",
        "--to",
        "repo:libs",
        "--by",
        "lead-a",
        observation,
    ]);
    assert_eq!(
        cloud.git(&clone, &["show", "--format=", "--name-only", "HEAD"]),
        "inbox.md"
    );
    assert_eq!(original, cloud.run(&brief));
    assert!(!cloud.home.join("code").exists());
    cloud.run(&["save", "-m", "publish verified candidate"]);
    a.run(&["save", "-m", "receive candidate"]);
    let normal = a.run(&["--json", "recall", "ScopedSample"]);
    let regular: serde_json::Value = serde_json::from_str(&normal).unwrap();
    assert_eq!(regular["hits"], serde_json::json!([]));
    let raw = a.run(&[
        "--json",
        "recall",
        "--pending",
        "--scope",
        "repo:libs",
        "ScopedSample",
    ]);
    let found: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(found["pending"][0]["by"], "lead-a");
    assert_eq!(found["pending"][0]["unreviewed"], true);
    assert!(
        a.run(&["recall", "--pending", "ScopedSample"])
            .contains("by=lead-a")
    );
    let result = a.run(&[
        "-s",
        "demo",
        "learn",
        "--to",
        "repo:libs",
        "--by",
        "lead-b",
        observation,
    ]);
    assert!(result.contains("already known"));
}
