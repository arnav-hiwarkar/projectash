# Architecture: decided once, every milestone builds on it
Read this with SPEC §16. Changing anything here means editing this file in the same PR and saying why.

## Crate shape
- One binary crate. `main.rs` carries `#![allow(dead_code)]` until the final M9 cleanup removes it and deletes leftovers.
- Deps: M0 adds serde (derive), serde_json, toml, toml_edit, chrono (`serde`), anstyle; dev: tempfile, assert_cmd,
  predicates, insta. M2 adds sha2, M6 clap_complete, M8 ratatui + crossterm. No other milestone edits Cargo.toml.
- Commands: each handler is `pub fn <cmd>(app: &App, a: &<Cmd>Args) -> Result<()>`, or `(app)` if it takes no args.
  M0 writes the whole clap tree and the whole dispatch `match` in main.rs, with every handler stubbed in
  its owning module as `error::todo("status")`. Later milestones fill in bodies and do not touch dispatch.

## Modules (owner milestone → public surface)
| module | owner | exposes |
|---|---|---|
| main.rs | M0 | parse → apply `-C` → `prompt` fast path → `App::new` → dispatch → `error::exit_code` |
| cli.rs | M0 | `Cli`, `Globals`, `Cmd`, one `*Args` per command, `Scope`, `Section`, `ShellKind` (value types parse in clap) |
| error.rs | M0 | `Code`, `Coded`, `usage()`, `safety()`, `paused()`, `todo()`, `exit_code()` |
| out.rs | M0 | `Out`, `Sym`, `Tone`, `table()` |
| paths.rs | M0 | `home()`, `expand(&str)`, `contract(&Path)`, `config_file()`, `state_dir()` |
| config.rs | M0 | `Name` + every serde struct below, `read()`, `edit()` |
| locate.rs | M0 | `App`, `Instance`, `Space` (layout methods), `Located`, `resolve()` |
| ask.rs, lock.rs | M0 | `Ask`, `parse_pick()`; `BrainLock`, `WorkspaceLock`, `ConfigLock`, `brain(root)`, `workspace(space, project)`, `config(user_path)` |
| git.rs | M0 core, M1 mirrors, M2 worktrees/state | `run`, `ok`, `status` (exit status + raw stdout), `run_input`, `par_map`, then shared helpers. Every call clears GIT_DIR, GIT_WORK_TREE, GIT_INDEX_FILE, GIT_OBJECT_DIRECTORY, GIT_ALTERNATE_OBJECT_DIRECTORIES, GIT_COMMON_DIR, GIT_PREFIX. A git call with one caller stays in that caller as `git::run(dir, [..])` |
| brain.rs | M0 init/instance/commit/write, M1 save, M2 inbox/layers/budget | see Output section |
| builtin.rs + src/builtin/** | M0 (sections per milestone) | `get(path) -> Option<&'static str>`, `dir(prefix)` |
| space.rs | M1 | space new/ls, repo add/ls/rm, `ensure_mirrors()` |
| sync.rs | M1 sync + fetch state, M5 update | `sync`, `fetch_if_stale`, `last_fetch`, `record_fetch`, `update` |
| blueprint.rs | M1 `substitute`, M2 built-ins/apply, M4 user/path + ls/save | |
| workspace.rs context.rs gh.rs model.rs views.rs | M2 (M6 adds board/summary to views.rs, model.rs) | |
| memory.rs M3 · setup.rs M4 · multi.rs M5 (run/push/pr/fork/review) · shell.rs M0 prompt, M6 rest · doctor/gc/schedule.rs M7 · ui/ M8 | | |

## Core types (config.rs, locate.rs)
```rust
pub struct Name(String); // [a-z0-9][a-z0-9._-]*; FromStr/Deserialize validate; Display, Deref<str>, Ord, Serialize
impl Name { pub fn slug(s: &str) -> String }      // the parse error is "invalid name 'X' … (try 'x')"
// All structs: #[serde(default)] where SPEC shows a default; unknown keys ignored (team brains span versions).
pub struct UserConfig { pub default: Option<Name>, pub instances: BTreeMap<Name, String>, pub trust: BTreeMap<String, String> }
pub struct InstanceConfig { pub name: Name, pub default_space: Option<Name>, pub git: GitCfg, pub agents: AgentsCfg,
    pub sync: SyncCfg, pub update: UpdateCfg, pub pr: PrCfg, pub views: ViewsCfg, pub budget: BudgetCfg }
pub struct GitCfg { pub autocommit: bool /*true*/, pub push: bool }   pub struct SyncCfg { pub fetch_ttl_minutes: u32 /*15*/ }
pub struct AgentsCfg { pub open: String, pub skills_dirs: Vec<String> /*[".claude/skills"]*/ }   pub struct PrCfg { pub draft: bool /*true*/ }
pub struct UpdateCfg { pub strategy: Strategy /*Rebase*/, pub autostash: bool }   pub enum Strategy { Rebase, Merge } // lowercase
pub struct ViewsCfg { pub stale_days: u32 /*14*/, pub shortcut: String /*"pa"*/ }
pub struct BudgetCfg { pub rules_kb: u32 /*4*/, pub learnings_kb: u32 /*12*/, pub context_kb: u32 /*48*/ }
pub struct SpaceConfig { pub root: String, pub owner: String, pub branch_prefix: String,
    pub default_blueprint: String /*"fix"*/, pub repos: BTreeMap<Name, RepoConfig>, pub hooks: HooksCfg }
