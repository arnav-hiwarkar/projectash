//! Blueprints: lookup, substitution, apply, ls/save (SPEC §9.3). Owners: M1, M2, M4.

use anyhow::Result;

use crate::cli::BlueprintSaveArgs;
use crate::error;
use crate::locate::App;

pub fn blueprint_ls(_app: &App) -> Result<()> {
    error::todo("blueprint ls")
}

pub fn blueprint_save(_app: &App, _a: &BlueprintSaveArgs) -> Result<()> {
    error::todo("blueprint save")
}
