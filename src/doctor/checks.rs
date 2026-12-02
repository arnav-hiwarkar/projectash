//! Doctor check rows, their renderer and pure helpers (SPEC §15.1, M7 §2). Probes live in doctor.rs.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::out::{self, Out, Tone};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

/// One doctor row. `fix` is a command to print; `fixable` means `doctor --fix` can repair it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub status: Status,
    pub name: String,
    pub detail: String,
    pub fix: Option<String>,
    #[serde(skip)]
    pub fixable: bool,
}

impl Check {
    fn new(status: Status, name: &str, detail: impl Into<String>) -> Check {
        Check {
            status,
            name: name.to_string(),
            detail: detail.into(),
            fix: None,
            fixable: false,
        }
    }

    pub fn ok(name: &str, detail: impl Into<String>) -> Check {
        Check::new(Status::Ok, name, detail)
    }

    pub fn warn(name: &str, detail: impl Into<String>) -> Check {
        Check::new(Status::Warn, name, detail)
    }

    pub fn fail(name: &str, detail: impl Into<String>) -> Check {
        Check::new(Status::Fail, name, detail)
    }

    pub fn fix(mut self, cmd: impl Into<String>) -> Check {
        self.fix = Some(cmd.into());
        self
    }

    pub fn fixable(mut self) -> Check {
        self.fixable = true;
        self
    }
}

/// Run `f` on a probe's value; a probe error becomes a Fail row carrying the error chain.
pub fn from_result<T>(name: &str, r: Result<T>, f: impl FnOnce(T) -> Check) -> Check {
    match r {
        Ok(v) => f(v),
        Err(e) => Check::fail(name, format!("{e:#}")),
    }
}

/// `git version 2.39.3 (Apple Git-146)` → (2, 39, 3); a missing patch is 0.
pub fn parse_git_version(s: &str) -> Option<(u32, u32, u32)> {
    let v = s.trim().strip_prefix("git version ")?;
    let v = v.split_whitespace().next()?;
    let mut parts = v.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts
        .next()
        .map(|p| {
            let digits: String = p.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().unwrap_or(0)
        })
        .unwrap_or(0);
    Some((major, minor, patch))
}

/// git ≥ 2.38 is required.
pub fn git_ok(v: (u32, u32, u32)) -> bool {
    v >= (2, 38, 0)
}

/// `ok|warn|FAIL  name  detail`, aligned.
pub fn render(checks: &[Check], o: &Out) -> Vec<String> {
    let rows: Vec<Vec<String>> = checks
        .iter()
        .map(|c| {
            let (label, tone) = match c.status {
                Status::Ok => ("ok", Tone::Ok),
                Status::Warn => ("warn", Tone::Warn),
                Status::Fail => ("FAIL", Tone::Bad),
            };
            vec![o.paint(tone, label), c.name.clone(), c.detail.clone()]
        })
        .collect();
    out::table(&rows)
}

/// The first row's fix, else `projectash doctor --fix` when any row is fixable.
pub fn next(checks: &[Check]) -> Option<String> {
    checks.iter().find_map(|c| c.fix.clone()).or_else(|| {
        checks
            .iter()
            .any(|c| c.fixable)
            .then(|| "projectash doctor --fix".to_string())
    })
}

/// Any Fail row means exit 1.
pub fn failed(checks: &[Check]) -> bool {
    checks.iter().any(|c| c.status == Status::Fail)
}

/// The background-sync line printed for the user's crontab (SPEC §15.3).
pub fn crontab_line(exe: &Path, state_dir: &Path) -> String {
    format!(
        "*/30 * * * * {} sync --all --quiet >> {} 2>&1",
        exe.display(),
        state_dir.join("sync.log").display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;
    use std::path::PathBuf;

    #[test]
    fn git_version_table() {
        let cases = [
            ("git version 2.39.3 (Apple Git-146)", Some((2, 39, 3))),
            ("git version 2.43.0\n", Some((2, 43, 0))),
            ("git version 2.38", Some((2, 38, 0))),
            ("git version 2.45.1.windows.1", Some((2, 45, 1))),
            ("git version 2.40.0-rc1", Some((2, 40, 0))),
            ("version 2.40.0", None),
            ("git version x.y", None),
            ("", None),
        ];
        for (s, want) in cases {
            assert_eq!(parse_git_version(s), want, "{s:?}");
        }
    }

    #[test]
    fn git_ok_boundary() {
        assert!(!git_ok((2, 37, 9)));
        assert!(git_ok((2, 38, 0)));
        assert!(git_ok((2, 39, 3)));
        assert!(git_ok((3, 0, 0)));
        assert!(!git_ok((1, 99, 0)));
    }

    fn sample() -> Vec<Check> {
        vec![
            Check::ok("git", "2.43.0"),
            Check::warn("mirror config", "libs: fetch refspec missing").fixable(),
            Check::fail("mirrors", "app: missing").fix("projectash sync"),
        ]
    }

    #[test]
    fn render_rows() {
        let lines = render(&sample(), &Out::default());
        assert_eq!(
            lines,
            vec![
                "ok    git            2.43.0",
                "warn  mirror config  libs: fetch refspec missing",
                "FAIL  mirrors        app: missing",
            ]
        );
    }

    #[test]
    fn next_prefers_first_fix() {
        let mut c = sample();
        c.push(Check::warn("brain", "2 unpushed commits").fix("projectash save"));
        assert_eq!(next(&c).as_deref(), Some("projectash sync"));
    }

    #[test]
    fn next_fixable_fallback() {
        let c = vec![
            Check::ok("git", "2.43.0"),
            Check::warn("worktrees", "1 stale").fixable(),
        ];
        assert_eq!(next(&c).as_deref(), Some("projectash doctor --fix"));
        assert_eq!(next(&[Check::ok("git", "2.43.0")]), None);
    }

    #[test]
    fn from_result_err_is_fail() {
        let e: Result<u32> = Err(anyhow!("inner").context("cannot run git --version"));
        let c = from_result("git", e, |_| Check::ok("git", "x"));
        assert_eq!(c.status, Status::Fail);
        assert_eq!(c.detail, "cannot run git --version: inner");
        assert!(failed(&[c]));
        let c = from_result("git", Ok(7), |n| Check::ok("git", n.to_string()));
        assert_eq!(c, Check::ok("git", "7"));
        assert!(!failed(&[c]));
    }

    #[test]
    fn json_shape() {
        insta::assert_snapshot!(serde_json::to_string_pretty(&sample()).unwrap());
    }

    #[test]
    fn crontab_line_format() {
        let line = crontab_line(
            &PathBuf::from("/usr/local/bin/projectash"),
            &PathBuf::from("/home/u/.local/state/projectash"),
        );
        assert_eq!(
            line,
            "*/30 * * * * /usr/local/bin/projectash sync --all --quiet >> /home/u/.local/state/projectash/sync.log 2>&1"
        );
    }
}
