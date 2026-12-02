#![forbid(unsafe_code)]
// Removed in the final M9 cleanup, with whatever it was hiding.
#![allow(dead_code)]

mod ask;
mod blueprint;
mod brain;
mod builtin;
mod cli;
mod config;
mod context;
mod doctor;
mod error;
mod gc;
mod gh;
mod git;
mod hooks;
mod locate;
mod lock;
mod md;
mod memory;
mod model;
mod multi;
mod out;
mod paths;
mod schedule;
mod setup;
mod shell;
mod space;
mod sync;
#[cfg(feature = "tui")]
mod ui;
mod views;
mod workspace;

use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;

use cli::{BlueprintCmd, Cli, Cmd, InstanceCmd, RepoCmd, ScheduleCmd, SpaceCmd};
use locate::App;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(error::exit_code(&e))
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    if let Some(dir) = &cli.g.dir {
        std::env::set_current_dir(dir)
            .with_context(|| format!("cannot use -C {}", dir.display()))?;
    }
    if matches!(cli.cmd, Some(Cmd::Prompt)) {
        shell::prompt();
        return Ok(());
    }
    let app = App::new(cli.g)?;
    dispatch(&app, cli.cmd)
}

fn dispatch(app: &App, cmd: Option<Cmd>) -> Result<()> {
    let Some(cmd) = cmd else {
        if app.user.instances.is_empty() {
            app.out.say("Projectash isn't set up yet.");
            app.out.next("projectash setup");
            return Ok(());
        }
        return views::summary(app);
    };
    match cmd {
        Cmd::Setup(a) => setup::setup(app, &a),
        Cmd::Init(a) => brain::init(app, &a),
        Cmd::Instance(c) => match c {
            InstanceCmd::Ls => brain::instance_ls(app),
            InstanceCmd::Use(a) => brain::instance_use(app, &a),
            InstanceCmd::Add(a) => brain::instance_add(app, &a),
        },
        Cmd::Space(c) => match c {
            SpaceCmd::New(a) => space::space_new(app, &a),
            SpaceCmd::Ls => space::space_ls(app),
        },
        Cmd::Repo(c) => match c {
            RepoCmd::Add(a) => space::repo_add(app, &a),
            RepoCmd::Ls(a) => space::repo_ls(app, &a),
            RepoCmd::Rm(a) => space::repo_rm(app, &a),
            RepoCmd::Import(a) => setup::repo_import(app, &a),
            RepoCmd::Create(a) => setup::repo_create(app, &a),
        },
        Cmd::Blueprint(c) => match c {
            BlueprintCmd::Ls => blueprint::blueprint_ls(app),
            BlueprintCmd::Save(a) => blueprint::blueprint_save(app, &a),
        },
        Cmd::New(a) => workspace::new(app, &a),
        Cmd::Open(a) => workspace::open(app, &a),
        Cmd::Add(a) => workspace::add(app, &a),
        Cmd::Drop(a) => workspace::drop(app, &a),
        Cmd::Review(a) => multi::review(app, &a),
        Cmd::Fork(a) => multi::fork(app, &a),
        Cmd::Main => workspace::overview(app),
        Cmd::Path(a) => workspace::path(app, &a),
        Cmd::Rename(a) => workspace::rename(app, &a),
        Cmd::Done(a) => workspace::done(app, &a),
        Cmd::Sync(a) => sync::sync(app, &a),
        Cmd::Update(a) => sync::update(app, &a),
        Cmd::Run(a) => multi::run(app, &a),
        Cmd::Push(a) => multi::push(app, &a),
        Cmd::Pr(a) => multi::pr(app, &a),
        Cmd::Learn(a) => memory::learn(app, &a),
        Cmd::Recall(a) => memory::recall(app, &a),
        Cmd::Resume(a) => memory::resume(app, &a),
        Cmd::Note(a) => memory::note(app, &a),
        Cmd::Triage(a) => memory::triage(app, &a),
        Cmd::Context(a) => workspace::context(app, &a),
        Cmd::Save(a) => brain::save_cmd(app, &a),
        Cmd::Status => views::status(app),
        Cmd::Ls(a) => views::ls(app, &a),
        Cmd::Board(a) => views::board(app, &a),
        Cmd::Log(a) => memory::log(app, &a),
        #[cfg(feature = "tui")]
        Cmd::Ui => ui::ui(app),
        #[cfg(not(feature = "tui"))]
        Cmd::Ui => anyhow::bail!("built without the tui feature; reinstall with default features"),
        Cmd::ShellInit(a) => shell::shell_init(app, &a),
        Cmd::Completions(a) => shell::completions(app, &a),
        Cmd::Prompt => {
            shell::prompt();
            Ok(())
        }
        Cmd::Guide(a) => shell::guide(app, &a),
        Cmd::Doctor(a) => doctor::doctor(app, &a),
        Cmd::Gc(a) => gc::gc(app, &a),
        Cmd::Schedule(c) => match c {
            ScheduleCmd::On(a) => schedule::schedule_on(app, &a),
            ScheduleCmd::Off => schedule::schedule_off(app),
            ScheduleCmd::Status => schedule::schedule_status(app),
        },
    }
}
