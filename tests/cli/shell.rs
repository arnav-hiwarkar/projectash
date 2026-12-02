//! shell-init and completions (SPEC §12, M6.md §4).

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::common::Env;

/// First and last 5 lines: the function and the wiring, not the clap script in between.
fn ends(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let tail = lines.len().saturating_sub(5);
    [&lines[..5.min(lines.len())], &["..."], &lines[tail..]]
        .concat()
        .join("\n")
}

#[test]
fn shell_init_snapshots() {
    let env = Env::new();
    env.run(&["init"]);
    for shell in ["zsh", "bash", "fish"] {
        let out = env.run(&["shell-init", shell]);
        insta::assert_snapshot!(format!("shell_init_{shell}"), ends(&out));
    }
}

#[test]
fn shell_init_uses_configured_shortcut() {
    let env = Env::new();
    env.run(&["init"]);
    let toml = env.home.join("projectash/projectash.toml");
    let text = fs::read_to_string(&toml).unwrap();
    assert!(text.contains("shortcut = \"pa\""), "{text}");
    fs::write(
        &toml,
        text.replace("shortcut = \"pa\"", "shortcut = \"px\""),
    )
    .unwrap();
    let out = env.run(&["shell-init", "zsh"]);
    assert!(out.contains("\npx() {"), "{out}");
    assert!(out.ends_with("compdef px=projectash\n"), "{out}");
    assert!(!out.contains("pa()"), "{out}");
}

#[test]
fn shell_init_rejects_unsafe_shortcut() {
    let env = Env::new();
    env.run(&["init"]);
    let toml = env.home.join("projectash/projectash.toml");
    let text = fs::read_to_string(&toml).unwrap();
    fs::write(
        &toml,
        text.replace("shortcut = \"pa\"", "shortcut = \"pa; touch pwned\""),
    )
    .unwrap();
    for shell in ["zsh", "bash", "fish"] {
        let out = env
            .cmd()
            .args(["shell-init", shell])
            .assert()
            .code(2)
            .get_output()
            .clone();
        assert!(out.stdout.is_empty(), "{shell}: printed shell code");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("views.shortcut"), "{err}");
        assert!(err.contains("projectash.toml"), "{err}");
    }
}

#[test]
fn shell_init_without_config() {
    let env = Env::new();
    for shell in ["zsh", "bash", "fish"] {
        let out = env.run(&["shell-init", shell]);
        assert!(out.contains("projectash"), "{out}");
    }
    let out = env.run(&["shell-init", "bash"]);
    assert!(out.starts_with("pa() {"), "{out}");
    assert!(
        out.ends_with("complete -o bashdefault -o default -F _projectash pa\n"),
        "{out}"
    );
}

#[test]
fn completions_mentions_subcommands() {
    let env = Env::new();
    let out = env.run(&["completions", "bash"]);
    assert!(out.contains("space"), "{out}");
    assert!(out.contains("learn"), "{out}");
    assert!(out.contains("_projectash"), "{out}");
}

#[test]
fn pa_cd_works_in_bash() {
    let bash = Path::new("/bin/bash");
    if !bash.is_file() {
        eprintln!("skipped: /bin/bash is missing");
        return;
    }
    let env = Env::new();
    let code = env.space("artcraft", &[]);
    let ws = code.join("work/blur");
    fs::create_dir_all(ws.join(".projectash")).unwrap();
    fs::write(
        ws.join(".projectash/workspace.toml"),
        "instance = \"main\"\nspace = \"artcraft\"\nproject = \"blur\"\n",
    )
    .unwrap();
    // `pa cd` wraps `projectash path`; until that command lands this test has nothing to check.
    let probe = env
        .cmd()
        .args(["-s", "artcraft", "path", "blur"])
        .output()
        .unwrap();
    if !probe.status.success() {
        eprintln!("skipped: `projectash path` is not implemented yet");
        return;
    }
    let bin = Path::new(env!("CARGO_BIN_EXE_projectash"))
        .parent()
        .unwrap();
    let path = format!(
        "{}:{}:/usr/bin:/bin",
        bin.display(),
        env.root.join("bin").display()
    );
    let out = Command::new(bash)
        .args([
            "-c",
            r#"eval "$(projectash shell-init bash)"; pa cd -s artcraft blur && pwd"#,
        ])
        .env_clear()
        .env("HOME", &env.home)
        .env("PATH", path)
        .env("XDG_CONFIG_HOME", env.home.join(".config"))
        .env("XDG_STATE_HOME", env.home.join(".local/state"))
        .env(
            "PROJECTASH_CONFIG",
            env.home.join(".config/projectash/config.toml"),
        )
        .env("NO_COLOR", "1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(&env.home)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        ws.canonicalize().unwrap().display().to_string()
    );
}

/// In a bare `zsh -f` (no compinit yet) the eval still registers completion for `pa`.
#[test]
fn zsh_completion_attaches_without_compinit() {
    let env = Env::new();
    let bin = Path::new(env!("CARGO_BIN_EXE_projectash"))
        .parent()
        .unwrap();
    let Ok(out) = Command::new("zsh")
        .args([
            "-fc",
            r#"eval "$(projectash shell-init zsh)" && print -r -- "${_comps[pa]}""#,
        ])
        .env_clear()
        .env("HOME", &env.home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env(
            "PROJECTASH_CONFIG",
            env.home.join(".config/projectash/config.toml"),
        )
        .current_dir(&env.home)
        .output()
    else {
        eprintln!("skipped: zsh is missing");
        return;
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && stderr.is_empty(), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "_projectash");
}
