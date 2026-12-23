//! Memory: learn, recall, resume, note, triage, log (SPEC §10).

pub mod brief;
mod log;
mod resume;
mod text;
mod write;
pub use log::{filter, layer_text, next, parse, render};
pub use resume::{Resume, render_resume, warnings};
mod recall;
mod recall_cmd;
pub use recall_cmd::recall;
pub use write::learn;
pub use write::note;

use anyhow::{Context, Result};

use crate::cli::{LogArgs, ResumeArgs, TriageArgs};
use crate::locate::App;

/// `resume [NAME]` (SPEC §10.6): the session brief. Fetches stale mirrors and asks gh for PRs unless `--no-fetch`.
pub fn resume(app: &App, a: &ResumeArgs) -> Result<()> {
    let space = app.space()?;
    let name = app.project_name(a.name.as_ref())?;
    if crate::views::is_overview(space, &name) {
        return crate::views::overview(app, space);
    }
    let p = crate::workspace::Project::load(space, &name)?;
    let repos: Vec<_> = p.cfg.repos.keys().cloned().collect();
    crate::sync::fetch_if_stale(app, space, &repos)?;
    let summary = crate::model::project(app, space, &p, !app.g.no_fetch)?;
    let notes_file = p.dir.join("notes.md");
    let notes = match std::fs::read_to_string(&notes_file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(e).with_context(|| {
                format!(
                    "cannot read {}; check its permissions",
                    crate::paths::contract(&notes_file)
                )
            });
        }
    };
    let mut earlier = std::collections::BTreeMap::new();
    let mut current = |heading: &str, key: &str, entries: usize, bytes: usize| -> Vec<String> {
        let body = crate::md::section_body(&notes, heading).unwrap_or_default();
        let c = brief::current(&body, entries, bytes);
        if c.earlier > 0 {
            earlier.insert(key.to_string(), c.earlier);
        }
        c.lines
    };
    let status = current("Status", "status", brief::MAX_ENTRIES, brief::MAX_BYTES);
    let next_steps = current(
        "Next steps",
        "next_steps",
        brief::MAX_ENTRIES,
        brief::MAX_BYTES,
    );
    let handoff = current(
        "Handoff",
        "handoff",
        brief::HANDOFF_ENTRIES,
        brief::HANDOFF_BYTES,
    );
    let mut commits = std::collections::BTreeMap::new();
    for r in summary.repos.iter().filter(|r| r.present) {
        let log = crate::git::run(
            &r.path,
            [
                "log",
                "--format=%s",
                "-n",
                "10",
                &format!("origin/{}..HEAD", r.base),
            ],
        )
        .with_context(|| format!("cannot list commits of {} since origin/{}", r.repo, r.base))?;
        commits.insert(
            r.repo.to_string(),
            log.lines().map(String::from).collect::<Vec<_>>(),
        );
    }
    let inbox = crate::brain::inbox(app.instance()?)?
        .iter()
        .filter(|e| e.from.as_ref() == Some(&name))
        .map(crate::brain::inbox_line)
        .collect();
    let now = chrono::Utc::now();
    let next = crate::views::render::next_for_resume(&summary);
    let r = Resume {
        status,
        next_steps,
        handoff,
        earlier,
        notes_file,
        commits,
        inbox,
        warnings: warnings(&summary, now),
        project: summary,
    };
    if app.g.json {
        return app
            .out
            .json(&serde_json::json!({ "resume": r, "next": next }));
    }
    app.out
        .row(render_resume(&r, now, &next, &app.out).trim_end());
    Ok(())
}

/// Count observations, never echo untrusted inbox content into the curator prompt.
fn review_counts(
    entries: &[crate::brain::InboxEntry],
    today: chrono::NaiveDate,
    days: u32,
) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut aged = 0;
    let mut repeated = 0;
    for entry in entries {
        if (today - entry.date).num_days() >= i64::from(days) {
            aged += 1;
        }
        if !seen.insert((&entry.to, text::normalize(&entry.text))) {
            repeated += 1;
        }
    }
    format!("{aged} aged at least {days} days, {repeated} repeated within a scope")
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
            ("inbox_lines", &crate::space::plural(inbox.len(), "line")),
            ("inbox_oldest", &oldest),
            (
                "review_counts",
                &review_counts(
                    &inbox,
                    chrono::Local::now().date_naive(),
                    inst.cfg.views.stale_days,
                ),
            ),
            ("imports", &bullets(&imports)),
            ("over_budget", &bullets(&over)),
            ("rules_kb", &inst.cfg.budget.rules_kb.to_string()),
            ("learnings_kb", &inst.cfg.budget.learnings_kb.to_string()),
        ],
    );
    if app.out.json {
        let next = format!(
            "open {} in your agent tool and paste this",
            inst.root.display()
        );
        return app
            .out
            .json(&serde_json::json!({ "prompt": prompt.trim_end(), "next": next }));
    }
    app.out.row(prompt.trim_end());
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
pub fn imported_dirs(root: &std::path::Path) -> Result<Vec<std::path::PathBuf>> {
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
        // A subject without a scope has `scope: null` (docs/json.md: a missing value is null).
        let rows: Vec<serde_json::Value> = entries
            .iter()
            .map(|e| {
                serde_json::json!({
                    "date": e.date,
                    "kind": e.kind,
                    "scope": (!e.scope.is_empty()).then_some(&e.scope),
                    "summary": e.summary,
                })
            })
            .collect();
        return app
            .out
            .json(&serde_json::json!({ "entries": rows, "next": next(&entries) }));
    }
    if entries.is_empty() {
        app.out.row("no brain commits match");
    }
    for line in render(&entries) {
        app.out.row(&line);
    }
    if let Some(cmd) = next(&entries) {
        app.out.next(&cmd);
    }
    Ok(())
}
