# resume: the resume command
Tier: S (Opus, medium) · Depends on: state, worktree, resume-render, md, inbox · Est: 15 min · PR: `feat(memory): resume`

## Goal
`projectash resume [NAME]`, the first command an agent runs, prints the project's state, notes and next step.

## Read
SPEC §10.6; M3.md §4; docs/plan/packets/resume-render.md, state.md (`model::project`), views-render.md (`next_for`).

## Owns
memory.rs: the `resume` handler. tests/cli/resume.rs (new) + its line in tests/cli.rs.

## Behaviour
`project_name` → `Project::load` → `model::project(app, space, &p, net = !no_fetch)`. From notes.md: `md::section_body` of
`Status` and `Next steps`, split into non-empty lines. Commits per present repo: `git log --format=%s -n 10 origin/<base>..HEAD`.
Inbox: entries with `from == name`, as `inbox_line` text. `warnings = resume::warnings(&summary, now)`. Print
`render_resume(&r, now, &next_for(&summary), &app.out)` to stdout. `--json`: `{"resume": Resume, "next"}`. Issues are listed as
written in project.toml (live issue state is deferred, SPEC §20).

## Tests (tests/cli/resume.rs; `Env::space` + `new`)
`resume_snapshot` (insta, `env.redact`, after a commit and a note) · `resume_json` · `resume_by_name_from_outside` ·
`resume_warns_behind_base` (`commit_to` the remote's main, `resume` without `--no-fetch`) · `resume_no_fetch_makes_no_gh_calls`.

## Done when
The queue.md done rule holds and the tests above pass.

## Drift check (origin/main 3438305)
- `memory::{Resume { project, status, next_steps, commits: BTreeMap<String, Vec<String>>, inbox: Vec<String>, warnings }, render_resume(&Resume, now, next: &str, &Out) -> String, warnings(&ProjectSummary, now) -> Vec<String>}`.
- `md::section_body(doc, "Status") -> Option<String>` (plain heading text); `views::render::next_for(&ProjectSummary) -> String`.
- `model::project` (not on main yet: promised by packet state).

## Ship
Branch `p-resume`, worktree `../projectash-resume`, target clone `/Users/ash/Projects/.projectash-target-resume` (AGENTS.md "Local dev").
1. Before every push: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (incremental, seconds),
   and your area's tests: `cargo test --bin projectash <filter>` for unit tests (there is no lib target) and
   `cargo test --test cli <filter>` for integration tests.
2. Rebase on origin/main, push, and open the PR ready for review: `gh pr create --title 'feat(memory): resume' --body-file
   /tmp/projectash-pr-resume.md`. The body file name must be unique to this packet, because parallel agents share /tmp.
3. Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`, then `gh pr checks <n> --watch` and fix what fails.
No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, the PR title or the PR body.
