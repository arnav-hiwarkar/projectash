//! Across repos: review, fork, run, push, pr (SPEC §8). Owner: M5.

mod fmt;
mod lease;
mod pr;
mod prblock;
mod push;
mod run;
mod topo;
#[allow(unused_imports)] // until M1/M2a/M5 call them; removed in the M9 cleanup
pub use fmt::{RunResult, any_failed, fork_name, header, render_summary, review_name};
#[allow(unused_imports)] // until M1/M2a/M5 call them; removed in the M9 cleanup
pub use prblock::{BEGIN, END, block, body, title, with_block};
#[allow(unused_imports)] // until M1/M2a/M5 call them; removed in the M9 cleanup
pub use topo::{cycle_message, find_cycle, order, topo, with_deps};

pub use lease::{lease_begin, lease_discard, lease_promote, lease_take, usable_lease};
#[allow(unused_imports)] // packet pr calls these
pub use push::{PushAction, PushResult, push_action, push_repos};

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

pub fn push(app: &App, a: &PushArgs) -> Result<()> {
    push::push(app, a)
}

pub fn pr(app: &App, a: &PrArgs) -> Result<()> {
    pr::pr(app, a)
}
