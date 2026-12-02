# recall: the recall command
Tier: S (Opus, medium) · Depends on: recall-match · Est: 15 min · PR: `feat(memory): recall`

## Goal
`projectash recall QUERY… [--scope S] [--archive] [-n N]` gathers the brain's memory files and prints ranked hits.

## Read
SPEC §10.5; M3.md §3; docs/plan/packets/recall-match.md (`Source`, `search`, `render_hits`).

## Owns
memory.rs: the `recall` handler (body may go in src/memory/recall_cmd.rs). tests/cli/recall.rs (new) + its line in tests/cli.rs.

## Behaviour
Needs an instance; space and project are optional. Build `Source`s with brain-relative paths:
`global/{rules,learnings}.md` → `global`; `spaces/<s>/{rules,learnings}.md` → `space:<s>`; `spaces/<s>/repos/<r>/{rules,learnings}.md`
→ `repo:<r>`; `spaces/<s>/projects/<p>/{notes,rules}.md` → `project` when `p` is the located project, else `project:<p>`;
every `workflows/*/SKILL.md` in those layers with `description_only = true`; with `--archive`, everything under
`projects/_archive/**` → `archive`. Spaces: every space of the instance. Missing files are skipped. `search(…, scope, n)`
(default n 30), print `render_hits`. No hits → `→ projectash recall --archive <query>` (only when `--archive` wasn't given).
`--json`: `{"hits":[{"layer","path","line","text"}]}`.

## Tests (tests/cli/recall.rs)
`recall_ranks_project_before_global` · `recall_matches_words_across_section` · `recall_archive_flag` (a `done` archived project
is found only with `--archive`; write the `_archive` folder by hand if `done` isn't on main) · `recall_scope_repo` · `recall_json`
· `recall_limit_n` · `recall_workflow_description` · `recall_no_hits_suggests_archive`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `memory::{Source { label, path, text, description_only }, Hit { layer, path, line, text }, search(&[Source], &[String], Option<&Scope>, n) -> Vec<Hit>, render_hits(&[Hit]) -> Vec<String>, rank}`. `RecallArgs { query, scope, archive, n }`.
- **Can start before worktree merges:** tests hand-write brain files; the located-project ranking test hand-writes a workspace.toml. Nothing here calls worktree's API.

## Ship
Branch `p-recall`, worktree `../projectash-recall`, target clone `/Users/ash/Projects/.projectash-target-recall` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(memory): recall' --body-file
   /tmp/projectash-pr-recall.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
