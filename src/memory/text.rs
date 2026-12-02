//! Pure checks `learn` and `note` run before writing to the brain (SPEC §10.4, M3 §1–2).

use anyhow::{Result, bail};

const MAX_LEARNING: usize = 300;
const PREFIXES: [&str; 7] = [
    "ghp_",
    "gho_",
    "github_pat_",
    "sk-",
    "xoxb-",
    "xoxp-",
    "AKIA",
];
const KEYWORDS: [&str; 4] = ["key", "token", "secret", "password"];
const NEAR: usize = 3;
const LONG: usize = 32;

/// A learning is one line of at most 300 characters.
pub fn check_learning(text: &str) -> Result<()> {
    if text.contains('\n') || text.chars().count() > MAX_LEARNING {
        bail!("too long; put details in notes: projectash note …");
    }
    Ok(())
}

/// True when the text looks like it carries a credential. No regex, on purpose.
pub fn looks_secret(text: &str) -> bool {
    if text.contains("-----BEGIN") {
        return true;
    }
    let words: Vec<&str> = text
        .split(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '=' | ':'
                        | ','
                        | ';'
                        | '"'
                        | '\''
                        | '`'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '<'
                        | '>'
                )
        })
        .filter(|w| !w.is_empty())
        .collect();
    if words
        .iter()
        .any(|w| PREFIXES.iter().any(|p| w.starts_with(p)))
    {
        return true;
    }
    let keyword_at: Vec<usize> = words
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            let w = w.to_lowercase();
            KEYWORDS.iter().any(|k| w.contains(k))
        })
        .map(|(i, _)| i)
        .collect();
    words.iter().enumerate().any(|(i, w)| {
        is_token_like(w) && keyword_at.iter().any(|&k| k != i && k.abs_diff(i) <= NEAR)
    })
}

/// At least 32 chars of `[A-Za-z0-9+/_=-]` with both letters and digits.
fn is_token_like(w: &str) -> bool {
    w.len() >= LONG
        && w.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '_' | '=' | '-'))
        && w.chars().any(|c| c.is_ascii_alphabetic())
        && w.chars().any(|c| c.is_ascii_digit())
}

pub fn check_secret(text: &str) -> Result<()> {
    if looks_secret(text) {
        bail!("that looks like a credential; rephrase without it");
    }
    Ok(())
}

/// Lowercase, whitespace runs collapsed to one space, trimmed.
pub fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Some line of `doc`, normalized, contains the normalized `text`.
pub fn known_in(doc: &str, text: &str) -> bool {
    let needle = normalize(text);
    doc.lines().any(|l| normalize(l).contains(&needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED40: &str = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8s9T0";

    #[test]
    fn check_learning_cases() {
        assert!(check_learning(&"a".repeat(300)).is_ok());
        assert!(check_learning(&"é".repeat(300)).is_ok());
        let e = check_learning(&"a".repeat(301)).unwrap_err().to_string();
        assert_eq!(e, "too long; put details in notes: projectash note …");
        assert!(check_learning("one\ntwo").is_err());
    }

    #[test]
    fn looks_secret_true_table() {
        let cases = [
            "token ghp_abc".to_string(),
            "gho_xyz".to_string(),
            "use github_pat_11AB here".to_string(),
            "export KEY=sk-proj123".to_string(),
            "slack xoxb-1-2".to_string(),
            "\"xoxp-9\"".to_string(),
            "id AKIAIOSFODNN7EXAMPLE".to_string(),
            "-----BEGIN OPENSSH PRIVATE KEY-----".to_string(),
            format!("api_key={MIXED40}"),
            format!("token is {MIXED40}"),
            format!("{MIXED40} is the PASSWORD"),
        ];
        for c in &cases {
            assert!(looks_secret(c), "should flag: {c}");
        }
        let e = check_secret(&cases[0]).unwrap_err().to_string();
        assert_eq!(e, "that looks like a credential; rephrase without it");
    }

    #[test]
    fn prefix_inside_markdown_punctuation() {
        let tok = format!("ghp_{}", "A1b2".repeat(9));
        for c in [
            format!("use `{tok}` here"),
            format!("set it to \"{tok}\""),
            format!("set it to '{tok}'"),
            format!("see ({tok})"),
            format!("[{tok}]"),
            format!("```{tok}```"),
            format!("token `{MIXED40}`"),
        ] {
            assert!(looks_secret(&c), "should flag: {c}");
            assert!(check_secret(&c).is_err());
        }
        assert!(!looks_secret("rename `xghp_thing` before merging"));
    }

    #[test]
    fn looks_secret_false_table() {
        let cases = [
            "fixed in 3f786850e387550fdab836ed7e6dc881de23001b after review".to_string(),
            "update the task-list before merging".to_string(),
            "run cargo test before pushing; the linker is slow on macOS".to_string(),
            format!("key {}", "abcdefghij".repeat(4)),
            format!("token one two three four {MIXED40}"),
        ];
        for c in &cases {
            assert!(!looks_secret(c), "should not flag: {c}");
        }
        assert!(check_secret(&cases[0]).is_ok());
    }

    #[test]
    fn normalize_cases() {
        assert_eq!(normalize("  Hello\t  World \n"), "hello world");
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("A"), "a");
    }

    #[test]
    fn known_in_ignores_case_and_spacing() {
        let doc = "# Notes\n## Learnings\n- [2026-01-01] Run   CARGO test\tfirst\n";
        assert!(known_in(doc, "run cargo  test first"));
        assert!(!known_in(doc, "run cargo test last"));
        assert!(!known_in(doc, "test first learnings"));
    }
}
