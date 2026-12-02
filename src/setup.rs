//! Guided setup, repo import and repo create (SPEC §9). Owner: M4.

use anyhow::Result;

use crate::cli::{RepoCreateArgs, RepoImportArgs, SetupArgs};
use crate::error;
use crate::locate::App;

pub fn setup(_app: &App, _a: &SetupArgs) -> Result<()> {
    error::todo("setup")
}

pub fn repo_import(_app: &App, _a: &RepoImportArgs) -> Result<()> {
    error::todo("repo import")
}

pub fn repo_create(_app: &App, _a: &RepoCreateArgs) -> Result<()> {
    error::todo("repo create")
}
