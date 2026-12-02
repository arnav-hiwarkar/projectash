//! Context detection (SPEC §5), `App`, and `Instance`/`Space` with their layout paths.

use std::cell::OnceCell;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::ask::Ask;
use crate::cli::Globals;
use crate::config::{self, InstanceConfig, Name, SpaceConfig, UserConfig, WorkspaceToml};
use crate::out::Out;
use crate::paths;

pub struct App {
    pub g: Globals,
    pub out: Out,
    pub ask: Ask,
    pub cwd: PathBuf,
    pub user_path: PathBuf,
    pub user: UserConfig,
    loc: OnceCell<Located>,
}

impl App {
    pub fn new(g: Globals) -> Result<App> {
        // Resolved once: the config lock and every edit use this same path.
        let user_path = paths::resolve_file(&paths::config_file()?);
        let user = if user_path.exists() {
            config::read(&user_path)?
        } else {
            UserConfig::default()
        };
        let cwd = std::env::current_dir()
            .context("cannot read the current folder; cd somewhere that exists")?;
        Ok(App {
            out: Out::new(&g),
            ask: Ask::new(g.yes),
            g,
            cwd,
            user_path,
            user,
            loc: OnceCell::new(),
        })
    }

    /// Resolve (instance, space, project) once, lazily.
    pub fn loc(&self) -> Result<&Located> {
        if let Some(l) = self.loc.get() {
            return Ok(l);
        }
        let env = std::env::var("PROJECTASH_INSTANCE").ok();
        let l = resolve(&self.g, &self.cwd, &self.user, env.as_deref())?;
        Ok(self.loc.get_or_init(|| l))
    }

    pub fn instance(&self) -> Result<&Instance> {
        self.loc()?.instance.as_ref().ok_or_else(|| {
            anyhow!("no projectash brain yet → projectash setup (or projectash init)")
        })
    }

    pub fn space(&self) -> Result<&Space> {
        self.instance()?;
        self.loc()?.space.as_ref().ok_or_else(|| {
            anyhow!("no space selected; pass -s NAME → projectash space new NAME --root DIR")
        })
    }

    pub fn project_name(&self, explicit: Option<&Name>) -> Result<Name> {
        if let Some(n) = explicit {
            return Ok(n.clone());
        }
        self.loc()?
            .project
            .clone()
            .ok_or_else(|| anyhow!("no project here; pass a name → projectash ls"))
    }
}

#[derive(Debug, Clone)]
pub struct Instance {
    pub name: Name,
    /// Canonical brain root.
    pub root: PathBuf,
    pub cfg: InstanceConfig,
}

impl Instance {
    pub fn load(name: Name, root: PathBuf) -> Result<Self> {
        let root = root.canonicalize().map_err(|_| {
            anyhow!(
                "brain for instance '{name}' not found at {} → projectash instance ls",
                paths::contract(&root)
            )
        })?;
        let cfg = config::read(&root.join("projectash.toml"))?;
        Ok(Instance { name, root, cfg })
    }

    /// Spaces with a space.toml, sorted.
    pub fn space_names(&self) -> Result<Vec<Name>> {
        let dir = self.root.join("spaces");
        let mut out: Vec<Name> = subdirs(&dir)?
            .into_iter()
            .filter(|n| dir.join(&**n).join("space.toml").is_file())
            .collect();
        out.sort();
        Ok(out)
    }

    pub fn space(&self, n: &Name) -> Result<Space> {
        let dir = self.root.join("spaces").join(&**n);
        let file = dir.join("space.toml");
        if !file.is_file() {
            let known = join(&self.space_names()?);
            return Err(anyhow!(
                "unknown space '{n}' in instance '{}' (known: {known}) → projectash space ls",
                self.name
            ));
        }
        let cfg: SpaceConfig = config::read(&file)?;
        let root = paths::expand(&cfg.root)?;
        let root = root.canonicalize().unwrap_or(root);
        Ok(Space {
            name: n.clone(),
            dir,
            root,
            cfg,
        })
    }

    pub fn inbox(&self) -> PathBuf {
        self.root.join("inbox.md")
    }
}

#[derive(Debug, Clone)]
pub struct Space {
    pub name: Name,
    /// `<brain>/spaces/<s>`
    pub dir: PathBuf,
    /// The code root, expanded (canonical when it exists).
    pub root: PathBuf,
    pub cfg: SpaceConfig,
}

