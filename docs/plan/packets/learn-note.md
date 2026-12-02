# learn-note: learn and note
Tier: M (Opus, high) · Depends on: memtext, md, inbox · Est: 20 min · PR: `feat(memory): learn and note`

## Goal
Agents write knowledge back: `learn` files a one-line finding into the right layer (or the inbox), `note` appends to the
project's notes. Both are guarded, deduped and committed.

## Read
SPEC §10.4, §10.6, §14; M3.md §1 and §2 (scopes, check order, messages, commit subjects, output); docs/plan/packets/memtext.md,
md.md, inbox.md.

## Owns
memory.rs: the `learn` and `note` handlers (bodies may go in src/memory/write.rs with `mod write;`). tests/cli/memory.rs.

## Behaviour
- `learn TEXT… [--to SCOPE]`: join TEXT with spaces. Scope default `project` when a project is located, else
  `usage("no project here; pass --to repo:<r>|space|global")`; `repo:<r>` must be a repo of the space. Checks in order:
  `check_learning`, `check_secret`, then dedupe: `known_in` over the target file and inbox.md → print `already known (in <file>)`,
  exit 0. Project scope: `md::append_to_section(notes, "Learnings", "- [<date>] <text>")` into the project's notes.md. Other
  scopes: append `inbox_line(InboxEntry { date, to: <scope text>, from: <located project>, text })` to inbox.md. Under the
  BrainLock: `brain::write`, then commit `learn(<scope>): <first 60 chars>` (project scope → the project name). Print
  `learned → <scope>`, no next line.
- `note [--section S] TEXT…`: needs a project; `check_secret`; `append_to_section(notes, <heading>, "- [<date>] <text>")` with
  headings `Status`, `Decisions`, `Open questions`, `Next steps` (default), `Learnings`; commit `note(<project>): <section>`;
  print `noted → <section>`.

## Consumes
`memory::text::{check_learning, check_secret, known_in}`, `md::append_to_section`, `brain::{inbox_line, InboxEntry, write,
commit}`, `lock::brain`, `cli::{Scope, Section, LearnArgs, NoteArgs}`, `workspace::Project`, `App::{loc, space, project_name}`.

## Tests (tests/cli/memory.rs; `Env::space` + `new`)
`learn_project_appends_to_notes_learnings` · `learn_repo_goes_to_inbox` (exact line, `from=`) · `learn_global_and_space_go_to_inbox`
· `learn_dedupes_case_and_space` · `learn_dedupes_against_inbox` · `learn_refuses_secret` (ghp_ and key=long-token; nothing
written) · `learn_refuses_long_and_multiline` · `learn_outside_project_needs_to_exit_2` · `learn_unknown_repo_scope_errors` ·
`learn_commits_brain` (subject) · `note_appends_to_section_and_creates_missing` · `note_refuses_secret` · `note_default_section_is_next_steps`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `memory::{check_learning(&str) -> Result<()>, check_secret(&str) -> Result<()>, known_in(doc, text) -> bool}`.
- `md::append_to_section(doc, "Learnings", bullet)`: the heading is plain text, without `## `.
- `NoteArgs.section: Section` is not optional (default `NextSteps`). `Scope` implements `Display`, so use `scope.to_string()` for `to=`.
- **Can start before worktree merges:** tests hand-write the space, project and workspace as context.md's tests do (no `new`). Nothing here calls worktree's API.

## Ship
Branch `p-learn-note`, worktree `../projectash-learn-note`, target clone `/Users/ash/Projects/.projectash-target-learn-note` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(memory): learn and note' --body-file
   /tmp/projectash-pr-learn-note.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
