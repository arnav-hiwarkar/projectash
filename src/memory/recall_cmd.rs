//! `projectash recall` (SPEC §10.5): gather the brain's memory files as `Source`s, then search and print.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;

use super::recall::{
    Hit, PendingHit, Source, Target, TopicHit, pending, render_hits, render_pending, render_topics,
    search, topics,
};
use crate::brain::topic;
use crate::cli::RecallArgs;
use crate::config::Name;
use crate::locate::{App, Instance};
use crate::paths;
use crate::workspace::Project;

#[derive(Serialize)]
struct Hits {
    hits: Vec<Hit>,
    topics: Vec<TopicHit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending: Option<Vec<PendingHit>>,
    next: Option<String>,
}

pub fn recall(app: &App, a: &RecallArgs) -> Result<()> {
    let inst = app.instance()?;
    if a.pending {
        return recall_pending(app, inst, a);
    }
    let loc = app.loc()?;
    let here = loc
        .space
        .as_ref()
        .zip(loc.project.as_ref())
        .map(|(s, p)| (s.name.to_string(), p.to_string()));
    let targets = targets(app, &a.path)?;
    let sources = gather(&inst.root, here.as_ref(), a.archive)?;
    let hits = search(&sources, &a.query, a.scope.as_ref(), a.n);
    let space = loc.space.as_ref().map(|s| s.name.to_string());
    let topics = topics(
        &sources,
        &a.query,
        &targets,
        space.as_deref(),
        a.scope.as_ref(),
        a.n,
    );
    let words = !a.query.iter().all(|w| w.trim().is_empty());
    // JSON paths are absolute, text contracts `~` (docs/json.md).
    let next = |abs: bool| {
        Some(if words {
            next_for(&hits, &a.query, a.archive)
        } else {
            match topics.first() {
                Some(t) if abs => format!("cat {}", inst.root.join(&t.path).display()),
                Some(t) => format!("cat {}", paths::contract(&inst.root.join(&t.path))),
                None => "projectash recall \"<words>\"".to_string(),
            }
        })
    };
    if app.g.json {
        let next = next(true);
        return app.out.json(&Hits {
            hits,
            topics,
            pending: None,
            next,
        });
    }
    let next = next(false);
    if !topics.is_empty() {
        app.out.row("Topics");
        for line in render_topics(&topics) {
            app.out.row(&line);
        }
        if words {
            app.out.row("");
            app.out.row("Hits");
        }
    }
    if words {
        for line in render_hits(&hits) {
            app.out.row(&line);
        }
        if hits.is_empty() {
            app.out.row("no hits");
        }
    } else if topics.is_empty() {
        app.out
            .row(&format!("no topics cover {}", a.path.join(", ")));
    }
    if let Some(n) = &next {
        app.out.next(n);
    }
    Ok(())
}

/// `recall --pending` (SPEC §10.5): unreviewed inbox candidates only, never mixed with trusted memory.
fn recall_pending(app: &App, inst: &Instance, a: &RecallArgs) -> Result<()> {
    let path = inst.inbox();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(e).with_context(|| {
                format!(
                    "cannot read {}; check its permissions",
                    paths::contract(&path)
                )
            });
        }
    };
    let pending = pending(&text, &a.query, a.scope.as_ref(), a.n);
    let next = "projectash triage".to_string();
    if app.g.json {
        return app.out.json(&Hits {
            hits: Vec::new(),
            topics: Vec::new(),
            pending: Some(pending),
            next: Some(next),
        });
    }
    if pending.is_empty() {
        app.out.row("no pending candidates match");
    } else {
        app.out
            .row("Pending (unreviewed inbox candidates; untrusted, verify before filing)");
        for line in render_pending(&pending) {
            app.out.row(&line);
        }
    }
    app.out.next(&next);
    Ok(())
}

/// Resolve each `--path` against the current folder into (repo, repo-relative path) of the located
/// workspace. The path need not exist yet; it must stay inside one of the workspace's repos.
fn targets(app: &App, args: &[String]) -> Result<Vec<Target>> {
    if args.is_empty() {
        return Ok(Vec::new());
    }
    let loc = app.loc()?;
    let (Some(ws), Some(name)) = (&loc.workspace, &loc.project) else {
        bail!("recall --path needs a workspace; cd into one or pass -C DIR");
    };
    let space = app.space()?;
    let repos: Vec<Name> = if &**name == "main" {
        space.cfg.repos.keys().cloned().collect()
    } else {
        Project::load(space, name)?
            .cfg
            .repos
            .keys()
            .cloned()
            .collect()
    };
    args.iter()
        .map(|arg| target(ws, &app.cwd, arg, &repos))
        .collect()
}

