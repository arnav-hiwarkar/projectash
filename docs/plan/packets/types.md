# types: shared plain-data types
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(model): shared plain-data types`

## Goal
Land the plain structs and enums every pure packet consumes, so renderers can be built before any gathering exists.

## Read
docs/plan/architecture.md "model.rs" and "Core types" (binding); M2a.md "Files" (brain.rs layer types, `Project`);
M6.md §1 (Board types); M7.md §1 (event names); SPEC §4.4, §4.6.

## Owns
- src/model.rs (new): types only. End the file with two marker comments: `// --- gather (packet: state)` and `// --- M6: Board`
  (put the Board types *above* that second marker is fine; the marker is where `board` adds its gather fn).
- src/brain/layer.rs (new), src/views/fmt.rs (new), src/hooks.rs (new: the no-op seam).
- workspace.rs: `Project` and `Project::load` only, placed above the handler stubs.
- Mod lines: main.rs `mod hooks; mod model;`; brain.rs `pub mod layer; pub use layer::{Doc, Layer, LayerId, Workflow};`;
  views.rs `pub mod fmt;`.

## Provides
- model.rs, exactly as architecture.md lists: `GitOp`, `PrState`, `Checks`, `Pr`, `RepoState`, `ProjectSummary`, `SpaceSummary`,
  `BrainHealth`, `Board`. Derive `Debug, Clone, PartialEq, Serialize`; enums `#[serde(rename_all = "kebab-case")]`.
  `Pr`, `PrState`, `Checks` also derive `Deserialize` (the PR cache stores them). No functions here: `is_safe_to_remove`
  and the gather fns belong to the `state` packet.
- brain/layer.rs: `enum LayerId { Global, Space(Name), Repo(Name), Project }` with `fn heading(&self) -> String`
  (`Global`, `Space: s`, `Repo: r`, `Project`) and `fn label(&self) -> String` (`global`, `space:s`, `repo:r`, `project`);
  `struct Doc { path: PathBuf, text: String }`; `struct Workflow { name: String, description: String, dir: PathBuf }`;
  `struct Layer { id: LayerId, rules: Option<Doc>, learnings: Option<Doc>, workflows: Vec<Workflow> }`. Derive Debug, Clone, PartialEq.
- workspace.rs: `pub struct Project { pub name: Name, pub dir: PathBuf, pub ws: PathBuf, pub cfg: ProjectConfig }`;
  `impl Project { pub fn load(space: &Space, name: &Name) -> Result<Project> }`: `dir = space.project_dir(name)`,
  `ws = space.workspace(name)`, `cfg = config::read(dir/project.toml)`. A missing project errors
  `no project '<n>' in space <s> (projects: a, b) → projectash ls`.
- views/fmt.rs: `pub fn age(then: DateTime<Utc>, now: DateTime<Utc>) -> String`: under 1 h → `Nm` (min 0m), under 1 day →
  `Nh`, else `Nd`. A `then` in the future renders `0m`.
- hooks.rs: `pub enum Event { AfterWorkspace, BeforeDone, AfterSync }` with `fn key(self) -> &'static str`
  (`after_workspace`, `before_done`, `after_sync`); `pub fn run(app: &App, space: &Space, event: Event, ws: &Path,
  project: &Name, repos: &[Name])` with an empty body and the comment `// packet hooks (M7) implements this`.

## Consumes
`config::{Name, ProjectConfig}`, `locate::{App, Space}`, `config::read`, chrono, serde.

## Tests (unit, in the files above)
`model_json_shape` (insta JSON snapshot of a filled `ProjectSummary`: snake_case fields, kebab enums) · `pr_round_trip`
(serde_json) · `age_table` (0m, 59m, 1h, 23h, 1d, 6d, future) · `layer_heading_and_label` · `project_load_ok` and
`project_load_unknown_lists_projects` (tempdir with a hand-written project.toml; build `Space` directly).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-types`, worktree `../projectash-types`, target clone `/Users/ash/Projects/.projectash-target-types` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
