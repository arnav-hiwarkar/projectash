# inbox: inbox parsing and budget scan
Tier: S (Opus, medium) · Depends on: m0 · Est: 20 min · PR: `feat(brain): inbox parsing and budget scan`

## Goal
Read and write inbox lines, and list brain files over budget, for learn, done, triage, board and doctor.

## Read
SPEC §10.4 (inbox line), §10.7 (budgets), §4.2 (layout); M2b.md "Files" (brain.rs bullet).

## Owns
src/brain/inbox.rs (new). brain.rs gets `mod inbox; pub use inbox::{inbox, inbox_line, over_budget, parse_inbox, InboxEntry};`.

## Provides
- `#[derive(Debug, Clone, PartialEq, Serialize)] pub struct InboxEntry { pub date: NaiveDate, pub to: String, pub from: Option<Name>, pub text: String }`.
- `pub fn inbox_line(e: &InboxEntry) -> String` → `- [2026-12-02] to=repo:x from=fix-x · text` (` from=…` only when set).
- `pub fn parse_line(line: &str) -> Option<InboxEntry>` (the exact inverse; the text may itself contain ` · `; anything else → `None`)
  and `pub fn parse_inbox(text: &str) -> Vec<InboxEntry>` (ignores non-entry lines such as `# Inbox`).
- `pub fn inbox(inst: &Instance) -> Result<Vec<InboxEntry>>`: reads `inst.inbox()`; a missing file is empty.
- `pub fn over_budget(inst: &Instance) -> Result<Vec<(PathBuf, u64, u32)>>`: walks the brain (skip `.git` and
  `projects/_archive`) for every `rules.md` (limit `budget.rules_kb`) and `learnings.md` (`budget.learnings_kb`); returns
  `(path, bytes, limit_kb)` where `bytes > limit_kb * 1024`, sorted by path.

## Consumes
`locate::Instance` (`root`, `cfg.budget`, `inbox()`), `config::Name`, chrono.

## Tests (unit; build `Instance` with `Instance::load` over a tempdir holding `projectash.toml` = `name = "main"`)
`line_round_trip` (with and without `from`) · `parse_ignores_other_lines` · `text_may_contain_separator` · `bad_date_is_ignored`
· `inbox_missing_file_is_empty` · `over_budget_lists_big_files_only` (a 5 KB rules.md over a 4 KB limit; an archived one is skipped).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-inbox`, worktree `../projectash-inbox`, target clone `/Users/ash/Projects/.projectash-target-inbox` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
