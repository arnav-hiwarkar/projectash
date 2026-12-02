//! Space hooks with trust (SPEC §4.3, §14).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::common::Env;

const MARK: &str = "#!/bin/sh\necho hook-says-hi\nprintf '%s %s %s %s %s\\n' \"$PROJECTASH_EVENT\" \"$PROJECTASH_REPOS\" \
\"$PROJECTASH_INSTANCE\" \"$PROJECTASH_SPACE\" \"$PROJECTASH_PROJECT\" > hooked\n";

/// Space `demo` with repos app + libs and `after_workspace = "hooks/h.sh"` holding `script` (mode `mode`).
/// Returns (code root, the hook's absolute path).
fn hooked_space(env: &Env, script: &str, mode: u32) -> (PathBuf, PathBuf) {
    let code = env.space("demo", &[("app", &[]), ("libs", &[])]);
    let dir = env.home.join("projectash/spaces/demo");
    let toml = dir.join("space.toml");
    let text = fs::read_to_string(&toml).unwrap();
    let text = text.replacen(
        "after_workspace = \"\"",
        "after_workspace = \"hooks/h.sh\"",
        1,
    );
    fs::write(&toml, text).unwrap();
    let hook = dir.join("hooks/h.sh");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, script).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(mode)).unwrap();
    (code, hook)
}

/// Record `hook`'s current content as trusted in the user config.
fn trust(env: &Env, hook: &Path) {
    let cfg = env.home.join(".config/projectash/config.toml");
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(&cfg).unwrap().parse().unwrap();
    let sha: String = Sha256::digest(fs::read(hook).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    doc.entry("trust")
        .or_insert(toml_edit::table())
        .as_table_like_mut()
        .unwrap()
        .insert(&hook.display().to_string(), toml_edit::value(sha));
    fs::write(&cfg, doc.to_string()).unwrap();
}

/// Run in HOME; assert success; return (stdout, stderr).
fn run2(env: &Env, args: &[&str]) -> (String, String) {
    let out = env.cmd().args(args).output().unwrap();
    let (o, e) = (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    assert!(out.status.success(), "projectash {args:?}\n{o}\n{e}");
    (o, e)
}

#[test]
fn hook_untrusted_skipped_noninteractive() {
    let env = Env::new();
    let (code, _) = hooked_space(&env, MARK, 0o755);
    let (_, err) = run2(&env, &["new", "fix-x", "app"]);
    assert!(
        err.contains(
            "hook hooks/h.sh is not trusted (new or changed); skipped. Review it, then trust it: projectash doctor --fix --trust-hooks"
        ),
        "{err}"
    );
    assert!(!code.join("work/fix-x/hooked").exists());
}

#[test]
fn hook_trusted_runs_with_env() {
    let env = Env::new();
    let (code, hook) = hooked_space(&env, MARK, 0o755);
    trust(&env, &hook);
    let (out, err) = run2(&env, &["new", "fix-x", "app", "libs"]);
    // cwd = the workspace root; hook output goes to stderr only.
    assert_eq!(
        fs::read_to_string(code.join("work/fix-x/hooked")).unwrap(),
        "after_workspace app libs main demo fix-x\n"
    );
    assert!(err.contains("hook-says-hi"), "{err}");
    assert!(!out.contains("hook-says-hi"), "{out}");
    assert!(!err.contains("warning"), "{err}");
}

#[test]
fn hook_changed_is_untrusted() {
    let env = Env::new();
    let (code, hook) = hooked_space(&env, MARK, 0o755);
    trust(&env, &hook);
    fs::write(&hook, format!("{MARK}echo changed\n")).unwrap();
    let (_, err) = run2(&env, &["new", "fix-x", "app"]);
    assert!(err.contains("is not trusted (new or changed)"), "{err}");
    assert!(!code.join("work/fix-x/hooked").exists());
}

#[test]
fn hook_failure_only_warns() {
    let env = Env::new();
    let (code, hook) = hooked_space(&env, "#!/bin/sh\nexit 3\n", 0o755);
    trust(&env, &hook);
    let (_, err) = run2(&env, &["new", "fix-x", "app"]);
    assert!(err.contains("warning: hook hooks/h.sh failed"), "{err}");
    assert!(code.join("work/fix-x/app").is_dir());
}

#[test]
fn hook_not_executable_suggests_chmod() {
    let env = Env::new();
    let (_, hook) = hooked_space(&env, MARK, 0o644);
    trust(&env, &hook);
    let (_, err) = run2(&env, &["new", "fix-x", "app"]);
    assert!(
        err.contains(&format!("chmod +x {}", hook.display())),
        "{err}"
    );
}

#[test]
fn hook_runs_on_open_once_trusted() {
    let env = Env::new();
    let (code, hook) = hooked_space(&env, MARK, 0o755);
    run2(&env, &["new", "fix-x", "app"]);
    let marker = code.join("work/fix-x/hooked");
    assert!(!marker.exists());
    trust(&env, &hook);
    run2(&env, &["open", "fix-x"]);
    assert_eq!(
        fs::read_to_string(marker).unwrap(),
        "after_workspace app main demo fix-x\n"
    );
}
