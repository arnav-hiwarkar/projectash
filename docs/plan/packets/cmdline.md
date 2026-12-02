# cmdline: opener command splitter
Tier: S (Opus, medium) · Depends on: m0 · Est: 10 min · PR: `feat(workspace): opener command splitter`

## Goal
Turn `agents.open` / `open --with` text into an argv without a shell, with `{path}` filled in.

## Read
M2a.md §5 first bullet; SPEC §14 (never a shell), §4.2 (`agents.open` examples).

## Owns
src/workspace/cmdline.rs (new). workspace.rs gets `mod cmdline;` (types also edits workspace.rs; keep both on conflict).

## Provides
- `pub fn split(cmd: &str) -> Result<Vec<String>>`: whitespace separates words; `'…'` is literal; `"…"` allows `\"` and `\\`;
  quotes may join with adjacent text (`a"b c"` → `ab c`). Unterminated quote → error `unterminated quote in '<cmd>'`.
  Empty or blank → error `empty command`.
- `pub fn with_path(args: Vec<String>, path: &str) -> Vec<String>`: replaces every `{path}` inside each arg; if no arg contained
  `{path}`, appends `path` as the last arg.

## Tests (unit)
`split_table` (`code {path}`, `open -a "T3 Code" {path}`, `'a b' c`, `a"b c"`, escaped quote, tabs) · `split_errors`
(unterminated, empty) · `with_path_replaces_and_appends` (`--folder={path}` keeps the prefix).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-cmdline`, worktree `../projectash-cmdline`, target clone `/Users/ash/Projects/.projectash-target-cmdline` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
