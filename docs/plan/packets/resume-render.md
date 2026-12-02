# resume-render: resume renderer and warnings
Tier: S (Opus, medium) · Depends on: types · Est: 20 min · PR: `feat(memory): resume renderer`

## Goal
Render `projectash resume` (the first thing an agent runs) as markdown and JSON from plain data.

## Read
SPEC §10.6; M3.md §4 (sections, bullet format, warnings, JSON shape); docs/plan/packets/types.md (`ProjectSummary`, `RepoState`).

## Owns
src/memory/resume.rs (new). memory.rs gets `mod resume;` (plus `pub use` of what you export).

## Provides
- `#[derive(Serialize)] pub struct Resume { pub project: ProjectSummary, pub status: Vec<String>, pub next_steps: Vec<String>,
  pub commits: BTreeMap<String, Vec<String>>, pub inbox: Vec<String>, pub warnings: Vec<String> }`.
- `pub fn warnings(s: &ProjectSummary, now: DateTime<Utc>) -> Vec<String>`: per repo behind its base (`app is 3 behind main`),
  update paused (`update paused in app → projectash update --continue`), notes untouched > 7 days, diverged repos.
- `pub fn repo_bullet(r: &RepoState, o: &Out) -> String` → `app: branch fix-x, ↑2 ↓0 vs main, clean, PR #12 draft ✓`, plus
  `diverged`, `merged`, `missing`, `<op> in progress` when they apply.
- `pub fn render_resume(r: &Resume, now: DateTime<Utc>, next: &str, o: &Out) -> String`: `# <p> · <space>`, then
  `<blueprint> · <age> old · notes updated <age> ago`, then `## Status`, `## Next steps`, `## Repos`, `## Commits` (one `### repo`
  per repo with commits), `## PRs and issues`, `## Inbox from this project`, `## Warnings`; empty sections omitted; last line
  `→ <next>` (via `o.sym(Sym::Next)`). Ages via `views::fmt::age`.

## Tests (unit + insta)
`resume_full_snapshot` · `resume_minimal_omits_sections` · `warnings_cases` · `repo_bullet_cases` · `resume_json_shape`
(insta JSON of a `Resume`). Fix `now`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-resume-render`, worktree `../projectash-resume-render`, target clone `/Users/ash/Projects/.projectash-target-resume-render` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
