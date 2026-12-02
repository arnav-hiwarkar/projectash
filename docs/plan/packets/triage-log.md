# triage-log: triage and log
Tier: S (Opus, medium) · Depends on: worktree, log-parse, inbox · Est: 20 min · PR: `feat(memory): triage and log`

## Goal
`projectash triage` prints a ready-to-paste prompt for the weekly brain clean-up; `projectash log` shows what changed in the brain.

## Read
SPEC §10.7, §11.5; M3.md §5 and the "deferred" list; docs/plan/packets/log-parse.md, inbox.md.

## Owns
- memory.rs: the `triage` and `log` handlers. src/builtin/memory/triage.md (new) and its entry in builtin.rs's `// M3 memory`
  section (keep the starter packet's entries on conflict).
- cli.rs: remove `--edit` from `TriageArgs` and `-p` from `LogArgs` (both deferred to SPEC §20); fix any core test that used them.
- tests/cli/triage.rs (new) + its line in tests/cli.rs.

## Behaviour
- triage.md: the SPEC §10.7 bullets verbatim, plus "never put secrets in the brain" and "finish with `projectash save -m triage`",
  with placeholders `{{brain}} {{inbox_count}} {{inbox_oldest}} {{imports}} {{over_budget}} {{rules_kb}} {{learnings_kb}}`.
- `triage`: needs an instance (any cwd). Fill via `blueprint::substitute`: brain = contracted root; imports = one line per
  `spaces/*/imported/*` dir; over_budget = `path (N KB > M KB)` lines from `brain::over_budget`; empty lists → `none`. Print to
  stdout; last line `→ open <brain> in your agent tool and paste this`.
- `log [--project P] [--layer L] [-n N]`: `git log -n <5N when filtering, else N> --date=short --format=%ad%x1f%s` in the brain;
  `log::parse` each line; `filter`; `render`; `log::next`. `--layer project` means the located project's name. `--json`:
  `{"entries":[{"date","kind","scope","summary"}]}`.

## Tests (tests/cli/triage.rs)
`triage_lists_inbox_and_over_budget` · `triage_without_space` · `triage_mentions_save` · `log_parses_kinds_and_filters` ·
`log_layer_repo` · `log_json` · `triage_edit_flag_is_gone` (exit 2).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-triage-log`, worktree `../projectash-triage-log`, target clone `/Users/ash/Projects/.projectash-target-triage-log` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
