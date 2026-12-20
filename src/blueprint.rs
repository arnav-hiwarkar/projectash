//! Blueprints: lookup, substitution, apply, ls/save (SPEC §9.3). Owners: M1, M2, M4.

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use toml_edit::DocumentMut;
use toml_edit::visit_mut::VisitMut;

use crate::cli::BlueprintSaveArgs;
use crate::config::{Name, SpaceConfig};
use crate::locate::{App, Instance, Space};
use crate::lock::{self, BrainLock};
use crate::workspace::Project;
use crate::{brain, builtin, error, paths};

mod merge;
pub use merge::{Listed, Origin, mark_shadowed, merge_toml, render_ls};

/// A blueprint folder: `blueprint.toml` (kept whole in `toml`) plus its template files.
#[derive(Debug, Clone)]
pub struct Blueprint {
    pub name: String,
    pub kind: String,
    pub description: String,
    /// Every file, relative to the blueprint folder, including blueprint.toml.
    pub files: Vec<(PathBuf, String)>,
    /// Files (relative, as in `files`) whose exec bit `apply` must set.
    pub exec: BTreeSet<PathBuf>,
    pub toml: toml::Table,
}

impl Blueprint {
    fn parse(name: &str, files: Vec<(PathBuf, String)>) -> Result<Blueprint> {
        let text = files
            .iter()
            .find(|(p, _)| p == Path::new("blueprint.toml"))
            .map(|(_, t)| t.as_str())
            .ok_or_else(|| anyhow!("blueprint '{name}' has no blueprint.toml"))?;
        let toml: toml::Table = toml::from_str(text)
            .with_context(|| format!("invalid blueprint.toml in blueprint '{name}'"))?;
        let field = |k: &str| toml.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let kind = field("kind").to_string();
        if kind.is_empty() {
            return Err(anyhow!(
                "blueprint '{name}' has no kind; set kind = \"space\", \"project\" or \"repo\" in its blueprint.toml"
            ));
        }
        Ok(Blueprint {
            name: name.to_string(),
            description: field("description").to_string(),
            kind,
            files,
            exec: BTreeSet::new(),
            toml,
        })
    }
}

/// Project fields of a `kind = "project"` blueprint (SPEC §9.3). Missing keys → defaults.
impl Blueprint {
    fn flag(&self, key: &str) -> bool {
        self.toml
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// Repos always included; each must be a valid name.
    pub fn repos(&self) -> Result<Vec<Name>> {
        let Some(v) = self.toml.get("repos") else {
            return Ok(Vec::new());
        };
        let arr = v.as_array().ok_or_else(|| {
            anyhow!(
                "blueprint '{}': repos must be a list of repo names, e.g. repos = [\"api\"]",
                self.name
            )
        })?;
        arr.iter()
            .map(|r| {
                r.as_str()
                    .ok_or_else(|| "not a string".to_string())
                    .and_then(Name::from_str)
                    .map_err(|e| {
                        anyhow!(
                            "blueprint '{}': bad entry in repos: {e}; fix its blueprint.toml",
                            self.name
                        )
                    })
            })
            .collect()
    }

    pub fn ask_repos(&self) -> bool {
        self.flag("ask_repos")
    }

    pub fn deps(&self) -> bool {
        self.flag("deps")
    }

    /// Branch template, default `{{name}}`.
    pub fn branch(&self) -> String {
        self.toml
            .get("branch")
            .and_then(|v| v.as_str())
            .unwrap_or("{{name}}")
            .to_string()
    }

    pub fn open(&self) -> bool {
        self.flag("open")
    }
}

fn builtin_names() -> BTreeSet<&'static str> {
    builtin::dir("blueprints")
        .filter_map(|(rel, _)| rel.split_once('/').map(|(n, _)| n))
        .collect()
}

fn builtin_bp(name: &str) -> Option<Result<Blueprint>> {
    let files: Vec<(PathBuf, String)> = builtin::dir(&format!("blueprints/{name}"))
        .map(|(rel, text)| (PathBuf::from(rel), text.to_string()))
        .collect();
    (!files.is_empty()).then(|| Blueprint::parse(name, files))
}

/// `name` names a folder on disk rather than a blueprint to look up.
fn is_path(name: &str) -> bool {
    name.contains('/') || name.starts_with('.') || name.starts_with('~')
}

