//! Cleanup report (SPEC §15.2). Owner: M7.

mod report;

use anyhow::Result;

use crate::cli::GcArgs;
use crate::error;
use crate::locate::App;
#[allow(unused_imports)] // until the gc wiring uses them
pub use report::{
    BranchItem, DiskItem, GcReport, big_children, branch_safe, dir_size, human, next, render,
};

pub fn gc(_app: &App, _a: &GcArgs) -> Result<()> {
    error::todo("gc")
}
