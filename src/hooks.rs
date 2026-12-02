//! Space hooks (SPEC §4.3 `[hooks]`). The seam callers use now; packet hooks (M7) fills it in.

mod trust;

use std::path::Path;

use crate::config::Name;
use crate::locate::{App, Space};
#[allow(unused_imports)] // until packet hooks (M7) calls them
pub use trust::{Trust, decide, hook_env, preview};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    AfterWorkspace,
    BeforeDone,
    AfterSync,
}

impl Event {
    /// The `[hooks]` key in space.toml.
    pub fn key(self) -> &'static str {
        match self {
            Event::AfterWorkspace => "after_workspace",
            Event::BeforeDone => "before_done",
            Event::AfterSync => "after_sync",
        }
    }
}

pub fn run(
    _app: &App,
    _space: &Space,
    _event: Event,
    _ws: &Path,
    _project: &Name,
    _repos: &[Name],
) {
    // packet hooks (M7) implements this
}
