//! Health checks (SPEC §15.1). Owner: M7.

use anyhow::Result;

use crate::cli::DoctorArgs;
use crate::error;
use crate::locate::App;

pub fn doctor(_app: &App, _a: &DoctorArgs) -> Result<()> {
    error::todo("doctor")
}