pub struct RepoConfig { pub url: String, pub default: String /*"main"*/, pub deps: Vec<Name>, pub partial: bool, pub submodules: bool /*true*/ }
pub struct HooksCfg { pub after_workspace: String, pub before_done: String, pub after_sync: String } // "" = none
pub struct ProjectConfig { pub name: Name, pub created: NaiveDate, pub blueprint: String, pub branch: String,
    pub forked_from: Option<Name>, pub issues: Vec<String>, pub repos: BTreeMap<Name, ProjectRepo> }
pub struct ProjectRepo { pub base: String, pub branch: Option<String> }
pub struct WorkspaceToml { pub instance: Name, pub space: Name, pub project: Name }
pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T>;   // missing/invalid → error naming the file
pub fn edit(path: &Path, f: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<()>) -> Result<()>;
// edit keeps comments, treats a missing file as an empty doc, and writes atomically. Use it for every write to
// an existing TOML. New files come from builtin templates. Brain files: the caller holds the BrainLock.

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
// Explicit -i is loaded first; with -i, errors in the inferred context are ignored. Missing registered roots are skipped.
```

## model.rs (M2 creates; M6 appends the Board section; nobody else edits it)
```rust
pub enum GitOp { Rebase, Merge, CherryPick }   pub enum PrState { Open, Draft, Merged, Closed }   pub enum Checks { Passing, Failing, Pending, None }
pub struct Pr { pub number: u64, pub url: String, pub state: PrState, pub checks: Checks }
pub struct RepoState { pub repo: Name, pub path: PathBuf, pub present: bool, pub branch: Option<String> /*None=detached*/,
    pub base: String, pub ahead: u32, pub behind: u32, pub unpushed: Option<u32> /*None=no origin/<branch>*/,
    pub dirty: u32, pub diverged: bool, pub merged: bool, pub op: Option<GitOp>, pub pr: Option<Pr> }
pub struct ProjectSummary { pub space: Name, pub name: Name, pub blueprint: String, pub created: NaiveDate,
    pub touched: DateTime<Utc>, pub notes_updated: Option<DateTime<Utc>>, pub repos: Vec<RepoState>,
    pub issues: Vec<String>, pub inbox: u32, pub update_paused: Option<Name>, pub stale: bool, pub merged: bool }
