//! `setup` (SPEC §9.1, M4 §4): the guided first run. It only orchestrates existing handlers. Each step prints
//! one line saying what it did or skipped, and re-running skips what is already done. It never edits a file
//! of the user's outside projectash's folders: it prints the line to add instead.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use super::plan;
use crate::cli::{InitArgs, RepoAddArgs, RepoImportArgs, SetupArgs};
use crate::config::{self, InstanceConfig, Name, UserConfig};
use crate::locate::{App, Instance};
use crate::{brain, doctor, error, gh, git, lock, out, paths, space, sync, workspace};

pub fn run(app: &App, a: &SetupArgs) -> Result<()> {
    // Fail before touching anything when a non-interactive run can't finish: it needs -s, or a brain
    // that already has a default space (a re-run).
    if a.from.is_none()
        && app.g.space.is_none()
        && !app.ask.interactive
        && default_space(&app.cwd, a.brain.as_deref().unwrap_or(BRAIN)).is_none()
    {
        return Err(error::usage("space name: pass -s NAME"));
    }
    let raw = match &a.brain {
        Some(b) => b.clone(),
        None => app.ask.text("Brain location", Some(BRAIN), "--brain")?,
    };
    let brain = absolute(&app.cwd, &raw)?;
    if let Some(src) = &a.from {
        return from(app, src, &brain);
    }

    // 1. Brain. `App` caches config and context once, so every later step gets a fresh one.
    let inst_name = ensure_brain(app, &brain)?;
    let app_i = fresh(app, &inst_name, None)?;
    let inst = app_i.instance()?.clone();
    // 3–5. Remote, agent tool, skills folders.
    remote(&app_i, &inst, a)?;
    agent_tool(&app_i, &inst, a)?;
    skills(&app_i, &inst, a)?;
    // 6. Global rules for agent tools.
    rules(app, &inst)?;
    // 7. First space.
    let sp = space_step(&app_i, &inst, app.g.space.as_ref(), a)?;
    // 8. Repos.
    repos(app, &inst_name, &sp, a)?;
    // 9. The overview workspace.
    let app_s = fresh(app, &inst_name, Some(&sp))?;
    let space = app_s.space()?;
    let repo_names: Vec<Name> = space.cfg.repos.keys().cloned().collect();
    if repo_names.is_empty() {
        line(app, "main", "skipped (no repos yet)");
    } else {
        line(app, "main", &format!("work/main in {}", sp));
        workspace::overview(&app_s)?;
    }
    // 10. Lines for the user to add, then a summary.
    finish(app, &inst_name, &sp, &repo_names)
}

/// One step's result line.
fn line(app: &App, label: &str, text: &str) {
    app.out.say(&format!("{label:<11} {text}"));
}

/// A line for the user to copy, on its own row.
fn copy_line(app: &App, text: &str) {
    app.out.say(&format!("              {text}"));
}

/// A fresh `App` with the instance (and space) explicit: the first one cached config from before setup changed it.
/// Child commands run with it print their rows but not their `→` lines; setup ends with its own.
fn fresh(app: &App, inst: &Name, space: Option<&Name>) -> Result<App> {
    let mut g = app.g.clone();
    g.instance = Some(inst.clone());
    g.space = space.cloned();
    g.json = false;
    let mut child = App::new(g)?;
    child.out.no_hints = true;
    Ok(child)
}

fn quiet(app: &App) -> Result<App> {
    let mut g = app.g.clone();
    g.quiet = true;
    g.json = false;
    App::new(g)
}

/// The brain location setup offers.
const BRAIN: &str = "~/projectash";

/// `default_space` of the brain at `raw`, when there is one.
fn default_space(cwd: &Path, raw: &str) -> Option<Name> {
    let root = absolute(cwd, raw).ok()?;
    config::read::<InstanceConfig>(&root.join("projectash.toml"))
        .ok()?
        .default_space
}

fn absolute(cwd: &Path, raw: &str) -> Result<PathBuf> {
    let p = paths::expand(raw)?;
    Ok(if p.is_relative() { cwd.join(p) } else { p })
}

/// The instance registered at `path`, if any.
fn registered(user: &UserConfig, path: &Path) -> Option<Name> {
    let canon = path.canonicalize().ok()?;
    user.instances
        .iter()
        .find(|(_, p)| {
            paths::expand(p)
                .ok()
                .and_then(|p| p.canonicalize().ok())
                .as_ref()
                == Some(&canon)
        })
        .map(|(n, _)| n.clone())
}

