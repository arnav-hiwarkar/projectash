# gc-report: gc report model and sizes
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(gc): report model and size formatting`

## Goal
The report types, size walk, renderer and next rule for `gc`, ahead of the gc wiring.

## Read
SPEC §15.2; M7.md §3 (sections, disk rules, `--json` shape, next rule).

## Owns
src/gc/report.rs (new). gc.rs gets `mod report;` (plus `pub use` of what you export).

## Provides
- `#[derive(Serialize)] pub struct GcReport { pub merged: Vec<String>, pub stale: Vec<String>, pub branches: Vec<BranchItem>,
  pub disk: Vec<DiskItem> }`; `BranchItem { mirror: String, branch: String, reason: String }`;
  `DiskItem { path: String, bytes: u64, big: Vec<(String, u64)> }`.
- `pub fn human(bytes: u64) -> String`: `512 B`, `1.2 KB`, `340 MB`, `1.4 GB` (1024-based; one decimal under 10).
- `pub fn dir_size(path: &Path) -> u64`: recursive walk with `symlink_metadata`, never following symlinks; unreadable entries skipped.
- `pub fn big_children(path: &Path, min: u64) -> Vec<(PathBuf, u64)>`: direct children whose `dir_size` ≥ `min`, largest first.
- `pub fn branch_safe(ancestor_of_default: bool, outside_origin: u32) -> bool` = ancestor or no commits outside origin.
- `pub fn render(r: &GcReport) -> Vec<String>`: sections `merged`, `stale`, `branches`, `disk` (omitted when empty); disk
  largest first with `human` sizes and big children indented.
- `pub fn next(r: &GcReport) -> Option<String>`: first merged → `projectash done <p>`, else `projectash gc --apply` when
  branches exist, else `None`.

## Tests (unit; tempdirs)
`human_table` · `dir_size_counts_files_not_symlink_targets` · `big_children_sorted` · `branch_safe_table` · `render_omits_empty`
· `render_disk_order` · `next_rules` · `json_shape` (insta JSON).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-gc-report`, worktree `../projectash-gc-report`, target clone `/Users/ash/Projects/.projectash-target-gc-report` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
