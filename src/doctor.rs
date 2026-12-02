//! Health checks (SPEC §15.1). Owner: M7.

mod checks;

use anyhow::Result;

use crate::cli::DoctorArgs;
use crate::error;
use crate::locate::App;
#[allow(unused_imports)] // until packet doctor (M7) wires the probes
pub use checks::{
    Check, Status, crontab_line, failed, from_result, git_ok, next, parse_git_version, render,
};

pub fn doctor(_app: &App, _a: &DoctorArgs) -> Result<()> {
    error::todo("doctor")
}
