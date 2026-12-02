//! Serde structs for every TOML file (SPEC §4), plus `read` and comment-preserving `edit`.
//! Unknown keys are ignored: team brains span versions.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::path::Path;
use std::str::FromStr;

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

/// A name for an instance, space, repo or project: `[a-z0-9][a-z0-9._-]*`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(String);

impl Name {
    /// The closest valid name: lowercase, runs of other characters become one `-`.
    pub fn slug(s: &str) -> String {
        let mut out = String::new();
        for c in s.trim().chars().flat_map(char::to_lowercase) {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_' {
                out.push(c);
            } else if !out.ends_with('-') {
                out.push('-');
            }
        }
        out.trim_start_matches(['-', '.', '_'])
            .trim_end_matches('-')
            .to_string()
    }

    fn valid(s: &str) -> bool {
        let mut cs = s.chars();
        cs.next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && cs.all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')
            })
    }
}

impl FromStr for Name {
    type Err = String;
    fn from_str(s: &str) -> Result<Name, String> {
        if Name::valid(s) {
            return Ok(Name(s.to_string()));
        }
        let mut msg =
            format!("invalid name '{s}': use a-z 0-9 . _ - and start with a letter or digit");
        let slug = Name::slug(s);
        if !slug.is_empty() {
            msg.push_str(&format!(" (try '{slug}')"));
        }
        Err(msg)
    }
}

impl TryFrom<String> for Name {
    type Error = String;
    fn try_from(s: String) -> Result<Name, String> {
        s.parse()
    }
}

