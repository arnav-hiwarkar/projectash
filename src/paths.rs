//! `~` expansion and the config/state locations (SPEC §4.1). The only place that expands `~`.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

pub fn home() -> Result<PathBuf> {
    match std::env::var_os("HOME") {
        Some(h) if !h.is_empty() => Ok(PathBuf::from(h)),
        _ => bail!("HOME is not set; set HOME to your home folder"),
    }
}

/// Expand `~` and `~/…`; anything else is returned as-is.
pub fn expand(s: &str) -> Result<PathBuf> {
    if s == "~" || s.starts_with("~/") {
        Ok(expand_with(s, &home()?))
    } else {
        Ok(PathBuf::from(s))
    }
}

fn expand_with(s: &str, home: &Path) -> PathBuf {
    match s.strip_prefix("~") {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(s),
    }
}

/// Turn a $HOME prefix back into `~` (for display and for paths stored in config).
pub fn contract(p: &Path) -> String {
    match home() {
        Ok(h) => {
            let canon = h.canonicalize().ok();
            contract_with(p, &h)
                .or_else(|| canon.and_then(|c| contract_with(p, &c)))
                .unwrap_or_else(|| p.display().to_string())
        }
        Err(_) => p.display().to_string(),
    }
}

fn contract_with(p: &Path, home: &Path) -> Option<String> {
    let rest = p.strip_prefix(home).ok()?;
    if rest.as_os_str().is_empty() {
        Some("~".into())
    } else {
        Some(format!("~/{}", rest.display()))
    }
}

/// `$XDG_<kind>/projectash`, else `~/<fallback>/projectash`. A relative XDG value is ignored (XDG spec).
fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    match std::env::var_os(var).map(PathBuf::from) {
        Some(v) if v.is_absolute() => Ok(v.join("projectash")),
        _ => Ok(home()?.join(fallback).join("projectash")),
    }
}

/// PROJECTASH_CONFIG, else `$XDG_CONFIG_HOME/projectash/config.toml`, else `~/.config/projectash/config.toml`.
pub fn config_file() -> Result<PathBuf> {
    match std::env::var_os("PROJECTASH_CONFIG") {
        Some(v) if !v.is_empty() => Ok(PathBuf::from(v)),
        _ => Ok(xdg("XDG_CONFIG_HOME", ".config")?.join("config.toml")),
    }
}

/// `p` with symlinks resolved, so a symlinked file is edited in place. A file that doesn't exist yet
/// gets its parent resolved; a missing parent leaves `p` as-is.
pub fn resolve_file(p: &Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() {
        return c;
    }
    match (p.parent(), p.file_name()) {
        (Some(dir), Some(name)) => dir
            .canonicalize()
            .map_or_else(|_| p.into(), |d| d.join(name)),
        _ => p.into(),
    }
}

/// `$XDG_STATE_HOME/projectash`, else `~/.local/state/projectash`.
pub fn state_dir() -> Result<PathBuf> {
    xdg("XDG_STATE_HOME", ".local/state")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_only_handles_tilde() {
        let h = Path::new("/home/me");
        assert_eq!(expand_with("~", h), PathBuf::from("/home/me"));
        assert_eq!(
            expand_with("~/projectash", h),
            PathBuf::from("/home/me/projectash")
        );
        assert_eq!(expand_with("~//x", h), PathBuf::from("/home/me/x"));
        assert_eq!(expand_with("~other/x", h), PathBuf::from("~other/x"));
        assert_eq!(expand_with("/abs/x", h), PathBuf::from("/abs/x"));
        assert_eq!(expand_with("rel/x", h), PathBuf::from("rel/x"));
    }

    #[test]
    fn contract_turns_home_into_tilde() {
        let h = Path::new("/home/me");
        assert_eq!(
            contract_with(Path::new("/home/me"), h).as_deref(),
            Some("~")
        );
        assert_eq!(
            contract_with(Path::new("/home/me/projectash"), h).as_deref(),
            Some("~/projectash")
        );
        assert_eq!(contract_with(Path::new("/home/meow"), h), None);
        assert_eq!(contract_with(Path::new("/srv/x"), h), None);
    }
}