/// The user blueprint folders in lookup order: the space's (if any), then global.
fn user_dirs(inst: &Instance, space: Option<&Space>) -> Vec<(Origin, PathBuf)> {
    let mut dirs = Vec::new();
    if let Some(sp) = space {
        dirs.push((Origin::Space, sp.dir.join("blueprints")));
    }
    dirs.push((Origin::Global, inst.root.join("global/blueprints")));
    dirs
}

pub(crate) type Tree = (Vec<(PathBuf, String)>, BTreeSet<PathBuf>);

/// Every file under `dir`, recursively and sorted, relative to it, plus the ones with an exec bit.
pub(crate) fn read_tree(dir: &Path) -> Result<Tree> {
    fn walk(root: &Path, dir: &Path, tree: &mut Tree) -> Result<()> {
        let rd =
            std::fs::read_dir(dir).with_context(|| format!("cannot list {}", dir.display()))?;
        for entry in rd {
            let entry = entry.with_context(|| format!("cannot list {}", dir.display()))?;
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                walk(root, &path, tree)?;
                continue;
            }
            let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            let text = std::fs::read_to_string(&path).with_context(|| {
                format!(
                    "cannot read {} as UTF-8; blueprints hold text files only",
                    path.display()
                )
            })?;
            if meta.permissions().mode() & 0o111 != 0 {
                tree.1.insert(rel.clone());
            }
            tree.0.push((rel, text));
        }
        Ok(())
    }
    let mut tree = (Vec::new(), BTreeSet::new());
    walk(dir, dir, &mut tree)?;
    tree.0.sort();
    Ok(tree)
}

/// Load the blueprint folder `dir` as blueprint `name`.
fn load(name: &str, dir: &Path) -> Result<Blueprint> {
    let (files, exec) = read_tree(dir)?;
    let mut bp =
        Blueprint::parse(name, files).with_context(|| format!("in {}", paths::contract(dir)))?;
    bp.exec = exec;
    Ok(bp)
}

/// Find a blueprint (SPEC §9.3): a path when `name` has a `/` or starts with `.` or `~`; otherwise
/// `spaces/<s>/blueprints/<name>/`, then `global/blueprints/<name>/`, then the built-ins. First match wins.
pub fn find(inst: &Instance, space: Option<&Space>, name: &str) -> Result<Blueprint> {
    if is_path(name) {
        let dir = paths::expand(name)?;
        if !dir.join("blueprint.toml").is_file() {
            return Err(error::usage(format!(
                "no blueprint.toml in {}; point --blueprint at a blueprint folder",
                dir.display()
            )));
        }
        let short = dir
            .canonicalize()
            .ok()
            .and_then(|d| d.file_name().map(|f| f.to_string_lossy().into_owned()))
            .unwrap_or_else(|| name.to_string());
        return load(&short, &dir);
    }
    for (_, dir) in user_dirs(inst, space) {
        let dir = dir.join(name);
        if dir.is_dir() {
            return load(name, &dir);
        }
    }
    if let Some(bp) = builtin_bp(name) {
        return bp;
    }
    let known: Vec<&str> = builtin_names().into_iter().collect();
    Err(error::usage(format!(
        "unknown blueprint '{name}' (built-in: {}) → projectash blueprint ls",
        known.join(", ")
    )))
}

