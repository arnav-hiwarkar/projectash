//! `projectash recall` (SPEC §10.5): gather the brain's memory files as `Source`s, then search and print.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;

use super::recall::{Hit, Source, render_hits, search};
use crate::cli::RecallArgs;
use crate::locate::App;

#[derive(Serialize)]
struct Hits {
    hits: Vec<Hit>,
    next: Option<String>,
}

pub fn recall(app: &App, a: &RecallArgs) -> Result<()> {
    let inst = app.instance()?;
    let loc = app.loc()?;
    let here = loc
        .space
        .as_ref()
        .zip(loc.project.as_ref())
        .map(|(s, p)| (s.name.to_string(), p.to_string()));
    let sources = gather(&inst.root, here.as_ref(), a.archive)?;
    let hits = search(&sources, &a.query, a.scope.as_ref(), a.n);
    let next = Some(next_for(&hits, &a.query, a.archive));
    if app.g.json {
        return app.out.json(&Hits { hits, next });
    }
    for line in render_hits(&hits) {
        app.out.row(&line);
    }
    if hits.is_empty() {
        app.out.row("no hits");
    }
    if let Some(n) = &next {
        app.out.next(n);
    }
    Ok(())
}

/// Every view ends with a `→` line (SPEC §22): widen to the archive first; after an archive
/// search, the history of the first archived project hit, else the brain's history.
fn next_for(hits: &[Hit], query: &[String], archive: bool) -> String {
    if !archive {
        return format!("projectash recall --archive {}", query.join(" "));
    }
    hits.iter()
        .filter(|h| h.layer == "archive")
        .find_map(|h| archived_project(&h.path))
        .map_or_else(
            || "projectash log".to_string(),
            |p| format!("projectash log --project {p}"),
        )
}

/// `spaces/<s>/projects/_archive/<date>-<name>/…` → `<name>`.
fn archived_project(path: &str) -> Option<&str> {
    let dir = path
        .split_once("/projects/_archive/")?
        .1
        .split('/')
        .next()?;
    let dated = dir.as_bytes().get(10) == Some(&b'-')
        && dir
            .get(..10)
            .is_some_and(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok());
    Some(if dated { &dir[11..] } else { dir })
}

/// Every memory file of the brain at `root`, labelled. `here` is the located (space, project).
fn gather(root: &Path, here: Option<&(String, String)>, archive: bool) -> Result<Vec<Source>> {
    let mut g = Gather {
        root,
        out: Vec::new(),
    };
    g.layer("global", "global", &["rules.md", "learnings.md"])?;
    for s in dirs(&root.join("spaces"))? {
        if !root.join("spaces").join(&s).join("space.toml").is_file() {
            continue;
        }
        let sd = format!("spaces/{s}");
        g.layer(&format!("space:{s}"), &sd, &["rules.md", "learnings.md"])?;
        for r in dirs(&root.join(&sd).join("repos"))? {
            g.layer(
                &format!("repo:{r}"),
                &format!("{sd}/repos/{r}"),
                &["rules.md", "learnings.md"],
            )?;
        }
        let pd = format!("{sd}/projects");
        for p in dirs(&root.join(&pd))? {
            if p == "_archive" {
                continue;
            }
            let label = if here.is_some_and(|(hs, hp)| *hs == s && *hp == p) {
                "project".to_string()
            } else {
                format!("project:{p}")
            };
            g.layer(&label, &format!("{pd}/{p}"), &["notes.md", "rules.md"])?;
        }
        if archive {
            g.archive(&format!("{pd}/_archive"))?;
        }
    }
    Ok(g.out)
}

struct Gather<'a> {
    root: &'a Path,
    out: Vec<Source>,
}

impl Gather<'_> {
    /// `files` in `dir` plus the descriptions of `dir/workflows/*/SKILL.md`.
    fn layer(&mut self, label: &str, dir: &str, files: &[&str]) -> Result<()> {
        for f in files {
            self.add(label, format!("{dir}/{f}"), false)?;
        }
        for w in dirs(&self.root.join(dir).join("workflows"))? {
            self.add(label, format!("{dir}/workflows/{w}/SKILL.md"), true)?;
        }
        Ok(())
    }

    /// Every `.md` file below `dir`, sorted.
    fn archive(&mut self, dir: &str) -> Result<()> {
        let mut files = Vec::new();
        walk(&self.root.join(dir), &mut files)?;
        files.sort();
        for f in files {
            if let Ok(rel) = f.strip_prefix(self.root) {
                let rel = rel.to_string_lossy().into_owned();
                self.add("archive", rel, false)?;
            }
        }
        Ok(())
    }

    fn add(&mut self, label: &str, path: String, description_only: bool) -> Result<()> {
        let full = self.root.join(&path);
        match std::fs::read_to_string(&full) {
            Ok(text) => {
                self.out.push(Source {
                    label: label.to_string(),
                    path,
                    text,
                    description_only,
                });
                Ok(())
            }
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::IsADirectory) => Ok(()),
            Err(e) => Err(e)
                .with_context(|| format!("cannot read {}; check its permissions", full.display())),
        }
    }
}

/// Subfolder names of `dir`, sorted, dotfiles skipped. Missing dir → empty.
fn dirs(dir: &Path) -> Result<Vec<String>> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(e)
                .with_context(|| format!("cannot list {}; check its permissions", dir.display()));
        }
    };
    let mut out = Vec::new();
    for entry in rd {
        let entry = entry.with_context(|| format!("cannot list {}", dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && entry.path().is_dir() {
            out.push(name);
        }
    }
    out.sort();
    Ok(out)
}

/// Every `.md` file below `dir`. Missing dir → nothing.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(e)
                .with_context(|| format!("cannot list {}; check its permissions", dir.display()));
        }
    };
    for entry in rd {
        let path = entry
            .with_context(|| format!("cannot list {}", dir.display()))?
            .path();
        if path.is_dir() {
            walk(&path, out)?;
        } else if path.extension().is_some_and(|x| x == "md") {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_project_strips_date() {
        let p = "spaces/demo/projects/_archive/2026-01-02-old-one/notes.md";
        assert_eq!(archived_project(p), Some("old-one"));
        let undated = "spaces/d/projects/_archive/old/notes.md";
        assert_eq!(archived_project(undated), Some("old"));
        assert_eq!(archived_project("global/rules.md"), None);
    }
}
