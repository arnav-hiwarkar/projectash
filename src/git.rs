//! The only place git runs: argument arrays, never a shell. A git call with one caller stays in that
//! caller as `git::run(dir, [..])`; shared helpers live here.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result, bail};

fn collect<I, S>(args: I) -> Vec<OsString>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .map(|a| a.as_ref().to_os_string())
        .collect()
}

fn show(args: &[OsString]) -> String {
    args.iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Repo-local variables a git hook exports. Cleared so a call made from inside a hook can't act on the
/// caller's repo; credentials and user config (GIT_CONFIG_GLOBAL) stay.
const REPO_ENV: [&str; 10] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
];

fn exec(cwd: &Path, args: &[OsString], input: Option<&str>) -> Result<Output> {
    exec_env(cwd, args, input, &[])
}

fn exec_env(
    cwd: &Path,
    args: &[OsString],
    input: Option<&str>,
    env: &[(&str, &str)],
) -> Result<Output> {
    let mut cmd = Command::new("git");
    for v in REPO_ENV {
        cmd.env_remove(v);
    }
    // `git -c` / GIT_CONFIG_COUNT pairs a caller (or a hook) passed down.
    for (k, _) in std::env::vars_os() {
        if k.to_str()
            .is_some_and(|k| k.starts_with("GIT_CONFIG_KEY_") || k.starts_with("GIT_CONFIG_VALUE_"))
        {
            cmd.env_remove(k);
        }
    }
    // Unit tests never read the developer's git config.
    #[cfg(test)]
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com");
    cmd.envs(env.iter().copied())
        .args(args)
        .current_dir(cwd)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .context("cannot run git; install git 2.38 or newer and put it on PATH")?;
    if let Some(text) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin
            .write_all(text.as_bytes())
            .with_context(|| format!("cannot write to git {}", show(args)))?;
    }
    child
        .wait_with_output()
        .with_context(|| format!("git {} did not finish", show(args)))
}

/// A git command that exited non-zero. Display: `git <args> failed in <cwd>: <stderr>`.
#[derive(Debug)]
pub struct GitError {
    pub cmd: String,
    pub cwd: String,
    pub stderr: String,
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "git {} failed in {}: {}",
            self.cmd, self.cwd, self.stderr
        )
    }
}

impl std::error::Error for GitError {}

/// The first line of git's stderr if `e` came from git, else the first line of the whole message.
/// For one-line `failed: …` rows.
pub fn first_line(e: &anyhow::Error) -> String {
    let text = e
        .chain()
        .find_map(|c| c.downcast_ref::<GitError>())
        .map(|g| g.stderr.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{e:#}"));
    text.lines().next().unwrap_or_default().to_string()
}

fn finish(cwd: &Path, args: &[OsString], out: Output) -> Result<String> {
    if !out.status.success() {
        return Err(GitError {
            cmd: show(args),
            cwd: cwd.display().to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        }
        .into());
    }
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    if s.ends_with('\n') {
        s.pop();
    }
    Ok(s)
}

/// Run git in `cwd`; stdout minus the trailing newline. The error names the command, cwd and stderr.
pub fn run<I, S>(cwd: &Path, args: I) -> Result<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args = collect(args);
    let out = exec(cwd, &args, None)?;
    finish(cwd, &args, out)
}

/// Whether git exits 0. Errors only when git can't run.
pub fn ok<I, S>(cwd: &Path, args: I) -> Result<bool>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args = collect(args);
    Ok(exec(cwd, &args, None)?.status.success())
}

/// The raw `Output` (status and both streams), so a predicate can tell "no" from "git failed".
/// Errors only when git can't run.
pub fn raw<I, S>(cwd: &Path, args: I) -> Result<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args = collect(args);
    exec(cwd, &args, None)
}

/// `raw` with extra environment variables (e.g. `GIT_EDITOR=:`, so a rebase never opens an editor).
pub fn raw_env<I, S>(cwd: &Path, env: &[(&str, &str)], args: I) -> Result<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args = collect(args);
    exec_env(cwd, &args, None, env)
}

