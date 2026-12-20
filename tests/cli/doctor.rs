//! doctor [--fix] (SPEC §15.1) and the removed schedule command (§15.3).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use crate::common::Env;

/// Space `demo` with repo `app`, gh logged in, and project `h1` built by `new`. Returns the code root.
fn healthy(env: &Env) -> PathBuf {
    let code = env.space("demo", &[("app", &[])]);
    env.gh("auth status", "", 0);
    env.run(&["new", "h1", "app"]);
    code
}

/// Run doctor with `args`; return (exit code, stdout, stderr).
fn doctor(env: &Env, args: &[&str]) -> (i32, String, String) {
    let out = env.cmd().arg("doctor").args(args).output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The row for check `name`, e.g. `warn  hooks  demo after_workspace (untrusted)`.
fn row<'a>(out: &'a str, name: &str) -> &'a str {
    out.lines()
        .find(|l| {
            l.split_once(' ')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with(&format!("{name}  ")))
        })
        .unwrap_or_else(|| panic!("no {name} row in:\n{out}"))
}

#[test]
fn doctor_healthy_exits_0() {
    let env = Env::new();
    healthy(&env);
    let (code, out, err) = doctor(&env, &[]);
    assert_eq!(code, 0, "{out}\n{err}");
    let rows: Vec<&str> = out.lines().filter(|l| !l.starts_with('→')).collect();
    for name in [
        "git",
        "gh",
        "config",
        "mirrors",
        "worktrees",
        "symlinks",
        "hooks",
        "inbox",
        "fetch",
    ] {
        assert!(row(&out, name).starts_with("ok "), "{out}");
    }
    assert!(rows.iter().all(|l| l.starts_with("ok ")), "{out}");
    assert!(
        row(&out, "symlinks").contains("1 workspace intact"),
        "{out}"
    );
    assert!(out.ends_with("→ projectash ls\n"), "{out}");
}

#[test]
fn doctor_missing_mirror_fails() {
    let env = Env::new();
    let code = healthy(&env);
    fs::remove_dir_all(code.join("repos/app.git")).unwrap();
    let (exit, out, err) = doctor(&env, &[]);
    assert_eq!(exit, 1, "{out}\n{err}");
    assert!(row(&out, "mirrors").starts_with("FAIL  mirrors"), "{out}");
    assert!(row(&out, "mirrors").contains("missing: demo/app"), "{out}");
    assert!(out.contains("→ projectash sync --all"), "{out}");
    assert!(err.contains("1 check failed"), "{err}");
}

