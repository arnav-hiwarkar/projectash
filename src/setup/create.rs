//! `repo create NAME` (SPEC §9.4): render a repo blueprint into a temp repo, publish it with
//! `gh repo create --source --push`, then register it, make its mirror and seed its repo layer.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::blueprint::{self, Blueprint};
use crate::cli::RepoCreateArgs;
use crate::config::RepoConfig;
use crate::locate::{App, Space};
use crate::lock;
use crate::space::{self, MirrorReq};
use crate::{brain, error, gh, git, paths, sync};

pub fn run(app: &App, a: &RepoCreateArgs) -> Result<()> {
    let inst = app.instance()?;
    let space = app.space()?;
    let name = &a.name;

    // Fail early: gh, auth, owner, name, blueprint. Nothing is written before these pass.
    if !gh::available() {
        return Err(error::usage(
            "repo create needs the GitHub CLI (gh); install it from https://cli.github.com → gh auth login",
        ));
    }
    if gh::run(&app.cwd, ["auth", "status"]).is_err() {
        return Err(error::usage(
            "gh is not logged in to GitHub → gh auth login",
        ));
    }
    let owner = owner(a.owner.as_deref(), space)?;
    if space.cfg.repos.contains_key(name) {
        return Err(error::usage(format!(
            "repo '{name}' is already registered in space {}; pick another name → projectash repo ls",
            space.name
        )));
    }
    let bp_name = a.blueprint.as_deref().unwrap_or("basic");
    let bp = blueprint::find(inst, Some(space), bp_name)?;
    if bp.kind != "repo" {
        return Err(error::usage(format!(
            "blueprint '{}' is a {} blueprint; repo create needs kind = \"repo\" → projectash blueprint ls",
            bp.name, bp.kind
        )));
    }
    let visibility = visibility(a, &bp)?;
    let vars = [("name", &**name), ("owner", owner.as_str())];
    let overlay = repo_toml(&bp, &vars)?;
    // The overlay must make a valid [repos.<name>] before anything is published.
    with_overlay(
        RepoConfig {
            url: String::new(),
            default: "main".into(),
            deps: Vec::new(),
            partial: false,
            submodules: true,
        },
        overlay.as_ref(),
    )
    .map_err(|e| {
        error::usage(format!(
            "invalid repo.toml in blueprint '{}': {e:#} → fix it (deps is a list of repo names, partial and submodules are true/false)",
            bp.name
        ))
    })?;

    let tmp = TmpDir::new(
        paths::state_dir()?
            .join("tmp")
            .join(format!("create-{name}-{}", std::process::id())),
    )?;
    render_files(&bp, &tmp.0, &vars)?;
    git::run(&tmp.0, ["init", "-q", "-b", "main"])?;
    git::run(&tmp.0, ["add", "-A"])?;
    git::run(
        &tmp.0,
        [
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            &format!("Initial commit from projectash blueprint {}", bp.name),
        ],
    )?;

    let full = format!("{owner}/{name}");
    app.out
        .step(&format!("creating {visibility} GitHub repo {full}…"));
    let source = tmp.0.display().to_string();
    gh::run(
        &tmp.0,
        [
            "repo",
            "create",
            full.as_str(),
            &format!("--{visibility}"),
            "--source",
            source.as_str(),
            "--push",
        ],
    )?;
    // The same ssh form `repo add NAME` registers, whatever URL gh prints.
    let url = space::url_for(&owner, name);

    // From here the GitHub repo exists: every error says how to finish by hand.
    let finish = || format!("{full} exists on GitHub; finish with: projectash repo add {url}");
    app.out.step(&format!(
        "cloning {name} into {}…",
        paths::contract(&space.root.join("repos"))
    ));
    let req = MirrorReq {
        name: name.clone(),
        url: url.clone(),
        partial: false,
        reference: None,
    };
    let default = space::ensure_mirrors(app, space, std::slice::from_ref(&req))
        .into_iter()
        .next()
        .map(|(_, r)| r)
        .unwrap_or_else(|| Err(anyhow!("no mirror result")))
        .with_context(finish)?;

    let l = lock::brain(&inst.root)?;
    let fresh = inst.space(&space.name)?;
    let cfg = RepoConfig {
        url: url.clone(),
        default,
        deps: Vec::new(),
        partial: false,
        submodules: true,
    };
    let cfg = with_overlay(cfg, overlay.as_ref()).with_context(finish)?;
    space::register_repo(&l, &fresh, name, &cfg).with_context(finish)?;
    if let Some((_, text)) = bp.files.iter().find(|(p, _)| p == Path::new("rules.md")) {
        let rules = fresh.dir.join("repos").join(&**name).join("rules.md");
        if !rules.exists() {
            brain::write(&l, &rules, &blueprint::substitute(text, &vars))?;
        }
    }
    sync::record_fetch(&[fresh.mirror(name)])?;
    brain::commit(&l, inst, &format!("repo({}): create {name}", space.name))?;
    drop(tmp);

    app.out.say(&format!("created {url} ({visibility})"));
    app.out.say(&format!(
        "registered {name} in space {} from blueprint {}",
        space.name, bp.name
    ));
    app.out
        .next(&format!("projectash new <something> {name} --open"));
    Ok(())
}

