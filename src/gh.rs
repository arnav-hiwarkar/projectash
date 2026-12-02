//! The only place gh runs. The pure part parses gh's JSON and stdout into the PR model, so callers
//! never parse inline; the wiring (spawning gh, the on-disk cache) follows the marker at the end.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use serde_json::Value;

use crate::model::{Checks, Pr, PrState};
use crate::out::{Out, Sym};

/// Cached PRs keyed by [`cache_key`].
pub type PrCache = BTreeMap<String, Pr>;

/// A registered repo as gh names it: every gh call that touches PRs passes `--repo <arg>`, so gh
/// never guesses the repo from a checkout's remotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhRepo {
    /// `owner/name` on github.com, `host/owner/name` on any other host.
    pub arg: String,
    pub owner: String,
}

impl GhRepo {
    /// From a repo URL as space.toml stores it (`git@host:o/r.git`, `https://host/o/r`, `ssh://…`).
    pub fn from_url(url: &str) -> GhRepo {
        let slug = crate::context::repo_slug(url);
        let owner = slug.split_once('/').map_or("", |(o, _)| o).to_string();
        let host = host(url);
        let arg = if host.is_empty() || is_github(&host) {
            slug
        } else {
            format!("{host}/{slug}")
        };
        GhRepo { arg, owner }
    }

    /// [`GhRepo::from_url`] for a github.com URL (https, ssh or scp form); anything else (file://,
    /// GitLab, a self-hosted server) is `None`, so PR lookups never ask gh about it.
    pub fn github(url: &str) -> Option<GhRepo> {
        is_github(&host(url)).then(|| GhRepo::from_url(url))
    }

    /// What a PR's head and base must be to count as `branch` of this repo into `base`.
    pub fn head<'a>(&'a self, branch: &'a str, base: &'a str) -> Head<'a> {
        Head {
            owner: &self.owner,
            branch,
            base,
        }
    }
}

/// The lowercased host of a repo URL; empty for a path or file:// URL.
fn host(url: &str) -> String {
    let u = url.trim();
    let host = match u.split_once("://") {
        Some((_, rest)) => rest.split('/').next().unwrap_or_default(),
        None => u
            .split_once(':')
            .filter(|(h, _)| !h.contains('/'))
            .map_or("", |(h, _)| h),
    };
    let host = host.rsplit('@').next().unwrap_or_default();
    host.split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn is_github(host: &str) -> bool {
    matches!(host, "github.com" | "www.github.com" | "ssh.github.com")
}

/// The one line a failed PR lookup prints: a short reason, never the gh command. `arrow` is `→`
/// or its ASCII fallback.
pub fn warning(e: &anyhow::Error, arrow: &str) -> String {
    match e.downcast_ref::<GhFailed>() {
        Some(f) if f.unauthenticated() => {
            format!("gh isn't logged in; PR info skipped {arrow} gh auth login")
        }
        Some(f) => format!("gh failed ({}); PR info may be stale", f.reason()),
        None => {
            let msg = format!("{e:#}");
            let line = msg.lines().next().unwrap_or_default().trim().to_string();
            format!("gh failed ({line}); PR info may be stale")
        }
    }
}

/// gh exited non-zero. Shown in full it names the command, for `pr` and `repo create`, which stop on
/// it; views reduce it to one line with [`warning`].
#[derive(Debug)]
pub struct GhFailed {
    shown: String,
    dir: PathBuf,
    code: Option<i32>,
    stderr: String,
}

impl GhFailed {
    /// gh exits 4 when it needs a login, and its message says `gh auth login`.
    pub fn unauthenticated(&self) -> bool {
        self.code == Some(4) || self.stderr.contains("gh auth login")
    }

    /// gh's first non-empty stderr line, or its exit status when it printed nothing.
    fn reason(&self) -> String {
        match self.stderr.lines().map(str::trim).find(|l| !l.is_empty()) {
            Some(l) => l.to_string(),
            None => match self.code {
                Some(c) => format!("exit {c}"),
                None => "killed by a signal".to_string(),
            },
        }
    }
}

impl std::fmt::Display for GhFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "gh {} failed in {}: {} → gh auth status",
            self.shown,
            self.dir.display(),
            self.stderr.trim()
        )
    }
}

