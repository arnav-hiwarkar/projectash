//! Blueprints: lookup, substitution, apply, ls/save (SPEC §9.3). Owners: M1, M2, M4.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::cli::BlueprintSaveArgs;
use crate::locate::{App, Instance, Space};
use crate::lock::BrainLock;
use crate::{brain, builtin, error};

mod merge;
#[allow(unused_imports)] // until bp-lookup calls them
pub use merge::{Listed, Origin, mark_shadowed, merge_toml, render_ls};

/// A blueprint folder: `blueprint.toml` (kept whole in `toml`) plus its template files.
#[derive(Debug, Clone)]
pub struct Blueprint {
    pub name: String,
    pub kind: String,
    pub description: String,
    /// Every file, relative to the blueprint folder, including blueprint.toml.
    pub files: Vec<(PathBuf, String)>,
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
            toml,
        })
    }
}

fn builtin_names() -> BTreeSet<&'static str> {
    builtin::dir("blueprints")
        .filter_map(|(rel, _)| rel.split_once('/').map(|(n, _)| n))
        .collect()
}

/// Find a blueprint by name. Built-ins only for now; M4 adds the space → global → path lookup here.
pub fn find(_inst: &Instance, _space: Option<&Space>, name: &str) -> Result<Blueprint> {
    let files: Vec<(PathBuf, String)> = builtin::dir(&format!("blueprints/{name}"))
        .map(|(rel, text)| (PathBuf::from(rel), text.to_string()))
        .collect();
    if files.is_empty() {
        let known: Vec<&str> = builtin_names().into_iter().collect();
        return Err(error::usage(format!(
            "unknown blueprint '{name}' (built-in: {}) → projectash blueprint ls",
            known.join(", ")
        )));
    }
    Blueprint::parse(name, files)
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

/// Write every file of `bp` except blueprint.toml under `dest`, substituted with `vars`.
pub fn apply(l: &BrainLock, bp: &Blueprint, dest: &Path, vars: &[(&str, &str)]) -> Result<()> {
    for (rel, text) in &bp.files {
        if rel == Path::new("blueprint.toml") {
            continue;
        }
        brain::write(l, &dest.join(rel), &substitute(text, vars))?;
    }
    Ok(())
}

pub fn blueprint_ls(_app: &App) -> Result<()> {
    error::todo("blueprint ls")
}

pub fn blueprint_save(_app: &App, _a: &BlueprintSaveArgs) -> Result<()> {
    error::todo("blueprint save")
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
}
