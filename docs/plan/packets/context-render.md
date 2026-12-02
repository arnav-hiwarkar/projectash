# context-render: pure AGENTS.md renderer
Tier: M (Opus, high) · Depends on: types, md · Est: 25 min · PR: `feat(context): pure AGENTS.md renderer`

## Goal
Render a workspace's AGENTS.md and its explain report from plain data, snapshot-tested.

## Read
SPEC §10.1–10.3 (the exact §10.2 layout, comment line and "Working with projectash" bullets); M2a.md §4 (all bullets);
M2b.md §5 first bullet (the overview variant); docs/plan/packets/md.md and types.md for the helpers and `Layer`.

## Owns
src/context.rs (new). main.rs gets `mod context;`.

## Provides
- `pub struct RepoRow { pub folder: String, pub slug: String, pub branch: String, pub base: String }`.
- `pub struct ContextInput { pub project: String, pub space: String, pub brain: String /*contracted*/, pub repos: Vec<RepoRow>,
  pub space_repos: Vec<Name>, pub layers: Vec<Layer> /*general → specific*/, pub skills_dir: String, pub budget_bytes: usize,
  pub overview: bool }`.
- `pub struct Explain { pub layer: String /*LayerId::heading*/, pub part: String /*rules|learnings*/, pub path: PathBuf,
  pub size: u64, pub inlined: bool }` and `pub struct Rendered { pub text: String, pub report: Vec<Explain>,
  pub workflows: Vec<WinningWorkflow> }` with `pub struct WinningWorkflow { pub wf: Workflow, pub layer: LayerId,
  pub overrides: Vec<LayerId> }`.
- `pub fn render(input: &ContextInput) -> Rendered`: §10.2 order; `## Rules` general → specific, `## Learnings` specific →
  general, `### Global` / `### Space: s` / `### Repo: r` / `### Project`; embedded files go through `md::demote(text, 2)`; empty
  `##` sections omitted; workflows from all layers, the more specific layer winning a name clash, listed by name as
  `` - `name`: description (skill: <skills_dir>/<name>) ``. The project layer's learnings Doc already holds only the body of
  notes.md's `## Learnings` (the layers gatherer extracts it); embed it as is.
- Budget: if the text exceeds `budget_bytes`, replace global learnings, then (if still over) space learnings, with
  `See <path> (sections: A, B)` using `md::h2_headings`; their report rows get `inlined: false`.
- Overview (`overview: true`): title `# main · <space> (overview)`, table branch `(detached)`, plus the line
  `Read-only overview: real changes belong in a project: projectash new NAME REPO`. The caller passes no project layer.
- `pub fn repo_slug(url: &str) -> String`: `owner/repo` from `git@host:o/r(.git)`, `ssh://git@host[:port]/o/r(.git)`,
  `https://host/o/r(.git)` and `file:///…/o/r(.git)` (last two segments); anything else → the last segment.

## Tests (unit + insta snapshots next to the module)
`render_full_snapshot` (all four layers, two repos, three workflows) · `render_overview_snapshot` · `empty_sections_omitted` ·
`learnings_order_specific_first` · `workflow_specific_wins_and_reports_override` · `budget_references_global_then_space` ·
`report_lists_every_file_with_size` · `embedded_headings_demoted` · `repo_slug_table` (ssh, https ± `.git`, ssh:// with port, file).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-context-render`, worktree `../projectash-context-render`, target clone `/Users/ash/Projects/.projectash-target-context-render` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