impl std::error::Error for GhFailed {}

/// A PR is ours when its base is `base` and its head is `branch` of the same repo, not a fork's
/// branch of the same name.
#[derive(Debug, Clone, Copy)]
pub struct Head<'a> {
    pub owner: &'a str,
    pub branch: &'a str,
    pub base: &'a str,
}

impl Head<'_> {
    /// `strict`: the head branch and the same-repo flag must be present, not just not contradicted.
    fn matches(&self, item: &Value, strict: bool) -> bool {
        let same_repo = match item["isCrossRepository"].as_bool() {
            Some(cross) => !cross,
            None => !strict,
        };
        let branch = match item["headRefName"].as_str() {
            Some(b) => b == self.branch,
            None => !strict,
        };
        let owner = match item["headRepositoryOwner"]["login"].as_str() {
            Some(o) => self.owner.is_empty() || o.eq_ignore_ascii_case(self.owner),
            None => true,
        };
        item["baseRefName"].as_str() == Some(self.base) && same_repo && branch && owner
    }
}

/// The first PR in `gh pr list --json <PR_FIELDS>` output that is `head` (see [`Head`]); none is `None`.
pub fn parse_pr_list(json: &str, head: &Head) -> Result<Option<Pr>> {
    let list: Vec<Value> = serde_json::from_str(json)
        .context("could not parse `gh pr list --json` output; check that gh is up to date")?;
    let Some(item) = list.iter().find(|i| head.matches(i, false)) else {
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

/// `"<mirror>#<branch>:<base>"` (`:` can't occur in a branch name). The base is part of the key, so
/// a PR looked up for one base is never read back for another.
pub fn cache_key(mirror: &Path, branch: &str, base: &str) -> String {
    format!("{}#{branch}:{base}", mirror.display())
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
        parse_pr_list(
            &json.replace(r#""state""#, r#""baseRefName":"main","state""#),
            &h("main"),
        )
        .unwrap()
        .unwrap()
    }

    fn h(base: &str) -> Head<'_> {
        Head {
            owner: "o",
            branch: "b",
            base,
        }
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
        assert_eq!(parse_pr_list("[]", &h("main")).unwrap(), None);
        assert_eq!(parse_pr_list(" [ ]\n", &h("main")).unwrap(), None);
    }

    #[test]
    fn parse_skips_other_bases_and_forks() {
        let json = r#"[
            {"number":1,"url":"a","state":"MERGED","baseRefName":"release","headRefOid":"x"},
            {"number":2,"url":"b","state":"MERGED","baseRefName":"main","isCrossRepository":true,"headRefOid":"x"},
            {"number":3,"url":"c","state":"OPEN","baseRefName":"main","isCrossRepository":false,"headRefOid":"x"}
        ]"#;
        let num = |base: &str| parse_pr_list(json, &h(base)).unwrap().map(|p| p.number);
        assert_eq!(num("main"), Some(3));
        assert_eq!(num("release"), Some(1));
        assert_eq!(num("dev"), None);
        // No baseRefName: no evidence of the base, so no PR.
        let bare = r#"[{"number":4,"url":"d","state":"MERGED"}]"#;
        assert_eq!(parse_pr_list(bare, &h("main")).unwrap(), None);
    }

    #[test]
    fn parse_skips_other_heads_and_owners() {
        let json = r#"[
            {"number":1,"url":"a","state":"OPEN","baseRefName":"main","headRefName":"b-other","headRefOid":"x"},
            {"number":2,"url":"b","state":"OPEN","baseRefName":"main","headRefName":"b","headRepositoryOwner":{"login":"mallory"},"headRefOid":"x"},
            {"number":3,"url":"c","state":"OPEN","baseRefName":"main","headRefName":"b","headRepositoryOwner":{"login":"O"},"isCrossRepository":false,"headRefOid":"x"}
        ]"#;
        assert_eq!(
            parse_pr_list(json, &h("main")).unwrap().map(|p| p.number),
            Some(3)
        );
    }

    #[test]
    fn gh_repo_from_url() {
        let r = |u: &str| GhRepo::from_url(u);
        for u in [
            "git@github.com:acme/app.git",
            "https://github.com/acme/app",
            "https://github.com/acme/app.git/",
            "ssh://git@github.com/acme/app.git",
        ] {
            assert_eq!(
                r(u),
                GhRepo {
                    arg: "acme/app".into(),
                    owner: "acme".into()
                },
                "{u}"
            );
        }
        assert_eq!(r("git@ghe.corp:acme/app.git").arg, "ghe.corp/acme/app");
        assert_eq!(
            r("https://u@GHE.corp:8443/acme/app").arg,
            "ghe.corp/acme/app"
        );
        assert_eq!(r("file:///tmp/remotes/app.git").arg, "remotes/app");
    }

    #[test]
    fn only_github_urls_are_looked_up() {
        for u in [
            "git@github.com:acme/app.git",
            "github.com:acme/app",
            "https://GitHub.com/acme/app",
            "ssh://git@ssh.github.com:443/acme/app.git",
        ] {
            assert_eq!(
                GhRepo::github(u).map(|g| g.arg).as_deref(),
                Some("acme/app"),
                "{u}"
            );
        }
        for u in [
            "file:///tmp/remotes/app.git",
            "/tmp/remotes/app.git",
            "https://gitlab.com/acme/app",
            "git@ghe.corp:acme/app.git",
            "https://github.com.evil.example/acme/app",
        ] {
            assert_eq!(GhRepo::github(u), None, "{u}");
        }
    }

    fn failed(code: i32, stderr: &str) -> anyhow::Error {
        GhFailed {
            shown: "pr list --repo acme/app".into(),
            dir: PathBuf::from("/w"),
            code: Some(code),
            stderr: stderr.into(),
        }
        .into()
    }

    #[test]
    fn warning_is_one_short_line() {
        let auth = "To get started with GitHub CLI, please run:  gh auth login\nAlternatively, populate the GH_TOKEN environment variable with a GitHub API authentication token.\n";
        assert_eq!(
            warning(&failed(4, auth), "→"),
            "gh isn't logged in; PR info skipped → gh auth login"
        );
        assert_eq!(
            warning(&failed(4, ""), "->"),
            "gh isn't logged in; PR info skipped -> gh auth login"
        );
        assert_eq!(
            warning(&failed(1, "\nHTTP 502: Bad Gateway\nretry later\n"), "→"),
            "gh failed (HTTP 502: Bad Gateway); PR info may be stale"
        );
        assert_eq!(
            warning(&failed(1, ""), "→"),
            "gh failed (exit 1); PR info may be stale"
        );
        let parse = parse_pr_list("nope", &h("main")).unwrap_err();
        let w = warning(&parse, "→");
        assert!(
            w.starts_with("gh failed (could not parse") && !w.contains('\n'),
            "{w}"
        );
        // In full, for pr and repo create, it still names the command.
        assert!(
            failed(1, "boom")
                .to_string()
                .contains("gh pr list --repo acme/app failed in /w: boom")
        );
    }

    #[test]
    fn parse_bad_json_errors() {
        assert!(parse_pr_list("", &h("main")).is_err());
        assert!(parse_pr_list("not json", &h("main")).is_err());
        assert!(parse_pr_list("{}", &h("main")).is_err());
        assert!(parse_pr_list(r#"[{"url":"u","baseRefName":"main"}]"#, &h("main")).is_err());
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
        let key = cache_key(Path::new("/s/repos/app.git"), "feat/x", "main");
        assert_eq!(key, "/s/repos/app.git#feat/x:main");
        assert_ne!(
            key,
            cache_key(Path::new("/s/repos/app.git"), "feat/x", "dev")
        );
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

// --- wiring

/// Whether a `gh` executable is on PATH. Checked once per process, without spawning gh (a spawn
/// costs more than the views can spare, and `ls` must stay gh-free).
pub fn available() -> bool {
    static GH: OnceLock<bool> = OnceLock::new();
    *GH.get_or_init(|| {
        std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|d| {
                std::fs::metadata(d.join("gh"))
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
        })
    })
}

/// Run gh in `dir`; its stdout. `Ok(None)` when gh is not installed; `Err` when it exits non-zero.
pub fn run<I, S>(dir: &Path, args: I) -> Result<Option<String>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    if !available() {
        return Ok(None);
    }
    let args: Vec<OsString> = args.into_iter().map(|a| a.as_ref().to_owned()).collect();
    let shown = args
        .iter()
        .map(|a| a.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    let out = Command::new("gh")
        .args(&args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("cannot run gh {shown}; check that gh is installed"))?;
    if !out.status.success() {
        return Err(GhFailed {
            shown,
            dir: dir.to_path_buf(),
            code: out.status.code(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
        .into());
    }
    Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()))
}

/// The fields `lookup_pr` asks gh for.
pub const PR_FIELDS: &str = "number,url,state,isDraft,statusCheckRollup,headRefOid,baseRefName,headRefName,isCrossRepository,headRepositoryOwner";

/// How many PRs a lookup asks gh for. gh's `--head` also matches forks' branches of the same name,
/// so this is generous and the head is checked after the list comes back.
const LIST_LIMIT: &str = "100";

/// The newest PR from `branch` of `repo` into `base`; gh is pinned to `repo`, not `dir`'s origin.
/// `Ok(None)`: no PR, or no gh. `Err`: gh failed or printed something unparseable.
pub fn lookup_pr(dir: &Path, repo: &GhRepo, branch: &str, base: &str) -> Result<Option<Pr>> {
    let args = [
        "pr", "list", "--head", branch, "--base", base, "--state", "all", "--limit", LIST_LIMIT,
        "--json", PR_FIELDS, "--repo", &repo.arg,
    ];
    match run(dir, args)? {
        Some(json) => parse_pr_list(&json, &repo.head(branch, base)),
        None => Ok(None),
    }
}

/// [`lookup_pr`], except a gh failure warns once per process and gives `Ok(None)`.
pub fn pr_for_branch(
    out: &Out,
    dir: &Path,
    repo: &GhRepo,
    branch: &str,
    base: &str,
) -> Result<Option<Pr>> {
    lookup_pr(dir, repo, branch, base).or_else(|e| {
        warn_once(out, &e);
        Ok(None)
    })
}

/// [`warning`] on stderr, the first time only, so a gh outage or a missing login doesn't flood a view.
pub fn warn_once(out: &Out, e: &anyhow::Error) {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        out.warn(&warning(e, out.sym(Sym::Next)));
    }
}

fn cache_path() -> Result<PathBuf> {
    Ok(crate::paths::state_dir()?.join("prs.json"))
}

fn load_at(path: &Path) -> PrCache {
    std::fs::read_to_string(path)
        .map(|s| cache_from_json(&s))
        .unwrap_or_default()
}

/// Read, merge and atomically write under `prs.lock`, so concurrent refreshes keep each other's entries.
fn store_at(path: &Path, entries: &[(String, Option<Pr>)]) -> Result<()> {
    let _lock = crate::lock::pr_cache(path)?;
    let mut cache = load_at(path);
    for (key, pr) in entries {
        match pr {
            Some(pr) => cache.insert(key.clone(), pr.clone()),
            None => cache.remove(key),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    craft_atomic::atomic_write(path, cache_to_json(&cache).as_bytes())
        .with_context(|| format!("cannot write {}; check its permissions", path.display()))
}

/// The whole PR cache (`<state>/prs.json`); missing or unreadable → empty.
pub fn load_cache() -> PrCache {
    cache_path().map(|p| load_at(&p)).unwrap_or_default()
}

/// Merge fresh lookups into the cache: `Some` replaces the entry, `None` (gh says no PR) removes it.
pub fn store(entries: &[(String, Option<Pr>)]) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    store_at(&cache_path()?, entries)
}

#[cfg(test)]
mod wiring_tests {
    use super::*;

    #[test]
    fn checks_from_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("state/prs.json");
        let key = cache_key(Path::new("/s/repos/app.git"), "fix-x", "main");
        let other = cache_key(Path::new("/s/repos/lib.git"), "fix-x", "main");
        let pr = Pr {
            number: 88,
            url: "https://github.com/o/app/pull/88".into(),
            state: PrState::Open,
            checks: Checks::Failing,
            head_oid: "abc".into(),
        };
        store_at(
            &path,
            &[
                (key.clone(), Some(pr.clone())),
                (other.clone(), Some(pr.clone())),
            ],
        )
        .unwrap();
        assert_eq!(
            load_at(&path).get(&key).map(|p| p.checks),
            Some(Checks::Failing)
        );
        // A fresh "no PR" removes only that entry.
        store_at(&path, &[(other.clone(), None)]).unwrap();
        let cache = load_at(&path);
        assert_eq!(cache.get(&key), Some(&pr));
        assert!(!cache.contains_key(&other));
        assert!(load_at(&tmp.path().join("missing.json")).is_empty());
    }
}

// --- pr

/// An open PR as `projectash pr` sees it: enough to rewrite its body and mark it ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPr {
    pub number: u64,
    pub url: String,
    pub body: String,
    pub draft: bool,
}

