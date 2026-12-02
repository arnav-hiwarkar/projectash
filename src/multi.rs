//! Across repos: review, fork, run, push, pr (SPEC §8). Owner: M5.

use anyhow::Result;

use crate::cli::{ForkArgs, PrArgs, PushArgs, ReviewArgs, RunArgs};
use crate::error;
use crate::locate::App;

pub fn review(_app: &App, _a: &ReviewArgs) -> Result<()> {
    error::todo("review")
}

pub fn fork(_app: &App, _a: &ForkArgs) -> Result<()> {
    error::todo("fork")
}

pub fn run(_app: &App, _a: &RunArgs) -> Result<()> {
    error::todo("run")
}

pub fn push(_app: &App, _a: &PushArgs) -> Result<()> {
    error::todo("push")
}

pub fn pr(_app: &App, _a: &PrArgs) -> Result<()> {
    error::todo("pr")
}
