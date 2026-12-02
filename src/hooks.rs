//! Space hooks (SPEC §4.3 `[hooks]`, §14): run a hook only once the user trusted that exact file. What
//! runs is a private copy of the bytes that were hashed, so a file changed after the check never runs.

mod trust;

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

use crate::config::{self, HooksCfg, Name, WorkspaceToml};
use crate::locate::{App, Space};
use crate::{lock, paths};
pub use trust::{Trust, decide, hook_env, preview};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    AfterWorkspace,
    BeforeDone,
    AfterSync,
}

impl Event {
    pub const ALL: [Event; 3] = [Event::AfterWorkspace, Event::BeforeDone, Event::AfterSync];

    /// The `[hooks]` key in space.toml.
    pub fn key(self) -> &'static str {
        match self {
            Event::AfterWorkspace => "after_workspace",
            Event::BeforeDone => "before_done",
            Event::AfterSync => "after_sync",
        }
    }

    /// The hook path configured for this event, relative to the space dir; `""` means none.
    fn path(self, cfg: &HooksCfg) -> &str {
        match self {
            Event::AfterWorkspace => &cfg.after_workspace,
            Event::BeforeDone => &cfg.before_done,
            Event::AfterSync => &cfg.after_sync,
        }
    }
}

/// Run `space`'s hook for `event` in workspace `ws`, if one is set and trusted. Never fails: every problem
/// is a warning, so a hook can't abort the command that triggered it.
pub fn run(app: &App, space: &Space, event: Event, ws: &Path, project: &Name, repos: &[Name]) {
    let rel = event.path(&space.cfg.hooks);
    if rel.is_empty() {
        return;
    }
    if let Err(e) = run_hook(app, space, event, rel, ws, project, repos) {
        app.out.warn(&format!("hook {rel}: {e:#}"));
    }
}

fn run_hook(
    app: &App,
    space: &Space,
    event: Event,
    rel: &str,
    ws: &Path,
    project: &Name,
    repos: &[Name],
) -> Result<()> {
    let abs = space.dir.join(rel);
    if !abs.is_file() {
        app.out.warn(&format!(
            "hook {rel} not found at {}; skipped. Fix [hooks] {} in space.toml",
            abs.display(),
            event.key()
        ));
        return Ok(());
    }
    let bytes = std::fs::read(&abs).with_context(|| format!("cannot read {}", abs.display()))?;
    let sha = sha256_hex(&bytes);
    let key = abs.display().to_string();
    let stored = app.user.trust.get(&key).map(String::as_str);
    if decide(true, Some(&sha), stored) != Trust::Trusted
        && !ask_trust(
            app,
            rel,
            &format!("trust and run hook {rel}?"),
            &key,
            &sha,
            &bytes,
        )?
    {
        return Ok(());
    }

    let wt: WorkspaceToml = config::read(&ws.join(".projectash/workspace.toml"))?;
    let env = hook_env(&wt.instance, &space.name, project, ws, repos, event);
    let executable = std::fs::metadata(&abs).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
    if !executable {
        app.out.warn(&format!(
            "hook {rel} is not executable; skipped. Give it a #! line and: chmod +x {key}"
        ));
        return Ok(());
    }
    let copy = HookCopy::new(event, &bytes)?;
    let status = Command::new(&copy.0)
        .current_dir(ws)
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::io::stderr()))
        .stderr(Stdio::from(std::io::stderr()))
        .status();
    drop(copy);
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => app.out.warn(&format!(
            "hook {rel} failed ({s}); the command itself succeeded"
        )),
        Err(e) => app.out.warn(&format!(
            "hook {rel} could not start ({e}); give it a #! line and make it executable: chmod +x {key}"
        )),
    }
    Ok(())
}

/// A private executable copy (mode 0700, in `<state>/hooks/`, also 0700) of the hook bytes that were
/// hashed and approved; removed when dropped.
struct HookCopy(PathBuf);

impl HookCopy {
    fn new(event: Event, bytes: &[u8]) -> Result<HookCopy> {
        let dir = paths::state_dir()?.join("hooks");
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("cannot set the mode of {}", dir.display()))?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut n = 0u32;
        loop {
            let path = dir.join(format!(
                "{}-{}-{stamp}-{n}",
                event.key(),
                std::process::id()
            ));
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o700)
                .open(&path);
            match file {
                Ok(mut f) => {
                    // Owned from here, so a failed write still removes it.
                    let copy = HookCopy(path);
                    f.write_all(bytes)
                        .and_then(|()| f.set_permissions(std::fs::Permissions::from_mode(0o700)))
                        .with_context(|| format!("cannot write {}", copy.0.display()))?;
                    return Ok(copy);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => {
                    return Err(e).with_context(|| format!("cannot create {}", path.display()));
                }
            }
        }
    }
}