impl From<Name> for String {
    fn from(n: Name) -> String {
        n.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Deref for Name {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::borrow::Borrow<str> for Name {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// `""` and a missing key both mean None.
fn opt_name<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Name>, D::Error> {
    match Option::<String>::deserialize(d)? {
        None => Ok(None),
        Some(s) if s.is_empty() => Ok(None),
        Some(s) => s.parse().map(Some).map_err(serde::de::Error::custom),
    }
}

/// `~/.config/projectash/config.toml` (§4.1). Paths are stored contracted (`~/…`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserConfig {
    #[serde(deserialize_with = "opt_name", skip_serializing_if = "Option::is_none")]
    pub default: Option<Name>,
    pub instances: BTreeMap<Name, String>,
    pub trust: BTreeMap<String, String>,
}

/// `<brain>/projectash.toml` (§4.2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceConfig {
    pub name: Name,
    #[serde(
        default,
        deserialize_with = "opt_name",
        skip_serializing_if = "Option::is_none"
    )]
    pub default_space: Option<Name>,
    #[serde(default)]
    pub git: GitCfg,
    #[serde(default)]
    pub agents: AgentsCfg,
    #[serde(default)]
    pub sync: SyncCfg,
    #[serde(default)]
    pub update: UpdateCfg,
    #[serde(default)]
    pub pr: PrCfg,
    #[serde(default)]
    pub views: ViewsCfg,
    #[serde(default)]
    pub budget: BudgetCfg,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GitCfg {
    pub autocommit: bool,
    pub push: bool,
}

impl Default for GitCfg {
    fn default() -> Self {
        GitCfg {
            autocommit: true,
            push: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentsCfg {
    pub open: String,
    pub skills_dirs: Vec<String>,
}

impl Default for AgentsCfg {
    fn default() -> Self {
        AgentsCfg {
            open: String::new(),
            skills_dirs: vec![".claude/skills".into()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncCfg {
    pub fetch_ttl_minutes: u32,
}

impl Default for SyncCfg {
    fn default() -> Self {
        SyncCfg {
            fetch_ttl_minutes: 15,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateCfg {
    pub strategy: Strategy,
    pub autostash: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strategy {
    #[default]
    Rebase,
    Merge,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrCfg {
    pub draft: bool,
}

impl Default for PrCfg {
    fn default() -> Self {
        PrCfg { draft: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewsCfg {
    pub stale_days: u32,
    pub shortcut: String,
}

impl Default for ViewsCfg {
    fn default() -> Self {
        ViewsCfg {
            stale_days: 14,
            shortcut: "pa".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BudgetCfg {
    pub rules_kb: u32,
    pub learnings_kb: u32,
    pub context_kb: u32,
}

impl Default for BudgetCfg {
    fn default() -> Self {
        BudgetCfg {
            rules_kb: 4,
            learnings_kb: 12,
            context_kb: 48,
        }
    }
}

fn fix() -> String {
    "fix".into()
}

fn main_branch() -> String {
    "main".into()
}

fn yes() -> bool {
    true
}

/// `spaces/<space>/space.toml` (§4.3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpaceConfig {
    pub root: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub branch_prefix: String,
    #[serde(default = "fix")]
    pub default_blueprint: String,
    #[serde(default)]
    pub repos: BTreeMap<Name, RepoConfig>,
    #[serde(default)]
    pub hooks: HooksCfg,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoConfig {
    pub url: String,
    #[serde(default = "main_branch")]
    pub default: String,
    #[serde(default)]
    pub deps: Vec<Name>,
    #[serde(default)]
    pub partial: bool,
    #[serde(default = "yes")]
    pub submodules: bool,
}

/// Paths relative to the space dir; `""` means none.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HooksCfg {
    pub after_workspace: String,
    pub before_done: String,
    pub after_sync: String,
}

/// `spaces/<space>/projects/<name>/project.toml` (§4.4).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub name: Name,
    pub created: NaiveDate,
    #[serde(default)]
    pub blueprint: String,
    #[serde(default)]
    pub branch: String,
    #[serde(
        default,
        deserialize_with = "opt_name",
        skip_serializing_if = "Option::is_none"
    )]
    pub forked_from: Option<Name>,
    #[serde(default)]
    pub issues: Vec<String>,
    #[serde(default)]
    pub repos: BTreeMap<Name, ProjectRepo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRepo {
    /// Remote branch name.
    pub base: String,
    /// Resolved at claim time.
    #[serde(default)]
    pub branch: String,
    /// The PR number, for review projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<u64>,
    /// `existing` for repos a fork inherited; absent → a missing branch is made from origin/<base>.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<RepoStart>,
}

/// Where a rebuild may start a repo's missing branch (`start` in project.toml).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoStart {
    /// Inherited from the parent project: only the branch itself, locally or on origin.
    Existing,
}

/// `<workspace>/.projectash/workspace.toml` (§4.6).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceToml {
    pub instance: Name,
    pub space: Name,
    pub project: Name,
}

/// Read and parse a TOML file. Missing or invalid files are errors that name the file.
pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    toml::from_str(&text)
        .with_context(|| format!("invalid {}; fix the file by hand", path.display()))
}

/// Edit a TOML file in place, keeping comments. A missing file is an empty document. Writes atomically.
/// Brain files: the caller holds the BrainLock.
pub fn edit(path: &Path, f: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<()>) -> Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    let mut doc: toml_edit::DocumentMut = text
        .parse()
        .with_context(|| format!("invalid {}; fix the file by hand", path.display()))?;
    f(&mut doc)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    craft_atomic::atomic_write(path, doc.to_string().as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))
}

/// [`edit`], but the edited text must still parse as `T`; if it doesn't, nothing is written.
pub fn edit_as<T: DeserializeOwned>(
    path: &Path,
    f: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<()>,
) -> Result<()> {
    edit(path, |doc| {
        f(doc)?;
        toml::from_str::<T>(&doc.to_string())
            .map(drop)
            .with_context(|| {
                format!(
                    "this change would leave {} unreadable, so it was not written",
                    path.display()
                )
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_parses_and_slugs() {
        for ok in ["main", "blur-edge", "a", "9lives", "craft.libs_2"] {
            assert!(ok.parse::<Name>().is_ok(), "{ok}");
        }
        for bad in ["", "Main", "-x", ".x", "_x", "a b", "a/b"] {
            assert!(bad.parse::<Name>().is_err(), "{bad}");
        }
        let e = "Blur Edge".parse::<Name>().unwrap_err();
        assert_eq!(
            e,
            "invalid name 'Blur Edge': use a-z 0-9 . _ - and start with a letter or digit (try 'blur-edge')"
        );
        assert_eq!(Name::slug("  My__Repo!! "), "my__repo");
        assert_eq!(Name::slug("--Hello  World--"), "hello-world");
        assert_eq!(Name::slug("Ünïcode"), "n-code");
        assert_eq!(Name::slug("!!!"), "");
    }

    #[test]
    fn configs_default_and_ignore_unknown_keys() {
        let c: InstanceConfig =
            toml::from_str("name = \"main\"\ndefault_space = \"\"\nfuture = 1\n").unwrap();
        assert_eq!(&*c.name, "main");
        assert!(c.default_space.is_none());
        assert!(c.git.autocommit);
        assert_eq!(c.agents.skills_dirs, vec![".claude/skills"]);
        assert_eq!(c.update.strategy, Strategy::Rebase);
        assert_eq!(c.budget.context_kb, 48);

        let s: SpaceConfig = toml::from_str(
            "root = \"~/x\"\n[repos.a]\nurl = \"u\"\n[repos.b]\nurl = \"v\"\ndeps = [\"a\"]\n",
        )
        .unwrap();
        assert_eq!(s.default_blueprint, "fix");
        assert_eq!(s.repos["a"].default, "main");
        assert!(s.repos["a"].submodules);
        assert_eq!(s.repos["b"].deps[0].to_string(), "a");

        let p: ProjectConfig =
            toml::from_str("name = \"p\"\ncreated = \"2026-12-02\"\nforked_from = \"\"\n[repos]\na = { base = \"main\" }\n")
                .unwrap();
        assert!(p.forked_from.is_none());
        assert!(p.repos["a"].pr.is_none());

        assert!(toml::from_str::<UserConfig>("[instances]\n\"Bad\" = \"~/x\"\n").is_err());
    }

    #[test]
    fn edit_keeps_comments_and_creates_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/config.toml");
        edit(&p, |d| {
            d["default"] = toml_edit::value("main");
            Ok(())
        })
        .unwrap();
        std::fs::write(&p, "# keep me\ndefault = \"main\"\n").unwrap();
        edit(&p, |d| {
            d["default"] = toml_edit::value("team");
            Ok(())
        })
        .unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("# keep me"));
        let u: UserConfig = read(&p).unwrap();
        assert_eq!(u.default.as_deref(), Some("team"));
        assert!(read::<UserConfig>(&dir.path().join("missing.toml")).is_err());
    }

    #[test]
    fn edit_as_refuses_an_unreadable_result() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("space.toml");
        let before = "root = \"~/code\"\n\n[repos.app]\nurl = \"u\"\n";
        std::fs::write(&p, before).unwrap();
        let err = edit_as::<SpaceConfig>(&p, |d| {
            d["repos"]["app"]["deps"] = toml_edit::value("lib");
            Ok(())
        })
        .unwrap_err();
        assert!(format!("{err:#}").contains("unreadable"), "{err:#}");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), before);
        edit_as::<SpaceConfig>(&p, |d| {
            d["repos"]["app"]["partial"] = toml_edit::value(true);
            Ok(())
        })
        .unwrap();
        assert!(read::<SpaceConfig>(&p).unwrap().repos["app"].partial);
    }
}
