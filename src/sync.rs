//! sync and update (SPEC §7.4, §7.5). Owners: M1 sync, M5 update.

use anyhow::Result;

use crate::cli::{SyncArgs, UpdateArgs};
use crate::error;
use crate::locate::App;

pub fn sync(_app: &App, _a: &SyncArgs) -> Result<()> {
    error::todo("sync")
}

pub fn update(_app: &App, _a: &UpdateArgs) -> Result<()> {
    error::todo("update")
}
