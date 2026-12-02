//! Memory: learn, recall, resume, note, triage, log (SPEC §10). Owner: M3.

mod log;
mod resume;
mod text;
#[allow(unused_imports)] // until the M3 log wiring calls them
pub use log::{Entry, filter, layer_text, next, parse, render};
#[allow(unused_imports)] // until the M3 resume wiring calls them
pub use resume::{Resume, render_resume, repo_bullet, warnings};
#[allow(unused_imports)] // until the M3 learn/note wiring calls them
pub use text::{check_learning, check_secret, known_in, looks_secret, normalize};
mod recall;
#[allow(unused_imports)] // until the recall command calls them
pub use recall::{Hit, Source, rank, render_hits, search};

use anyhow::Result;

use crate::cli::{LearnArgs, LogArgs, NoteArgs, RecallArgs, ResumeArgs, TriageArgs};
use crate::error;
use crate::locate::App;

pub fn learn(_app: &App, _a: &LearnArgs) -> Result<()> {
    error::todo("learn")
}

pub fn recall(_app: &App, _a: &RecallArgs) -> Result<()> {
    error::todo("recall")
}

pub fn resume(_app: &App, _a: &ResumeArgs) -> Result<()> {
    error::todo("resume")
}

pub fn note(_app: &App, _a: &NoteArgs) -> Result<()> {
    error::todo("note")
}

pub fn triage(_app: &App, _a: &TriageArgs) -> Result<()> {
    error::todo("triage")
}

pub fn log(_app: &App, _a: &LogArgs) -> Result<()> {
    error::todo("log")
}