// M6: SpaceSummary { name, root, synced: Option<DateTime<Utc>>, repos: u32, projects: Vec<ProjectSummary> }
//     BrainHealth { root, inbox: u32, inbox_oldest: Option<NaiveDate>, import_batches: u32, over_budget: Vec<PathBuf>, unpushed: u32 }
//     Board { instance: Name, spaces: Vec<SpaceSummary>, brain: BrainHealth }
```
All model types derive `Serialize` (enums `rename_all = "kebab-case"`). Gather fills them using `git::par_map`
(≤8 threads), views render them with pure functions, and `--json` serializes them.

## Output, errors, commits
- `Out { color, ascii, quiet, json }`. color = the stream is a TTY, NO_COLOR is unset or empty, and TERM != dumb. ascii =
  PROJECTASH_ASCII=1, or the first non-empty of LC_ALL/LC_CTYPE/LANG is missing or lacks "UTF-8"/"utf8".
  `say` (stdout, silent with -q), `step` (stderr, one line before every network step), `warn` (stderr `warning: `),
  `next(cmd)` (stdout `→ cmd`, skipped with -q or --json), `json(&T)` (stdout, pretty), `paint(Tone, &str)`.
- Symbols (`Sym`): ↑ `+`, ↓ `-`, ● `*`, ⇅ `!`, ✓ `ok`, ✗ `x`, → `->`, · `-`, — `-` (ASCII fallback after each).
  `table(rows)` pads columns by visible width (ANSI stripped), separates them with two spaces, and trims trailing space.
- Stdout carries only the result (views, `path`, `--json`); progress, warnings and errors go to stderr. Every `--json`
  output is one object: lists sit under a plural key, and views add a `"next"` string.
- Errors: main prints `error: {e:#}` to stderr. `exit_code` finds a `Coded` in the chain: Usage → 2, Safety → 3,
  Paused → 4, else 1. clap's own parse errors exit 2. A missing value on a non-interactive run is `usage("… pass --flag")`.
- Brain commits are `kind(scope): summary` (`space(artcraft): new`, `learn(repo:effectcraft): …`, `save: <msg>`), which `log`
  parses. Kinds: init space repo new add drop done rename fork learn note triage blueprint sync save.
- `brain::write(&BrainLock, path, text)` (create the parent dirs, then atomic_write) and `brain::commit(&BrainLock, &Instance, msg) -> Result<bool>`
  (add -A, then commit if anything is staged; no-op when git.autocommit=false). Taking the lock as a parameter proves it is held.
- Locks live outside anything a command deletes: `<brain>/.git/projectash.lock`, `<state_dir>/locks/<space>-<project>.lock`
  (a workspace folder is disposable), and `config.lock` beside config.toml, held around every read-modify-write of it
  (re-read the config after taking it).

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
PATH is only `<root>/bin`, so the real gh (in /usr/bin on CI) can't leak in. Test hooks and `run` commands use
absolute paths (`/bin/sh`) or shell builtins. The gh stub sets PATH=/usr/bin:/bin, appends `$*` to `calls.log`, and
answers from the first `responses/NNN.args` prefix match (`.out`, `.code`). No match exits 1. Later milestones stub `launchctl` the same way.

## Concurrency plan
Waves, each merged to main before the next starts: **A** M0 → **B** M1 → **C** M2 (the M2 brief may split it
into M2a/M2b, run back to back) → **D** M3 ∥ M4 ∥ M5 ∥ M6 ∥ M7 → **E** M8 ∥ M9, then the M9 dead-code cleanup last.
Wave D/E agents each work in `git worktree add ../projectash-mN -b mN-<slug>`. Each copies the shared target dir
with an APFS clone (`cp -cR /Users/ash/Projects/.projectash-target /Users/ash/Projects/.projectash-target-mN`)
and uses it as CARGO_TARGET_DIR, so builds stay warm and don't wait on one cargo lock. Delete the copy after merge.

Wave D ownership (files a milestone may create or edit; everything else is read-only to it):
| M | owns | shared-file edits allowed |
|---|---|---|
| M3 memory | memory.rs, src/builtin/{brain,workflows}/**, tests/cli/memory.rs | its own builtin.rs section, docs/json.md section |
| M4 setup | setup.rs, blueprint.rs, src/builtin/blueprints/basic/**, tests/cli/{setup,blueprint}.rs | `SetupArgs`/`Repo*Args`/`Blueprint*Args` in cli.rs, builtin.rs section |
| M5 across | sync.rs, multi.rs, gh.rs, tests/cli/{multi,update}.rs | its own Args in cli.rs, docs/json.md section |
| M6 views | views.rs, shell.rs, model.rs (Board), locate.rs (name suggestions), docs/guide/*, docs/json.md frame, tests/cli/{views,shell}.rs | Cargo.toml (+clap_complete), builtin.rs guides section |
| M7 maint | doctor.rs, gc.rs, schedule.rs, tests/cli/maint.rs | docs/json.md section |

Shared hot spots, and why they merge cleanly. M0 pre-creates dispatch, the clap tree, every test module file,
and commented per-milestone sections in builtin.rs. M2 creates docs/json.md with one heading per milestone.
model.rs, git.rs, brain.rs, workspace.rs and tests/common/mod.rs are frozen in wave D: wave-D helpers stay in
the milestone's own module or test file. M2 must make `workspace::create` take per-repo start points and
`blueprint::apply` take a vars slice, so M5's fork/review need no edits there. SPEC edits in wave D touch only
the milestone's own sections, plus new lines appended to §22.
