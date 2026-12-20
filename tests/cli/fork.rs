//! `fork [NEW] [--open]` and `review REPO PR [--open]` (SPEC §8.4, §8.5).

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;
use crate::common::ws::{brain, commit};

const OPENER: &str = "/usr/bin/touch {path}/.opened";

fn project_dir(env: &Env, p: &str) -> PathBuf {
    brain(env).join("spaces/demo/projects").join(p)
}

fn project_toml(env: &Env, p: &str) -> toml::Table {
    let text = fs::read_to_string(project_dir(env, p).join("project.toml")).unwrap();
    toml::from_str(&text).unwrap()
}

fn write_file(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn head(env: &Env, wt: &Path) -> String {
    env.git(wt, &["rev-parse", "HEAD"])
}

fn branch(env: &Env, wt: &Path) -> String {
    env.git(wt, &["symbolic-ref", "--short", "HEAD"])
}

fn set_opener(env: &Env) {
    let f = brain(env).join("projectash.toml");
    let text = fs::read_to_string(&f).unwrap();
    fs::write(
        &f,
        text.replacen("open = \"\"", &format!("open = \"{OPENER}\""), 1),
    )
    .unwrap();
}

/// Project fix-x over app + libs, with one local commit in app. Returns (code root, parent workspace, commit).
fn parent(env: &Env) -> (PathBuf, PathBuf, String) {
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    env.run(&["new", "fix-x", "app", "libs"]);
    let ws = code.join("work/fix-x");
    let sha = commit(env, &ws.join("app"), "a.txt", "parent\n");
    (code, ws, sha)
}

#[test]
fn fork_branches_from_parent_head() {
    let env = Env::new();
    let (code, ws, sha) = parent(&env);
    fs::write(
        project_dir(&env, "fix-x").join("rules.md"),
        "# Rules\n\n- parent rule\n",
    )
    .unwrap();

    let out = env.run_in(&ws, &["fork"]);
    assert!(out.contains("git merge fix-x-2"), "{out}");
    assert!(out.contains("→ projectash open fix-x-2"), "{out}");
    let fws = code.join("work/fix-x-2");
    assert_eq!(
        head(&env, &fws.join("app")),
        sha,
        "fork starts at the parent's head"
    );
    assert_eq!(branch(&env, &fws.join("app")), "fix-x-2");
    assert_eq!(branch(&env, &fws.join("libs")), "fix-x-2");

    let t = project_toml(&env, "fix-x-2");
    assert_eq!(t["forked_from"].as_str(), Some("fix-x"));
    assert_eq!(t["blueprint"].as_str(), Some("fix"));
    assert_eq!(t["repos"]["app"]["start"].as_str(), Some("existing"));
    assert_eq!(t["repos"]["app"]["base"].as_str(), Some("main"));
    let notes = fs::read_to_string(project_dir(&env, "fix-x-2").join("notes.md")).unwrap();
    assert!(
        notes.starts_with("# fix-x-2\n\nForked from fix-x at "),
        "{notes}"
    );
    assert_eq!(
        fs::read_to_string(project_dir(&env, "fix-x-2").join("rules.md")).unwrap(),
        "# Rules\n\n- parent rule\n"
    );
    let log = env.git(&brain(&env), &["log", "--format=%s"]);
    assert!(log.starts_with("fork(fix-x-2): from fix-x\n"), "{log}");
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");

    // The parent brings the winner back with plain git: the branch is in the shared mirror.
    let win = commit(&env, &fws.join("app"), "b.txt", "fork\n");
    env.git(&ws.join("app"), &["merge", "-q", "--no-edit", "fix-x-2"]);
    assert_eq!(head(&env, &ws.join("app")), win);
    assert!(ws.join("app/b.txt").is_file());
}

#[test]
fn fork_default_name_increments() {
    let env = Env::new();
    let (code, ws, _) = parent(&env);
    env.run_in(&ws, &["fork"]);
    env.run_in(&ws, &["fork"]);
    assert!(code.join("work/fix-x-2/app").is_dir());
    assert!(code.join("work/fix-x-3/app").is_dir());
    assert_eq!(
        project_toml(&env, "fix-x-3")["forked_from"].as_str(),
        Some("fix-x")
    );
}

#[test]
fn fork_with_open_launches() {
    let env = Env::new();
    let (code, ws, sha) = parent(&env);
    set_opener(&env);
    env.run(&["save", "-m", "opener"]);
    env.run_in(&ws, &["fork", "try-b", "--open"]);
    let fws = code.join("work/try-b");
    assert!(fws.join(".opened").is_file());
    assert_eq!(head(&env, &fws.join("app")), sha);
    assert_eq!(branch(&env, &fws.join("app")), "try-b");
}

#[test]
fn fork_rebuild_uses_existing() {
    let env = Env::new();
    let (code, ws, sha) = parent(&env);
    env.run_in(&ws, &["fork"]);
    // Move the parent on: the rebuild must use the fork's own branch, not the parent's head.
    commit(&env, &ws.join("app"), "c.txt", "later\n");
    let fws = code.join("work/fix-x-2");
    fs::remove_dir_all(fws.join("app")).unwrap();
    let out = env.run(&["open", "fix-x-2"]);
    assert!(out.contains("app  fix-x-2  reused local branch"), "{out}");
    assert_eq!(head(&env, &fws.join("app")), sha);
}

/// Finding: the default name ignored branches on origin, and a fork whose branch existed there
/// tracked it instead of starting at the parent's head.
#[test]
fn fork_default_name_skips_a_branch_on_origin() {
    let env = Env::new();
    let (code, ws, sha) = parent(&env);
    env.commit_to("app", "fix-x-2", "o.txt", "someone else\n");
    crate::common::ws::fetch(&env, &code, "app");
    let out = env.run_in(&ws, &["fork"]);
    assert!(out.contains("git merge fix-x-3"), "{out}");
    assert!(!code.join("work/fix-x-2").exists());
    assert_eq!(head(&env, &code.join("work/fix-x-3/app")), sha);
}

#[test]
fn fork_starts_at_parent_head_even_when_origin_has_the_branch() {
    let env = Env::new();
    let (code, ws, sha) = parent(&env);
    env.commit_to("app", "try-b", "o.txt", "someone else\n");
    crate::common::ws::fetch(&env, &code, "app");
    let out = env.run_in(&ws, &["fork", "try-b"]);
    assert!(!out.contains("tracking"), "{out}");
    let app = code.join("work/try-b/app");
    assert_eq!(head(&env, &app), sha);
    assert_eq!(branch(&env, &app), "try-b");
}

/// A taken branch is refused with a fix fork has: no --reuse-branch or --branch.
#[test]
fn fork_taken_branch_suggests_only_fork_flags() {
    let env = Env::new();
    let (code, ws, _) = parent(&env);
    env.git(
        &code.join("repos/app.git"),
        &["branch", "taken", "origin/main"],
    );
    let err = env
        .cmd()
        .current_dir(&ws)
        .args(["fork", "taken"])
        .output()
        .unwrap();
    assert_eq!(err.status.code(), Some(3));
    let err = String::from_utf8_lossy(&err.stderr);
    assert!(
        err.contains("pick another name: projectash fork NEW"),
        "{err}"
    );
    assert!(!err.contains("--reuse-branch"), "{err}");
    assert!(!err.contains("--branch"), "{err}");
}

#[test]
fn fork_outside_project_exits_2() {
    let env = Env::new();
    env.space("demo", &[("app", &[])]);
    let err = env.fail(&["fork"], 2);
    assert!(err.contains("fork needs a project"), "{err}");
}

/// Space demo with app, whose remote has `refs/pull/7/head` (a commit on no branch). Returns (code, PR sha).
fn pr_remote(env: &Env) -> (PathBuf, String) {
    let code = env.space("demo", &[("app", &[])]);
    let sha = env.commit_to("app", "pr-src", "pr.txt", "pr\n");
    let remote = env.root.join("remotes/app.git");
    env.git(&remote, &["update-ref", "refs/pull/7/head", &sha]);
    env.git(&remote, &["update-ref", "-d", "refs/heads/pr-src"]);
    (code, sha)
}

#[test]
fn review_checks_out_pr_head() {
    let env = Env::new();
    let (code, sha) = pr_remote(&env);
    env.gh(
        "pr view 7",
        r#"{"title":"Speed up","author":{"login":"alice"},"url":"https://github.com/o/app/pull/7"}"#,
        0,
    );
    let out = env.run(&["review", "app", "7"]);
    assert!(out.contains("app  review-app-7  new from pull/7"), "{out}");
    assert!(out.contains("→ projectash open review-app-7"), "{out}");
    let wt = code.join("work/review-app-7/app");
    assert_eq!(head(&env, &wt), sha);
    assert_eq!(branch(&env, &wt), "review-app-7");
    let t = project_toml(&env, "review-app-7");
    assert_eq!(t["blueprint"].as_str(), Some("review"));
    assert_eq!(t["repos"]["app"]["pr"].as_integer(), Some(7));
    assert!(
        env.gh_calls()
            .iter()
            .any(|c| c.starts_with("pr view 7 --repo ") && c.ends_with("--json title,author,url")),
        "{:?}",
        env.gh_calls()
    );

    // Nothing committed locally: done is safe without --force.
    env.run(&["done", "review-app-7"]);
    assert!(!code.join("work/review-app-7").exists());
}

#[test]
fn review_notes_seeded_from_pr() {
    let env = Env::new();
    pr_remote(&env);
    env.gh(
        "pr view 7",
        r#"{"title":"Speed up","author":{"login":"alice"},"url":"https://github.com/o/app/pull/7"}"#,
        0,
    );
    env.run(&["review", "app", "7"]);
    let notes = fs::read_to_string(project_dir(&env, "review-app-7").join("notes.md")).unwrap();
    assert!(notes.starts_with("# Review: Speed up\n"), "{notes}");
    assert!(
        notes.contains("app#7 by alice · https://github.com/o/app/pull/7 · review started"),
        "{notes}"
    );
}

#[test]
fn review_without_gh_falls_back_to_repo_and_pr() {
    let env = Env::new();
    let (code, sha) = pr_remote(&env);
    env.no_gh();
    env.run(&["review", "app", "7", "--open"]);
    assert_eq!(head(&env, &code.join("work/review-app-7/app")), sha);
    let notes = fs::read_to_string(project_dir(&env, "review-app-7").join("notes.md")).unwrap();
    assert!(notes.starts_with("# Review: app#7\n"), "{notes}");
    assert!(notes.contains("\napp#7 · review started"), "{notes}");
    assert!(!notes.contains("{{"), "{notes}");
}

/// Finding: after `done`, the review's unmerged local branch stayed, and reviewing the PR again was
/// refused with flags review doesn't have. It now picks review-app-7-2 on the PR's current head.
#[test]
fn review_again_after_done_picks_the_next_name() {
    let env = Env::new();
    let (code, _) = pr_remote(&env);
    env.no_gh();
    env.run(&["review", "app", "7"]);
    env.run(&["done", "review-app-7"]);
    let mirror = code.join("repos/app.git");
    assert!(
        !env.git(&mirror, &["branch", "--list", "review-app-7"])
            .is_empty()
    );

    // The PR moves on.
    let new = env.commit_to("app", "pr-src2", "pr2.txt", "pr2\n");
    let remote = env.root.join("remotes/app.git");
    env.git(&remote, &["update-ref", "refs/pull/7/head", &new]);
    env.git(&remote, &["update-ref", "-d", "refs/heads/pr-src2"]);

    let out = env.run(&["review", "app", "7"]);
    assert!(
        out.contains("app  review-app-7-2  new from pull/7"),
        "{out}"
    );
    assert!(out.contains("→ projectash open review-app-7-2"), "{out}");
    let wt = code.join("work/review-app-7-2/app");
    assert_eq!(head(&env, &wt), new);
    assert_eq!(branch(&env, &wt), "review-app-7-2");
    assert_eq!(
        project_toml(&env, "review-app-7-2")["repos"]["app"]["pr"].as_integer(),
        Some(7)
    );
}

#[test]
fn review_unknown_repo_exits_2() {
    let env = Env::new();
    env.space("demo", &[("app", &[])]);
    let err = env.fail(&["review", "nope", "7"], 2);
    assert!(err.contains("unknown repo 'nope'"), "{err}");
}

/// The child gets the parent's present state (newest Status and Next steps, paths into the parent's
/// workspace made repo-relative), its project rules and workflows, but none of the parent's history.
/// `resume` in the child shows the handoff.
#[test]
fn fork_hands_off_present_state_without_history() {
    let env = Env::new();
    let (code, ws, _) = parent(&env);
    let pdir = project_dir(&env, "fix-x");
    let status: Vec<String> = (1..=20)
        .map(|i| format!("- [2026-01-{i:02}] attempt {i:02} failed"))
        .collect();
    fs::write(
        pdir.join("notes.md"),
        format!(
            "# fix-x\n\n## Status\n\n{}\n\n## Decisions\n\n- parent-only decision\n\n## Next steps\n\n- profile {}/app/src/main.rs\n",
            status.join("\n"),
            ws.display()
        ),
    )
    .unwrap();
    fs::create_dir_all(pdir.join("workflows/bench")).unwrap();
    fs::write(
        pdir.join("workflows/bench/SKILL.md"),
        "---\nname: bench\ndescription: run the benchmark\n---\nRun it.\n",
    )
    .unwrap();
    env.run(&["save", "-m", "parent notes"]);

    env.run_in(&ws, &["fork"]);
    let cdir = project_dir(&env, "fix-x-2");
    let notes = fs::read_to_string(cdir.join("notes.md")).unwrap();
    assert!(
        notes.starts_with("# fix-x-2\n\nForked from fix-x at "),
        "{notes}"
    );
    assert!(
        notes.contains("## Handoff\n\nfix-x's present state when forked; its full history stays in spaces/demo/projects/fix-x/notes.md.\n"),
        "{notes}"
    );
    assert!(
        notes.contains("attempt 20 failed") && notes.contains("attempt 15 failed"),
        "{notes}"
    );
    assert!(!notes.contains("attempt 14 failed"), "{notes}");
    assert!(!notes.contains("parent-only decision"), "{notes}");
    assert!(notes.contains("- profile app/src/main.rs\n"), "{notes}");
    assert!(!notes.contains("work/fix-x"), "{notes}");
    assert!(notes.ends_with("\n## Status\n\n## Next steps\n"), "{notes}");
    assert_eq!(
        fs::read_to_string(cdir.join("workflows/bench/SKILL.md")).unwrap(),
        fs::read_to_string(pdir.join("workflows/bench/SKILL.md")).unwrap()
    );
    let t = project_toml(&env, "fix-x-2");
    assert!(t.get("owner").is_none(), "{t:?}");

    let fws = code.join("work/fix-x-2");
    let out = env.run_in(&fws, &["--no-fetch", "resume"]);
    assert!(out.contains("## Handoff\n\nfix-x's present state"), "{out}");
    assert!(out.contains("- profile app/src/main.rs"), "{out}");
    assert!(!out.contains("## Status"), "{out}");

    // The child stands alone: closing the parent with done leaves its handoff readable.
    env.run(&["--yes", "done", "fix-x", "--force"]);
    let out = env.run_in(&fws, &["--no-fetch", "resume"]);
    assert!(out.contains("attempt 20 failed"), "{out}");
}

/// A parent without notes.md still forks; the handoff says there was nothing to carry.
#[test]
fn fork_without_parent_notes() {
    let env = Env::new();
    let (_, ws, _) = parent(&env);
    fs::remove_file(project_dir(&env, "fix-x").join("notes.md")).unwrap();
    env.run(&["save", "-m", "no notes"]);
    env.run_in(&ws, &["fork"]);
    let notes = fs::read_to_string(project_dir(&env, "fix-x-2").join("notes.md")).unwrap();
    assert!(
        notes.contains("fix-x had no Status or Next steps when forked; its notes: spaces/demo/projects/fix-x/notes.md.\n"),
        "{notes}"
    );
}

/// The fork gets the parent's current knowledge documents, not the blueprint's stale copies: additions,
/// edits and deletions carry over, literal text stays literal, and symlinks, hidden entries, nested files
/// and non-Markdown files are skipped. The parent's knowledge is left untouched.
#[test]
fn fork_replaces_blueprint_knowledge_with_parents_current_docs() {
    let env = Env::new();
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    let bp = brain(&env).join("spaces/demo/blueprints/fork-k");
    write_file(&bp, "blueprint.toml", "kind = \"project\"\n");
    write_file(&bp, "knowledge/edited.md", "blueprint edit\n");
    write_file(&bp, "knowledge/removed.md", "blueprint removed\n");
    write_file(&bp, "knowledge/kept.md", "blueprint kept\n");
    env.run(&["new", "fix-x", "app", "libs", "--blueprint", "fork-k"]);
    let ws = code.join("work/fix-x");
    let pdir = project_dir(&env, "fix-x");
    fs::remove_dir_all(pdir.join("knowledge")).unwrap();
    let literal = "# Knowledge\n\nKeep `{{name}}` literal.\n";
    write_file(&pdir, "knowledge/edited.md", literal);
    write_file(&pdir, "knowledge/added.md", "added\n");
    write_file(&pdir, "knowledge/private.log", "secret\n");
    write_file(&pdir, "knowledge/.hidden.md", "hidden\n");
    write_file(&pdir, "knowledge/nested/inside.md", "nested\n");
    std::os::unix::fs::symlink(
        pdir.join("knowledge/edited.md"),
        pdir.join("knowledge/link.md"),
    )
    .unwrap();
    env.run(&["save", "-m", "parent knowledge"]);

    env.run_in(&ws, &["fork"]);
    let ck = project_dir(&env, "fix-x-2").join("knowledge");
    assert_eq!(fs::read_to_string(ck.join("edited.md")).unwrap(), literal);
    assert_eq!(fs::read_to_string(ck.join("added.md")).unwrap(), "added\n");
    for skipped in [
        "removed.md",
        "kept.md",
        "private.log",
        ".hidden.md",
        "nested",
        "link.md",
    ] {
        assert!(!ck.join(skipped).exists(), "{skipped} should not be copied");
    }
    assert_eq!(
        fs::read_to_string(pdir.join("knowledge/edited.md")).unwrap(),
        literal
    );
    assert!(pdir.join("knowledge/.hidden.md").is_file());
    assert!(pdir.join("knowledge/nested/inside.md").is_file());
    assert!(
        pdir.join("knowledge/link.md")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");
}

/// Archiving the parent leaves the fork's own copy of its knowledge intact.
#[test]
fn fork_knowledge_survives_parent_archive() {
    let env = Env::new();
    let (code, ws, _) = parent(&env);
    let doc = "# Architecture\n\nParent knowledge.\n";
    write_file(
        &project_dir(&env, "fix-x"),
        "knowledge/architecture.md",
        doc,
    );
    env.run(&["save", "-m", "parent knowledge"]);
    env.run_in(&ws, &["fork"]);

    env.run(&["--yes", "done", "fix-x", "--force"]);
    assert!(!project_dir(&env, "fix-x").exists());
    let cdir = project_dir(&env, "fix-x-2");
    let copy = cdir.join("knowledge/architecture.md");
    assert!(copy.symlink_metadata().unwrap().is_file());
    assert_eq!(fs::read_to_string(copy).unwrap(), doc);
    assert!(code.join("work/fix-x-2/app").is_dir());
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");
}
