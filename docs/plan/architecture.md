# Architecture: decided once, every milestone builds on it
Read with SPEC §16. Changing anything here means editing this file in the same PR and saying why.
## Crate shape
- One binary crate, with no `allow(dead_code)`: code nothing calls is deleted (the M9 cleanup removed the last of it).
- Deps: M0 adds serde (derive), serde_json, toml, toml_edit, chrono (`serde`), anstyle; dev: tempfile, assert_cmd,
  predicates, insta. M6 adds clap_complete, M7 sha2, M8 ratatui + crossterm. No other milestone edits Cargo.toml.
- Commands: each handler is `pub fn <cmd>(app: &App, a: &<Cmd>Args) -> Result<()>`, or `(app)` if it takes no args. Args fields are
  `pub`, so setup can call other handlers. M0 writes the clap tree and the dispatch `match`, with every handler stubbed as
  `error::todo(..)`. Later milestones fill in bodies. Only command removals (M5 rename, M7 schedule) touch dispatch.

## Modules (owner milestone → public surface)
| module | owner | exposes |
|---|---|---|
| main.rs, cli.rs, error.rs, out.rs | M0 | dispatch; `Cli Globals Cmd *Args Scope Section ShellKind`; `Code Coded usage safety paused todo exit_code`; `Out Sym Tone table` |
| paths.rs, config.rs | M0 | `home expand contract config_file state_dir`; `Name`, the structs below, `read`, `edit` |
| locate.rs | M0 | `App Instance Space Located resolve`. Explicit flags resolve first; instance roots that don't exist are skipped during detection |
| ask.rs | M0 | `Ask`, `parse_pick()` |
| lock.rs | M0 | `brain(root)` → `<brain>/.git/projectash.lock`; `workspace(space, project)` → `<state>/locks/<space>/<project>.lock`; `config(&app.user_path)` → `config.lock` next to the resolved config file (every user-config write) |
| git.rs | M0 core, M1 mirrors | `run ok raw run_input par_map` (+ shared helpers: `clone_mirror mirror_config default_branch fetch rev count`; failures are a `GitError`, and `first_line(&e)` gives git's first stderr line for `failed: …` rows). Every call clears inherited `GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR GIT_NAMESPACE GIT_PREFIX GIT_CONFIG_PARAMETERS GIT_CONFIG_COUNT GIT_CONFIG_KEY_* GIT_CONFIG_VALUE_*` (GIT_CONFIG_GLOBAL and credentials stay). A one-caller git call stays in its caller as `git::run(dir, [..])` |
| brain.rs | M0 init (resumable)/instance/commit/write, M1 save, M2a layers, M2b inbox/budget | see Output section; `save(app, inst, msg) -> Result<Saved { committed, pushed }>` (prints nothing; the `save` command's handler is `save_cmd`) |
| builtin.rs | M0 (per-milestone sections) | `get(path)`, `dir(prefix)` over `src/builtin/**` |
| space.rs | M1 | `create(app, inst, name, root, owner, blueprint) -> Result<Space>`, `register_repo`, `ensure_mirrors` (returns each detected default) |
| sync.rs | M1, M5 update | `sync fetch_if_stale last_fetch record_fetch update` |
| blueprint.rs | M1 (`Blueprint`, `find` of built-ins, `substitute`, `apply`), M2a project kinds, M4 lookup + ls/save | |
| workspace.rs, context.rs | M2a (M2b done/overview) | `Project`, `NewSpec`, `spawn`, `Start`, `create`, `refresh`; `context::render` (pure) |
| model.rs, gh.rs, views.rs | M2b (M6 board/summary) | gather fns (explicit targets), `is_safe_to_remove`; `available run pr_for_branch` + PR cache; renderers |
| hooks.rs | M2a no-op seam, M7 | `run(app, space, Event, ws, project, repos)` |
| memory.rs M3 · setup.rs M4 · multi.rs M5 · shell.rs M0 prompt, M6 rest · doctor.rs gc.rs M7 · ui/ M8 | | |

Locking: lock order is brain → workspace, never the reverse. Anything that changes mirror membership (repo add/rm) or creates
worktrees for a space holds the brain lock and re-reads space.toml after acquiring it. There is no per-space lock.

## Core types (config.rs, locate.rs)
```rust
pub struct Name(String); // [a-z0-9][a-z0-9._-]*; FromStr/Deserialize validate; Display, Deref<str>, Ord, Serialize
impl Name { pub fn slug(s: &str) -> String }      // the parse error is "invalid name 'X' … (try 'x')"
// All structs: #[serde(default)] where SPEC shows a default; unknown keys ignored (team brains span versions).
pub struct UserConfig { pub default: Option<Name>, pub instances: BTreeMap<Name, String>, pub trust: BTreeMap<String, String> }
pub struct InstanceConfig { pub name: Name, pub default_space: Option<Name>, pub git: GitCfg, pub agents: AgentsCfg,
    pub sync: SyncCfg, pub update: UpdateCfg, pub pr: PrCfg, pub views: ViewsCfg, pub budget: BudgetCfg }
pub struct GitCfg { pub autocommit: bool /*true*/, pub push: bool }   pub struct SyncCfg { pub fetch_ttl_minutes: u32 /*15*/ }   pub struct AgentsCfg { pub open: String, pub skills_dirs: Vec<String> /*[".claude/skills"]*/ }   pub struct PrCfg { pub draft: bool /*true*/ }
pub struct UpdateCfg { pub strategy: Strategy /*Rebase*/, pub autostash: bool }   pub enum Strategy { Rebase, Merge } // lowercase
pub struct ViewsCfg { pub stale_days: u32 /*14*/, pub shortcut: String /*"pa"*/ }   pub struct BudgetCfg { pub rules_kb: u32 /*4*/, pub learnings_kb: u32 /*12*/, pub context_kb: u32 /*48*/ }
pub struct SpaceConfig { pub root: String, pub owner: String, pub branch_prefix: String,
    pub default_blueprint: String /*"fix"*/, pub repos: BTreeMap<Name, RepoConfig>, pub hooks: HooksCfg }
pub struct RepoConfig { pub url: String, pub default: String /*"main"*/, pub deps: Vec<Name>, pub partial: bool, pub submodules: bool /*true*/ }
pub struct HooksCfg { pub after_workspace: String, pub before_done: String, pub after_sync: String } // "" = none
pub struct ProjectConfig { pub name: Name, pub created: NaiveDate, pub blueprint: String, pub branch: String,
    pub forked_from: Option<Name>, pub issues: Vec<String>, pub repos: BTreeMap<Name, ProjectRepo> }
pub struct ProjectRepo { pub base: String /*remote branch name*/, pub branch: String /*resolved at claim time*/, pub pr: Option<u64> /*review*/ }
pub struct WorkspaceToml { pub instance: Name, pub space: Name, pub project: Name }
pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T>;   // missing/invalid → error naming the file
pub fn edit(path: &Path, f: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<()>) -> Result<()>;
// edit keeps comments, treats a missing file as an empty doc, and writes atomically. Use it for every write to an existing TOML.
// New files come from builtin templates. Brain files: the caller holds the BrainLock. The user config: the caller holds lock::config(&app.user_path).

pub struct App { pub g: Globals, pub out: Out, pub ask: Ask, pub cwd: PathBuf, pub user_path: PathBuf, pub user: UserConfig,
    loc: OnceCell<Located> }   // fill the cell with get()/set(); get_or_try_init is unstable
impl App { pub fn new(g: Globals) -> Result<App>; pub fn loc(&self) -> Result<&Located>;
    pub fn instance(&self) -> Result<&Instance>; pub fn space(&self) -> Result<&Space>;
    pub fn project_name(&self, explicit: Option<&Name>) -> Result<Name> }
pub struct Instance { pub name: Name, pub root: PathBuf /*canonical*/, pub cfg: InstanceConfig }
impl Instance { pub fn load(name: Name, root: PathBuf) -> Result<Self>; pub fn space_names(&self) -> Result<Vec<Name>>;
    pub fn space(&self, n: &Name) -> Result<Space>; pub fn inbox(&self) -> PathBuf }
pub struct Space { pub name: Name, pub dir: PathBuf /*<brain>/spaces/<s>*/, pub root: PathBuf /*expanded*/, pub cfg: SpaceConfig }
impl Space { pub fn mirror(&self, r: &Name) -> PathBuf; pub fn workspace(&self, p: &Name) -> PathBuf;
    pub fn project_dir(&self, p: &Name) -> PathBuf; pub fn projects(&self) -> Result<Vec<Name>> /*excl. _archive*/ }
pub struct Located { pub instance: Option<Instance>, pub space: Option<Space>, pub project: Option<Name>, pub workspace: Option<PathBuf> }
pub fn resolve(g: &Globals, cwd: &Path, user: &UserConfig, env_instance: Option<&str>) -> Result<Located>;
```

## model.rs (M2b creates; M6 appends the Board section; nobody else edits it)
```rust
pub enum GitOp { Rebase, Merge, CherryPick }   pub enum PrState { Open, Draft, Merged, Closed }   pub enum Checks { Passing, Failing, Pending, None }
pub struct Pr { pub number: u64, pub url: String, pub state: PrState, pub checks: Checks, pub head_oid: String }
pub struct RepoState { pub repo: Name, pub path: PathBuf, pub present: bool, pub branch: Option<String> /*None=detached*/,
    pub tip: String, pub base: String, pub ahead: u32, pub behind: u32, pub unpushed: Option<u32> /*None=detached or no origin/<branch>*/,
    pub local_only: u32 /*commits on HEAD not on any origin ref*/, pub in_review_ref: bool /*review project: HEAD in its own pr ref*/,
    pub dirty: u32, pub blockers: Vec<String> /*hidden index entries, submodule work*/, pub diverged: bool,
    pub merged: bool /*display only*/, pub op: Option<GitOp>, pub pr: Option<Pr> }
pub struct ProjectSummary { pub space: Name, pub name: Name, pub blueprint: String, pub created: NaiveDate,
    pub touched: DateTime<Utc>, pub notes_updated: Option<DateTime<Utc>>, pub repos: Vec<RepoState>,
    pub issues: Vec<String>, pub inbox: u32, pub update_paused: Option<Name>, pub stale: bool, pub merged: bool,
    pub assignment: Option<Assignment> }  // M10: notes.md ## Assignment, model/assignment.rs
// model/safety.rs (SPEC §7.6), called in this order by done and drop; gc --apply uses only the last:
pub enum Cleanup { Done, Drop }
pub fn is_safe_to_remove(s: &RepoState, by: Cleanup) -> Result<(), Vec<String>>; // the one check; review exception for Done only
pub fn recheck(s: &RepoState) -> Result<()>;                // after hooks: tip/branch/dirty/op/blockers unchanged, else exit 3
pub fn preserve(mirror: &Path, project: &Name, repo: &Name, path: &Path) -> Result<Option<String>>; // archive refs, before removal
pub fn delete_merged_branch(mirror: &Path, project: &Name, repo: &Name, branch: &str, base: &str) -> Result<bool>; // after a fetch
// M6: SpaceSummary { name, root, synced: Option<DateTime<Utc>>, repos: u32, projects: Vec<ProjectSummary>,
//     overlaps: Vec<Overlap> }  // M10
//     BrainHealth { root, inbox: u32, inbox_oldest: Option<NaiveDate>, import_batches: u32, over_budget: Vec<PathBuf>, unpushed: u32 }
//     Board { instance: Name, spaces: Vec<SpaceSummary>, brain: BrainHealth }
```
- `merged` (display and UX only): the PR for this branch and base is merged *and* its `head_oid == tip`, or the tip reached
  `origin/<base>` through a merge commit. Safe to remove: clean (strictly), nothing hidden, no op in progress, and (`merged` or
  `local_only == 0`, or `Done` with `in_review_ref`). Branches are deleted only by ancestry (`delete_merged_branch`).
- All model types derive `Serialize` (enums `kebab-case`). Gather fns take explicit targets (`&Instance`, `&Space`,
  `&Project`), never `app.loc()`, because the TUI gathers for whatever it highlights. Views are pure renderers, and `--json` serializes the same structs.
- TUI (M8, SPEC §11.6): it reads through these gather fns. Every action runs `current_exe()` with the exact argv shown in its
  footer (`-C <ws>` or the project name), on a worker thread that captures output. After the TUI's own confirm, it passes `-y`.

## Output, errors, commits
- `Out { color, ascii, quiet, json }`. color = the stream is a TTY, NO_COLOR is unset or empty, and TERM != dumb. ascii =
  PROJECTASH_ASCII=1, or the first non-empty of LC_ALL/LC_CTYPE/LANG is missing or lacks "UTF-8"/"utf8". `say` (stdout, silent
  with -q), `step` (stderr, before every network step), `warn`, `next(cmd)` (stdout `→ cmd`; not with -q/--json), `json`, `paint`.
- Symbols: ↑ `+`, ↓ `-`, ● `*`, ⇅ `!`, ✓ `ok`, ✗ `x`, → `->`, · `-`, — `-` (ASCII fallback after each). `table(rows)` pads
  by visible width (ANSI stripped), with two-space gaps.
- Stdout carries only the result (views, `path`, `--json`); everything else goes to stderr. Every `--json` output is one
  object: lists under a plural key, and views add `"next"`.
- Errors: main prints `error: {e:#}`. `exit_code` finds a `Coded` in the chain: Usage → 2, Safety → 3, Paused → 4, else 1.
  clap errors exit 2. A missing value on a non-interactive run is `usage("… pass --flag")`.
- Brain commits are `kind(scope): summary` (`space(artcraft): new`, `learn(repo:effectcraft): …`, `save: <msg>`), which `log` parses.
- `brain::write(&BrainLock, path, text)` (mkdir -p, then atomic_write) and `brain::commit(&BrainLock, &Instance, msg) -> Result<bool>`
  (refuses while the brain has a rebase or merge in progress; add -A; commit if anything is staged; no-op when autocommit=false).

## Test harness (tests/common/mod.rs, built in M0)
One integration test binary: `tests/cli.rs` = `mod common; mod cli { mod core; mod space; … }`, modules in `tests/cli/<name>.rs`.
M0 creates them all, empty except `core.rs`: core space workspace memory setup blueprint multi update views shell maint ui.
```rust
pub struct Env { pub tmp: TempDir, pub root: PathBuf /*canonicalized; macOS /var → /private/var*/, pub home: PathBuf }
impl Env {
  pub fn new() -> Env;                      // home/, bin/, remotes/, gh/; home/.gitconfig (user, init.defaultBranch=main,
                                            // protocol.file.allow=always); bin/git → symlink to the real git; bin/gh stub
  pub fn cmd(&self) -> assert_cmd::Command;            // env_clear + HOME, PATH=<root>/bin, XDG_CONFIG_HOME, XDG_STATE_HOME,
                                                       // PROJECTASH_CONFIG, LANG=en_US.UTF-8, NO_COLOR=1, TERM=dumb,
                                                       // GIT_CONFIG_NOSYSTEM=1, GIT_EDITOR=true, GH_STUB_DIR; cwd = home
  pub fn run(&self, args: &[&str]) -> String;  pub fn run_in(&self, dir: &Path, args: &[&str]) -> String; // assert ok → stdout
  pub fn fail(&self, args: &[&str], code: i32) -> String;  pub fn git(&self, dir: &Path, args: &[&str]) -> String; // → stderr; panics
  pub fn remote(&self, name: &str) -> String;          // bare remotes/<name>.git (uploadpack.allowFilter) with 1 commit on main; file:// URL
  pub fn commit_to(&self, remote: &str, branch: &str, file: &str, text: &str) -> String; // via scratch clone; returns sha
  pub fn gh(&self, args_prefix: &str, stdout: &str, code: i32);  pub fn gh_calls(&self) -> Vec<String>;  pub fn no_gh(&self);
  pub fn redact(&self, s: &str) -> String;             // root → <ROOT>, today → <DATE>
}
```
PATH is only `<root>/bin`, so the real gh (in /usr/bin on CI) can't leak in. Test hooks and `run` commands use absolute paths
(`/bin/sh`) or shell builtins. The gh stub sets PATH=/usr/bin:/bin, appends `$*` to `calls.log`, and answers from the first
`responses/NNN.args` prefix match (`.out`, `.code`). No match exits 1.

## Concurrency plan
Waves, each merged before the next: **A** M0 → **B** M1 → **C** M2a then M2b → **D** M3 ∥ M4 ∥ M5 ∥ M6 ∥ M7 → **E** M8 ∥ M9,
then the M9 dead-code cleanup last. Wave D/E agents work in `git worktree add ../projectash-mN -b mN-<slug>`, with
CARGO_TARGET_DIR set to an APFS clone (`cp -cR /Users/ash/Projects/.projectash-target /Users/ash/Projects/.projectash-target-mN`),
so builds stay warm and never wait on one cargo lock. Delete the clone after merge.

Wave D ownership (files a milestone may create or edit; everything else is read-only to it):
| M | owns | shared-file edits allowed |
|---|---|---|
| M3 memory | memory.rs, src/builtin/{brain,memory}/**, tests/cli/memory.rs | builtin.rs M3 section, docs/json.md M3, `TriageArgs`, brain.rs `init` only |
| M4 setup | setup.rs, blueprint.rs, src/builtin/blueprints/basic/**, tests/cli/{setup,blueprint}.rs | `SetupArgs`/`Repo{Import,Create}Args`/`Blueprint*Args`, builtin.rs M4 section, docs/json.md M4 |
| M5 across | sync.rs, multi.rs, gh.rs, tests/cli/{multi,update}.rs | its own Args, rename removal (cli/main/workspace.rs), `drop` body in workspace.rs, docs/json.md M5 |
| M6 views | views.rs, shell.rs, model.rs (Board), docs/json.md conventions + M6, tests/cli/{views,shell}.rs | Cargo.toml (+clap_complete) |
| M7 maint | hooks.rs, doctor.rs, gc.rs, tests/cli/maint.rs | Cargo.toml (+sha2), schedule removal (cli/main/schedule.rs), docs/json.md M7 |

Shared hot spots merge cleanly because M0 pre-creates dispatch, the clap tree, every test module file and the builtin.rs
sections, and M2b creates docs/json.md with one heading per milestone. model.rs, git.rs, brain.rs, workspace.rs and
tests/common/mod.rs are frozen in wave D, apart from the exceptions in the table. Cargo.lock conflicts: take main's, then run `cargo check`.
SPEC edits in wave D touch only the milestone's own sections, plus lines appended to §22.