/// Replace `{{key}}` with its value. Unknown keys stay as-is; values are not rescanned.
pub fn substitute(text: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let key = &after[..end];
                match vars.iter().find(|(k, _)| *k == key) {
                    Some((_, v)) => out.push_str(v),
                    None => {
                        out.push_str("{{");
                        out.push_str(key);
                        out.push_str("}}");
                    }
                }
                rest = &after[end + 2..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Parse a TOML template and substitute `vars` inside its string values, so a value (a `--root` with a
/// quote, say) stays one TOML string. `name` is a slug, safe anywhere, so it is substituted in the text
/// first (comments included).
fn substitute_toml(text: &str, vars: &[(&str, &str)]) -> Result<DocumentMut, toml_edit::TomlError> {
    struct Values<'a>(&'a [(&'a str, &'a str)]);
    impl VisitMut for Values<'_> {
        fn visit_string_mut(&mut self, s: &mut toml_edit::Formatted<String>) {
            let new = substitute(s.value(), self.0);
            if new != *s.value() {
                let decor = s.decor().clone();
                *s = toml_edit::Formatted::new(new);
                *s.decor_mut() = decor;
            }
        }
    }
    let names: Vec<(&str, &str)> = vars.iter().copied().filter(|(k, _)| *k == "name").collect();
    let mut doc: DocumentMut = substitute(text, &names).parse()?;
    Values(vars).visit_document_mut(&mut doc);
    Ok(doc)
}

fn knowledge_file(rel: &Path) -> bool {
    rel.components().count() == 2
        && rel.starts_with("knowledge")
        && rel.extension().is_some_and(|ext| ext == "md")
}

/// The direct, plain, visible `knowledge/*.md` documents of project folder `dir`, relative to
/// `knowledge/`. Symlinks, hidden entries, nested files and other files are skipped.
fn read_knowledge(dir: &Path) -> Result<Vec<(PathBuf, String)>> {
    let knowledge = dir.join("knowledge");
    if !knowledge.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&knowledge)
        .with_context(|| format!("cannot list {}", knowledge.display()))?
    {
        let entry = entry.with_context(|| format!("cannot list {}", knowledge.display()))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let rel = PathBuf::from("knowledge").join(name);
        if name.starts_with('.') || !knowledge_file(&rel) {
            continue;
        }
        let path = entry.path();
        if !entry
            .file_type()
            .with_context(|| format!("cannot read {}", path.display()))?
            .is_file()
        {
            continue;
        }
        files.push((PathBuf::from(name), read_text(&path)?));
    }
    files.sort();
    Ok(files)
}

/// Copy the direct plain visible `knowledge/*.md` documents from project folder `from` to
/// `to/knowledge`, verbatim, replacing what was there (additions, edits and deletions carry over).
pub(crate) fn copy_knowledge(l: &BrainLock, from: &Path, to: &Path) -> Result<()> {
    let files = read_knowledge(from)?;
    let dest = to.join("knowledge");
    match dest.symlink_metadata() {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&dest)
            .with_context(|| format!("cannot replace {}; check its permissions", dest.display()))?,
        Ok(_) => std::fs::remove_file(&dest)
            .with_context(|| format!("cannot replace {}; check its permissions", dest.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", dest.display())),
    }
    for (rel, text) in files {
        brain::write(l, &dest.join(rel), &text)?;
    }
    Ok(())
}

/// Write blueprint files under `dest`, keeping knowledge documents literal.
pub fn apply(l: &BrainLock, bp: &Blueprint, dest: &Path, vars: &[(&str, &str)]) -> Result<()> {
    for (rel, text) in &bp.files {
        if rel == Path::new("blueprint.toml") {
            continue;
        }
        if rel.starts_with("knowledge") && !knowledge_file(rel) {
            continue;
        }
        let body = if knowledge_file(rel) {
            text.clone()
        } else {
            substitute(text, vars)
        };
        brain::write(l, &dest.join(rel), &body)?;
        if bp.exec.contains(rel) {
            set_exec(&dest.join(rel))?;
        }
    }
    Ok(())
}

pub(crate) fn set_exec(path: &Path) -> Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .with_context(|| format!("cannot make {} executable", path.display()))
}

/// Write space blueprint `bp` into the new space folder `dest` (SPEC §9.3). The built-in `default` goes first;
/// any other space blueprint then merges its space.toml into that, and adds rules.md and learnings.md (both
/// substituted with `vars`) plus workflows/, hooks/ and blueprints/ (verbatim, exec bits kept).
pub fn apply_space(
    l: &BrainLock,
    bp: &Blueprint,
    dest: &Path,
    vars: &[(&str, &str)],
) -> Result<()> {
    let mut base = builtin_bp("default").ok_or_else(|| {
        anyhow!("built-in blueprint 'default' is missing; reinstall projectash")
    })??;
    let custom = bp.files != base.files;
    let space_toml = |b: &Blueprint| {
        b.files
            .iter()
            .find(|(p, _)| p == Path::new("space.toml"))
            .map(|(_, t)| substitute_toml(t, vars))
    };
    let mut doc = space_toml(&base)
        .unwrap_or_else(|| Ok(DocumentMut::new()))
        .context("invalid built-in space.toml; reinstall projectash")?;
    if custom && let Some(overlay) = space_toml(bp) {
        let overlay = overlay.with_context(|| {
            format!(
                "invalid space.toml in blueprint '{}'; fix its TOML",
                bp.name
            )
        })?;
        merge_toml(&mut doc, &overlay);
    }
    let text = doc.to_string();
    toml::from_str::<SpaceConfig>(&text).with_context(|| {
        format!(
            "blueprint '{}' makes an invalid space.toml; fix its TOML",
            bp.name
        )
    })?;
    base.files.retain(|(p, _)| p != Path::new("space.toml"));
    apply(l, &base, dest, vars)?;
    brain::write(l, &dest.join("space.toml"), &text)?;
    if !custom {
        return Ok(());
    }
    for (rel, text) in &bp.files {
        let top = rel.components().next().and_then(|c| c.as_os_str().to_str());
        let nested = rel.components().count() > 1;
        let body = match top {
            Some("rules.md" | "learnings.md") => substitute(text, vars),
            Some("workflows" | "hooks" | "blueprints") if nested => text.clone(),
            Some("knowledge") if knowledge_file(rel) => text.clone(),
            _ => continue,
        };
        let path = dest.join(rel);
        brain::write(l, &path, &body)?;
        if bp.exec.contains(rel) {
            set_exec(&path)?;
        }
    }
    Ok(())
}

