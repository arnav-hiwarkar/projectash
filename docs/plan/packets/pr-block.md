# pr-block: managed PR block, title and body
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(multi): managed PR block`

## Goal
Pure text functions for linked PRs: the managed block, replacing it in an existing body, the title and the initial body.

## Read
SPEC §8.3; M5.md §4 (block text, markers, title rule, body).

## Owns
src/multi/prblock.rs (new). multi.rs gets `mod prblock;` (plus `pub use` of what you export).

## Provides
- `pub const BEGIN: &str = "<!-- projectash:begin -->"; pub const END: &str = "<!-- projectash:end -->";`
- `pub fn block(project: &str, chain: &[(String /*owner/repo*/, Option<u64>)]) -> String` → `BEGIN\nPart of **<p>** · merge in
  order: owner/a#1 → owner/b#2\nEND`. A PR without a number yet renders as `owner/b` (first pass, before numbers are known).
- `pub fn with_block(body: &str, block: &str) -> String`: replace from BEGIN through END (inclusive) when both exist in that order;
  otherwise prepend `block + "\n\n"`. Everything outside the block is unchanged byte for byte. Idempotent.
- `pub fn title(notes: &str, project: &str, last_subject: &str) -> String`: notes' first `# ` heading unless it equals the
  project name (or is missing), else `last_subject`.
- `pub fn body(block: &str, subjects: &[String]) -> String` → `block + "\n\n" + "- s1\n- s2"`.

## Tests (unit)
`block_with_and_without_numbers` · `with_block_replaces_only_block` · `with_block_prepends_when_absent` · `with_block_end_before_begin_prepends`
· `with_block_idempotent` · `title_rules` · `body_lists_subjects`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-pr-block`, worktree `../projectash-pr-block`, target clone `/Users/ash/Projects/.projectash-target-pr-block` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
