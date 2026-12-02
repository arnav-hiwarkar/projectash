# doctor-checks: doctor rows and renderer
Tier: S (Opus, medium) · Depends on: m0 · Est: 20 min · PR: `feat(doctor): check rows and renderer`

## Goal
The data shape, renderer and pure helpers of `doctor`, so the doctor wiring only runs probes.

## Read
SPEC §15.1; M7.md §2 (check list, output format, next rule, JSON, crontab line).

## Owns
src/doctor/checks.rs (new). doctor.rs gets `mod checks;` (plus `pub use` of what you export).

## Provides
- `#[derive(Serialize)] #[serde(rename_all = "kebab-case")] pub enum Status { Ok, Warn, Fail }`.
- `#[derive(Serialize)] pub struct Check { pub status: Status, pub name: String, pub detail: String, pub fix: Option<String>,
  #[serde(skip)] pub fixable: bool }`, with constructors `ok(name, detail)`, `warn(..)`, `fail(..)` and builders
  `.fix(cmd)`, `.fixable()`.
- `pub fn from_result<T>(name: &str, r: Result<T>, f: impl FnOnce(T) -> Check) -> Check`: an `Err` becomes Fail with `{e:#}`.
- `pub fn parse_git_version(s: &str) -> Option<(u32, u32, u32)>` (`git version 2.39.3 (Apple Git-146)`, `git version 2.43.0`,
  `git version 2.38`) and `pub fn git_ok(v: (u32, u32, u32)) -> bool` (≥ 2.38).
- `pub fn render(checks: &[Check], o: &Out) -> Vec<String>`: `ok|warn|FAIL  name  detail` via `out::table`.
- `pub fn next(checks: &[Check]) -> Option<String>`: the first `fix`, else `projectash doctor --fix` when any is fixable.
- `pub fn failed(checks: &[Check]) -> bool`.
- `pub fn crontab_line(exe: &Path, state_dir: &Path) -> String` →
  `*/30 * * * * <exe> sync --all --quiet >> <state>/sync.log 2>&1`.

## Tests (unit)
`git_version_table` · `git_ok_boundary` · `render_rows` · `next_prefers_first_fix` · `next_fixable_fallback` · `from_result_err_is_fail`
· `json_shape` (insta JSON) · `crontab_line_format`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-doctor-checks`, worktree `../projectash-doctor-checks`, target clone `/Users/ash/Projects/.projectash-target-doctor-checks` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
