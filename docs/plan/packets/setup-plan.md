# setup-plan: pure setup and import decisions
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(setup): pure setup decisions`

## Goal
The decisions `setup` and `repo import` make, as pure functions over facts the wiring gathers.

## Read
SPEC §9.1, §9.2; M4.md §2 (memory files to copy) and §4 steps 4, 5, 6 and 10.

## Owns
src/setup/plan.rs (new). setup.rs gets `mod plan;` (plus `pub use` of what you export).

## Provides
- `pub fn openers(on_path: &[&str], t3_app: bool) -> Vec<String>`: for each of `code`, `cursor`, `zed` present in `on_path`,
  `<cmd> {path}`; then `open -a "T3 Code" {path}` when `t3_app`. Order as listed; the first is the default.
- `pub fn skills_dirs(claude: bool, codex: bool) -> Vec<String>`: `.claude/skills` when `claude`, `.agents/skills` when
  `codex`; never empty (falls back to `.claude/skills`).
- `pub fn shell_kind(shell_env: Option<&str>) -> &'static str`: basename of `$SHELL` if zsh, bash or fish, else `bash`;
  `pub fn rc_line(kind: &str) -> String` → `eval "$(projectash shell-init <kind>)"` (fish: `projectash shell-init fish | source`).
- `pub fn claude_rules_line(brain: &str) -> String` → `@<brain>/global/rules.md`; `pub fn codex_rules_line(brain: &str) -> String`
  → `Read <brain>/global/rules.md before starting work.`
- `pub fn memory_files(rel_paths: &[PathBuf], repo_dirs: &[String]) -> Vec<PathBuf>`: keep top-level `AGENTS.md` and
  `CLAUDE.md`, and every `*.md` under `memory/`, `learnings/`, `notes/`, `workflows/`, `skills/`, `.claude/`; drop anything inside a
  `repo_dirs` entry. Sorted.
- `pub fn gh_login(stdout: &str) -> Option<String>`: trimmed first line of `gh api user -q .login`, `None` if empty.

## Tests (unit)
`openers_order_and_default` · `skills_dirs_cases` · `shell_kind_and_rc_line` · `rules_lines` · `memory_files_filter` · `gh_login_cases`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-setup-plan`, worktree `../projectash-setup-plan`, target clone `/Users/ash/Projects/.projectash-target-setup-plan` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