impl Drop for HookCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Untrusted or changed hook: show it and ask (interactive), else warn. Yes records the trust in the user config.
fn ask_trust(app: &App, rel: &str, q: &str, key: &str, sha: &str, bytes: &[u8]) -> Result<bool> {
    if !app.ask.interactive {
        app.out.warn(&format!(
            "hook {rel} is not trusted (new or changed); skipped. Review it, then trust it: projectash doctor --fix --trust-hooks"
        ));
        return Ok(false);
    }
    eprintln!(
        "hook {key}:\n{}",
        preview(&String::from_utf8_lossy(bytes), 40)
    );
    if !app.ask.confirm(q, Some(false), "")? {
        return Ok(false);
    }
    record_trust(app, key, sha)?;
    Ok(true)
}

/// Store `sha` as the trusted hash of the hook at `key` in the user config.
fn record_trust(app: &App, key: &str, sha: &str) -> Result<()> {
    let _lock = lock::config(&app.user_path)?;
    config::edit(&app.user_path, |doc| {
        let table = doc
            .entry("trust")
            .or_insert(toml_edit::table())
            .as_table_like_mut()
            .with_context(|| {
                format!(
                    "[trust] in {} is not a table; fix the file by hand",
                    app.user_path.display()
                )
            })?;
        table.insert(key, toml_edit::value(sha));
        Ok(())
    })
}

/// doctor --fix --trust-hooks: trust each untrusted or changed hook of `space` without asking. Returns,
/// per hook, the lines that show what was trusted: its path and event, its sha256 and its first lines.
/// The hash is of the bytes shown, so a file that changes afterwards is untrusted again.
pub fn trust_all(app: &App, space: &Space) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    for (event, abs, t) in trust_status(app, space) {
        if !matches!(t, Trust::Untrusted | Trust::Changed) {
            continue;
        }
        let bytes =
            std::fs::read(&abs).with_context(|| format!("cannot read {}", abs.display()))?;
        let key = abs.display().to_string();
        let sha = sha256_hex(&bytes);
        record_trust(app, &key, &sha)?;
        lines.push(format!(
            "trusted hook {key} ({} in {})",
            event.key(),
            space.name
        ));
        lines.push(format!("  sha256 {sha}"));
        let text = preview(&String::from_utf8_lossy(&bytes), 20);
        lines.extend(text.lines().map(|l| format!("  | {l}")));
    }
    Ok(lines)
}

/// doctor --fix: show each untrusted or changed hook of `space` and ask whether to trust it.
pub fn review(app: &App, space: &Space) -> Result<()> {
    for (event, abs, t) in trust_status(app, space) {
        if !matches!(t, Trust::Untrusted | Trust::Changed) {
            continue;
        }
        let bytes =
            std::fs::read(&abs).with_context(|| format!("cannot read {}", abs.display()))?;
        let rel = event.path(&space.cfg.hooks);
        let key = abs.display().to_string();
        ask_trust(
            app,
            rel,
            &format!("trust hook {rel}?"),
            &key,
            &sha256_hex(&bytes),
            &bytes,
        )?;
    }
    Ok(())
}

/// Each configured hook of `space` with its trust, for doctor.
pub fn trust_status(app: &App, space: &Space) -> Vec<(Event, PathBuf, Trust)> {
    Event::ALL
        .into_iter()
        .filter(|e| !e.path(&space.cfg.hooks).is_empty())
        .map(|e| {
            let abs = space.dir.join(e.path(&space.cfg.hooks));
            let sha = std::fs::read(&abs).ok().map(|b| sha256_hex(&b));
            let stored = app.user.trust.get(&abs.display().to_string());
            let t = decide(abs.is_file(), sha.as_deref(), stored.map(String::as_str));
            (e, abs, t)
        })
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn event_path_picks_its_key() {
        let cfg = HooksCfg {
            after_workspace: "a.sh".into(),
            before_done: "b.sh".into(),
            after_sync: "c.sh".into(),
        };
        let got: Vec<(&str, &str)> = Event::ALL.iter().map(|e| (e.key(), e.path(&cfg))).collect();
        assert_eq!(
            got,
            [
                ("after_workspace", "a.sh"),
                ("before_done", "b.sh"),
                ("after_sync", "c.sh")
            ]
        );
    }
}
