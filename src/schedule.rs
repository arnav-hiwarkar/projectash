//! Background sync via launchd/systemd (SPEC §15.3). Owner: M7.

use anyhow::Result;

use crate::cli::ScheduleOnArgs;
use crate::error;
use crate::locate::App;

pub fn schedule_on(_app: &App, _a: &ScheduleOnArgs) -> Result<()> {
    error::todo("schedule on")
}

pub fn schedule_off(_app: &App) -> Result<()> {
    error::todo("schedule off")
}

pub fn schedule_status(_app: &App) -> Result<()> {
    error::todo("schedule status")
}
