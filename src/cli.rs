//! clap definitions only (SPEC §6). Help text is the §6 Purpose column.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};

use crate::config::Name;

#[derive(Parser, Debug)]
#[command(
    name = "projectash",
    version,
    about = "Shared memory for coding agents, and multi-repo workspaces to use it in"
)]
pub struct Cli {
    #[command(flatten)]
    pub g: Globals,
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
}

#[derive(Args, Debug, Clone, Default)]
pub struct Globals {
    /// Instance (brain) to use
    #[arg(short = 'i', long, global = true, value_name = "NAME")]
    pub instance: Option<Name>,
    /// Space to use
    #[arg(short = 's', long, global = true, value_name = "NAME")]
    pub space: Option<Name>,
    /// Print less
    #[arg(short, long, global = true)]
    pub quiet: bool,
    /// Never prompt; accept defaults
    #[arg(short, long, global = true)]
    pub yes: bool,
    /// Machine-readable output
    #[arg(long, global = true)]
    pub json: bool,
    /// Skip the automatic fetch
    #[arg(long, global = true)]
    pub no_fetch: bool,
    /// Run as if started in DIR
    #[arg(short = 'C', global = true, value_name = "DIR")]
    pub dir: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Guided first run; idempotent; --from rebuilds from an existing brain
    Setup(SetupArgs),
    /// Non-interactive brain creation/registration
    Init(InitArgs),
    /// Manage instances
    #[command(subcommand)]
    Instance(InstanceCmd),
    /// Spaces
    #[command(subcommand)]
    Space(SpaceCmd),
    /// Register repos, make mirrors, import clones, spawn new repos
    #[command(subcommand)]
    Repo(RepoCmd),
    /// List / capture blueprints
    #[command(subcommand)]
    Blueprint(BlueprintCmd),
    /// Spawn a project (asks for missing pieces when interactive)
    New(NewArgs),
    /// Ensure the workspace exists (rebuild if missing), refresh context, launch the agent tool
    Open(OpenArgs),
    /// Grow the current project
    Add(AddArgs),
    /// Shrink the current project; refuses on unmerged work
    Drop(DropArgs),
    /// Project for reviewing a PR
    Review(ReviewArgs),
    /// Sibling project branched from this one, for parallel attempts or agents
    Fork(ForkArgs),
    /// Create/refresh the overview workspace
    Main,
    /// Print a workspace path (used by pa cd)
    Path(PathArgs),
    /// Rename a project: brain folder, workspace folder, branches (local + --remote)
    Rename(RenameArgs),
    /// Safe cleanup and archive
    Done(DoneArgs),
    /// Fetch every mirror, refresh main, regenerate contexts, save the brain
    Sync(SyncArgs),
    /// Rebase/merge every project repo onto its base, in dependency order
    Update(UpdateArgs),
    /// Run a command in each repo of the workspace
    Run(RunArgs),
    /// Push project branches that are ahead
    Push(PushArgs),
    /// Create/update linked PRs in merge order
    Pr(PrArgs),
    /// Record a learning
    Learn(LearnArgs),
    /// Search the brain
    Recall(RecallArgs),
    /// Session brief for agents and humans
    Resume(ResumeArgs),
    /// Append to a section of notes.md (default: Next steps)
    Note(NoteArgs),
    /// Print the triage prompt
    Triage(TriageArgs),
    /// Regenerate / print / explain the workspace AGENTS.md
    Context(ContextArgs),
    /// Commit (and push) the brain
    Save(SaveArgs),
    /// Current project board
    Status,
    /// Projects in the space
    Ls(LsArgs),
    /// Everything in flight, plus brain health
    Board(BoardArgs),
    /// History of the brain: what was learned, triaged, decided
    Log(LogArgs),
    /// Interactive dashboard (TUI)
    Ui,
    /// Print the pa function, pa cd, completions
    ShellInit(ShellInitArgs),
    /// Static completion script
    Completions(CompletionsArgs),
    /// Fast prompt segment space/project
    Prompt,
    /// Built-in docs: concepts, worktrees, memory, blueprints, agents
    Guide(GuideArgs),
    /// Health checks; --fix applies safe repairs
    Doctor(DoctorArgs),
    /// Find stale/merged projects, prune, report disk use
    Gc(GcArgs),
    /// Background sync via launchd/systemd
    #[command(subcommand)]
    Schedule(ScheduleCmd),
}