impl Space {
    pub fn mirror(&self, r: &Name) -> PathBuf {
        self.root.join("repos").join(format!("{r}.git"))
    }

    pub fn workspace(&self, p: &Name) -> PathBuf {
        self.root.join("work").join(&**p)
    }

    pub fn project_dir(&self, p: &Name) -> PathBuf {
        self.dir.join("projects").join(&**p)
    }

    /// Projects in the brain, sorted, excluding `_archive`.
    pub fn projects(&self) -> Result<Vec<Name>> {
        let mut out = subdirs(&self.dir.join("projects"))?;
        out.sort();
        Ok(out)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Located {
    pub instance: Option<Instance>,
    pub space: Option<Space>,
    pub project: Option<Name>,
    pub workspace: Option<PathBuf>,
}

/// Subfolders whose names are valid `Name`s (so `_archive` and dotfiles drop out). Missing dir → empty.
fn subdirs(dir: &Path) -> Result<Vec<Name>> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("cannot list {}", dir.display())),
    };
    let mut out = Vec::new();
    for entry in rd {
        let entry = entry.with_context(|| format!("cannot list {}", dir.display()))?;
        if entry.path().is_dir()
            && let Some(n) = entry.file_name().to_str().and_then(|s| s.parse().ok())
        {
            out.push(n);
        }
    }
    Ok(out)
}

