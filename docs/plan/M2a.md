# M2a: Workspaces and agent context
Branch `m2a-workspaces`, PR `feat(m2a): new, open, add, path, context`. Starts from main with M1 merged. Read AGENTS.md,
docs/plan/architecture.md, SPEC §4.4, §4.6, §7.2, §9.3 (project blueprints), §10.1–10.3, §13, §19 (project blueprints).
About 30 minutes. M2b (status, ls, done, main, sync refresh) follows right after it. Hooks are deferred: this
milestone adds only the call seam.

## Goal
`projectash new fix-x app --deps` builds a workspace folder of worktrees with a generated AGENTS.md, which any agent can
be pointed at. `open` rebuilds and launches it, `add` grows it, `path` finds it, and `context` regenerates or explains it.

## Files
- workspace.rs: handlers `new`, `open`, `add`, `path`, `context`. Plus:
  `pub struct Project { pub name: Name, pub dir: PathBuf, pub ws: PathBuf, pub cfg: ProjectConfig }`,
  `impl Project { pub fn load(space: &Space, name: &Name) -> Result<Project> }` (an unknown name lists the projects, `→ projectash ls`),
  `pub fn branch_for(space: &Space, p: &Project, repo: &Name) -> String` (the per-repo override, else `branch_prefix + cfg.branch`),
  `pub enum Start { Base, At(String) }` (where a *new* branch starts: `origin/<base>`, or a given rev that fork uses),
  `pub fn create(app: &App, space: &Space, p: &Project, repos: &[(Name, Start)], reuse_branch: bool) -> Vec<(Name, Result<()>)>`,
  `pub fn refresh(app: &App, inst: &Instance, space: &Space, p: &Project) -> Result<()>` (writes .projectash files, symlinks, skills, AGENTS.md).
- context.rs (pure): `ContextInput`, `Rendered { text: String, report: Vec<Explain> }`, `render(&ContextInput) -> Rendered`.
- brain.rs: `LayerId { Global, Space(Name), Repo(Name), Project }`, `Doc { path, text }`, `Workflow { name, description,
  dir }`, `Layer { id, rules: Option<Doc>, learnings: Option<Doc>, workflows: Vec<Workflow> }`, and
  `pub fn layers(inst: &Instance, space: &Space, repos: &[Name], project: Option<&Project>) -> Result<Vec<Layer>>` (general → specific).
- blueprint.rs: `Blueprint { name, kind, description, repos: Vec<Name>, ask_repos, deps, branch, open, files: Vec<(PathBuf, String)> }`,
  `pub fn find(inst: &Instance, space: &Space, name: &str) -> Result<Blueprint>` (built-ins only now; M4 adds the space →
  global → path lookup inside `find`), `pub fn apply(_l: &BrainLock, bp: &Blueprint, dest: &Path, vars: &[(&str, &str)]) -> Result<()>`
  (writes every file except blueprint.toml through `substitute`).
- hooks.rs (new; M7 fills it in): `pub fn run(app: &App, space: &Space, event: Event, ws: &Path, project: &Name, repos: &[Name])` with
  `enum Event { AfterWorkspace, BeforeDone, AfterSync }`. For now it does nothing. Call it where §4.3 says.
- src/builtin/blueprints/{fix,feature,review,explore}/: blueprint.toml + notes.md (§19 headings; review seeds
  `{{pr_title}}`/`{{pr_url}}`). Fix: `open = true`. Feature: `deps = true`, `ask_repos = true`. Explore: notes only.
  Register them in builtin.rs's M2 section.
- tests/cli/workspace.rs.

## 1. new [NAME] [REPO…] [--blueprint B] [--deps] [--branch BR] [--base REF] [--open] [--reuse-branch] (§7.2, §9.3)
1. `bp = find(--blueprint or space.default_blueprint)`. NAME comes from the arg, else `ask.text("project name", "", "NAME")`.
   Reject `main` and any name whose project dir or workspace dir already exists (use `error::usage`).
