//! Hook trust and environment (SPEC §4.3, §14): pure decisions, no I/O.

use std::path::Path;

use serde::Serialize;

use super::Event;
use crate::config::Name;

/// Whether a hook script may run: its sha256 must match the one stored in user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trust {
    Trusted,
    Untrusted,
    Changed,
    Missing,
}

/// Trust for a hook file, given whether it exists, its current sha256 and the stored one.
pub fn decide(exists: bool, current_sha: Option<&str>, stored_sha: Option<&str>) -> Trust {
    if !exists {
        return Trust::Missing;
    }
    match stored_sha {
        None => Trust::Untrusted,
        Some(stored) if Some(stored) == current_sha => Trust::Trusted,
        Some(_) => Trust::Changed,
    }
}

/// The `PROJECTASH_*` variables a hook runs with, in a fixed order.
pub fn hook_env(
    instance: &Name,
    space: &Name,
    project: &Name,
    ws: &Path,
    repos: &[Name],
    event: Event,
) -> Vec<(String, String)> {
    let repos = repos.iter().map(|r| &**r).collect::<Vec<&str>>().join(" ");
    [
        ("PROJECTASH_INSTANCE", instance.to_string()),
        ("PROJECTASH_SPACE", space.to_string()),
        ("PROJECTASH_PROJECT", project.to_string()),
        ("PROJECTASH_WORKSPACE", ws.display().to_string()),
        ("PROJECTASH_REPOS", repos),
        ("PROJECTASH_EVENT", event.key().to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

/// The first `lines` lines of a hook script, with `… (N more lines)` when cut.
pub fn preview(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    if all.len() <= lines {
        return all.join("\n");
    }
    let mut out = all[..lines].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&format!("… ({} more lines)", all.len() - lines));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    #[test]
    fn decide_table() {
        assert_eq!(decide(false, None, Some("a")), Trust::Missing);
        assert_eq!(decide(false, None, None), Trust::Missing);
        assert_eq!(decide(true, Some("a"), None), Trust::Untrusted);
        assert_eq!(decide(true, Some("a"), Some("b")), Trust::Changed);
        assert_eq!(decide(true, None, Some("b")), Trust::Changed);
        assert_eq!(decide(true, Some("a"), Some("a")), Trust::Trusted);
        assert_eq!(
            serde_json::to_string(&Trust::Untrusted).unwrap(),
            "\"untrusted\""
        );
    }

    #[test]
    fn hook_env_order_and_values() {
        let env = hook_env(
            &n("main"),
            &n("acme"),
            &n("fix-login"),
            Path::new("/w/acme/fix-login"),
            &[n("api"), n("web")],
            Event::AfterWorkspace,
        );
        let want = [
            ("PROJECTASH_INSTANCE", "main"),
            ("PROJECTASH_SPACE", "acme"),
            ("PROJECTASH_PROJECT", "fix-login"),
            ("PROJECTASH_WORKSPACE", "/w/acme/fix-login"),
            ("PROJECTASH_REPOS", "api web"),
            ("PROJECTASH_EVENT", "after_workspace"),
        ];
        let got: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn preview_cuts_and_counts() {
        let text = "a\nb\nc\nd\n";
        assert_eq!(preview(text, 10), "a\nb\nc\nd");
        assert_eq!(preview(text, 4), "a\nb\nc\nd");
        assert_eq!(preview(text, 2), "a\nb\n… (2 more lines)");
        assert_eq!(preview(text, 0), "… (4 more lines)");
        assert_eq!(preview("", 3), "");
    }
}
