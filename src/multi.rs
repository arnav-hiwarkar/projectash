//! Across repos: review, fork, run, push, pr (SPEC §8). Owner: M5.

mod fmt;
mod prblock;
mod run;
mod topo;
#[allow(unused_imports)] // until M1/M2a/M5 call them; removed in the M9 cleanup
pub use fmt::{RunResult, any_failed, fork_name, header, render_summary, review_name};
#[allow(unused_imports)] // until M1/M2a/M5 call them; removed in the M9 cleanup
pub use prblock::{BEGIN, END, block, body, title, with_block};
#[allow(unused_imports)] // until M1/M2a/M5 call them; removed in the M9 cleanup
pub use topo::{cycle_message, find_cycle, order, topo, with_deps};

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

pub fn run(app: &App, a: &RunArgs) -> Result<()> {
    run::run(app, a)
}

pub fn push(_app: &App, _a: &PushArgs) -> Result<()> {
    error::todo("push")
}

pub fn pr(_app: &App, _a: &PrArgs) -> Result<()> {
    error::todo("pr")
}
