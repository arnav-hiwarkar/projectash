//! Text for `run`, `fork` and `review` (SPEC §8.1, §8.4, §8.5): the per-repo header, the run
//! summary table and the default fork and review project names. Pure: data in, strings out.

use crate::out;

/// Exit code reported for a command that could not be spawned.
const SPAWN_FAILED: i32 = 127;

/// The line printed before a repo's output: `== repo ==`.
pub fn header(repo: &str) -> String {
    format!("== {repo} ==")
}

/// One repo's outcome of `run`. `err` is set when the command could not be spawned.
#[derive(Debug, Clone, PartialEq)]
pub struct RunResult {
    pub repo: String,
    pub code: i32,
    pub secs: f64,
    pub err: Option<String>,
}

impl RunResult {
    fn exit(&self) -> i32 {
        if self.err.is_some() {
            SPAWN_FAILED
        } else {
            self.code
        }
    }
}

/// The summary table: a `repo  exit  time` header, then one aligned row per repo. A spawn error
/// shows exit 127 and its message after the time.
pub fn render_summary(rs: &[RunResult]) -> Vec<String> {
    let mut rows = vec![vec!["repo".to_string(), "exit".into(), "time".into()]];
    for r in rs {
        let mut row = vec![r.repo.clone(), r.exit().to_string(), duration(r.secs)];
        if let Some(e) = &r.err {
            row.push(e.clone());
        }
        rows.push(row);
    }
    out::table(&rows)
}

/// True if any repo exited non-zero or failed to spawn.
pub fn any_failed(rs: &[RunResult]) -> bool {
    rs.iter().any(|r| r.exit() != 0)
}

/// `0.4s` under ten seconds, `12s` under a minute, `2m03s` from there on.
fn duration(secs: f64) -> String {
    let secs = secs.max(0.0);
    if secs < 9.95 {
        format!("{secs:.1}s")
    } else if secs < 59.5 {
        format!("{secs:.0}s")
    } else {
        let total = secs.round() as u64;
        format!("{}m{:02}s", total / 60, total % 60)
    }
}

/// The default name for a fork of `parent`: the first of `<parent>-2`, `<parent>-3`, … that
/// `taken` rejects.
pub fn fork_name(parent: &str, taken: impl Fn(&str) -> bool) -> String {
    (2u64..)
        .map(|n| format!("{parent}-{n}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| format!("{parent}-fork"))
}

/// The project name for reviewing PR `pr` of `repo`: `review-<repo>-<pr>`.
pub fn review_name(repo: &str, pr: u64) -> String {
    format!("review-{repo}-{pr}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(repo: &str, code: i32, secs: f64) -> RunResult {
        RunResult {
            repo: repo.into(),
            code,
            secs,
            err: None,
        }
    }

    #[test]
    fn header_format() {
        assert_eq!(header("api"), "== api ==");
    }

    #[test]
    fn summary_rows_and_times() {
        let rs = [
            ok("api", 0, 0.42),
            ok("web-frontend", 2, 12.3),
            ok("db", 0, 123.0),
        ];
        assert_eq!(
            render_summary(&rs),
            [
                "repo          exit  time",
                "api           0     0.4s",
                "web-frontend  2     12s",
                "db            0     2m03s",
            ]
        );
        assert!(any_failed(&rs));
        assert!(!any_failed(&rs[..1]));
        assert_eq!(duration(9.96), "10s");
        assert_eq!(duration(59.6), "1m00s");
    }

    #[test]
    fn summary_spawn_error() {
        let rs = [
            ok("api", 0, 1.0),
            RunResult {
                repo: "web".into(),
                code: 0,
                secs: 0.0,
                err: Some("No such file or directory (os error 2)".into()),
            },
        ];
        assert_eq!(
            render_summary(&rs),
            [
                "repo  exit  time",
                "api   0     1.0s",
                "web   127   0.0s  No such file or directory (os error 2)",
            ]
        );
        assert!(any_failed(&rs));
    }

    #[test]
    fn fork_name_skips_taken() {
        assert_eq!(fork_name("feat", |_| false), "feat-2");
        let taken = ["feat-2", "feat-3"];
        assert_eq!(fork_name("feat", |n| taken.contains(&n)), "feat-4");
    }

    #[test]
    fn review_name_format() {
        assert_eq!(review_name("api", 42), "review-api-42");
    }
}