/// Step 1: reuse a registered brain, register an existing one, or create it. Returns the instance name.
fn ensure_brain(app: &App, path: &Path) -> Result<Name> {
    let shown = paths::contract(path);
    if let Some(n) = registered(&app.user, path) {
        line(app, "brain", &format!("{shown} (instance {n})"));
        return Ok(n);
    }
    let toml = path.join("projectash.toml");
    let existed = toml.is_file();
    let name = match &app.g.instance {
        // `-i NAME` names the instance; it must be free.
        Some(n) => {
            name_free(app, n)?;
            Some(n.clone())
        }
        // An existing brain (e.g. cloned by --from) keeps its own name, or the first free `<name>-N`.
        None if existed => Some(free_name(
            &app.user,
            &config::read::<InstanceConfig>(&toml)?.name,
        )?),
        // A second brain can't take the name `main` when it's used; name it after its folder instead.
        None => (app.user.instances.keys().any(|n| &**n == "main"))
            .then(|| path.file_name().and_then(|f| f.to_str()))
            .flatten()
            .and_then(|f| Name::slug(f).parse::<Name>().ok()),
    };
    brain::init(
        &quiet(app)?,
        &InitArgs {
            path: Some(path.display().to_string()),
            name,
        },
    )?;
    let user: UserConfig = config::read(&app.user_path)?;
    let n = registered(&user, path)
        .ok_or_else(|| anyhow!("brain {shown} was not registered → projectash init {shown}"))?;
    let did = if existed { "registered" } else { "created" };
    line(app, "brain", &format!("{did} {shown} (instance {n})"));
    Ok(n)
}

/// `-i NAME` for a new brain must not name a registered instance.
fn name_free(app: &App, n: &Name) -> Result<()> {
    match app.user.instances.get(n) {
        Some(p) => Err(error::usage(format!(
            "instance name '{n}' is already used by {p}; pass another -i NAME"
        ))),
        None => Ok(()),
    }
}

/// `base` when no instance has that name, else the first free `<base>-2`, `<base>-3`, ….
fn free_name(user: &UserConfig, base: &Name) -> Result<Name> {
    if !user.instances.contains_key(base) {
        return Ok(base.clone());
    }
    (2u32..)
        .map(|i| format!("{base}-{i}"))
        .find(|n| !user.instances.contains_key(n.as_str()))
        .context("no free instance name")?
        .parse()
        .map_err(|e: String| anyhow!("{e}; pass -i NAME"))
}

/// Step 2: `--from SRC`: clone an existing brain, register it, fetch its mirrors, rebuild work/main, list projects.
fn from(app: &App, src: &str, brain: &Path) -> Result<()> {
    let shown = paths::contract(brain);
    if let Some(n) = app.g.instance.as_ref().filter(|_| !brain.exists()) {
        name_free(app, n)?;
    }
    if brain.exists() {
        line(app, "brain", &format!("{shown} exists; not cloning {src}"));
    } else {
        if let Some(parent) = brain.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        app.out.step(&format!("cloning {src} into {shown}…"));
        git::run(
            &app.cwd,
            [
                "clone".as_ref(),
                "-q".as_ref(),
                src.as_ref(),
                brain.as_os_str(),
            ],
        )
        .with_context(|| format!("cannot clone the brain from {src}; check the URL or path"))?;
    }
    let n = ensure_brain(app, brain)?;
    // Commands for a brain that isn't the default name it with -i.
    let user: UserConfig = config::read(&app.user_path)?;
    let pin = if user.default.as_ref() == Some(&n) {
        String::new()
    } else {
        format!("-i {n} ")
    };
    let app_i = fresh(app, &n, None)?;
    let inst = app_i.instance()?.clone();
    let mut rows = Vec::new();
    for s in inst.space_names()? {
        let app_s = fresh(app, &n, Some(&s))?;
        let sp = app_s.space()?;
        if !sp.cfg.repos.is_empty() {
            // An explicit sync also saves pending edits and may publish the brain.
            // Restore only needs the selected instance's mirrors.
            if sync::sync_space(&app_s, sp)? != 0 {
                bail!(
                    "failed to restore mirrors for {s}; fix the errors above and retry setup --from"
                );
            }
            line(app, "main", &format!("work/main in {s}"));
            workspace::overview(&app_s)?;
        }
        for p in sp.projects()? {
            rows.push(vec![
                s.to_string(),
                p.to_string(),
                format!("→ projectash {pin}-s {s} open {p}"),
            ]);
        }
    }
    if rows.is_empty() {
        line(app, "projects", "none yet");
    } else {
        line(app, "projects", "open one to rebuild its workspace:");
        for l in out::table(&rows) {
            app.out.say(&format!("  {l}"));
        }
    }
    app.out.next(&format!("projectash {pin}board"));
    Ok(())
}