2. Repos = `bp.repos` ∪ REPO…. If there are none and the run is interactive, use `ask.pick_many` over the space's repos;
   if still none, `usage("no repos; pass REPO…")`. Unknown repos error with the space's list. With `--deps` or `bp.deps`,
   add transitive `deps` (registration order, no duplicates). Base = `--base`, else the repo's `default`.
3. `branch = --branch`, else `substitute(bp.branch, vars)`. vars: name, space, date (today), branch, repos (comma list), owner.
4. `sync::fetch_if_stale`. Under the BrainLock: write project.toml (fresh file, `toml::to_string`), `apply` the blueprint
   into the project dir (create `notes.md` as `# <name>\n` if the blueprint had none), and commit `new(<name>): <bp>, N repos`.
5. Take the WorkspaceLock, run `create`, then `refresh`, then `hooks::run(AfterWorkspace)`. A failed repo is reported and makes
   the exit 1, with `→ projectash open <name>` (open rebuilds what's missing). Nothing is rolled back.
6. Output: one row per repo, `app  fix-x  new from origin/main` / `tracking origin/fix-x` / `reused local branch`; then
   `workspace ~/…/work/fix-x`. Launch if `--open`, or if `bp.open` and the run is interactive and `agents.open` is set.
   Next: `→ projectash open fix-x`, or `→ cd $(projectash path fix-x)` when no opener is configured.

## 2. create (one repo at a time, sequentially; §7.2 step 3)
Skip a repo whose `<ws>/<repo>` already exists, and never touch it. Error if the mirror is missing (`→ projectash sync`). Run
`git worktree prune` on the mirror first, because a deleted folder otherwise blocks re-adding it. Then, with `b = branch_for(…)`:
- local `refs/heads/b` exists: refuse unless `reuse_branch` (`branch b already exists in <mirror>; pass --reuse-branch or
  choose --branch`). With reuse: `git worktree add <path> <b>`.
- else, if `refs/remotes/origin/b` exists: `git worktree add --track -b <b> <path> origin/<b>` (resuming work, e.g. from another machine).
- else: `git worktree add -b <b> <path> <start>` (`origin/<base>` or `Start::At`), then `git config branch.<b>.remote origin`
  and `branch.<b>.merge refs/heads/<b>`.
- Then if `submodules` and `<path>/.gitmodules` exists: `step(…)` and `git submodule update --init --recursive`.
`open` and `add` call `create` with `reuse_branch = true`: an existing local branch there is the project's own.

## 3. refresh: workspace files (§4.6)
`.projectash/workspace.toml` (instance, space, project); symlinks `.projectash/notes.md` → the brain notes.md and
`.projectash/brain` → the brain root (absolute; replace a symlink that points elsewhere). Atomically write `AGENTS.md`, and make
`CLAUDE.md` → `AGENTS.md` an absolute symlink. Skills: for each `agents.skills_dirs` entry, make `<ws>/<dir>/<wf>` → the
winning workflow dir. Remove symlinks there that point into the brain but are no longer wanted. Never delete real files: when
one is in the way, warn and skip.

## 4. context.rs render (§10.2, pure; snapshot-tested with insta)
- Input: project name, space name, brain path (already contracted), a repo table (folder, `owner/repo` slug from the URL, branch,
  base), the space's repo names, layers, skills_dirs[0], budget bytes.
- Output, exactly in §10.2's order: the generated-file comment; `# <project> · <space>`; the workspace paragraph; the table; the
  repo-rules sentence; `## Working with projectash` (the §10.2 bullets as a const); `## Rules` with general → specific
  sections; `## Learnings` with specific → general sections; `## Workflows` (`- \`name\`: description (skill: <dir>/<name>)`).
  Headings: `### Global`, `### Space: s`, `### Repo: r`, `### Project`. Omit any `##` section that would be empty.
- Embedding a file: drop a first-line `# ` title and demote the remaining ATX headings by three levels (`##` → `#####`, capped
  at six), skipping fenced code. Project learnings = the body of notes.md's `## Learnings`; notes are not otherwise inlined.
- Workflows: global + space + the project's repos + project. A more specific layer wins a name clash, and the report records
  which one won. Frontmatter `name:`/`description:` sit between leading `---` lines, and `name` defaults to the folder name.
- Budget (§10.2): if the text exceeds `budget.context_kb`, replace global learnings, then space learnings, with
  `See <path> (sections: A, B)`, using its `## ` headings. The report marks every file inlined or referenced, with its size.

## 5. open [NAME] [--with CMD], add REPO… [--deps], path [NAME], context [--print|--explain]
- `open`: `project_name` → `Project::load` → WorkspaceLock → `create` (all repos, reuse) → `refresh`. Launch with `--with`, else
  `agents.open`. Split the command with a tiny quote-aware splitter (`'…'`, `"…"`, no shell) and replace `{path}` in each arg,
  appending the path if no arg contains `{path}`. Run it directly, wait, and warn (don't fail) on non-zero. With no opener:
  print the path to stdout, then `→ set agents.open in <brain>/projectash.toml, or pass --with CMD`. Wire up `open main` in M2b.
- `add`: needs a project. Skip repos already in it (`app already in fix-x`). With `--deps`, add their deps too. Under the
  BrainLock: add `[repos.<r>] base = <default>` with `config::edit`, then commit `add(<p>): a, b`. Then
  `create` → `refresh` → hook. Output and next are like `new`'s.
- `path`: print to stdout only. NAME given: that workspace (`main` → `<root>/work/main`). Else the current project's
  workspace, else the space root. If the folder is missing, warn on stderr (`→ projectash open NAME`) but still print the path.
- `context`: needs a workspace (else `no workspace here; cd into one or pass -C`). With no flag: `refresh`, then
  `wrote <ws>/AGENTS.md (12 KB)`. `--print`: render to stdout and write nothing. `--explain`: print the report as a table
  `layer  part  path  size  inlined|referenced`, then `workflow <name>  <layer>  (overrides <layer>)`, then `total N KB of M KB`.

## 6. Tests
Integration (tests/cli/workspace.rs, using `Env::space`): `new_creates_workspace` (worktree on branch `fix-x`,
`branch.fix-x.merge`, workspace.toml, both symlinks, CLAUDE.md, AGENTS.md table row, project.toml, notes.md headings from
fix, brain commit) · `new_with_deps` · `new_tracks_existing_remote_branch` (`commit_to` on branch `x` first) ·
`new_refuses_local_branch_then_reuse` · `new_rejects_main_and_duplicate` · `new_without_repos_noninteractive_exits_2` ·
`new_applies_branch_prefix_and_base` · `new_inits_submodules` · `add_from_inside_workspace` · `open_rebuilds_deleted_worktree`
(`rm -rf` one repo folder) · `open_with_runs_command` (`--with '/usr/bin/touch {path}/opened'`) · `open_without_opener_prints_path`
· `path_variants` · `context_layers_in_order` (rules, learnings and workflows written into all four layers; assert section
order) · `context_explain_lists_files` · `context_budget_references_global_learnings` (`context_kb = 1`) ·
`workflow_specific_layer_wins` (symlink target).
Unit: context render insta snapshot (fixed input), heading demotion with a code fence, `branch_for`, command splitter,
`owner/repo` slug for ssh, https and file URLs.

## Done when
- The AGENTS.md check commands and `cargo check --no-default-features` pass, and CI is green.
- Smoke (the scratch HOME from M0.md and the remote seeded as in M1.md): `p init && p space new demo --root "$T/code" &&
  p repo add file://$T/libs.git && p new fix-x libs` → row `libs  fix-x  new from origin/main` + `workspace ~/code/work/fix-x` ·
  `head -3 $T/code/work/fix-x/AGENTS.md` shows the generated comment and `# fix-x · demo` · `p context --explain -C
  $T/code/work/fix-x` lists `Global  rules  ~/projectash/global/rules.md` · `p path fix-x` prints the folder.
- Report as in M0. Also state the final `create`/`Start` signatures, because M5's fork and review depend on them.
