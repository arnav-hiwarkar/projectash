//! Pure decisions behind `setup` and `repo import` (SPEC §9.1, §9.2): the wiring gathers facts, these pick.

use std::path::{Component, Path, PathBuf};

/// Editors we know how to open a folder with, in offer order.
const EDITORS: [&str; 3] = ["code", "cursor", "zed"];

/// Top-level folders whose `*.md` files count as agent memory on import.
const MEMORY_DIRS: [&str; 6] = [
    "memory",
    "learnings",
    "notes",
    "workflows",
    "skills",
    ".claude",
];

/// Open commands to offer: each known editor found on PATH, then T3 Code when its app exists. The first is the default.
pub fn openers(on_path: &[&str], t3_app: bool) -> Vec<String> {
    let mut out: Vec<String> = EDITORS
        .iter()
        .filter(|e| on_path.contains(e))
        .map(|e| format!("{e} {{path}}"))
        .collect();
    if t3_app {
        out.push(r#"open -a "T3 Code" {path}"#.to_string());
    }
    out
}

/// Skill folders to link, by which agent tools are present. Never empty.
pub fn skills_dirs(claude: bool, codex: bool) -> Vec<String> {
    let mut out = Vec::new();
    if claude || !codex {
        out.push(".claude/skills".to_string());
    }
    if codex {
        out.push(".agents/skills".to_string());
    }
    out
}

/// The shell to write an rc line for: the basename of `$SHELL` when it is zsh, bash or fish, else bash.
pub fn shell_kind(shell_env: Option<&str>) -> &'static str {
    let base = shell_env
        .and_then(|s| Path::new(s).file_name())
        .and_then(|n| n.to_str());
    match base {
        Some("zsh") => "zsh",
        Some("fish") => "fish",
        _ => "bash",
    }
}

/// The line to add to the shell's rc file.
pub fn rc_line(kind: &str) -> String {
    if kind == "fish" {
        "projectash shell-init fish | source".to_string()
    } else {
        format!(r#"eval "$(projectash shell-init {kind})""#)
    }
}

/// The line that makes Claude Code read the global rules.
pub fn claude_rules_line(brain: &str) -> String {
    format!("@{brain}/global/rules.md")
}

/// The line that makes Codex read the global rules.
pub fn codex_rules_line(brain: &str) -> String {
    format!("Read {brain}/global/rules.md before starting work.")
}

/// Memory files to copy on import, from paths relative to the import root: top-level AGENTS.md and CLAUDE.md, and
/// every `*.md` under a memory folder, skipping anything inside a repo folder. Sorted.
pub fn memory_files(rel_paths: &[PathBuf], repo_dirs: &[String]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = rel_paths
        .iter()
        .filter(|p| {
            let parts: Vec<&str> = p
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => s.to_str(),
                    _ => None,
                })
                .collect();
            let Some((first, rest)) = parts.split_first() else {
                return false;
            };
            if repo_dirs.iter().any(|r| p.starts_with(r)) {
                return false;
            }
            if rest.is_empty() {
                return *first == "AGENTS.md" || *first == "CLAUDE.md";
            }
            if *first == ".claude"
                && rest.iter().any(|c| {
                    let c = c.to_lowercase();
                    c.contains("settings") || c.contains("credentials")
                })
            {
                return false;
            }
            MEMORY_DIRS.contains(first) && p.extension().is_some_and(|e| e == "md")
        })
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The login from `gh api user -q .login` output, `None` when empty.
pub fn gh_login(stdout: &str) -> Option<String> {
    let line = stdout.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openers_order_and_default() {
        assert_eq!(
            openers(&["zed", "git", "code"], true),
            ["code {path}", "zed {path}", r#"open -a "T3 Code" {path}"#]
        );
        assert_eq!(openers(&["cursor"], false), ["cursor {path}"]);
        assert_eq!(openers(&[], true), [r#"open -a "T3 Code" {path}"#]);
        assert!(openers(&["vim"], false).is_empty());
    }

    #[test]
    fn skills_dirs_cases() {
        assert_eq!(skills_dirs(true, false), [".claude/skills"]);
        assert_eq!(skills_dirs(false, true), [".agents/skills"]);
        assert_eq!(
            skills_dirs(true, true),
            [".claude/skills", ".agents/skills"]
        );
        assert_eq!(skills_dirs(false, false), [".claude/skills"]);
    }

    #[test]
    fn shell_kind_and_rc_line() {
        assert_eq!(shell_kind(Some("/bin/zsh")), "zsh");
        assert_eq!(shell_kind(Some("/opt/homebrew/bin/fish")), "fish");
        assert_eq!(shell_kind(Some("/bin/bash")), "bash");
        assert_eq!(shell_kind(Some("/bin/tcsh")), "bash");
        assert_eq!(shell_kind(Some("")), "bash");
        assert_eq!(shell_kind(None), "bash");
        assert_eq!(rc_line("zsh"), r#"eval "$(projectash shell-init zsh)""#);
        assert_eq!(rc_line("bash"), r#"eval "$(projectash shell-init bash)""#);
        assert_eq!(rc_line("fish"), "projectash shell-init fish | source");
    }

    #[test]
    fn rules_lines() {
        assert_eq!(
            claude_rules_line("/home/a/projectash"),
            "@/home/a/projectash/global/rules.md"
        );
        assert_eq!(
            codex_rules_line("/home/a/projectash"),
            "Read /home/a/projectash/global/rules.md before starting work."
        );
    }

    #[test]
    fn memory_files_filter() {
        let paths: Vec<PathBuf> = [
            "notes/b.md",
            "AGENTS.md",
            "CLAUDE.md",
            "README.md",
            "memory/a.md",
            "memory/deep/x.md",
            "memory/img.png",
            ".claude/settings.json",
            ".claude/commands/go.md",
            "skills/wrap/SKILL.md",
            "learnings/l.md",
            "workflows/w.md",
            "docs/d.md",
            "effectcraft/AGENTS.md",
            "effectcraft/notes/n.md",
            "notes/AGENTS.md",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let got = memory_files(&paths, &["effectcraft".to_string(), "notes/".to_string()]);
        let want: Vec<PathBuf> = [
            ".claude/commands/go.md",
            "AGENTS.md",
            "CLAUDE.md",
            "learnings/l.md",
            "memory/a.md",
            "memory/deep/x.md",
            "skills/wrap/SKILL.md",
            "workflows/w.md",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(got, want);
        assert_eq!(
            memory_files(&paths[..2], &[]),
            [PathBuf::from("AGENTS.md"), PathBuf::from("notes/b.md")]
        );
    }

    #[test]
    fn memory_files_skip_claude_credentials_and_settings() {
        let paths: Vec<PathBuf> = [
            ".claude/credentials/x.md",
            ".claude/settings.local.md",
            ".claude/Settings/deep/y.md",
            ".claude/agents/credentials-notes.md",
            ".claude/commands/go.md",
            "notes/settings.md",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(
            memory_files(&paths, &[]),
            [
                PathBuf::from(".claude/commands/go.md"),
                PathBuf::from("notes/settings.md")
            ]
        );
    }

    #[test]
    fn gh_login_cases() {
        assert_eq!(gh_login("octocat\n"), Some("octocat".to_string()));
        assert_eq!(
            gh_login("  octocat  \nextra\n"),
            Some("octocat".to_string())
        );
        assert_eq!(gh_login(""), None);
        assert_eq!(gh_login("\n"), None);
        assert_eq!(gh_login("   "), None);
    }
}