/// Edit the instance's projectash.toml under the brain lock and commit it.
fn set(inst: &Instance, msg: &str, f: impl FnOnce(&mut toml_edit::DocumentMut)) -> Result<()> {
    let l = lock::brain(&inst.root)?;
    config::edit(&inst.root.join("projectash.toml"), |doc| {
        f(doc);
        Ok(())
    })?;
    brain::commit(&l, inst, msg)?;
    Ok(())
}

/// Step 3: the brain's remote (`none`, a URL, or `github`), then whether to push after every commit.
fn remote(app: &App, inst: &Instance, a: &SetupArgs) -> Result<()> {
    let root = &inst.root;
    let origin = git::run(root, ["remote", "get-url", "origin"])
        .ok()
        .filter(|u| !u.is_empty());
    let has_remote = match origin {
        Some(url) => {
            line(app, "remote", &format!("origin {url} (already set)"));
            true
        }
        None => {
            let choice = match &a.remote {
                Some(r) => r.clone(),
                None => app.ask.text(
                    "Brain remote: none, a git URL, or github (create a private repo)",
                    Some("none"),
                    "--remote",
                )?,
            };
            match choice.as_str() {
                "" | "none" => {
                    line(app, "remote", "none; add one later with:");
                    copy_line(
                        app,
                        &format!("git -C {} remote add origin URL", paths::contract(root)),
                    );
                    false
                }
                "github" => {
                    if !gh::available() {
                        bail!(
                            "--remote github needs gh → install gh and run gh auth login, or pass --remote URL"
                        );
                    }
                    app.out.step("asking gh for your GitHub login…");
                    let me = gh::run(root, ["api", "user", "-q", ".login"])?
                        .as_deref()
                        .and_then(plan::gh_login)
                        .ok_or_else(|| anyhow!("gh printed no login → gh auth login"))?;
                    let repo = format!("{me}/projectash-brain");
                    app.out
                        .step(&format!("creating private GitHub repo {repo}…"));
                    gh::run(
                        root,
                        [
                            "repo".as_ref(),
                            "create".as_ref(),
                            repo.as_ref(),
                            "--private".as_ref(),
                            "--source".as_ref(),
                            root.as_os_str(),
                            "--push".as_ref(),
                        ],
                    )?;
                    line(
                        app,
                        "remote",
                        &format!("created {repo} on GitHub (private)"),
                    );
                    true
                }
                url => {
                    git::run(root, ["remote", "add", "origin", url])?;
                    line(app, "remote", &format!("origin {url}"));
                    true
                }
            }
        }
    };
    if inst.cfg.git.push {
        line(app, "push", "on (already set)");
    } else if a.push
        || (has_remote
            && app
                .ask
                .confirm("Push the brain after every commit?", Some(false), "--push")?)
    {
        set(inst, "setup: push the brain after every commit", |doc| {
            doc["git"]["push"] = toml_edit::value(true);
        })?;
        line(app, "push", "on (git.push = true)");
    } else if has_remote {
        line(
            app,
            "push",
            "off (projectash save commits; pass --push to push too)",
        );
    }
    Ok(())
}

