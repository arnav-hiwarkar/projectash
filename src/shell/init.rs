//! The text `shell-init` prints around the clap_complete script (SPEC §12, M6.md §4).
//! Pure: `function` goes before the completion script, `wiring` after it.

use crate::cli::ShellKind;

/// `^[_A-Za-z][_A-Za-z0-9]*$`: a name every supported shell takes verbatim as a function name.
/// `function` and `wiring` splice the name in unquoted, so callers check it with this first.
pub fn valid_shortcut(name: &str) -> bool {
    let mut cs = name.chars();
    cs.next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && cs.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// The `<name>` shell function:`<name> cd ARGS` cds into `projectash path ARGS`, anything else runs projectash.
/// zsh first loads compinit if needed: the clap script that follows calls `compdef`.
pub fn function(kind: ShellKind, name: &str) -> String {
    let posix = format!(
        "{name}() {{ if [ \"$1\" = cd ]; then shift; local d; d=\"$(command projectash path \"$@\")\" && cd \"$d\"; else command projectash \"$@\"; fi; }}\n"
    );
    match kind {
        ShellKind::Zsh => {
            format!(
                "(( $+functions[compdef] )) || {{ autoload -Uz compinit && compinit; }}\n{posix}"
            )
        }
        ShellKind::Bash => posix,
        ShellKind::Fish => format!(
            "function {name}; if test \"$argv[1]\" = cd; set -l d (command projectash path $argv[2..-1]); and cd $d; else; command projectash $argv; end; end\n"
        ),
    }
}

/// The lines after the completion script that attach projectash's completions to `<name>`.
pub fn wiring(kind: ShellKind, name: &str) -> String {
    match kind {
        ShellKind::Zsh => format!("compdef {name}=projectash\n"),
        ShellKind::Bash => format!("complete -o bashdefault -o default -F _projectash {name}\n"),
        ShellKind::Fish => format!("complete -c {name} -w projectash\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};

    #[test]
    fn function_snapshots() {
        insta::assert_snapshot!(function(ShellKind::Zsh, "pa"), @r#"
        (( $+functions[compdef] )) || { autoload -Uz compinit && compinit; }
        pa() { if [ "$1" = cd ]; then shift; local d; d="$(command projectash path "$@")" && cd "$d"; else command projectash "$@"; fi; }
        "#);
        insta::assert_snapshot!(function(ShellKind::Bash, "pa"), @r#"pa() { if [ "$1" = cd ]; then shift; local d; d="$(command projectash path "$@")" && cd "$d"; else command projectash "$@"; fi; }"#);
        insta::assert_snapshot!(function(ShellKind::Fish, "pa"), @r#"function pa; if test "$argv[1]" = cd; set -l d (command projectash path $argv[2..-1]); and cd $d; else; command projectash $argv; end; end"#);
    }

    #[test]
    fn wiring_snapshots() {
        insta::assert_snapshot!(wiring(ShellKind::Zsh, "pa"), @"compdef pa=projectash");
        insta::assert_snapshot!(wiring(ShellKind::Bash, "pa"), @"complete -o bashdefault -o default -F _projectash pa");
        insta::assert_snapshot!(wiring(ShellKind::Fish, "pa"), @"complete -c pa -w projectash");
    }

    #[test]
    fn shortcut_names() {
        for ok in ["pa", "_x", "P2", "a_b_9"] {
            assert!(valid_shortcut(ok), "{ok}");
        }
        for bad in ["", "9a", "p-a", "pa;rm -rf ~", "$(x)", "a b", "pä", "a\nb"] {
            assert!(!valid_shortcut(bad), "{bad:?}");
        }
    }

    #[test]
    fn custom_name() {
        for kind in [ShellKind::Zsh, ShellKind::Bash, ShellKind::Fish] {
            let text = function(kind, "px") + &wiring(kind, "px");
            let rest = text.replace("projectash", "").replace("path", "");
            assert!(!rest.contains("pa"), "{kind:?}: {text}");
            assert!(text.contains("px"), "{kind:?}: {text}");
        }
        assert!(function(ShellKind::Bash, "px").starts_with("px() {"));
        assert!(function(ShellKind::Fish, "px").starts_with("function px;"));
        assert!(wiring(ShellKind::Zsh, "px").ends_with("compdef px=projectash\n"));
    }

    /// `shell -n` over `function + wiring` on stdin; `None` when the shell isn't installed.
    fn syntax_check(shell: &str, kind: ShellKind) -> Option<std::process::Output> {
        let mut child = Command::new(shell)
            .arg("-n")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        let text = function(kind, "pa") + &wiring(kind, "pa");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        Some(child.wait_with_output().unwrap())
    }

    #[test]
    fn bash_syntax_ok() {
        let shell = ["/bin/bash", "bash"]
            .into_iter()
            .find(|s| Command::new(s).arg("--version").output().is_ok());
        let Some(out) = shell.and_then(|s| syntax_check(s, ShellKind::Bash)) else {
            return;
        };
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn zsh_syntax_ok() {
        let Some(out) = syntax_check("zsh", ShellKind::Zsh) else {
            return;
        };
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
