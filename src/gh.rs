//! The only place gh runs. The pure part parses gh's JSON and stdout into the PR model, so callers
//! never parse inline; the wiring (spawning gh, the on-disk cache) follows the marker at the end.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::model::{Checks, Pr, PrState};

/// Cached PRs keyed by [`cache_key`].
pub type PrCache = BTreeMap<String, Pr>;

/// The first PR in `gh pr list --json number,url,state,isDraft,statusCheckRollup,headRefOid`
/// output; `[]` is `None`.
pub fn parse_pr_list(json: &str) -> Result<Option<Pr>> {
    let list: Vec<Value> = serde_json::from_str(json)
        .context("could not parse `gh pr list --json` output; check that gh is up to date")?;
    let Some(item) = list.first() else {
        return Ok(None);
    };
    let number = item["number"]
        .as_u64()
        .context("`gh pr list` entry has no number; check that gh is up to date")?;
    let url = item["url"].as_str().unwrap_or_default().to_string();
    let draft = item["isDraft"].as_bool().unwrap_or(false);
    let state = match item["state"].as_str().unwrap_or_default() {
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        _ if draft => PrState::Draft,
        _ => PrState::Open,
    };
    let checks = match item["statusCheckRollup"].as_array() {
        Some(items) => rollup(items),
        None => Checks::None,
    };
    let head_oid = item["headRefOid"].as_str().unwrap_or_default().to_string();
    Ok(Some(Pr {
        number,
        url,
        state,
        checks,
        head_oid,
    }))
}

/// Rolls `statusCheckRollup` items into one status. Each item counts as its `conclusion` when
/// non-empty, else its `state`.
pub fn rollup(items: &[Value]) -> Checks {
    if items.is_empty() {
        return Checks::None;
    }
    let values: Vec<&str> = items
        .iter()
        .map(|item| match item["conclusion"].as_str() {
            Some(c) if !c.is_empty() => c,
            _ => item["state"].as_str().unwrap_or_default(),
        })
        .collect();
    const FAILING: [&str; 6] = [
        "FAILURE",
        "ERROR",
        "CANCELLED",
        "TIMED_OUT",
        "ACTION_REQUIRED",
        "STARTUP_FAILURE",
    ];
    const PASSING: [&str; 3] = ["SUCCESS", "NEUTRAL", "SKIPPED"];
    if values.iter().any(|v| FAILING.contains(v)) {
        Checks::Failing
    } else if values.iter().all(|v| PASSING.contains(v)) {
        Checks::Passing
    } else {
        // PENDING, QUEUED, IN_PROGRESS, EXPECTED, null, empty, or anything unknown.
        Checks::Pending
    }
}

/// `"<mirror>#<branch>"`.
pub fn cache_key(mirror: &Path, branch: &str) -> String {
    format!("{}#{branch}", mirror.display())
}

/// Bad or empty JSON gives an empty cache.
pub fn cache_from_json(json: &str) -> PrCache {
    serde_json::from_str(json).unwrap_or_default()
}

pub fn cache_to_json(cache: &PrCache) -> String {
    serde_json::to_string_pretty(cache).unwrap_or_else(|_| "{}".to_string())
}

/// The PR number from a PR URL's last path segment.
pub fn pr_number_from_url(url: &str) -> Option<u64> {
    url.trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()?
        .parse()
        .ok()
}

