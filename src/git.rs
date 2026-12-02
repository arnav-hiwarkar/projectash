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
/// caller's repo; credentials and user config stay.
const REPO_ENV: [&str; 8] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
];

fn exec(cwd: &Path, args: &[OsString], input: Option<&str>) -> Result<Output> {
    let mut cmd = Command::new("git");
    for v in REPO_ENV {
        cmd.env_remove(v);
    }
    cmd.args(args)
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

fn finish(cwd: &Path, args: &[OsString], out: Output) -> Result<String> {
    if !out.status.success() {
        bail!(
            "git {} failed in {}: {}",
            show(args),
            cwd.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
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
    fn par_map_keeps_order() {
        let v: Vec<u32> = (0..37).collect();
        assert_eq!(
            par_map(&v, |x| x * 2),
            v.iter().map(|x| x * 2).collect::<Vec<_>>()
        );
        assert!(par_map(&Vec::<u32>::new(), |x| *x).is_empty());
    }
}