/// The fields `pr_open_for` asks gh for.
const OPEN_FIELDS: &str =
    "number,url,body,isDraft,baseRefName,headRefName,isCrossRepository,headRepositoryOwner";

/// The first PR in `gh pr list --json <OPEN_FIELDS>` output that is verifiably `head`: its base and
/// head branch match and it says it is not from a fork. `[]`, or nothing verified, is `None`.
pub fn parse_open_pr(json: &str, head: &Head) -> Result<Option<OpenPr>> {
    let list: Vec<Value> = serde_json::from_str(json)
        .context("could not parse `gh pr list --json` output; check that gh is up to date")?;
    let Some(item) = list.iter().find(|i| head.matches(i, true)) else {
        return Ok(None);
    };
    Ok(Some(OpenPr {
        number: item["number"]
            .as_u64()
            .context("`gh pr list` entry has no number; check that gh is up to date")?,
        url: item["url"].as_str().unwrap_or_default().to_string(),
        body: item["body"].as_str().unwrap_or_default().to_string(),
        draft: item["isDraft"].as_bool().unwrap_or(false),
    }))
}

/// Like [`run`], but a missing gh is an error.
fn need(dir: &Path, args: &[&str]) -> Result<String> {
    run(dir, args)?
        .context("gh is not installed; install it from https://cli.github.com → gh auth login")
}

