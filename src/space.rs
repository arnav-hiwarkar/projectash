//! Spaces, repo registration and bare mirrors (SPEC §4.3, §7.1). Owner: M1.

use anyhow::Result;

use crate::cli::{RepoAddArgs, RepoLsArgs, RepoRmArgs, SpaceNewArgs};
use crate::error;
use crate::locate::App;

pub fn space_new(_app: &App, _a: &SpaceNewArgs) -> Result<()> {
    error::todo("space new")
}

pub fn space_ls(_app: &App) -> Result<()> {
    error::todo("space ls")
}

pub fn repo_add(_app: &App, _a: &RepoAddArgs) -> Result<()> {
    error::todo("repo add")
}

pub fn repo_ls(_app: &App, _a: &RepoLsArgs) -> Result<()> {
    error::todo("repo ls")
}

pub fn repo_rm(_app: &App, _a: &RepoRmArgs) -> Result<()> {
    error::todo("repo rm")
}
