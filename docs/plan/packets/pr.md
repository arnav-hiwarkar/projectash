# pr: linked PRs in merge order
Tier: M (Opus, high) · Depends on: update, pr-block, gh-parse · Est: 25 min · PR: `feat(multi): pr`

## Goal
`projectash pr [--repos a,b] [--ready]` pushes and opens (or updates) one PR per changed repo, in dependency order, each carrying
a managed block that links the set.

## Read
SPEC §8.2, §8.3; M5.md §4; docs/plan/packets/pr-block.md, update.md (`push_repos`), gh-parse.md, state.md (`gh::{available, run,
store}`).

## Owns
multi.rs: the `pr` handler (body may go in src/multi/pr.rs). gh.rs: small helpers you need (`pr_open_for(dir, branch)`,
`pr_create`, `pr_edit_body`, `pr_ready`), appended at the end. tests/cli/pr.rs (new) + its line in tests/cli.rs.

## Behaviour
M5.md §4 exactly: needs gh (`available` + `gh auth status`, else `→ gh auth login`); plan = repos (topo order, `--repos` filter)
with ahead > 0; interactive without `-y` prints `repo  create|update  base` and `confirm(…, Some(true), "-y")`; `push_repos` (any
failure aborts); per repo find the open PR (`gh pr list --head <b> --state open --json number,url,body,isDraft --limit 1`),
else `gh pr create --head <b> --base <base> --title <prblock::title> --body <prblock::body>` (`--draft` if `pr.draft`), number
from the URL; second pass rewrites every body with the full block via `gh pr edit <n> --body` (`with_block`, so only the
block changes); `--ready` → `gh pr ready <n>` for drafts; refresh the PR cache. Rows `repo  #12 created|updated  url`; next
`projectash status`.

## Tests (tests/cli/pr.rs; gh stub responses per call prefix)
`pr_creates_in_order_with_block` (`gh_calls()`: create libs, create app, then edits containing `libs#1 → app#2`) ·
`pr_updates_only_block` (existing PR body with text around an old block keeps that text) · `pr_ready_marks_drafts` ·
`pr_without_gh_errors` · `pr_noninteractive_does_not_prompt` · `pr_skips_repos_without_commits` · `pr_title_from_notes`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `multi::{block(project, &[(String /*owner/repo*/, Option<u64>)]) -> String, with_block(body, block) -> String, title(notes, project, last_subject) -> String, body(block, &[String]) -> String}`.
- `gh::{pr_number_from_url(url) -> Option<u64>, last_url_line(stdout) -> Option<String>}`; `context::repo_slug(url)` for `owner/repo`; `app.ask.confirm(q, Some(true), "-y")`.
- Append your gh helpers after the `// --- wiring (packet: state)` section of gh.rs. `gh::{available, run, store}` (not on main yet: promised by packet state); `multi::push_repos` (not on main yet: promised by packet update).

## Ship
Branch `p-pr`, worktree `../projectash-pr`, target clone `/Users/ash/Projects/.projectash-target-pr` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(multi): pr' --body-file
   /tmp/projectash-pr-pr.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
