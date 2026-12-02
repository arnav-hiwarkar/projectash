# doctor: doctor [--fix]; remove schedule
Tier: M (Opus, high) · Depends on: hooks, doctor-checks, context, inbox, m1 · Est: 25 min · PR: `feat(doctor): doctor and safe repairs`

## Goal
`projectash doctor` explains what's wrong with a setup and `--fix` repairs the safe part. `schedule` leaves v1 (cron line instead).

## Read
SPEC §15.1, §15.3; M7.md "v1-essential" and §2; docs/plan/packets/doctor-checks.md, hooks.md (`trust_status`), context.md (`refresh`).

## Owns
doctor.rs: the `doctor` handler and the probes. Delete src/schedule.rs, `Cmd::Schedule` / `ScheduleCmd` in cli.rs and the
dispatch arm in main.rs. tests/cli/doctor.rs (new) + its line in tests/cli.rs.

## Behaviour
Checks per M7.md §2, each a `Check` (an `Err` becomes Fail via `from_result`): git ≥ 2.38 · gh present and authed (Warn listing
pr, review, repo create) · user config + every instance/space TOML parse · every registered repo has a mirror (Fail, fix
`projectash sync`) · mirror config keys (Warn, fixable) · stale worktrees (`git worktree prune --dry-run -v` non-empty; fixable)
· dangling workspace symlinks (fixable via `refresh`) · hooks untrusted or changed (Warn; fixable interactively) · files over
budget (Warn, fix `projectash triage`) · inbox oldest > 14 days · untriaged imports · unpushed brain commits when `git.push`
(fix `projectash save`) · no fetch in 24 h (Warn with `crontab_line`). Output `render`, `→ next`; exit 1 if `failed`.
`--json` `{"checks": […], "next"}`. `--fix`: `git worktree prune` per mirror, `git::ensure_mirror_config` (or set the three
keys), `refresh` every workspace with a workspace.toml, the trust prompt per untrusted hook when interactive; then re-run and
print the checks; everything else stays as instructions.

## Tests (tests/cli/doctor.rs)
`doctor_healthy_exits_0` · `doctor_missing_mirror_fails` · `doctor_fix_restores_refspec_and_symlink` (break both, `--fix`,
re-check ok) · `doctor_json` · `doctor_warns_untrusted_hook` · `doctor_cron_hint_without_recent_fetch` · `schedule_is_gone` (exit 2).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-doctor`, worktree `../projectash-doctor`, target clone `/Users/ash/Projects/.projectash-target-doctor` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