/// Every blueprint from the space, global and built-in origins (unsorted; shadowing is marked later).
fn collect(app: &App, inst: &Instance, space: Option<&Space>) -> Result<Vec<Listed>> {
    let listed = |bp: Blueprint, origin| Listed {
        name: bp.name,
        kind: bp.kind,
        origin,
        description: bp.description,
    };
    let mut items = Vec::new();
    for (origin, dir) in user_dirs(inst, space) {
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("cannot list {}", dir.display())),
        };
        let mut names: Vec<String> = rd
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .filter(|n| !n.starts_with('.'))
            .collect();
        names.sort();
        for name in names {
            match load(&name, &dir.join(&name)) {
                Ok(bp) => items.push(listed(bp, origin)),
                Err(e) => app.out.warn(&format!("skipping blueprint '{name}': {e:#}")),
            }
        }
    }
    for name in builtin_names() {
        if let Some(bp) = builtin_bp(name) {
            items.push(listed(bp?, Origin::Builtin));
        }
    }
    Ok(items)
}

#[derive(Serialize)]
struct LsRow {
    #[serde(flatten)]
    item: Listed,
    shadowed: bool,
}

#[derive(Serialize)]
struct LsJson {
    blueprints: Vec<LsRow>,
    next: String,
}

pub fn blueprint_ls(app: &App) -> Result<()> {
    let inst = app.instance()?;
    let space = app.loc()?.space.as_ref();
    let rows = mark_shadowed(collect(app, inst, space)?);
    let next = "projectash new NAME --blueprint B";
    if app.out.json {
        return app.out.json(&LsJson {
            blueprints: rows
                .into_iter()
                .map(|(item, shadowed)| LsRow { item, shadowed })
                .collect(),
            next: next.into(),
        });
    }
    for line in render_ls(&rows) {
        app.out.row(&line);
    }
    app.out.next(next);
    Ok(())
}

