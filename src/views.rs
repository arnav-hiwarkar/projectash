//! Views: status, ls, board and the no-argument summary (SPEC §11). Owners: M2, M6.

pub mod board;
pub mod fmt;
pub mod render;

use anyhow::{Result, bail};

use crate::cli::{BoardArgs, LsArgs};
use crate::error;
use crate::locate::App;

/// `projectash` with no subcommand, once an instance exists.
pub fn summary(_app: &App) -> Result<()> {
    bail!("the no-argument summary is not yet implemented → projectash instance ls")
}

pub fn status(_app: &App) -> Result<()> {
    error::todo("status")
}

pub fn ls(_app: &App, _a: &LsArgs) -> Result<()> {
    error::todo("ls")
}

pub fn board(_app: &App, _a: &BoardArgs) -> Result<()> {
    error::todo("board")
}