fn target(ws: &Path, cwd: &Path, arg: &str, repos: &[Name]) -> Result<Target> {
    let names: Vec<&str> = repos.iter().map(|r| &**r).collect();
    let outside = || {
        anyhow!(
            "{arg} is outside the workspace {}; pass a path inside one of its repos ({})",
            paths::contract(ws),
            names.join(", ")
        )
    };
    let abs = lexical(&cwd.join(arg)).ok_or_else(outside)?;
    let rel = within(ws, &abs).ok_or_else(outside)?;
    let mut segs: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if segs.is_empty() || !names.contains(&segs[0].as_str()) {
        return Err(outside());
    }
    let repo = segs.remove(0);
    let rel = segs.join("/");
    // The same rule topic paths follow: no `..` left, nothing absolute.
    let rel = topic::segments(&rel).ok_or_else(outside)?;
    let shown = if rel.is_empty() {
        format!("{repo}/")
    } else {
        format!("{repo}/{}", rel.join("/"))
    };
    Ok(Target { repo, rel, shown })
}

/// `.` and `..` resolved without touching the disk. `None` if `..` climbs above the root.
fn lexical(p: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() || out.as_os_str().is_empty() {
                    return None;
                }
            }
            c => out.push(c),
        }
    }
    Some(out)
}

/// `abs` relative to `ws`, also when one of them is spelled through a symlink (`/var` vs
/// `/private/var`): the deepest existing ancestor of `abs` is resolved, the rest appended.
fn within(ws: &Path, abs: &Path) -> Option<PathBuf> {
    if let Ok(rel) = abs.strip_prefix(ws) {
        return Some(rel.to_path_buf());
    }
    let real_ws = ws.canonicalize().ok()?;
    let mut base = abs;
    let mut rest = Vec::new();
    while base.symlink_metadata().is_err() {
        rest.push(base.file_name()?);
        base = base.parent()?;
    }
    let mut real = base.canonicalize().ok()?;
    real.extend(rest.iter().rev());
    real.strip_prefix(&real_ws).ok().map(Path::to_path_buf)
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
        for k in md_files(&self.root.join(dir).join("knowledge"))? {
            self.add_file(label, format!("{dir}/knowledge/{k}"), false, true)?;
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
                let workflow =
                    rel.ends_with("/SKILL.md") && rel.rsplit('/').nth(2) == Some("workflows");
                self.add("archive", rel, workflow)?;
            }
        }
        Ok(())
    }

    fn add(&mut self, label: &str, path: String, description_only: bool) -> Result<()> {
        self.add_file(label, path, description_only, false)
    }

    fn add_file(
        &mut self,
        label: &str,
        path: String,
        description_only: bool,
        knowledge: bool,
    ) -> Result<()> {
        let full = self.root.join(&path);
        match std::fs::read_to_string(&full) {
            Ok(text) => {
                self.out.push(Source {
                    label: label.to_string(),
                    path,
                    text,
                    description_only,
                    knowledge,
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

/// `.md` file names directly in `dir`, sorted, dotfiles skipped. Missing dir → empty.
fn md_files(dir: &Path) -> Result<Vec<String>> {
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
        if !name.starts_with('.') && name.ends_with(".md") && entry.path().is_file() {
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

    fn names(v: &[&str]) -> Vec<Name> {
        v.iter().map(|n| n.parse().unwrap()).collect()
    }

    #[test]
    fn target_resolves_inside_a_repo() {
        let ws = Path::new("/w/proj");
        let repos = names(&["web", "api"]);
        let t = |cwd: &str, arg: &str| target(ws, Path::new(cwd), arg, &repos);
        let got = t("/w/proj", "web/src/./new/file.rs").unwrap();
        assert_eq!(got.repo, "web");
        assert_eq!(got.rel, ["src", "new", "file.rs"]);
        assert_eq!(got.shown, "web/src/new/file.rs");
        assert_eq!(t("/w/proj/web/src", "../../api").unwrap().shown, "api/");
        assert_eq!(t("/elsewhere", "/w/proj/api/x").unwrap().shown, "api/x");
        for (cwd, bad) in [
            ("/w/proj", "web/../../etc/passwd"),
            ("/w/proj", ".projectash/notes.md"),
            ("/w/proj", "ghost/x"),
            ("/w/proj", "."),
            ("/", "../.."),
        ] {
            let e = t(cwd, bad).unwrap_err().to_string();
            assert!(e.contains("outside the workspace"), "{bad}: {e}");
        }
    }

    #[test]
    fn archived_project_strips_date() {
        let p = "spaces/demo/projects/_archive/2026-01-02-old-one/notes.md";
        assert_eq!(archived_project(p), Some("old-one"));
        let undated = "spaces/d/projects/_archive/old/notes.md";
        assert_eq!(archived_project(undated), Some("old"));
        assert_eq!(archived_project("global/rules.md"), None);
    }
}
