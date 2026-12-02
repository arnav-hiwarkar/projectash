# gh-parse: gh JSON into the PR model
Tier: S (Opus, medium) · Depends on: types · Est: 15 min · PR: `feat(gh): parse gh JSON into the PR model`

## Goal
Pure parsing of gh's JSON and stdout, so the gh wiring (state, pr, repo create) never parses inline.

## Read
M2b.md "Files" (gh.rs bullet: fields and the checks rule); M5.md §4 (create output, PR number from URL); M4.md §3 (URL from
the last stdout line); docs/plan/packets/types.md (`Pr`, `PrState`, `Checks`).

## Owns
src/gh.rs (new; only the pure part, ending with the marker `// --- wiring (packet: state)`). main.rs gets `mod gh;`.

## Provides
- `pub fn parse_pr_list(json: &str) -> Result<Option<Pr>>`: the first element of `gh pr list --json
  number,url,state,isDraft,statusCheckRollup,headRefOid` (`[]` → `None`). OPEN + isDraft → Draft, OPEN → Open, MERGED → Merged,
  CLOSED → Closed. `head_oid` from headRefOid.
- `pub fn rollup(items: &[serde_json::Value]) -> Checks`: per item, the value is `conclusion` if non-empty, else `state`.
  Any of FAILURE, ERROR, CANCELLED, TIMED_OUT, ACTION_REQUIRED, STARTUP_FAILURE → Failing; else any PENDING, QUEUED,
  IN_PROGRESS, EXPECTED, null or empty → Pending; else (SUCCESS, NEUTRAL, SKIPPED) → Passing; no items → None.
- `pub fn cache_key(mirror: &Path, branch: &str) -> String` → `"<mirror>#<branch>"`; `pub type PrCache = BTreeMap<String, Pr>`
  with `pub fn cache_from_json(&str) -> PrCache` (bad or empty JSON → empty) and `pub fn cache_to_json(&PrCache) -> String`.
- `pub fn pr_number_from_url(url: &str) -> Option<u64>` (last path segment) and `pub fn last_url_line(stdout: &str) -> Option<String>`
  (last non-empty line starting `https://`, `http://` or `file://`, trimmed).

## Tests (unit, JSON fixtures inline)
`parse_open_draft_merged_closed` · `parse_empty_list` · `parse_bad_json_errors` · `rollup_table` (each class, mixed, empty,
null state) · `cache_round_trip` · `pr_number_from_url_cases` · `last_url_line_cases`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-gh-parse`, worktree `../projectash-gh-parse`, target clone `/Users/ash/Projects/.projectash-target-gh-parse` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
