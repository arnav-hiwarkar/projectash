//! Memory: learn, recall, resume, note, triage, log (SPEC §10). Owner: M3.

mod log;
mod resume;
mod text;
pub use log::{Entry, filter, layer_text, next, parse, render};
#[allow(unused_imports)] // until the M3 resume wiring calls them
pub use resume::{Resume, render_resume, repo_bullet, warnings};
#[allow(unused_imports)] // until the M3 learn/note wiring calls them
pub use text::{check_learning, check_secret, known_in, looks_secret, normalize};
mod recall;
#[allow(unused_imports)] // until the recall command calls them
pub use recall::{Hit, Source, rank, render_hits, search};

use anyhow::{Context, Result};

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

pub fn triage(app: &App, _a: &TriageArgs) -> Result<()> {
    let inst = app.instance()?;
    let inbox = crate::brain::inbox(inst)?;
    let oldest = inbox
        .iter()
        .map(|e| e.date)
        .min()
        .map_or_else(|| "none".to_string(), |d| d.to_string());
    let rel = |p: &std::path::Path| {
        p.strip_prefix(&inst.root)
            .unwrap_or(p)
            .display()
            .to_string()
    };
    let imports: Vec<String> = imported_dirs(&inst.root)?.iter().map(|p| rel(p)).collect();
    let over: Vec<String> = crate::brain::over_budget(inst)?
        .iter()
        .map(|(p, bytes, limit)| format!("{} ({} KB > {limit} KB)", rel(p), bytes.div_ceil(1024)))
        .collect();
    let brain = crate::paths::contract(&inst.root);
    let template = crate::builtin::get("memory/triage.md")
        .ok_or_else(|| anyhow::anyhow!("built-in triage prompt missing; reinstall projectash"))?;
    let prompt = crate::blueprint::substitute(
        template,
        &[
            ("brain", &brain),
            ("inbox_count", &inbox.len().to_string()),
            ("inbox_oldest", &oldest),
            ("imports", &bullets(&imports)),
            ("over_budget", &bullets(&over)),
            ("rules_kb", &inst.cfg.budget.rules_kb.to_string()),
            ("learnings_kb", &inst.cfg.budget.learnings_kb.to_string()),
        ],
    );
    app.out.say(prompt.trim_end());
    app.out
        .next(&format!("open {brain} in your agent tool and paste this"));
    Ok(())
}

/// Indented `- item` lines for the triage prompt; `- none` when empty.
fn bullets(items: &[String]) -> String {
    if items.is_empty() {
        return "  - none".to_string();
    }
    items
        .iter()
        .map(|i| format!("  - {i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every `spaces/*/imported/*` folder, sorted.
fn imported_dirs(root: &std::path::Path) -> Result<Vec<std::path::PathBuf>> {
    let mut out = Vec::new();
    for space in subdirs(&root.join("spaces"))? {
        out.extend(subdirs(&space.join("imported"))?);
    }
    out.sort();
    Ok(out)
}

/// Child folders of `dir`; a missing `dir` has none.
fn subdirs(dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(e).with_context(|| {
                format!(
                    "cannot list {}; check its permissions",
                    crate::paths::contract(dir)
                )
            });
        }
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("cannot list {}", crate::paths::contract(dir)))?
            .path();
        if path.is_dir() {
            out.push(path);
        }
    }
    Ok(out)
}

#[derive(serde::Serialize)]
struct LogJson {
    entries: Vec<Entry>,
}

pub fn log(app: &App, a: &LogArgs) -> Result<()> {
    let inst = app.instance()?;
    let layer = match &a.layer {
        Some(crate::cli::Scope::Project) => Some(app.project_name(None)?.to_string()),
        Some(s) => Some(layer_text(s)),
        None => None,
    };
    let project = a.project.as_ref().map(|p| p.to_string());
    let fetch = if layer.is_some() || project.is_some() {
        a.n.saturating_mul(5)
    } else {
        a.n
    };
    let has_commits = crate::git::ok(&inst.root, ["rev-parse", "-q", "--verify", "HEAD"])?;
    let text = if has_commits {
        crate::git::run(
            &inst.root,
            [
                "log",
                &format!("-n{fetch}"),
                "--date=short",
                "--format=%ad%x1f%s",
            ],
        )?
    } else {
        String::new()
    };
    let entries = filter(
        text.lines().filter_map(parse).collect(),
        project.as_deref(),
        layer.as_deref(),
        a.n,
    );
    if app.out.json {
        return app.out.json(&LogJson { entries });
    }
    if entries.is_empty() {
        app.out.say("no brain commits match");
    }
    for line in render(&entries) {
        app.out.say(&line);
    }
    if let Some(cmd) = next(&entries) {
        app.out.next(&cmd);
    }
    Ok(())
}
