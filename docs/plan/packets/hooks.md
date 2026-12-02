# hooks: space hooks with trust
Tier: M (Opus, high) · Depends on: worktree, trust · Est: 20 min · PR: `feat(hooks): run trusted space hooks`

## Goal
Space hooks (e.g. artcraft's link-local-libs) run at their events, but only after the user trusted that exact file.

## Read
SPEC §4.3 (hooks), §14; M7.md §1 and its hook tests; docs/plan/packets/trust.md; hooks.rs (the seam from `types`);
examples/artcraft/hooks/link-local-libs.sh for a real hook.

## Owns
hooks.rs: the body of `run`, plus `pub fn trust_status(app: &App, space: &Space) -> Vec<(Event, PathBuf, Trust)>` for doctor.
Cargo.toml: add `sha2` (take main's Cargo.lock on conflict and re-run `cargo check`). tests/cli/maint.rs (hook tests).

## Behaviour
M7.md §1 exactly: path from `space.cfg.hooks.<event.key()>`; `""` → return; `abs = space.dir.join(rel)`; missing → warn and
return. sha256 hex of the bytes vs `app.user.trust[abs]` via `trust::decide`. Untrusted or changed: interactive → print
`trust::preview(text, 40)` to stderr and `ask.confirm("trust and run hook <rel>?", false, "")`; yes → under `lock::config()`
`config::edit` the user config `trust."<abs>" = "<sha>"`, then run. Non-interactive → warn `hook <rel> is not trusted (new or
changed); skipped. Review it with: projectash doctor --fix` and return. Run `Command::new(abs)` directly, cwd = the workspace,
stdin null, stdout and stderr to our stderr, env from `trust::hook_env`. Spawn error (suggest `chmod +x`) or non-zero exit → warn;
never fail the command.

## Tests (tests/cli/maint.rs)
`hook_untrusted_skipped_noninteractive` (warning; marker file absent) · `hook_trusted_runs_with_env` (trust written into the
config with the right sha; the `#!/bin/sh` hook writes `$PROJECTASH_EVENT $PROJECTASH_REPOS` to a file) · `hook_changed_is_untrusted`
· `hook_failure_only_warns` · `hook_not_executable_suggests_chmod` · `hook_runs_after_sync_event`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-hooks`, worktree `../projectash-hooks`, target clone `/Users/ash/Projects/.projectash-target-hooks` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
