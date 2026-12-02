//! Projects and workspaces (SPEC §7.2-§7.6, §10.2). Owner: M2.

mod cmdline;

use anyhow::Result;

use crate::cli::{
    AddArgs, ContextArgs, DoneArgs, DropArgs, NewArgs, OpenArgs, PathArgs, RenameArgs,
};
use crate::error;
use crate::locate::App;

pub fn new(_app: &App, _a: &NewArgs) -> Result<()> {
    error::todo("new")
}

pub fn open(_app: &App, _a: &OpenArgs) -> Result<()> {
    error::todo("open")
}

pub fn add(_app: &App, _a: &AddArgs) -> Result<()> {
    error::todo("add")
}

pub fn drop(_app: &App, _a: &DropArgs) -> Result<()> {
    error::todo("drop")
}

pub fn overview(_app: &App) -> Result<()> {
    error::todo("main")
}

pub fn path(_app: &App, _a: &PathArgs) -> Result<()> {
    error::todo("path")
}

pub fn rename(_app: &App, _a: &RenameArgs) -> Result<()> {
    error::todo("rename")
}

pub fn done(_app: &App, _a: &DoneArgs) -> Result<()> {
    error::todo("done")
}

pub fn context(_app: &App, _a: &ContextArgs) -> Result<()> {
    error::todo("context")
}