#[derive(Args, Debug)]
pub struct SetupArgs {
    /// Rebuild from an existing brain (git URL or path)
    #[arg(long, value_name = "SRC")]
    pub from: Option<String>,
    /// Brain location
    #[arg(long, value_name = "PATH")]
    pub brain: Option<String>,
    /// Brain remote: none, an existing URL, or github (create a private repo)
    #[arg(long, value_name = "none|URL|github")]
    pub remote: Option<String>,
    /// Push the brain after every commit
    #[arg(long)]
    pub push: bool,
    /// Command that opens a workspace in your agent tool ({path} is replaced)
    #[arg(long, value_name = "CMD")]
    pub open_cmd: Option<String>,
    /// Skills folders inside each workspace
    #[arg(long, value_delimiter = ',', value_name = "a,b")]
    pub skills_dirs: Vec<String>,
    /// Code root of the first space
    #[arg(long, value_name = "DIR")]
    pub root: Option<String>,
    /// Default GitHub owner of the first space
    #[arg(long, value_name = "O")]
    pub owner: Option<String>,
    /// Space blueprint
    #[arg(long, value_name = "B")]
    pub blueprint: Option<String>,
    /// Repos to register: numbers, ranges, all, a glob or names
    #[arg(long, value_delimiter = ',', value_name = "LIST")]
    pub repos: Vec<String>,
    /// Import existing clones from DIR
    #[arg(long, value_name = "DIR")]
    pub import: Option<String>,
    /// Don't clone mirrors now
    #[arg(long)]
    pub no_clone: bool,
    /// Append the shell-init line to your rc file
    #[arg(long)]
    pub shell_rc: bool,
    /// Turn on background sync, e.g. 30m
    #[arg(long, value_name = "EVERY")]
    pub schedule: Option<String>,
}

#[derive(Args, Debug)]
pub struct InitArgs {
    /// Brain folder [default: ~/projectash]
    pub path: Option<String>,
    /// Instance name [default: main]
    #[arg(long, value_name = "N")]
    pub name: Option<Name>,
}

#[derive(Subcommand, Debug)]
pub enum InstanceCmd {
    /// List instances
    Ls,
    /// Make NAME the default instance
    Use(InstanceUseArgs),
    /// Register an existing brain
    Add(InstanceAddArgs),
}

#[derive(Args, Debug)]
pub struct InstanceUseArgs {
    pub name: Name,
}

#[derive(Args, Debug)]
pub struct InstanceAddArgs {
    pub name: Name,
    pub path: String,
}

#[derive(Subcommand, Debug)]
pub enum SpaceCmd {
    /// Create a space with its own code root
    New(SpaceNewArgs),
    /// List spaces
    Ls,
}

#[derive(Args, Debug)]
pub struct SpaceNewArgs {
    pub name: Name,
    /// Code root for the space's mirrors and workspaces
    #[arg(long, value_name = "DIR")]
    pub root: String,
    /// Default GitHub owner
    #[arg(long, value_name = "O")]
    pub owner: Option<String>,
    /// Space blueprint
    #[arg(long, value_name = "B")]
    pub blueprint: Option<String>,
}

#[derive(Subcommand, Debug)]
pub enum RepoCmd {
    /// Register repos and make mirrors
    Add(RepoAddArgs),
    /// List repos in the space
    Ls(RepoLsArgs),
    /// Unregister a repo; refuses while any workspace uses it
    Rm(RepoRmArgs),
    /// Register existing clones and bring their memory in
    Import(RepoImportArgs),
    /// Spawn a brand-new GitHub repo
    Create(RepoCreateArgs),
}

#[derive(Args, Debug)]
pub struct RepoAddArgs {
    /// URLs or names (NAME uses the space owner)
    #[arg(required = true, value_name = "URL|NAME")]
    pub srcs: Vec<String>,
    /// Repos these depend on
    #[arg(long, value_delimiter = ',', value_name = "a,b")]
    pub deps: Vec<Name>,
    /// Partial clone (--filter=blob:none) for huge repos
    #[arg(long)]
    pub partial: bool,
}

#[derive(Args, Debug)]
pub struct RepoLsArgs {
    /// Names only, one per line
    #[arg(long)]
    pub names: bool,
}

#[derive(Args, Debug)]
pub struct RepoRmArgs {
    pub name: Name,
}

#[derive(Args, Debug)]
pub struct RepoImportArgs {
    /// Folder holding existing clones (its own id: `dir` is the global -C)
    #[arg(id = "import_dir", value_name = "DIR")]
    pub dir: String,
    /// Don't copy agent memory files
    #[arg(long)]
    pub no_memory: bool,
}

#[derive(Args, Debug)]
pub struct RepoCreateArgs {
    pub name: Name,
    /// Repo blueprint
    #[arg(long, value_name = "B")]
    pub blueprint: Option<String>,
    #[arg(long, conflicts_with = "public")]
    pub private: bool,
    #[arg(long)]
    pub public: bool,
    /// GitHub owner
    #[arg(long, value_name = "O")]
    pub owner: Option<String>,
}