/// Whether gh is installed and signed in.
pub fn authed(dir: &Path) -> bool {
    matches!(run(dir, ["auth", "status"]), Ok(Some(_)))
}

/// The open PR from `branch` of `repo` into `base`, verified by [`parse_open_pr`].
pub fn pr_open_for(dir: &Path, repo: &GhRepo, branch: &str, base: &str) -> Result<Option<OpenPr>> {
    let args = [
        "pr",
        "list",
        "--head",
        branch,
        "--base",
        base,
        "--state",
        "open",
        "--json",
        OPEN_FIELDS,
        "--limit",
        LIST_LIMIT,
        "--repo",
        &repo.arg,
    ];
    parse_open_pr(&need(dir, &args)?, &repo.head(branch, base))
}

/// `gh pr create` in `repo`; the new PR's number and URL, read from the last URL gh prints.
pub fn pr_create(
    dir: &Path,
    repo: &GhRepo,
    branch: &str,
    base: &str,
    title: &str,
    body: &str,
    draft: bool,
) -> Result<(u64, String)> {
    let mut args = vec![
        "pr", "create", "--head", branch, "--base", base, "--title", title, "--body", body,
    ];
    if draft {
        args.push("--draft");
    }
    args.extend(["--repo", &repo.arg]);
    let out = need(dir, &args)?;
    let url = last_url_line(&out).with_context(|| {
        format!(
            "gh pr create printed no PR URL in {}; check the PR on GitHub",
            dir.display()
        )
    })?;
    let n = pr_number_from_url(&url).with_context(|| {
        format!("no PR number in {url} from gh pr create; check the PR on GitHub")
    })?;
    Ok((n, url))
}