fn on_path(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

/// Step 4: the command that opens a workspace in the user's agent tool.
fn agent_tool(app: &App, inst: &Instance, a: &SetupArgs) -> Result<()> {
    let cur = &inst.cfg.agents.open;
    let want = match &a.open_cmd {
        Some(c) => c.clone(),
        None if !cur.is_empty() => {
            line(app, "agent tool", &format!("{cur} (already set)"));
            return Ok(());
        }
        None => {
            let found: Vec<&str> = ["code", "cursor", "zed"]
                .into_iter()
                .filter(|c| on_path(c))
                .collect();
            let t3 = cfg!(target_os = "macos") && Path::new("/Applications/T3 Code.app").exists();
            let offers = plan::openers(&found, t3);
            if app.ask.interactive {
                for (i, o) in offers.iter().enumerate() {
                    eprintln!("{:>3}  {o}", i + 1);
                }
                let ans = app.ask.text(
                    "Open command (a number, or a command with {path}; empty prints the path)",
                    Some(offers.first().map_or("", String::as_str)),
                    "--open-cmd",
                )?;
                match ans.parse::<usize>() {
                    Ok(i) if (1..=offers.len()).contains(&i) => offers[i - 1].clone(),
                    _ => ans,
                }
            } else {
                offers.first().cloned().unwrap_or_default()
            }
        }
    };
    if want.is_empty() {
        line(
            app,
            "agent tool",
            "none; open prints the workspace path (pass --open-cmd to set one)",
        );
        return Ok(());
    }
    if want != *cur {
        set(inst, "setup: agents.open", |doc| {
            doc["agents"]["open"] = toml_edit::value(want.as_str());
        })?;
    }
    line(app, "agent tool", &want);
    Ok(())
}

/// Step 5: skills folders linked into each workspace.
fn skills(app: &App, inst: &Instance, a: &SetupArgs) -> Result<()> {
    let cur = &inst.cfg.agents.skills_dirs;
    let builtin = [".claude/skills".to_string()];
    let want: Vec<String> = if !a.skills_dirs.is_empty() {
        a.skills_dirs.clone()
    } else if cur.as_slice() != builtin {
        line(app, "skills", &format!("{} (already set)", cur.join(", ")));
        return Ok(());
    } else {
        let home = paths::home()?;
        let d = plan::skills_dirs(home.join(".claude").is_dir(), home.join(".codex").is_dir());
        app.ask
            .text(
                "Skills folders in each workspace (comma-separated)",
                Some(&d.join(",")),
                "--skills-dirs",
            )?
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    if want != *cur {
        let arr: toml_edit::Array = want.iter().map(String::as_str).collect();
        set(inst, "setup: agents.skills_dirs", |doc| {
            doc["agents"]["skills_dirs"] = toml_edit::value(arr);
        })?;
    }
    line(app, "skills", &want.join(", "));
    Ok(())
}

/// Step 6: global rules. Symlink a missing `~/.claude/CLAUDE.md` / `~/.codex/AGENTS.md` to the brain's
/// global/rules.md; for an existing file, print the line to add (never edit it).
fn rules(app: &App, inst: &Instance) -> Result<()> {
    let home = paths::home()?;
    let rules = inst.root.join("global/rules.md");
    let brain = paths::contract(&inst.root);
    let mut any = false;
    for (dir, file, want) in [
        (".claude", "CLAUDE.md", plan::claude_rules_line(&brain)),
        (".codex", "AGENTS.md", plan::codex_rules_line(&brain)),
    ] {
        if !home.join(dir).is_dir() {
            continue;
        }
        any = true;
        let f = home.join(dir).join(file);
        let fs = paths::contract(&f);
        if f.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(&rules, &f)
                .with_context(|| format!("cannot create {fs}"))?;
            line(
                app,
                "rules",
                &format!("linked {fs} → {}", paths::contract(&rules)),
            );
        } else if f.canonicalize().ok() == rules.canonicalize().ok() {
            line(app, "rules", &format!("{fs} links to the global rules"));
        } else if std::fs::read_to_string(&f).is_ok_and(|t| t.contains(&want)) {
            line(
                app,
                "rules",
                &format!("{fs} already reads the global rules"),
            );
        } else {
            line(app, "rules", &format!("add this line to {fs}:"));
            copy_line(app, &want);
        }
    }
    if !any {
        line(app, "rules", "no ~/.claude or ~/.codex; skipped");
    }
    Ok(())
}

/// Step 7: the first space (name, root, owner, blueprint), created if missing. Returns its name.
fn space_step(app: &App, inst: &Instance, flag: Option<&Name>, a: &SetupArgs) -> Result<Name> {
    let name: Name = match flag {
        Some(s) => s.clone(),
        None => app
            .ask
            .text("Space name", inst.cfg.default_space.as_deref(), "-s NAME")?
            .parse()
            .map_err(|e: String| error::usage(e))?,
    };
    if inst
        .root
        .join("spaces")
        .join(&*name)
        .join("space.toml")
        .is_file()
    {
        let sp = inst.space(&name)?;
        line(
            app,
            "space",
            &format!(
                "{name} (root {}, already set up)",
                paths::contract(&sp.root)
            ),
        );
        return Ok(name);
    }
    let root = match &a.root {
        Some(r) => r.clone(),
        None => app.ask.text(
            &format!("Code root for space {name}"),
            Some(&format!("~/Projects/{name}")),
            "--root",
        )?,
    };
    let root = absolute(&app.cwd, &root)?;
    let owner = match &a.owner {
        Some(o) => o.clone(),
        None => {
            let login = gh_owner(app);
            app.ask.text(
                "GitHub owner",
                Some(login.as_deref().unwrap_or("")),
                "--owner",
            )?
        }
    };
    let bp = match &a.blueprint {
        Some(b) => b.clone(),
        None => app
            .ask
            .text("Space blueprint", Some("default"), "--blueprint")?,
    };
    space::create(app, inst, &name, &root, &owner, &bp)?;
    let owner = if owner.is_empty() { "none" } else { &owner };
    line(
        app,
        "space",
        &format!(
            "created {name} (root {}, owner {owner})",
            paths::contract(&root)
        ),
    );
    Ok(name)
}

/// `gh api user`'s login; `None` without gh or when it fails.
fn gh_owner(app: &App) -> Option<String> {
    if !gh::available() {
        return None;
    }
    app.out.step("asking gh for your GitHub login…");
    gh::run(&app.cwd, ["api", "user", "-q", ".login"])
        .ok()
        .flatten()
        .as_deref()
        .and_then(plan::gh_login)
}

/// Step 8: `--import DIR` and `--repos a,b`; interactively, one question for either.
fn repos(app: &App, inst: &Name, sp: &Name, a: &SetupArgs) -> Result<()> {
    let mut import = a.import.clone();
    let mut srcs = a.repos.clone();
    if import.is_none() && srcs.is_empty() {
        let app_s = fresh(app, inst, Some(sp))?;
        let known: Vec<String> = app_s
            .space()?
            .cfg
            .repos
            .keys()
            .map(|n| n.to_string())
            .collect();
        if !known.is_empty() {
            line(
                app,
                "repos",
                &format!("{} (already registered)", known.join(", ")),
            );
            return Ok(());
        }
        let ans = app.ask.text(
            "Repos to add: names or URLs (comma-separated), or a folder of clones to import",
            Some(""),
            "--repos a,b or --import DIR",
        )?;
        let dir = absolute(&app.cwd, &ans)?;
        if ans.is_empty() {
            line(app, "repos", "none yet (→ projectash repo add URL|NAME)");
            return Ok(());
        } else if dir.is_dir() && !dir.join(".git").exists() && !dir.join("HEAD").is_file() {
            import = Some(ans);
        } else {
            srcs = ans
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    if let Some(dir) = import {
        line(app, "repos", &format!("importing the clones in {dir}"));
        super::repo_import(
            &fresh(app, inst, Some(sp))?,
            &RepoImportArgs {
                dir,
                no_memory: false,
            },
        )?;
    }
    if !srcs.is_empty() {
        line(app, "repos", &format!("adding {}", srcs.join(", ")));
        space::repo_add(
            &fresh(app, inst, Some(sp))?,
            &RepoAddArgs {
                srcs,
                deps: Vec::new(),
                partial: false,
            },
        )?;
    }
    Ok(())
}

fn rc_file(kind: &str) -> &'static str {
    match kind {
        "zsh" => "~/.zshrc",
        "fish" => "~/.config/fish/config.fish",
        _ => "~/.bashrc",
    }
}

/// Step 10: the shell-init and crontab lines to add, a summary and three commands to try.
fn finish(app: &App, inst: &Name, sp: &Name, repos: &[Name]) -> Result<()> {
    let kind = plan::shell_kind(std::env::var("SHELL").ok().as_deref());
    line(
        app,
        "shell",
        &format!("add this line to {}:", rc_file(kind)),
    );
    copy_line(app, &plan::rc_line(kind));
    let exe = std::env::current_exe().context("cannot find the projectash executable")?;
    line(
        app,
        "sync",
        "for background sync, add this line with crontab -e:",
    );
    copy_line(app, &doctor::crontab_line(&exe, &paths::state_dir()?));
    let main = if repos.is_empty() {
        String::new()
    } else {
        ", work/main".to_string()
    };
    app.out.say(&format!(
        "\nready: instance {inst}, space {sp} with {}{main}. Try:",
        space::plural(repos.len(), "repo")
    ));
    let repo = repos.first().map_or("REPO", |r| &**r);
    let first = format!("projectash new NAME {repo} --open");
    for c in [first.as_str(), "projectash board", "projectash open main"] {
        app.out.say(&format!("  {c}"));
    }
    app.out.next(&first);
    Ok(())
}
