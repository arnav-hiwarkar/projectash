# setup: the guided first run
Tier: M (Opus, high) · Depends on: import, bp-lookup, setup-plan, main, doctor-checks · Est: 30 min · PR: `feat(setup): setup`

## Goal
One command gets a new machine or a migrating user to a working brain, space, repos and overview workspace; re-running is safe.

## Read
SPEC §9.1, §12, §13; M4.md "v1-essential" (what's cut) and §4 (the ten steps); docs/plan/packets/setup-plan.md, import.md.

## Owns
setup.rs: the `setup` handler (body may go in src/setup/run.rs). cli.rs: remove `--shell-rc`, `--schedule` and `--no-clone` from
`SetupArgs` (fix any core test that used them). tests/cli/setup.rs.

## Behaviour
M4.md §4 steps 1–10 exactly, each printing one line of what it did or skipped, calling the existing handlers with constructed
Args (`brain::init`, `brain::instance_add`, `space::space_new` or `space::create`, `space::repo_add`, `repo_import`,
`sync::sync`, `workspace::overview`). Prompts via `app.ask`, each naming its flag; non-interactive without a space name →
`usage("space name: pass -s NAME")`. Openers from `plan::openers` (PATH lookup + `/Applications/T3 Code.app` on macOS), skills
dirs from `plan::skills_dirs`, global rules: symlink a missing `~/.claude/CLAUDE.md` / `~/.codex/AGENTS.md` to
`global/rules.md`, else print `plan::claude_rules_line` / `codex_rules_line` (never edit the user's file). `--from SRC` only
when the brain folder doesn't exist: clone, register, `sync --all`, list projects with `→ projectash open <p>`, stop. Remote:
`none|URL|github` (github uses `gh api user` via `plan::gh_login`). Finish with `plan::rc_line`, the background-sync hint
`doctor::checks::crontab_line` (`schedule` is cut), then `projectash new NAME REPO --open`, `projectash board`, `projectash open main`.

## Tests (tests/cli/setup.rs)
`setup_noninteractive_full` (`-y --brain … -s demo --root … --repos <file url> --open-cmd '/usr/bin/true {path}'`: brain, config
keys, space, mirror, work/main) · `setup_is_idempotent` · `setup_from_existing_brain` (second Env runs `setup --from`) ·
`setup_prints_global_rules_line_when_file_exists` (file unchanged) · `setup_symlinks_missing_claude_md` · `setup_import_dir`
· `setup_noninteractive_needs_space_exit_2` · `setup_removed_flags_exit_2`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `setup::{openers(on_path: &[&str], t3_app: bool) -> Vec<String>, skills_dirs(claude: bool, codex: bool) -> Vec<String>, shell_kind(Option<&str>) -> &'static str, rc_line(kind: &str) -> String, claude_rules_line(brain: &str), codex_rules_line(brain: &str), gh_login(stdout) -> Option<String>}`; `doctor::crontab_line(exe, state_dir)`.
- Handlers: `brain::init(app, &InitArgs { path: Option<String>, name: Option<Name> })`, `brain::instance_add(app, &InstanceAddArgs { name, path: String })`, `space::create(app, inst, &name, &root, owner, blueprint) -> Result<Space>`, `space::repo_add(app, &RepoAddArgs { srcs, deps, partial })`, `setup::repo_import(app, &RepoImportArgs { dir: String, no_memory })`, `sync::sync(app, &SyncArgs { all })`, `workspace::overview(app)`.
- **Stale App:** `App` loads the user config and caches the located context (`OnceCell`) once. After `init`/`instance add`/`space::create` change config, build a fresh `App::new(globals)` with `instance`/`space` set explicitly before calling the next handler; never reuse the first one.
- `setup::repo_import` (not on main yet: promised by packet import, PR #87); `workspace::overview` (not on main yet: promised by packet main).

## Ship
Branch `p-setup`, worktree `../projectash-setup`, target clone `/Users/ash/Projects/.projectash-target-setup` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(setup): setup' --body-file
   /tmp/projectash-pr-setup.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