/// Replace PR `n`'s body in `repo`.
pub fn pr_edit_body(dir: &Path, repo: &GhRepo, n: u64, body: &str) -> Result<()> {
    let n = n.to_string();
    need(
        dir,
        &["pr", "edit", &n, "--body", body, "--repo", &repo.arg],
    )
    .map(drop)
}

/// Mark draft PR `n` of `repo` ready for review.
pub fn pr_ready(dir: &Path, repo: &GhRepo, n: u64) -> Result<()> {
    need(dir, &["pr", "ready", &n.to_string(), "--repo", &repo.arg]).map(drop)
}

#[cfg(test)]
mod pr_tests {
    use super::*;

    fn h() -> Head<'static> {
        Head {
            owner: "acme",
            branch: "fix-x",
            base: "main",
        }
    }

    /// A same-repo PR from fix-x into main, with `extra` fields merged over it.
    fn item(n: u64, extra: &str) -> String {
        let mut v: Value = serde_json::from_str(&format!(
            r#"{{"number":{n},"url":"u{n}","body":"b{n}","isDraft":true,"baseRefName":"main",
            "headRefName":"fix-x","isCrossRepository":false,"headRepositoryOwner":{{"login":"acme"}}}}"#
        ))
        .unwrap();
        let extra: Value = serde_json::from_str(&format!("{{{extra}}}")).unwrap();
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v.to_string()
    }

    fn num(items: &[String]) -> Option<u64> {
        parse_open_pr(&format!("[{}]", items.join(",")), &h())
            .unwrap()
            .map(|p| p.number)
    }

    #[test]
    fn parse_open_pr_cases() {
        assert_eq!(parse_open_pr("[]", &h()).unwrap(), None);
        assert_eq!(
            parse_open_pr(&format!("[{}]", item(4, r#""body":"b\nx""#)), &h()).unwrap(),
            Some(OpenPr {
                number: 4,
                url: "u4".into(),
                body: "b\nx".into(),
                draft: true,
            })
        );
        assert!(parse_open_pr("nope", &h()).is_err());
        assert!(parse_open_pr(&format!("[{}]", item(0, r#""number":null"#)), &h()).is_err());
    }

    /// A fork's PR, another head or base, or one that doesn't say where it comes from, is never
    /// picked, even when gh lists it first.
    #[test]
    fn parse_open_pr_verifies_the_head() {
        let ours = item(9, "");
        for bad in [
            item(1, r#""isCrossRepository":true"#),
            item(2, r#""headRepositoryOwner":{"login":"mallory"}"#),
            item(3, r#""headRefName":"fix-x-2""#),
            item(4, r#""baseRefName":"release""#),
            item(5, r#""isCrossRepository":null"#),
            item(6, r#""headRefName":null"#),
        ] {
            assert_eq!(num(std::slice::from_ref(&bad)), None, "{bad}");
            assert_eq!(num(&[bad.clone(), ours.clone()]), Some(9), "{bad}");
        }
        assert_eq!(
            num(&[item(7, r#""headRepositoryOwner":{"login":"ACME"}"#)]),
            Some(7)
        );
    }
}
