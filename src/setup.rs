//! Guided setup, repo import and repo create (SPEC §9). Owner: M4.

use anyhow::Result;

use crate::cli::{RepoCreateArgs, RepoImportArgs, SetupArgs};
use crate::error;
use crate::locate::App;

mod create;
mod import;
mod plan;
#[allow(unused_imports)] // until the setup and repo import wiring calls them
pub use plan::{
    claude_rules_line, codex_rules_line, gh_login, memory_files, openers, rc_line, shell_kind,
    skills_dirs,
};

pub fn setup(_app: &App, _a: &SetupArgs) -> Result<()> {
    error::todo("setup")
}

pub fn repo_import(app: &App, a: &RepoImportArgs) -> Result<()> {
    import::run(app, a)
}

pub fn repo_create(app: &App, a: &RepoCreateArgs) -> Result<()> {
    create::run(app, a)
}
