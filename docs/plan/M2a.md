# M2a: Workspaces and agent context
Branch `m2a-workspaces`, PR `feat(m2a): new, open, add, path, context`. Starts from main with M1 merged. Read AGENTS.md,
docs/plan/architecture.md, SPEC §4.4, §4.6, §7.2, §9.3 (project blueprints), §10.1–10.3, §13, §19. About 30 minutes.
M2b (status, ls, done, main, sync refresh) follows right after. Hooks get only the call seam here (M7 implements them).

## Goal
`projectash new fix-x app --deps` builds a workspace folder of worktrees with a generated AGENTS.md, which any agent can be
pointed at. `open` rebuilds and launches it, `add` grows it, `path` finds it, and `context` regenerates or explains it.

## Files
- workspace.rs: handlers `new`, `open`, `add`, `path`, `context`, plus
  `pub struct Project { pub name: Name, pub dir: PathBuf, pub ws: PathBuf, pub cfg: ProjectConfig }`,
  `impl Project { pub fn load(space: &Space, name: &Name) -> Result<Project> }` (unknown → lists projects, `→ projectash ls`),
  `pub enum Start { Base, At(String) /*fork*/, Pr(u64) /*review*/, Existing /*rebuild of a fork: the branch must exist*/ }`,
  `pub struct NewSpec { pub name: Name, pub repos: Vec<Name>, pub blueprint: Blueprint, pub branch: Option<String>,
  pub bases: BTreeMap<Name, String> /*missing → repo default*/, pub starts: BTreeMap<Name, Start>, pub forked_from: Option<Name>, pub extra_vars: Vec<(String,
  String)>, pub reuse_branch: bool }`, `pub fn spawn(app: &App, inst: &Instance, space: &Space, spec: &NewSpec) -> Result<Project>`
  (steps 3–6 of `new`; M5's fork and review call it),
  `pub fn create(app, space, p: &Project, repos: &[(Name, Start)], reuse_branch: bool) -> Vec<(Name, Result<()>)>`,
  `pub fn refresh(app: &App, inst: &Instance, space: &Space, p: &Project) -> Result<()>`.
- context.rs (pure): `ContextInput`, `Rendered { text: String, report: Vec<Explain> }`, `render(&ContextInput) -> Rendered`.
- brain.rs: `LayerId { Global, Space(Name), Repo(Name), Project }`, `Doc { path, text }`, `Workflow { name, description, dir }`,
  `Layer { id, rules: Option<Doc>, learnings: Option<Doc>, workflows: Vec<Workflow> }`,
  `pub fn layers(inst: &Instance, space: &Space, repos: &[Name], project: Option<&Project>) -> Result<Vec<Layer>>` (general → specific).
- blueprint.rs (M1 made `Blueprint`, `find`, `substitute`, `apply`): add project accessors on `Blueprint`: `repos()`,
  `ask_repos()`, `deps()`, `branch()` (default `{{name}}`), `open()`.
- hooks.rs (new; M7 fills it in): `pub enum Event { AfterWorkspace, BeforeDone, AfterSync }`,
  `pub fn run(app: &App, space: &Space, event: Event, ws: &Path, project: &Name, repos: &[Name])`. For now it does nothing. Call it where §4.3 says.
- cli.rs: add `--reuse-branch` to `AddArgs`.
- src/builtin/blueprints/{fix,feature,review,explore}/: blueprint.toml (`kind = "project"`) + notes.md (§19 headings; review
  seeds `{{pr_title}}`, `{{pr_author}}`, `{{pr_url}}`). Fix: `open = true`. Feature: `deps = true`, `ask_repos = true`.
  Register them in builtin.rs's M2 section. Then tests/cli/workspace.rs.

## 1. new [NAME] [REPO…] [--blueprint B] [--deps] [--branch BR] [--base REF] [--open] [--reuse-branch] (§7.2, §9.3)
1. `bp = find(inst, Some(space), B or space.default_blueprint)` with kind `project`. NAME comes from the arg, else
   `ask.text("project name", "", "NAME")`. Reject `main` and any name whose project dir or workspace exists (`error::usage`).
2. Repos = `bp.repos()` ∪ REPO…. If there are none and the run is interactive, `ask.pick_many` over the space's repos; still none
   → `usage("no repos; pass REPO…")`. Unknown repos error with the list. With `--deps` or `bp.deps()`, add transitive deps
   (registration order, no duplicates). Then `spawn`.
3. `spawn`: `fetch_if_stale`. Base per repo = `bases[r]` (`new --base` fills every repo), else the repo's `default`. It's a **remote branch name**: after
   the fetch, `origin/<base>` must exist (else error naming the repo and `→ projectash sync`). Branch per repo =
   `branch_prefix` + (`--branch`, else `substitute(bp.branch(), vars)`), **resolved now and written into project.toml as
   `[repos.<r>] base, branch`** (plus `pr` for `Start::Pr`). vars: name, space, date, branch, repos, owner, plus `extra_vars`.
4. Locks: the BrainLock first (re-read space.toml after acquiring it), then `lock::workspace(space, name)`. Write project.toml
   (`toml::to_string`) and `apply` the blueprint into the project dir (`notes.md` = `# <name>\n` if the blueprint had none). Run
   `create` (still under the brain lock, so a concurrent `repo rm` can't remove a mirror mid-create), then `refresh`. Commit
   `new(<name>): <bp>, N repos`. Release both locks, then `hooks::run(AfterWorkspace)`.
5. A failed repo is reported and makes the exit 1, with `→ projectash open <name>`. Nothing is rolled back.
6. Output: rows `app  fix-x  new from origin/main` / `tracking origin/fix-x` / `reused local branch`, then `workspace ~/…/work/fix-x`.
   Launch if `--open`, or if `bp.open()`, the run is interactive and `agents.open` is set. Next: `→ projectash open fix-x`, or
   `→ cd $(projectash path fix-x)` with no opener.

## 2. create (sequential per repo; §7.2 step 3). The caller holds the brain lock.
Skip a repo whose `<ws>/<repo>` exists, and never touch it. A missing mirror errors (`→ projectash sync`). Run `git worktree prune` on
the mirror first (a deleted folder otherwise blocks re-adding). Take `b` from project.toml. For `Start::Pr(n)`, first run
`git fetch origin +refs/pull/<n>/head:refs/projectash/pr/<n>` in the mirror.
- local `refs/heads/b` exists: refuse unless `reuse_branch` (`branch b already exists in <mirror>; pass --reuse-branch or
  choose --branch`). With reuse: `git worktree add <path> <b>`.
- else, if `origin/<b>` exists: `git worktree add --track -b <b> <path> origin/<b>` (resuming, e.g. from another machine).
- else, by start: `Base` → `origin/<base>`; `At(rev)` → rev; `Pr(n)` → `refs/projectash/pr/<n>`; `Existing` → error
  `missing source for <repo>: branch <b> is neither local nor on origin`. Run `git worktree add -b <b> <path> <start>`, then set
  `branch.<b>.remote origin` and `branch.<b>.merge refs/heads/<b>`.
- Then if `submodules` and `<path>/.gitmodules` exists: `step(…)` and `git submodule update --init --recursive`.

## 3. refresh: workspace files (§4.6)
`.projectash/workspace.toml`; absolute symlinks `.projectash/notes.md` → the brain notes.md and `.projectash/brain` → the brain
root (replace any symlink that points elsewhere). Atomically write `AGENTS.md`; `CLAUDE.md` → `AGENTS.md`. Skills: for each
`agents.skills_dirs` entry, `<ws>/<dir>/<wf>` → the winning workflow dir. Remove symlinks there that point into the brain but
are no longer wanted. Never delete real files: warn and skip.

## 4. context.rs render (§10.2, pure; insta snapshot)
- Input: project, space, contracted brain path, the repo table (folder, `owner/repo` slug from the URL, branch, base), the space's
  repo names, layers, skills_dirs[0], budget bytes, `overview: bool` (M2b uses it).
- Output, in §10.2's order: the generated comment; `# <project> · <space>`; the workspace paragraph; the table; the repo-rules
  sentence; `## Working with projectash` (§10.2 bullets as a const; the ask-before list is `push, pr, done, drop, repo create,
  setup`); `## Rules` (general → specific); `## Learnings` (specific → general); `## Workflows` (`- \`name\`: description
  (skill: <dir>/<name>)`). Headings: `### Global`, `### Space: s`, `### Repo: r`, `### Project`. Omit empty `##` sections.
- Embedding a file: drop a first-line `# ` title and demote the other ATX headings by two levels (max six; a later `# ` counts as `##`), so a file's `##` sits right under `### <layer>` and nothing climbs above `####`, skipping fenced code. A fence left open at the end of the file is closed with the same marker.
  Project learnings = the body of notes.md's `## Learnings`.
- Workflows: global + space + the project's repos + project. The more specific layer wins a clash, and the report records it.
  Frontmatter `name:`/`description:` sit between leading `---` lines; name defaults to the folder name.
- Budget: over `context_kb`, replace global learnings, then space learnings, with `See <path> (sections: A, B)`. The report
  marks every file inlined or referenced, with its size.

## 5. open [NAME] [--with CMD], add REPO… [--deps] [--reuse-branch], path [NAME], context [--print|--explain]
- `open`: `Project::load` → brain lock → workspace lock → `create` (every repo, `reuse_branch = true`, start: `pr` set →
  `Pr(n)`, `forked_from` set → `Existing`, else `Base`) → `refresh`. Launch with `--with`, else `agents.open`, through a quote-aware
  splitter (`'…'`, `"…"`, no shell). Replace `{path}`, or append the path if no arg has it. Run it directly, wait, and warn on
  non-zero. With no opener: print the path on stdout + `→ set agents.open in <brain>/projectash.toml, or pass --with CMD`. M2b wires `open main`.
- `add`: needs a project. Skip repos already in it. With `--deps`, add deps too. Validate the base like `new`. Resolve each
  branch now (`branch_prefix + cfg.branch`), with the same collision policy as `new` (refuse an existing local branch
  unless `--reuse-branch`). Locks as in `new`: `config::edit` the project.toml rows, `create`, `refresh`, then commit `add(<p>): a, b`. Then the hook.
- `path`: stdout only. NAME → that workspace (`main` → `<root>/work/main`); else the current project's; else the space root. If
  the folder is missing, warn on stderr (`→ projectash open NAME`) and still print the path.
- `context`: needs a workspace (else `no workspace here; cd into one or pass -C`). No flag: `refresh` and `wrote <ws>/AGENTS.md
  (12 KB)`. `--print`: render to stdout, write nothing. `--explain`: a table `layer  part  path  size  inlined|referenced`, then
  `workflow <name>  <layer>  (overrides <layer>)`, then `total N KB of M KB`.

## 6. Tests
tests/cli/workspace.rs (`Env::space`): `new_creates_workspace` (worktree on `fix-x`, `branch.fix-x.merge`, workspace.toml,
symlinks, CLAUDE.md, the AGENTS.md row, project.toml with `branch`/`base` per repo, fix notes headings, brain commit) ·
`new_with_deps` · `new_tracks_existing_remote_branch` · `new_refuses_local_branch_then_reuse` · `new_rejects_main_and_duplicate`
· `new_without_repos_noninteractive_exits_2` · `new_applies_branch_prefix_and_base` · `new_rejects_unknown_base` ·
`new_inits_submodules` · `add_from_inside_workspace` · `add_refuses_existing_local_branch` · `open_rebuilds_deleted_worktree`
· `open_rebuilds_review_from_pr_ref` (hand-write `pr = 7` + push `refs/pull/7/head`) · `open_fork_missing_source_errors` ·
`open_with_runs_command` (`--with '/usr/bin/touch {path}/opened'`) · `open_without_opener_prints_path` · `path_variants` ·
`context_layers_in_order` · `context_explain_lists_files` · `context_budget_references_global_learnings` · `workflow_specific_layer_wins`.
Unit: render snapshot, heading demotion with a fence, command splitter, `owner/repo` slug (ssh, https, file).

## Done when
- The AGENTS.md check commands and `cargo check --no-default-features` pass, and CI is green.
- Smoke (M0 HOME + M1 remote): `p init && p space new demo --root "$T/code" && p repo add file://$T/libs.git && p new fix-x libs`
  → `libs  fix-x  new from origin/main` + `workspace ~/code/work/fix-x` · `head -3 $T/code/work/fix-x/AGENTS.md` shows
  `# fix-x · demo` · `p context --explain -C $T/code/work/fix-x` lists `Global  rules` · `p path fix-x` prints the folder.
- Report as in M0. Also state the final `NewSpec`/`spawn`/`create`/`Start` signatures, because M5 depends on them.