/// `run` with `input` on stdin.
pub fn run_input<I, S>(cwd: &Path, args: I, input: &str) -> Result<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args = collect(args);
    let out = exec(cwd, &args, Some(input))?;
    finish(cwd, &args, out)
}

/// Map `f` over `items` on at most 8 scoped threads, keeping order.
pub fn par_map<T, R, F>(items: &[T], f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    if items.len() <= 1 {
        return items.iter().map(&f).collect();
    }
    let per = items.len().div_ceil(8);
    let f = &f;
    std::thread::scope(|s| {
        let handles: Vec<_> = items
            .chunks(per)
            .map(|chunk| s.spawn(move || chunk.iter().map(f).collect::<Vec<R>>()))
            .collect();
        let mut out = Vec::with_capacity(items.len());
        for h in handles {
            match h.join() {
                Ok(v) => out.extend(v),
                Err(p) => std::panic::resume_unwind(p),
            }
        }
        out
    })
}

// ---- Mirrors (SPEC §7.1) ----

pub const MIRROR_CONFIG: [(&str, &str); 3] = [
    ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
    ("fetch.prune", "true"),
    ("core.logAllRefUpdates", "true"),
];

/// Set the three mirror config keys (idempotent).
pub fn mirror_config(mirror: &Path) -> Result<()> {
    for (k, v) in MIRROR_CONFIG {
        run(mirror, ["config", "--replace-all", k, v])?;
    }
    Ok(())
}

/// Fresh bare mirror of `url` at `dest`: clone into a staging folder next to it, set the mirror config,
/// delete the local branches the clone made, fetch, then rename into place. The staging folder is removed
/// on any failure. `reference` borrows objects from an existing clone (`--reference-if-able … --dissociate`).
pub fn clone_mirror(url: &str, dest: &Path, partial: bool, reference: Option<&Path>) -> Result<()> {
    let parent = dest
        .parent()
        .with_context(|| format!("{} has no parent folder", dest.display()))?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("cannot create {}", parent.display()))?;
    let base = dest
        .file_name()
        .with_context(|| format!("{} has no file name", dest.display()))?;
    let staging = parent.join(format!(
        ".{}.tmp-{}",
        base.to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&staging);
    let res = stage_mirror(url, &staging, partial, reference).and_then(|()| {
        std::fs::rename(&staging, dest).with_context(|| {
            format!(
                "cannot move {} to {}; remove the existing folder and retry",
                staging.display(),
                dest.display()
            )
        })
    });
    if res.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    res
}

fn stage_mirror(url: &str, staging: &Path, partial: bool, reference: Option<&Path>) -> Result<()> {
    let parent = staging.parent().unwrap_or(staging);
    let mut args: Vec<OsString> = collect(["clone", "--bare", "-q"]);
    if partial {
        args.push("--filter=blob:none".into());
    }
    if let Some(r) = reference {
        args.push("--reference-if-able".into());
        args.push(r.as_os_str().to_os_string());
        args.push("--dissociate".into());
    }
    args.push(url.into());
    args.push(staging.as_os_str().to_os_string());
    run(parent, &args)?;
    mirror_config(staging)?;
    let heads = run(
        staging,
        ["for-each-ref", "--format=delete %(refname)", "refs/heads/"],
    )?;
    if !heads.is_empty() {
        run_input(staging, ["update-ref", "--stdin"], &format!("{heads}\n"))?;
    }
    fetch(staging)
}

/// The remote's default branch from `ls-remote --symref <remote> HEAD`. `Ok(None)`: the remote has no
/// symbolic HEAD (say, an empty repo). `Err`: git couldn't reach it.
pub fn default_branch(cwd: &Path, remote: &str) -> Result<Option<String>> {
    let out = run(cwd, ["ls-remote", "--symref", remote, "HEAD"])?;
    Ok(parse_symref(&out))
}

fn parse_symref(out: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let rest = l.strip_prefix("ref: refs/heads/")?;
        let (branch, what) = rest.split_once('\t')?;
        (what == "HEAD").then(|| branch.to_string())
    })
}

