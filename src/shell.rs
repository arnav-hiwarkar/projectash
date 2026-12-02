//! Shell integration (SPEC §12). M0: `prompt`; M6: the rest.

use std::path::Path;

use anyhow::Result;

use crate::cli::{CompletionsArgs, GuideArgs, ShellInitArgs};
use crate::config::{self, WorkspaceToml};
use crate::error;
use crate::locate::App;

mod guide;
mod init;
#[allow(unused_imports)] // until the shell packet prints them
pub use init::{function, wiring};

/// `space/project` for the workspace containing `cwd`, if any. Walks up and reads one TOML; no git.
pub fn prompt_segment(cwd: &Path) -> Option<String> {
    let file = cwd
        .ancestors()
        .map(|d| d.join(".projectash/workspace.toml"))
        .find(|f| f.is_file())?;
    let wt: WorkspaceToml = config::read(&file).ok()?;
    Some(format!("{}/{}", wt.space, wt.project))
}

/// Runs before `App::new`. Prints nothing outside a workspace or on any error; always exits 0.
pub fn prompt() {
    if let Some(seg) = std::env::current_dir()
        .ok()
        .and_then(|d| prompt_segment(&d))
    {
        println!("{seg}");
    }
}

pub fn shell_init(_app: &App, _a: &ShellInitArgs) -> Result<()> {
    error::todo("shell-init")
}

pub fn completions(_app: &App, _a: &CompletionsArgs) -> Result<()> {
    error::todo("completions")
}

pub fn guide(app: &App, a: &GuideArgs) -> Result<()> {
    guide::run(app, a)
}