#[derive(Subcommand, Debug)]
pub enum BlueprintCmd {
    /// List blueprints
    Ls,
    /// Capture a project as a blueprint
    Save(BlueprintSaveArgs),
}

#[derive(Args, Debug)]
pub struct BlueprintSaveArgs {
    pub name: Name,
    /// Project to capture [default: current]
    #[arg(long, value_name = "PROJECT")]
    pub from: Option<Name>,
}

#[derive(Args, Debug)]
pub struct NewArgs {
    pub name: Option<Name>,
    pub repos: Vec<Name>,
    /// Project blueprint
    #[arg(long, value_name = "B")]
    pub blueprint: Option<String>,
    /// Also add the repos' dependencies
    #[arg(long)]
    pub deps: bool,
    /// Branch name [default: project name]
    #[arg(long, value_name = "BR")]
    pub branch: Option<String>,
    /// Start from REF instead of the default branch
    #[arg(long, value_name = "REF")]
    pub base: Option<String>,
    /// Open the workspace in the agent tool
    #[arg(long)]
    pub open: bool,
    /// Use the branch even if it already exists
    #[arg(long)]
    pub reuse_branch: bool,
}

#[derive(Args, Debug)]
pub struct OpenArgs {
    pub name: Option<Name>,
    /// Open with this command instead of agents.open
    #[arg(long, value_name = "CMD")]
    pub with: Option<String>,
}

#[derive(Args, Debug)]
pub struct AddArgs {
    #[arg(required = true)]
    pub repos: Vec<Name>,
    /// Also add their dependencies
    #[arg(long)]
    pub deps: bool,
}

#[derive(Args, Debug)]
pub struct DropArgs {
    pub repo: Name,
    /// Drop even with dirty or unmerged work
    #[arg(long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct ReviewArgs {
    pub repo: Name,
    pub pr: u64,
    /// Open the workspace in the agent tool
    #[arg(long)]
    pub open: bool,
}

#[derive(Args, Debug)]
pub struct ForkArgs {
    pub new: Option<Name>,
    /// Open the workspace in the agent tool
    #[arg(long)]
    pub open: bool,
}

#[derive(Args, Debug)]
pub struct PathArgs {
    pub name: Option<Name>,
}

#[derive(Args, Debug)]
pub struct RenameArgs {
    pub new: Name,
    /// Also rename the remote branches
    #[arg(long)]
    pub remote: bool,
}

#[derive(Args, Debug)]
pub struct DoneArgs {
    pub name: Option<Name>,
    /// Clean up even with dirty or unmerged work
    #[arg(long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct SyncArgs {
    /// Every space of every instance
    #[arg(long)]
    pub all: bool,
}

#[derive(Args, Debug)]
#[command(group(ArgGroup::new("step").args(["cont", "abort", "skip"])))]
pub struct UpdateArgs {
    /// Continue after fixing a conflict
    #[arg(long = "continue")]
    pub cont: bool,
    /// Abort the paused update
    #[arg(long)]
    pub abort: bool,
    /// Skip the conflicting repo
    #[arg(long)]
    pub skip: bool,
    /// Merge instead of rebase
    #[arg(long)]
    pub merge: bool,
    /// Stash dirty changes around the update
    #[arg(long)]
    pub autostash: bool,
}

#[derive(Args, Debug)]
pub struct RunArgs {
    /// Only these repos
    #[arg(long, value_delimiter = ',', value_name = "a,b")]
    pub repos: Vec<Name>,
    /// Run in all repos at once
    #[arg(long)]
    pub parallel: bool,
    /// Keep going after a failure
    #[arg(long)]
    pub keep_going: bool,
    #[arg(last = true, required = true, value_name = "CMD")]
    pub cmd: Vec<OsString>,
}

#[derive(Args, Debug)]
pub struct PushArgs {
    /// Only these repos
    #[arg(long, value_delimiter = ',', value_name = "a,b")]
    pub repos: Vec<Name>,
}

#[derive(Args, Debug)]
pub struct PrArgs {
    /// Only these repos
    #[arg(long, value_delimiter = ',', value_name = "a,b")]
    pub repos: Vec<Name>,
    /// Mark the PRs ready for review
    #[arg(long)]
    pub ready: bool,
}

#[derive(Args, Debug)]
pub struct LearnArgs {
    #[arg(required = true, value_name = "TEXT")]
    pub text: Vec<String>,
    /// project, space, global or repo:<name>
    #[arg(long, value_name = "SCOPE")]
    pub to: Option<Scope>,
}