/// The last non-empty stdout line that is a URL, trimmed.
pub fn last_url_line(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .rfind(|l| {
            ["https://", "http://", "file://"]
                .iter()
                .any(|p| l.starts_with(p))
        })
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pr(json: &str) -> Pr {
        parse_pr_list(json).unwrap().unwrap()
    }

    #[test]
    fn parse_open_draft_merged_closed() {
        let open = pr(
            r#"[{"number":7,"url":"https://github.com/o/r/pull/7","state":"OPEN","isDraft":false,
            "statusCheckRollup":[{"conclusion":"SUCCESS","status":"COMPLETED"}],"headRefOid":"abc123"}]"#,
        );
        assert_eq!(
            open,
            Pr {
                number: 7,
                url: "https://github.com/o/r/pull/7".into(),
                state: PrState::Open,
                checks: Checks::Passing,
                head_oid: "abc123".into(),
            }
        );
        let draft = pr(
            r#"[{"number":8,"url":"u","state":"OPEN","isDraft":true,"statusCheckRollup":[],"headRefOid":"d"}]"#,
        );
        assert_eq!((draft.state, draft.checks), (PrState::Draft, Checks::None));
        let merged =
            pr(r#"[{"number":9,"url":"u","state":"MERGED","isDraft":false,"headRefOid":"m"}]"#);
        assert_eq!(merged.state, PrState::Merged);
        assert_eq!(merged.head_oid, "m");
        let closed = pr(
            r#"[{"number":10,"url":"u","state":"CLOSED","isDraft":true,"statusCheckRollup":null,"headRefOid":"c"}]"#,
        );
        assert_eq!(
            (closed.state, closed.checks),
            (PrState::Closed, Checks::None)
        );
        let first = pr(
            r#"[{"number":1,"url":"a","state":"OPEN","headRefOid":"x"},{"number":2,"url":"b","state":"OPEN","headRefOid":"y"}]"#,
        );
        assert_eq!(first.number, 1);
    }

    #[test]
    fn parse_empty_list() {
        assert_eq!(parse_pr_list("[]").unwrap(), None);
        assert_eq!(parse_pr_list(" [ ]\n").unwrap(), None);
    }

    #[test]
    fn parse_bad_json_errors() {
        assert!(parse_pr_list("").is_err());
        assert!(parse_pr_list("not json").is_err());
        assert!(parse_pr_list("{}").is_err());
        assert!(parse_pr_list(r#"[{"url":"u"}]"#).is_err());
    }

    #[test]
    fn rollup_table() {
        let c = |v: &str| json!({ "conclusion": v, "status": "COMPLETED" });
        let s = |v: Value| json!({ "state": v });
        for f in [
            "FAILURE",
            "ERROR",
            "CANCELLED",
            "TIMED_OUT",
            "ACTION_REQUIRED",
            "STARTUP_FAILURE",
        ] {
            assert_eq!(rollup(&[c(f)]), Checks::Failing, "{f}");
            assert_eq!(rollup(&[s(json!(f))]), Checks::Failing, "{f}");
        }
        for p in ["PENDING", "QUEUED", "IN_PROGRESS", "EXPECTED", ""] {
            assert_eq!(rollup(&[s(json!(p))]), Checks::Pending, "{p}");
        }
        for ok in ["SUCCESS", "NEUTRAL", "SKIPPED"] {
            assert_eq!(rollup(&[c(ok)]), Checks::Passing, "{ok}");
        }
        // Empty conclusion falls back to state; a check run in progress has neither.
        assert_eq!(
            rollup(&[json!({"conclusion":"","state":"SUCCESS"})]),
            Checks::Passing
        );
        assert_eq!(
            rollup(&[json!({"conclusion":"","status":"IN_PROGRESS"})]),
            Checks::Pending
        );
        assert_eq!(rollup(&[s(Value::Null)]), Checks::Pending);
        // Mixed: failing beats pending beats passing.
        assert_eq!(
            rollup(&[c("SUCCESS"), s(json!("PENDING")), c("FAILURE")]),
            Checks::Failing
        );
        assert_eq!(
            rollup(&[c("SUCCESS"), s(json!("PENDING"))]),
            Checks::Pending
        );
        assert_eq!(
            rollup(&[c("SUCCESS"), c("SKIPPED"), s(json!("NEUTRAL"))]),
            Checks::Passing
        );
        assert_eq!(rollup(&[]), Checks::None);
    }

    #[test]
    fn cache_round_trip() {
        let key = cache_key(Path::new("/s/repos/app.git"), "feat/x");
        assert_eq!(key, "/s/repos/app.git#feat/x");
        let mut cache = PrCache::new();
        cache.insert(
            key.clone(),
            Pr {
                number: 3,
                url: "https://h/o/r/pull/3".into(),
                state: PrState::Draft,
                checks: Checks::Pending,
                head_oid: "deadbeef".into(),
            },
        );
        assert_eq!(cache_from_json(&cache_to_json(&cache)), cache);
        assert!(cache_from_json("").is_empty());
        assert!(cache_from_json("{nope").is_empty());
        assert!(cache_from_json("[]").is_empty());
        assert_eq!(cache_to_json(&PrCache::new()), "{}");
    }

    #[test]
    fn pr_number_from_url_cases() {
        assert_eq!(
            pr_number_from_url("https://github.com/o/r/pull/42"),
            Some(42)
        );
        assert_eq!(
            pr_number_from_url("https://github.com/o/r/pull/42/\n"),
            Some(42)
        );
        assert_eq!(pr_number_from_url("file:///tmp/r/pull/5"), Some(5));
        assert_eq!(pr_number_from_url("https://github.com/o/r/pull/x"), None);
        assert_eq!(pr_number_from_url("https://github.com/o/r"), None);
        assert_eq!(pr_number_from_url(""), None);
    }

    #[test]
    fn last_url_line_cases() {
        let out = "Creating pull request for b into main\n\nhttps://github.com/o/r/pull/1\n  https://github.com/o/r/pull/2  \n\n";
        assert_eq!(
            last_url_line(out).as_deref(),
            Some("https://github.com/o/r/pull/2")
        );
        assert_eq!(
            last_url_line("http://h/x\nwarning: done\n").as_deref(),
            Some("http://h/x")
        );
        assert_eq!(
            last_url_line("file:///tmp/repo.git\n").as_deref(),
            Some("file:///tmp/repo.git")
        );
        assert_eq!(last_url_line("no url here\n"), None);
        assert_eq!(last_url_line(""), None);
        assert_eq!(last_url_line("ftp://x\n"), None);
    }
}

// --- wiring (packet: state)
