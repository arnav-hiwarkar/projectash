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

## Ship
Branch `p-setup`, worktree `../projectash-setup`, target clone `/Users/ash/Projects/.projectash-target-setup` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