#[derive(Args, Debug)]
pub struct RecallArgs {
    #[arg(required = true, value_name = "QUERY")]
    pub query: Vec<String>,
    /// project, space, global or repo:<name>
    #[arg(long, value_name = "SCOPE")]
    pub scope: Option<Scope>,
    /// Include archived projects
    #[arg(long)]
    pub archive: bool,
    /// Maximum results
    #[arg(short = 'n', default_value_t = 30)]
    pub n: usize,
}

#[derive(Args, Debug)]
pub struct ResumeArgs {
    pub name: Option<Name>,
}

#[derive(Args, Debug)]
pub struct NoteArgs {
    #[arg(required = true, value_name = "TEXT")]
    pub text: Vec<String>,
    #[arg(long, value_enum, default_value = "next-steps")]
    pub section: Section,
}

#[derive(Args, Debug)]
pub struct TriageArgs {
    /// Open the inbox in $EDITOR instead
    #[arg(long)]
    pub edit: bool,
}

#[derive(Args, Debug)]
pub struct ContextArgs {
    /// Print the AGENTS.md instead of writing it
    #[arg(long, conflicts_with = "explain")]
    pub print: bool,
    /// Explain which files went in and why
    #[arg(long)]
    pub explain: bool,
}

#[derive(Args, Debug)]
pub struct SaveArgs {
    /// Commit message
    #[arg(short = 'm', value_name = "MSG")]
    pub message: Option<String>,
}

#[derive(Args, Debug)]
pub struct LsArgs {
    /// Archived projects
    #[arg(long)]
    pub archived: bool,
    /// Only stale projects
    #[arg(long)]
    pub stale: bool,
    /// Names only, one per line
    #[arg(long)]
    pub names: bool,
}

#[derive(Args, Debug)]
pub struct BoardArgs {
    /// Every instance
    #[arg(long)]
    pub all: bool,
}

#[derive(Args, Debug)]
pub struct LogArgs {
    /// Only this project
    #[arg(long, value_name = "P")]
    pub project: Option<Name>,
    /// Only this layer
    #[arg(long, value_name = "SCOPE")]
    pub layer: Option<Scope>,
    /// Number of entries
    #[arg(short = 'n', default_value_t = 20)]
    pub n: usize,
    /// Show the changes
    #[arg(short = 'p')]
    pub patch: bool,
}

#[derive(Args, Debug)]
pub struct ShellInitArgs {
    #[arg(value_enum)]
    pub shell: ShellKind,
}

#[derive(Args, Debug)]
pub struct CompletionsArgs {
    #[arg(value_enum)]
    pub shell: ShellKind,
}

#[derive(Args, Debug)]
pub struct GuideArgs {
    /// concepts, worktrees, memory, blueprints, agents or views
    pub topic: Option<String>,
}

#[derive(Args, Debug)]
pub struct DoctorArgs {
    /// Apply safe repairs
    #[arg(long)]
    pub fix: bool,
}

#[derive(Args, Debug)]
pub struct GcArgs {
    /// Do the safe cleanups
    #[arg(long)]
    pub apply: bool,
}

#[derive(Subcommand, Debug)]
pub enum ScheduleCmd {
    /// Turn background sync on
    On(ScheduleOnArgs),
    /// Turn background sync off
    Off,
    /// Show background sync status
    Status,
}

#[derive(Args, Debug)]
pub struct ScheduleOnArgs {
    /// Interval, e.g. 30m or 2h
    #[arg(long, default_value = "30m", value_name = "DUR")]
    pub every: String,
}

/// A memory layer: `project | space | global | repo:<name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Project,
    Space,
    Global,
    Repo(Name),
}

impl FromStr for Scope {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "project" => Ok(Scope::Project),
            "space" => Ok(Scope::Space),
            "global" => Ok(Scope::Global),
            _ => match s.strip_prefix("repo:") {
                Some(r) => r.parse().map(Scope::Repo),
                None => Err(format!(
                    "invalid scope '{s}': use project, space, global or repo:<name>"
                )),
            },
        }
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Scope::Project => f.write_str("project"),
            Scope::Space => f.write_str("space"),
            Scope::Global => f.write_str("global"),
            Scope::Repo(r) => write!(f, "repo:{r}"),
        }
    }
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Status,
    Decisions,
    OpenQuestions,
    NextSteps,
    Learnings,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    Zsh,
    Bash,
    Fish,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn clap_tree_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn scope_parses() {
        assert_eq!("space".parse::<Scope>(), Ok(Scope::Space));
        let r: Scope = "repo:effectcraft".parse().expect("repo scope");
        assert_eq!(r.to_string(), "repo:effectcraft");
        assert!("repo:Bad Name".parse::<Scope>().is_err());
        assert!("everywhere".parse::<Scope>().is_err());
    }
}