/// `--owner`, else the space's owner. Must be one GitHub account or org name.
fn owner(flag: Option<&str>, space: &Space) -> Result<String> {
    let o = flag.unwrap_or(&space.cfg.owner).trim();
    if o.is_empty() {
        return Err(error::usage(format!(
            "no GitHub owner for space {}; pass --owner O or set owner in its space.toml",
            space.name
        )));
    }
    if o.contains(['/', ' ']) || o.starts_with('-') {
        return Err(error::usage(format!(
            "'{o}' is not a GitHub account name; pass --owner with a user or org name"
        )));
    }
    Ok(o.to_string())
}

/// `--private`/`--public`, else the blueprint's `visibility`, else private.
fn visibility(a: &RepoCreateArgs, bp: &Blueprint) -> Result<&'static str> {
    if a.public {
        return Ok("public");
    }
    if a.private {
        return Ok("private");
    }
    match bp.toml.get("visibility").and_then(|v| v.as_str()) {
        None | Some("private") => Ok("private"),
        Some("public") => Ok("public"),
        Some(v) => Err(error::usage(format!(
            "blueprint '{}' has visibility = \"{v}\"; use \"private\" or \"public\" in its blueprint.toml",
            bp.name
        ))),
    }
}

/// The blueprint's repo.toml, substituted and parsed, if it has one.
fn repo_toml(bp: &Blueprint, vars: &[(&str, &str)]) -> Result<Option<toml::Table>> {
    let Some((_, text)) = bp.files.iter().find(|(p, _)| p == Path::new("repo.toml")) else {
        return Ok(None);
    };
    blueprint::substitute(text, vars)
        .parse::<toml::Table>()
        .map(Some)
        .map_err(|e| {
            error::usage(format!(
                "invalid repo.toml in blueprint '{}': {e} → fix it",
                bp.name
            ))
        })
}

/// `base` with the repo.toml overlay's keys on top, as a typed RepoConfig. The URL stays `base`'s:
/// it is the repo gh made.
fn with_overlay(base: RepoConfig, overlay: Option<&toml::Table>) -> Result<RepoConfig> {
    let Some(overlay) = overlay else {
        return Ok(base);
    };
    let url = base.url.clone();
    let mut t = toml::Table::try_from(base).context("cannot encode a repo entry")?;
    t.extend(overlay.clone());
    let mut cfg: RepoConfig = t.try_into()?;
    cfg.url = url;
    Ok(cfg)
}

/// Write the blueprint's `files/**` under `dest`, substituted, exec bits kept.
fn render_files(bp: &Blueprint, dest: &Path, vars: &[(&str, &str)]) -> Result<()> {
    for (rel, text) in &bp.files {
        let Ok(sub) = rel.strip_prefix("files") else {
            continue;
        };
        let to = dest.join(sub);
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("cannot create {}", dir.display()))?;
        }
        craft_atomic::atomic_write(&to, blueprint::substitute(text, vars).as_bytes())
            .with_context(|| format!("cannot write {}", to.display()))?;
        if bp.exec.contains(rel) {
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755))
                .with_context(|| format!("cannot make {} executable", to.display()))?;
        }
    }
    Ok(())
}

/// A fresh temp folder, removed when dropped (success or failure).
struct TmpDir(PathBuf);

impl TmpDir {
    fn new(p: PathBuf) -> Result<TmpDir> {
        if p.exists() {
            std::fs::remove_dir_all(&p)
                .with_context(|| format!("cannot remove stale {}", p.display()))?;
        }
        std::fs::create_dir_all(&p).with_context(|| format!("cannot create {}", p.display()))?;
        Ok(TmpDir(p))
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