fn join(names: &[Name]) -> String {
    if names.is_empty() {
        return "none".into();
    }
    names
        .iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// The path components of `p` below `base`, if `p` is inside it.
fn below(p: &Path, base: &Path) -> Option<Vec<String>> {
    let rest = p.strip_prefix(base).ok()?;
    Some(
        rest.components()
            .filter_map(|c| match c {
                Component::Normal(s) => s.to_str().map(String::from),
                _ => None,
            })
            .collect(),
    )
}

fn find_workspace(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors()
        .find(|d| d.join(".projectash/workspace.toml").is_file())
        .map(Path::to_path_buf)
}

fn load_named(user: &UserConfig, name: &Name) -> Result<Instance> {
    let path = user.instances.get(name).ok_or_else(|| {
        let known: Vec<Name> = user.instances.keys().cloned().collect();
        anyhow!(
            "unknown instance '{name}' (known: {}) → projectash instance ls",
            join(&known)
        )
    })?;
    Instance::load(name.clone(), paths::expand(path)?)
}

/// Resolve (instance, space, project) per SPEC §5. Explicit -i/-s are loaded first and win; with either, a
/// broken inferred context (say, a stale workspace.toml) is ignored instead of failing the command.
pub fn resolve(
    g: &Globals,
    cwd: &Path,
    user: &UserConfig,
    env_instance: Option<&str>,
) -> Result<Located> {
    let cwd = canon(cwd);
    let explicit = match &g.instance {
        Some(i) => Some(load_named(user, i)?),
        None => None,
    };
    let explicit_space = match (&explicit, &g.space) {
        (Some(inst), Some(s)) => Some(inst.space(s)?),
        _ => None,
    };
    let detected = match detect(&cwd, user) {
        Ok(l) => l,
        Err(_) if g.instance.is_some() || g.space.is_some() => Located::default(),
        Err(e) => return Err(e),
    };
    let mut loc = match explicit {
        // A different -i drops the detected space and project.
        Some(inst)
            if detected
                .instance
                .as_ref()
                .is_none_or(|d| d.name != inst.name) =>
        {
            Located {
                instance: Some(inst),
                ..Located::default()
            }
        }
        _ => detected,
    };
    // (d) PROJECTASH_INSTANCE, else the default
    if loc.instance.is_none() {
        let name = match env_instance.filter(|s| !s.is_empty()) {
            Some(s) => Some(
                s.parse::<Name>()
                    .map_err(|e| anyhow!("PROJECTASH_INSTANCE: {e}"))?,
            ),
            None => user.default.clone(),
        };
        if let Some(n) = name {
            loc.instance = Some(load_named(user, &n)?);
        }
    }
    // A different -s drops the detected project.
    if let Some(s) = &g.space
        && loc.space.as_ref().is_none_or(|sp| &sp.name != s)
    {
        let space = match explicit_space {
            Some(sp) => sp,
            None => loc
                .instance
                .as_ref()
                .ok_or_else(|| {
                    anyhow!("no projectash brain yet → projectash setup (or projectash init)")
                })?
                .space(s)?,
        };
        loc.space = Some(space);
        loc.project = None;
        loc.workspace = None;
    }
    if loc.space.is_none()
        && let Some(inst) = &loc.instance
        && let Some(ds) = &inst.cfg.default_space
    {
        loc.space = Some(inst.space(ds)?);
    }
    Ok(loc)
}

/// Detection steps (a)-(c) of SPEC §5. Registered roots that don't exist (an offline volume) are skipped.
fn detect(cwd: &Path, user: &UserConfig) -> Result<Located> {
    let mut loc = Located::default();
    if let Some(ws) = find_workspace(cwd) {
        // (a) inside a workspace
        let file = ws.join(".projectash/workspace.toml");
        let wt: WorkspaceToml = config::read(&file)?;
        if !user.instances.contains_key(&wt.instance) {
            return Err(anyhow!(
                "workspace {} belongs to instance '{}', which isn't registered → projectash instance add {} PATH",
                paths::contract(&ws),
                wt.instance,
                wt.instance
            ));
        }
        let inst = load_named(user, &wt.instance)?;
        loc.space = Some(inst.space(&wt.space)?);
        loc.instance = Some(inst);
        loc.project = Some(wt.project);
        loc.workspace = Some(ws);
        return Ok(loc);
    }
    // (b) inside an instance root: that instance must load.
    for (name, path) in &user.instances {
        let Ok(root) = paths::expand(path) else {
            continue;
        };
        let root = canon(&root);
        let Some(parts) = below(cwd, &root) else {
            continue;
        };
        let inst = Instance::load(name.clone(), root)?;
        if let [spaces, s, rest @ ..] = parts.as_slice()
            && spaces == "spaces"
            && let Some(space) = s.parse().ok().and_then(|s| inst.space(&s).ok())
        {
            if let [projects, p, ..] = rest
                && projects == "projects"
            {
                loc.project = p.parse().ok();
            }
            loc.space = Some(space);
        }
        loc.instance = Some(inst);
        return Ok(loc);
    }
    // (c) inside a space root of any instance: the innermost root wins. An instance that fails to load
    // is skipped with a warning, so one broken brain doesn't break every command.
    let mut best: Option<(usize, Instance, Space, Vec<String>)> = None;
    for (name, path) in &user.instances {
        let Ok(root) = paths::expand(path) else {
            continue;
        };
        if !root.exists() {
            continue;
        }
        let inst = match Instance::load(name.clone(), root) {
            Ok(i) => i,
            Err(e) => {
                eprintln!("warning: skipping instance '{name}': {e:#}");
                continue;
            }
        };
        for s in inst.space_names().unwrap_or_default() {
            let Ok(space) = inst.space(&s) else { continue };
            let Some(parts) = below(cwd, &space.root) else {
                continue;
            };
            let depth = space.root.components().count();
            if best.as_ref().is_none_or(|b| depth > b.0) {
                best = Some((depth, inst.clone(), space, parts));
            }
        }
    }
    if let Some((_, inst, space, parts)) = best {
        if let [work, p, ..] = parts.as_slice()
            && work == "work"
        {
            loc.project = p.parse().ok();
        }
        loc.space = Some(space);
        loc.instance = Some(inst);
    }
    Ok(loc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fx {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        user: UserConfig,
    }

    fn write(p: &Path, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// Two brains: main (spaces art → code/art with project blur, web → code/web; default_space art)
    /// and team (space ops → code/ops).
    fn fx() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let main = root.join("main");
        write(
            &main.join("projectash.toml"),
            "name = \"main\"\ndefault_space = \"art\"\n",
        );
        for (s, code) in [("art", "code/art"), ("web", "code/web")] {
            write(
                &main.join(format!("spaces/{s}/space.toml")),
                &format!("root = \"{}\"\n", root.join(code).display()),
            );
            fs::create_dir_all(root.join(code).join("work/blur/effectcraft")).unwrap();
        }
        fs::create_dir_all(main.join("spaces/art/projects/blur")).unwrap();
        fs::create_dir_all(main.join("spaces/art/projects/_archive/old")).unwrap();
        let team = root.join("team");
        write(&team.join("projectash.toml"), "name = \"team\"\n");
        write(
            &team.join("spaces/ops/space.toml"),
            &format!("root = \"{}\"\n", root.join("code/ops").display()),
        );
        fs::create_dir_all(root.join("code/ops/work/deploy")).unwrap();
        // "gone" is registered but offline: detection skips it.
        let user: UserConfig = toml::from_str(&format!(
            "default = \"main\"\n[instances]\ngone = \"{}\"\nmain = \"{}\"\nteam = \"{}\"\n",
            root.join("offline").display(),
            main.display(),
            team.display()
        ))
        .unwrap();
        Fx {
            _tmp: tmp,
            root,
            user,
        }
    }

    fn names(l: &Located) -> (Option<String>, Option<String>, Option<String>) {
        (
            l.instance.as_ref().map(|i| i.name.to_string()),
            l.space.as_ref().map(|s| s.name.to_string()),
            l.project.as_ref().map(|p| p.to_string()),
        )
    }

    fn t(i: &str, s: &str, p: &str) -> (Option<String>, Option<String>, Option<String>) {
        let o = |x: &str| (!x.is_empty()).then(|| x.to_string());
        (o(i), o(s), o(p))
    }

    fn g(i: Option<&str>, s: Option<&str>) -> Globals {
        Globals {
            instance: i.map(|x| x.parse().unwrap()),
            space: s.map(|x| x.parse().unwrap()),
            ..Globals::default()
        }
    }

    #[test]
    fn a_workspace_toml_wins() {
        let f = fx();
        let ws = f.root.join("code/web/work/blur");
        write(
            &ws.join(".projectash/workspace.toml"),
            "instance = \"main\"\nspace = \"web\"\nproject = \"blur\"\n",
        );
        let l = resolve(&g(None, None), &ws.join("effectcraft"), &f.user, None).unwrap();
        assert_eq!(names(&l), t("main", "web", "blur"));
        assert_eq!(l.workspace.as_deref(), Some(ws.as_path()));

        write(
            &ws.join(".projectash/workspace.toml"),
            "instance = \"ghost\"\nspace = \"web\"\nproject = \"blur\"\n",
        );
        let e = resolve(&g(None, None), &ws, &f.user, None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("projectash instance add ghost PATH"), "{e}");
    }

    #[test]
    fn b_inside_an_instance_root() {
        let f = fx();
        let main = f.root.join("main");
        let l = resolve(
            &g(None, None),
            &main.join("spaces/art/projects/blur"),
            &f.user,
            None,
        )
        .unwrap();
        assert_eq!(names(&l), t("main", "art", "blur"));
        let l = resolve(
            &g(None, None),
            &main.join("spaces/art/projects/_archive/old"),
            &f.user,
            None,
        )
        .unwrap();
        assert_eq!(names(&l), t("main", "art", ""));
        let l = resolve(&g(None, None), &f.root.join("team"), &f.user, None).unwrap();
        assert_eq!(names(&l), t("team", "", ""));
    }

    #[test]
    fn c_inside_a_space_root() {
        let f = fx();
        let l = resolve(
            &g(None, None),
            &f.root.join("code/ops/work/deploy"),
            &f.user,
            None,
        )
        .unwrap();
        assert_eq!(names(&l), t("team", "ops", "deploy"));
        let l = resolve(&g(None, None), &f.root.join("code/web"), &f.user, None).unwrap();
        assert_eq!(names(&l), t("main", "web", ""));
    }

    #[test]
    fn d_env_then_default() {
        let f = fx();
        let l = resolve(&g(None, None), &f.root, &f.user, None).unwrap();
        assert_eq!(names(&l), t("main", "art", ""));
        let l = resolve(&g(None, None), &f.root, &f.user, Some("team")).unwrap();
        assert_eq!(names(&l), t("team", "", ""));
        let e = resolve(&g(None, None), &f.root, &f.user, Some("nope"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("known: gone, main, team"), "{e}");
        let empty = UserConfig::default();
        let l = resolve(&g(None, None), &f.root, &empty, None).unwrap();
        assert_eq!(names(&l), t("", "", ""));
    }

    #[test]
    fn explicit_instance_ignores_a_broken_inferred_context() {
        let f = fx();
        let ws = f.root.join("code/web/work/blur");
        write(&ws.join(".projectash/workspace.toml"), "not toml [");
        assert!(resolve(&g(None, None), &ws, &f.user, None).is_err());
        let l = resolve(&g(Some("team"), None), &ws, &f.user, None).unwrap();
        assert_eq!(names(&l), t("team", "", ""));
    }

    #[test]
    fn explicit_instance_drops_space_and_project() {
        let f = fx();
        let cwd = f.root.join("code/art/work/blur");
        let l = resolve(&g(Some("main"), None), &cwd, &f.user, None).unwrap();
        assert_eq!(names(&l), t("main", "art", "blur"));
        let l = resolve(&g(Some("team"), None), &cwd, &f.user, None).unwrap();
        assert_eq!(names(&l), t("team", "", ""));
    }

    #[test]
    fn explicit_space_drops_project() {
        let f = fx();
        let cwd = f.root.join("code/art/work/blur");
        let l = resolve(&g(None, Some("art")), &cwd, &f.user, None).unwrap();
        assert_eq!(names(&l), t("main", "art", "blur"));
        let l = resolve(&g(None, Some("web")), &cwd, &f.user, None).unwrap();
        assert_eq!(names(&l), t("main", "web", ""));
        let e = resolve(&g(None, Some("nope")), &cwd, &f.user, None)
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("known: art, web") && e.contains("projectash space ls"),
            "{e}"
        );
    }

    #[test]
    fn c_the_innermost_space_root_wins() {
        let f = fx();
        write(
            &f.root.join("team/spaces/inner/space.toml"),
            &format!("root = \"{}\"\n", f.root.join("code/art/inner").display()),
        );
        let cwd = f.root.join("code/art/inner/work/x");
        fs::create_dir_all(&cwd).unwrap();
        let l = resolve(&g(None, None), &cwd, &f.user, None).unwrap();
        assert_eq!(names(&l), t("team", "inner", "x"));
        let l = resolve(
            &g(None, None),
            &f.root.join("code/art/work/blur"),
            &f.user,
            None,
        )
        .unwrap();
        assert_eq!(names(&l), t("main", "art", "blur"));
    }

    #[test]
    fn c_skips_an_instance_that_fails_to_load_unless_selected() {
        let mut f = fx();
        let bad = f.root.join("bad");
        write(&bad.join("projectash.toml"), "not toml [");
        f.user
            .instances
            .insert("bad".parse().unwrap(), bad.display().to_string());
        let l = resolve(
            &g(None, None),
            &f.root.join("code/ops/work/deploy"),
            &f.user,
            None,
        )
        .unwrap();
        assert_eq!(names(&l), t("team", "ops", "deploy"));
        // Directly matched or explicitly selected: the error stands.
        assert!(resolve(&g(None, None), &bad, &f.user, None).is_err());
        assert!(resolve(&g(Some("bad"), None), &f.root, &f.user, None).is_err());
        assert!(resolve(&g(None, None), &f.root, &f.user, Some("bad")).is_err());
    }

    #[test]
    fn explicit_space_ignores_a_broken_inferred_context() {
        let f = fx();
        let ws = f.root.join("code/web/work/blur");
        write(&ws.join(".projectash/workspace.toml"), "not toml [");
        let l = resolve(&g(None, Some("web")), &ws, &f.user, None).unwrap();
        assert_eq!(names(&l), t("main", "web", ""));
        let l = resolve(&g(Some("team"), Some("ops")), &ws, &f.user, None).unwrap();
        assert_eq!(names(&l), t("team", "ops", ""));
    }

    #[test]
    fn space_layout() {
        let f = fx();
        let inst = Instance::load("main".parse().unwrap(), f.root.join("main")).unwrap();
        let s = inst.space(&"art".parse().unwrap()).unwrap();
        let blur: Name = "blur".parse().unwrap();
        assert_eq!(s.projects().unwrap(), vec![blur.clone()]);
        assert_eq!(s.workspace(&blur), f.root.join("code/art/work/blur"));
        assert_eq!(s.mirror(&blur), f.root.join("code/art/repos/blur.git"));
        assert_eq!(inst.space_names().unwrap().len(), 2);
    }
}