/// notes.md cut to its heading lines (outside code fences), with the project's own `# <project>` title turned
/// back into `# {{name}}`.
fn headings_only(notes: &str, project: &str) -> String {
    let title = format!("# {project}");
    let mut fence = false;
    let mut out: Vec<&str> = Vec::new();
    for line in notes.lines() {
        if line.trim_start().starts_with("```") {
            fence = !fence;
        } else if !fence && line.starts_with('#') {
            let line = line.trim_end();
            out.push(if line == title { "# {{name}}" } else { line });
        }
    }
    let mut text = out.join("\n\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// blueprint.toml of a blueprint saved from project `p` (M4 §1).
fn saved_toml(p: &Name, repos: &[&Name], date: chrono::NaiveDate) -> String {
    let mut doc = DocumentMut::new();
    doc["kind"] = toml_edit::value("project");
    doc["description"] = toml_edit::value(format!("Saved from {p} on {date}"));
    let arr: toml_edit::Array = repos.iter().map(|r| r.to_string()).collect();
    doc["repos"] = toml_edit::value(arr);
    doc["ask_repos"] = toml_edit::value(true);
    doc["deps"] = toml_edit::value(false);
    doc["branch"] = toml_edit::value("{{name}}");
    doc["open"] = toml_edit::value(false);
    doc.to_string()
}

fn read_text(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

pub fn blueprint_save(app: &App, a: &BlueprintSaveArgs) -> Result<()> {
    let inst = app.instance()?;
    let space = app.space()?;
    let pname = app.project_name(a.from.as_ref())?;
    let project = Project::load(space, &pname)?;
    let dest = space.dir.join("blueprints").join(&*a.name);
    let exists = || -> Result<()> {
        if dest.exists() {
            bail!(
                "blueprint '{}' already exists in space {} ({}); pick another name or remove that folder",
                a.name,
                space.name,
                paths::contract(&dest)
            );
        }
        Ok(())
    };
    exists()?;
    let l = lock::brain(&inst.root)?;
    exists()?;
    let repos: Vec<&Name> = project.cfg.repos.keys().collect();
    let today = chrono::Local::now().date_naive();
    brain::write(
        &l,
        &dest.join("blueprint.toml"),
        &saved_toml(&pname, &repos, today),
    )?;
    let rules = project.dir.join("rules.md");
    if rules.is_file() {
        brain::write(&l, &dest.join("rules.md"), &read_text(&rules)?)?;
    }
    let notes = project.dir.join("notes.md");
    if notes.is_file() {
        let text = headings_only(&read_text(&notes)?, &pname);
        brain::write(&l, &dest.join("notes.md"), &text)?;
    }
    let workflows = project.dir.join("workflows");
    if workflows.is_dir() {
        let (files, exec) = read_tree(&workflows)?;
        for (rel, text) in files {
            let path = dest.join("workflows").join(&rel);
            brain::write(&l, &path, &text)?;
            if exec.contains(&rel) {
                set_exec(&path)?;
            }
        }
    }
    copy_knowledge(&l, &project.dir, &dest)?;
    brain::commit(
        &l,
        inst,
        &format!("blueprint({}): save from {pname}", a.name),
    )?;
    app.out.say(&format!(
        "saved blueprint {} from {pname} ({} repo{}) in {}",
        a.name,
        repos.len(),
        if repos.len() == 1 { "" } else { "s" },
        paths::contract(&dest)
    ));
    // The blueprint brings its repos; without any, the new project needs some named.
    let repo_arg = if repos.is_empty() { " REPO" } else { "" };
    app.out.next(&format!(
        "projectash new NAME{repo_arg} --blueprint {}",
        a.name
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitute_replaces_known_keys_only() {
        let vars = [("name", "demo"), ("root", "{{name}}")];
        assert_eq!(
            substitute("{{name}} at {{root}}, {{nope}} {{ name }} {{x", &vars),
            "demo at {{name}}, {{nope}} {{ name }} {{x"
        );
        assert_eq!(substitute("", &vars), "");
        assert_eq!(substitute("}}{{name}}}}", &vars), "}}demo}}");
    }

    #[test]
    fn default_space_blueprint_renders() {
        let names = builtin_names();
        assert!(names.contains("default"));
        let files: Vec<(PathBuf, String)> = builtin::dir("blueprints/default")
            .map(|(r, t)| (PathBuf::from(r), t.to_string()))
            .collect();
        let bp = Blueprint::parse("default", files).unwrap();
        assert_eq!(bp.kind, "space");
        let text = bp
            .files
            .iter()
            .find(|(p, _)| p == Path::new("space.toml"))
            .map(|(_, t)| t.as_str())
            .unwrap();
        let out = substitute(
            text,
            &[("name", "demo"), ("root", "~/code"), ("owner", "me")],
        );
        insta::assert_snapshot!(out);
        let cfg: crate::config::SpaceConfig = toml::from_str(&out).unwrap();
        assert_eq!(cfg.root, "~/code");
        assert_eq!(cfg.default_blueprint, "fix");
        assert!(cfg.repos.is_empty());
    }

    fn builtin(name: &str) -> Blueprint {
        let files: Vec<(PathBuf, String)> = builtin::dir(&format!("blueprints/{name}"))
            .map(|(r, t)| (PathBuf::from(r), t.to_string()))
            .collect();
        Blueprint::parse(name, files).unwrap()
    }

    #[test]
    fn project_builtins_found() {
        for name in ["fix", "feature", "review", "explore"] {
            let bp = builtin(name);
            assert_eq!(bp.kind, "project", "{name}");
            assert!(bp.repos().unwrap().is_empty(), "{name}");
            assert_eq!(bp.branch(), "{{name}}", "{name}");
            assert!(bp.files.iter().any(|(p, _)| p == Path::new("notes.md")));
        }
    }

    #[test]
    fn fix_opens() {
        let bp = builtin("fix");
        assert!(bp.open());
        assert!(bp.ask_repos());
        assert!(!bp.deps());
    }

    #[test]
    fn feature_deps_and_ask() {
        let bp = builtin("feature");
        assert!(bp.deps());
        assert!(bp.ask_repos());
        let review = builtin("review");
        assert!(!review.ask_repos() && !review.open());
    }

    #[test]
    fn accessor_defaults() {
        let bp = Blueprint {
            name: "t".into(),
            kind: "project".into(),
            description: String::new(),
            files: Vec::new(),
            exec: BTreeSet::new(),
            toml: toml::Table::new(),
        };
        assert!(bp.repos().unwrap().is_empty());
        assert!(!bp.ask_repos() && !bp.deps() && !bp.open());
        assert_eq!(bp.branch(), "{{name}}");
        let bad = Blueprint {
            toml: toml::from_str("repos = [\"Bad Name\"]").unwrap(),
            ..bp.clone()
        };
        assert!(
            bad.repos()
                .unwrap_err()
                .to_string()
                .contains("blueprint 't'")
        );
        let ok = Blueprint {
            toml: toml::from_str("repos = [\"api\", \"web\"]").unwrap(),
            ..bp
        };
        let names: Vec<String> = ok.repos().unwrap().into_iter().map(String::from).collect();
        assert_eq!(names, ["api", "web"]);
    }

    #[test]
    fn review_notes_has_pr_vars() {
        let bp = builtin("review");
        let notes = bp
            .files
            .iter()
            .find(|(p, _)| p == Path::new("notes.md"))
            .map(|(_, t)| t.as_str())
            .unwrap();
        assert!(notes.contains("{{pr_title}}"));
    }

    fn user_bp(dir: &Path, desc: &str) {
        std::fs::create_dir_all(dir.join("workflows")).unwrap();
        std::fs::write(
            dir.join("blueprint.toml"),
            format!("kind = \"project\"\ndescription = \"{desc}\"\n"),
        )
        .unwrap();
        let script = dir.join("workflows/run.sh");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn find_lookup_order_space_global_builtin() {
        let tmp = tempfile::tempdir().unwrap();
        let inst = Instance {
            name: "main".parse().unwrap(),
            root: tmp.path().join("brain"),
            cfg: toml::from_str("name = \"main\"").unwrap(),
        };
        let sp = Space {
            name: "s".parse().unwrap(),
            dir: inst.root.join("spaces/s"),
            root: tmp.path().join("code"),
            cfg: toml::from_str("root = \"~/code\"").unwrap(),
        };
        let desc = |space| find(&inst, space, "fix").unwrap().description;
        assert_eq!(desc(Some(&sp)), builtin("fix").description);
        user_bp(&inst.root.join("global/blueprints/fix"), "global");
        assert_eq!(desc(Some(&sp)), "global");
        user_bp(&sp.dir.join("blueprints/fix"), "space");
        assert_eq!(desc(Some(&sp)), "space");
        assert_eq!(desc(None), "global");
        let bp = find(&inst, Some(&sp), "fix").unwrap();
        assert!(bp.exec.contains(Path::new("workflows/run.sh")));
        assert!(!bp.exec.contains(Path::new("blueprint.toml")));
        let path = sp.dir.join("blueprints/fix").display().to_string();
        assert_eq!(find(&inst, None, &path).unwrap().description, "space");
        let e = find(&inst, None, "nope").unwrap_err();
        assert_eq!(error::exit_code(&e), 2);
        assert!(is_path("./x") && is_path("~/x") && is_path("a/b") && !is_path("fix"));
    }

    #[test]
    fn headings_only_keeps_heading_lines() {
        let notes = "# fix-login\n\nFix in web\n\n## Status\nall good\n```\n# not a heading\n```\n## Next steps  \n- x\n";
        assert_eq!(
            headings_only(notes, "fix-login"),
            "# {{name}}\n\n## Status\n\n## Next steps\n"
        );
        assert_eq!(headings_only("plain\n", "p"), "");
    }

    #[test]
    fn saved_toml_fields() {
        let p: Name = "fix-login".parse().unwrap();
        let web: Name = "web".parse().unwrap();
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        insta::assert_snapshot!(saved_toml(&p, &[&web], date), @r#"
        kind = "project"
        description = "Saved from fix-login on 2026-12-02"
        repos = ["web"]
        ask_repos = true
        deps = false
        branch = "{{name}}"
        open = false
        "#);
    }
}