/// Fetch origin's branches into `refs/remotes/origin/*`, pruning there only. The refspec is on the command
/// line and `--refmap=` drops the configured one, so a mirror whose `remote.origin.fetch` was changed can
/// never prune or overwrite its local branches.
pub fn fetch(repo: &Path) -> Result<()> {
    run(
        repo,
        [
            "fetch",
            "-q",
            "--prune",
            "--no-tags",
            "--refmap=",
            "origin",
            "+refs/heads/*:refs/remotes/origin/*",
        ],
    )
    .map(|_| ())
}

/// The commit `rev` names, or `None` when it doesn't exist.
pub fn rev(dir: &Path, rev: &str) -> Result<Option<String>> {
    let spec = format!("{rev}^{{commit}}");
    let out = raw(dir, ["rev-parse", "--verify", "-q", spec.as_str()])?;
    if out.status.success() {
        return Ok(Some(
            String::from_utf8_lossy(&out.stdout).trim().to_string(),
        ));
    }
    if out.stderr.is_empty() {
        return Ok(None);
    }
    bail!(
        "git rev-parse {spec} failed in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr).trim()
    )
}

/// `git rev-list --count <range>`.
pub fn count(dir: &Path, range: &str) -> Result<u32> {
    let n = run(dir, ["rev-list", "--count", range])?;
    n.parse()
        .with_context(|| format!("git rev-list --count {range} printed '{n}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_ok_and_errors() {
        let dir = tempfile::tempdir().unwrap();
        run(dir.path(), ["init", "-q", "-b", "main"]).unwrap();
        assert_eq!(
            run(dir.path(), ["symbolic-ref", "--short", "HEAD"]).unwrap(),
            "main"
        );
        assert!(!ok(dir.path(), ["rev-parse", "--verify", "-q", "HEAD"]).unwrap());
        let e = run(dir.path(), ["rev-parse", "nope"])
            .unwrap_err()
            .to_string();
        assert!(e.starts_with("git rev-parse nope failed in "), "{e}");
        let h = run_input(dir.path(), ["hash-object", "--stdin"], "hi\n").unwrap();
        assert_eq!(h.len(), 40);
        let out = raw(dir.path(), ["rev-parse", "--is-inside-work-tree"]).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, b"true\n");
        let out = raw(dir.path(), ["rev-parse", "--verify", "nope"]).unwrap();
        assert!(!out.status.success() && !out.stderr.is_empty());
    }

    #[test]
    fn symref_parsing() {
        let out = "ref: refs/heads/trunk\tHEAD\nabc123\tHEAD";
        assert_eq!(parse_symref(out).as_deref(), Some("trunk"));
        assert_eq!(parse_symref(""), None);
        assert_eq!(parse_symref("abc\tHEAD"), None);
    }

    #[test]
    fn first_line_prefers_git_stderr() {
        let dir = tempfile::tempdir().unwrap();
        run(dir.path(), ["init", "-q"]).unwrap();
        let e = run(dir.path(), ["rev-parse", "--verify", "nope"])
            .context("outer")
            .unwrap_err();
        assert_eq!(first_line(&e), "fatal: Needed a single revision");
        assert_eq!(first_line(&anyhow::anyhow!("a\nb")), "a");
        assert_eq!(rev(dir.path(), "HEAD").unwrap(), None);
    }

    #[test]
    fn unit_tests_ignore_the_users_git_config() {
        let dir = tempfile::tempdir().unwrap();
        run(dir.path(), ["init", "-q", "-b", "main"]).unwrap();
        let scopes = run(dir.path(), ["config", "--list", "--show-scope"]).unwrap();
        assert!(scopes.lines().all(|l| l.starts_with("local")), "{scopes}");
        let ident = run(dir.path(), ["var", "GIT_AUTHOR_IDENT"]).unwrap();
        assert!(ident.starts_with("Test <test@example.com> "), "{ident}");
    }

    #[test]
    fn par_map_keeps_order() {
        let v: Vec<u32> = (0..37).collect();
        assert_eq!(
            par_map(&v, |x| x * 2),
            v.iter().map(|x| x * 2).collect::<Vec<_>>()
        );
        assert!(par_map(&Vec::<u32>::new(), |x| *x).is_empty());
    }
}