#[test]
fn doctor_fix_restores_refspec_and_symlink() {
    let env = Env::new();
    let code = healthy(&env);
    let mirror = code.join("repos/app.git");
    let ws = code.join("work/h1");
    env.git(
        &mirror,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    env.git(&mirror, &["config", "--unset", "fetch.prune"]);
    fs::remove_file(ws.join("CLAUDE.md")).unwrap();
    fs::remove_file(ws.join(".projectash/brain")).unwrap();
    // A worktree deleted by hand leaves stale admin data in the mirror.
    env.run(&["new", "gone", "app"]);
    fs::remove_dir_all(code.join("work/gone/app")).unwrap();

    let (exit, out, _) = doctor(&env, &[]);
    assert_eq!(exit, 0, "{out}");
    assert!(
        row(&out, "mirror config").contains("demo/app (remote.origin.fetch, fetch.prune)"),
        "{out}"
    );
    assert!(
        row(&out, "symlinks").contains("demo/h1: .projectash/brain, CLAUDE.md"),
        "{out}"
    );
    assert!(
        row(&out, "worktrees").contains("stale: demo/app (1)"),
        "{out}"
    );
    assert!(out.ends_with("→ projectash doctor --fix\n"), "{out}");

    let (exit, out, err) = doctor(&env, &["--fix"]);
    assert_eq!(exit, 0, "{out}\n{err}");
    assert!(
        out.contains("fixed: pruned and repaired worktrees"),
        "{out}"
    );
    assert!(out.contains("fixed: recreated links and contexts"), "{out}");
    for name in ["mirror config", "symlinks", "worktrees"] {
        assert!(row(&out, name).starts_with("ok "), "{out}");
    }
    assert_eq!(
        env.git(&mirror, &["config", "--get-all", "remote.origin.fetch"]),
        "+refs/heads/*:refs/remotes/origin/*"
    );
    assert_eq!(env.git(&mirror, &["config", "fetch.prune"]), "true");
    assert_eq!(
        fs::read_link(ws.join("CLAUDE.md")).unwrap(),
        ws.join("AGENTS.md")
    );
    assert!(ws.join(".projectash/brain").exists());
}

#[test]
fn doctor_fix_redetects_default_branch() {
    let env = Env::new();
    healthy(&env);
    env.commit_to("app", "trunk", "README.md", "# trunk\n");
    let remote = env.root.join("remotes/app.git");
    env.git(&remote, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    let (exit, out, err) = doctor(&env, &["--fix"]);
    assert_eq!(exit, 0, "{out}\n{err}");
    assert!(err.contains("checking default branches in demo…"), "{err}");
    assert!(
        out.contains("fixed: demo/app default branch main → trunk"),
        "{out}"
    );
    let toml = fs::read_to_string(env.home.join("projectash/spaces/demo/space.toml")).unwrap();
    assert!(toml.contains("default = \"trunk\""), "{toml}");
}

#[test]
fn doctor_json() {
    let env = Env::new();
    let code = healthy(&env);
    fs::remove_dir_all(code.join("repos/app.git")).unwrap();
    let out = env.cmd().args(["doctor", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let checks = v["checks"].as_array().unwrap();
    let mirrors = checks.iter().find(|c| c["name"] == "mirrors").unwrap();
    assert_eq!(mirrors["status"], "fail");
    assert_eq!(mirrors["detail"], "missing: demo/app");
    assert_eq!(mirrors["fix"], "projectash sync --all");
    let git = checks.iter().find(|c| c["name"] == "git").unwrap();
    assert_eq!(git["status"], "ok");
    assert!(git["fix"].is_null());
    assert_eq!(
        git.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["detail", "fix", "name", "status"]
    );
    assert_eq!(v["next"], "projectash sync --all");

    // The repair lines go to stderr, so stdout stays one object.
    let out = env
        .cmd()
        .args(["doctor", "--fix", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["checks"].is_array());
    assert!(String::from_utf8_lossy(&out.stderr).contains("fixed: recreated links"));
}

#[test]
fn doctor_warns_untrusted_hook() {
    let env = Env::new();
    healthy(&env);
    let dir = env.home.join("projectash/spaces/demo");
    let toml = dir.join("space.toml");
    let text = fs::read_to_string(&toml).unwrap().replacen(
        "after_workspace = \"\"",
        "after_workspace = \"hooks/h.sh\"",
        1,
    );
    fs::write(&toml, text).unwrap();
    let hook = dir.join("hooks/h.sh");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho hi\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();

    let (exit, out, _) = doctor(&env, &[]);
    assert_eq!(exit, 0, "{out}");
    assert_eq!(
        row(&out, "hooks"),
        "warn  hooks          demo after_workspace (untrusted)"
    );
    assert!(
        out.ends_with("→ projectash doctor --fix --trust-hooks\n"),
        "{out}"
    );
    // --fix without a terminal never trusts anything, and points at the flag instead of at itself.
    let (exit, out, _) = doctor(&env, &["--fix"]);
    assert_eq!(exit, 0, "{out}");
    assert!(row(&out, "hooks").starts_with("warn "), "{out}");
    assert!(
        out.ends_with("→ projectash doctor --fix --trust-hooks\n"),
        "{out}"
    );
    env.fail(&["doctor", "--trust-hooks"], 2);

    // The flag shows what it trusts (path, sha256, first lines), then the hook is trusted.
    let (exit, out, _) = doctor(&env, &["--fix", "--trust-hooks"]);
    assert_eq!(exit, 0, "{out}");
    let sha = "sha256 ".to_string() + &sha256_hex(&fs::read(&hook).unwrap());
    assert!(
        out.contains(&format!(
            "trusted hook {} (after_workspace in demo)\n  {sha}\n  | #!/bin/sh\n  | echo hi\n",
            hook.display()
        )),
        "{out}"
    );
    assert!(row(&out, "hooks").starts_with("ok "), "{out}");
    assert!(row(&out, "hooks").contains("1 trusted"), "{out}");

    // A changed hook is untrusted again until the flag is passed again.
    fs::write(&hook, "#!/bin/sh\necho changed\n").unwrap();
    let (_, out, _) = doctor(&env, &[]);
    assert!(row(&out, "hooks").contains("(changed)"), "{out}");
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn doctor_cron_hint_without_recent_fetch() {
    let env = Env::new();
    healthy(&env);
    let fetch = env.home.join(".local/state/projectash/fetch.toml");
    fs::remove_file(&fetch).unwrap();
    let (exit, out, _) = doctor(&env, &[]);
    assert_eq!(exit, 0, "{out}");
    let r = row(&out, "fetch");
    assert!(r.starts_with("warn  fetch"), "{out}");
    assert!(
        r.contains("never fetched; for background sync add to crontab -e: */30 * * * * "),
        "{r}"
    );
    let log = env.home.join(".local/state/projectash/sync.log");
    assert!(
        r.ends_with(&format!(" sync --all --quiet >> {} 2>&1", log.display())),
        "{r}"
    );
    assert!(out.contains("→ projectash sync --all"), "{out}");
}

#[test]
fn schedule_is_gone() {
    let env = Env::new();
    env.fail(&["schedule", "on"], 2);
    env.fail(&["schedule", "status"], 2);
}

#[test]
fn doctor_reports_topic_metadata_and_available_scoped_paths() {
    let env = Env::new();
    let code = healthy(&env);
    let dir = env.home.join("projectash/spaces/demo/knowledge");
    fs::create_dir_all(&dir).unwrap();
    let topic = dir.join("stale.md");
    let content = "---\npaths: app:gone, absent:missing, ../bad\n---\n# Topic\n";
    fs::write(&topic, content).unwrap();
    let (exit, out, err) = doctor(&env, &[]);
    assert_eq!(exit, 0, "{out}\n{err}");
    assert!(out.contains("no description"), "{out}");
    assert!(out.contains("'../bad' ignored"), "{out}");
    assert!(out.contains("app:gone"), "{out}");
    assert!(!out.contains("absent:missing"), "{out}");
    assert_eq!(fs::read_to_string(&topic).unwrap(), content);
    let (_, json, _) = doctor(&env, &["--json"]);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(
        value["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "topics" && c["detail"].as_str().unwrap().contains("app:gone"))
    );
    fs::remove_dir_all(code.join("work/h1/app")).unwrap();
    let (_, out, _) = doctor(&env, &[]);
    assert!(!out.contains("app:gone"), "{out}");
}
