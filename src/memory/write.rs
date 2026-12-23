//! `learn` and `note`: guarded, deduped, committed writes to the brain (SPEC §10.4, §10.6, M3 §1–2).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::text::{check_learning, check_secret, known_in};
use crate::brain::{self, InboxEntry};
use crate::cli::{LearnArgs, NoteArgs, Scope, Section};
use crate::config::Name;
use crate::error::usage;
use crate::locate::{App, Space};
use crate::out::Sym;
use crate::workspace::Project;
use crate::{lock, md, paths};

const NO_PROJECT_LEARN: &str = "no project here; pass --to repo:<r>|space|global";
const NO_PROJECT_NOTE: &str = "no project here; run note inside a workspace or pass -C <workspace>";
const COMMIT_CHARS: usize = 60;

pub fn learn(app: &App, a: &LearnArgs) -> Result<()> {
    let text = joined(&a.text, "learn")?;
    let inst = app.instance()?;
    let here = app.loc()?.project.clone();
    let scope = match (&a.to, &here) {
        (Some(s), _) => s.clone(),
        (None, Some(_)) => Scope::Project,
        (None, None) => return Err(usage(NO_PROJECT_LEARN)),
    };
    // `to=` / commit scope: the space is named (`space:<name>`, SPEC §10.4), like repo:<name>.
    let (target, commit_scope) = match &scope {
        Scope::Project => {
            let name = here.as_ref().ok_or_else(|| usage(NO_PROJECT_LEARN))?;
            let p = Project::load(app.space()?, name)?;
            (p.dir.join("notes.md"), name.to_string())
        }
        Scope::Repo(r) => {
            let space = app.space()?;
            check_repo(space, r)?;
            let file = space.dir.join("repos").join(&**r).join("learnings.md");
            (file, scope.to_string())
        }
        Scope::Space => {
            let space = app.space()?;
            (
                space.dir.join("learnings.md"),
                format!("space:{}", space.name),
            )
        }
        Scope::Global => (inst.root.join("global/learnings.md"), scope.to_string()),
    };
    if let Some(by) = &a.by {
        if scope == Scope::Project {
            return Err(usage(
                "--by labels inbox observations; pass --to repo:<r>|space|global",
            ));
        }
        check_secret(by)?;
    }
    check_learning(&text)?;
    check_secret(&text)?;

    let l = lock::brain(&inst.root)?;
    let inbox = inst.inbox();
    let target_doc = read(&target, "")?;
    let inbox_doc = read(&inbox, "# Inbox\n")?;
    for (file, doc) in [(&target, &target_doc), (&inbox, &inbox_doc)] {
        if known_in(doc, &text) {
            app.out
                .say(&format!("already known (in {})", rel(&inst.root, file)));
            return Ok(());
        }
    }
    let date = chrono::Local::now().date_naive();
    let (file, doc) = if scope == Scope::Project {
        let bullet = format!("- [{}] {text}", date.format("%Y-%m-%d"));
        let doc = md::append_to_section(&target_doc, "Learnings", &bullet);
        (&target, doc)
    } else {
        let line = brain::inbox_line(&InboxEntry {
            date,
            to: commit_scope.clone(),
            from: here,
            by: a.by.clone(),
            text: text.clone(),
        });
        (&inbox, append_line(&inbox_doc, &line))
    };
    let summary: String = text.chars().take(COMMIT_CHARS).collect();
    let msg = format!("learn({commit_scope}): {summary}");
    brain::write_and_commit(&l, inst, file, &doc, &msg)?;
    app.out
        .say(&format!("learned {} {scope}", app.out.sym(Sym::Next)));
    Ok(())
}

pub fn note(app: &App, a: &NoteArgs) -> Result<()> {
    let text = joined(&a.text, "note")?;
    let inst = app.instance()?;
    let name = app
        .loc()?
        .project
        .clone()
        .ok_or_else(|| usage(NO_PROJECT_NOTE))?;
    let p = Project::load(app.space()?, &name)?;
    check_secret(&text)?;
    let section = heading(a.section);

    let l = lock::brain(&inst.root)?;
    let file = p.dir.join("notes.md");
    let doc = read(&file, "")?;
    let date = chrono::Local::now().date_naive();
    let bullet = format!("- [{}] {text}", date.format("%Y-%m-%d"));
    let doc = md::append_to_section(&doc, section, &bullet);
    brain::write_and_commit(&l, inst, &file, &doc, &format!("note({name}): {section}"))?;
    app.out
        .say(&format!("noted {} {section}", app.out.sym(Sym::Next)));
    Ok(())
}

/// The notes.md heading for a section, without `## `.
fn heading(s: Section) -> &'static str {
    match s {
        Section::Status => "Status",
        Section::Decisions => "Decisions",
        Section::OpenQuestions => "Open questions",
        Section::NextSteps => "Next steps",
        Section::Learnings => "Learnings",
    }
}

/// The words joined with spaces and trimmed; blank text is a usage error.
fn joined(words: &[String], cmd: &str) -> Result<String> {
    let text = words.join(" ").trim().to_string();
    if text.is_empty() {
        return Err(usage(format!(
            "nothing to {cmd}; pass the text: projectash {cmd} TEXT"
        )));
    }
    Ok(text)
}

fn check_repo(space: &Space, r: &Name) -> Result<()> {
    if space.cfg.repos.contains_key(r) {
        return Ok(());
    }
    let known: Vec<String> = space.cfg.repos.keys().map(|n| n.to_string()).collect();
    let known = if known.is_empty() {
        "none".to_string()
    } else {
        known.join(", ")
    };
    Err(usage(format!(
        "unknown repo '{r}' in space {} (known: {known}) → projectash repo ls",
        space.name
    )))
}

/// The file's text, or `missing` when it doesn't exist.
fn read(path: &Path, missing: &str) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(missing.to_string()),
        Err(e) => Err(e).with_context(|| {
            format!(
                "cannot read {}; check its permissions",
                paths::contract(path)
            )
        }),
    }
}

/// `doc` with `line` appended on its own line.
fn append_line(doc: &str, line: &str) -> String {
    let mut out = doc.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(line);
    out.push('\n');
    out
}

/// `file` relative to the brain root, for messages.
fn rel(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .map(PathBuf::from)
        .unwrap_or_else(|_| file.to_path_buf())
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_line_adds_missing_newline() {
        assert_eq!(append_line("# Inbox", "- x"), "# Inbox\n- x\n");
        assert_eq!(append_line("# Inbox\n", "- x"), "# Inbox\n- x\n");
        assert_eq!(append_line("", "- x"), "- x\n");
    }

    #[test]
    fn headings_match_notes_sections() {
        assert_eq!(heading(Section::NextSteps), "Next steps");
        assert_eq!(heading(Section::OpenQuestions), "Open questions");
    }
}
