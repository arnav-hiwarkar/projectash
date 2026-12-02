//! Cleanup report (SPEC §15.2). Owner: M7.

use anyhow::Result;

use crate::cli::GcArgs;
use crate::error;
use crate::locate::App;

pub fn gc(_app: &App, _a: &GcArgs) -> Result<()> {
    error::todo("gc")
}
