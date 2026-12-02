//! Shell integration (SPEC §12). M0: `prompt`; M6: the rest.

use std::path::Path;

use anyhow::{Context, Result};
use clap::CommandFactory;

use crate::cli::{Cli, CompletionsArgs, ShellInitArgs, ShellKind};
use crate::config::{self, WorkspaceToml};
use crate::error;
use crate::locate::App;

mod guide;
mod init;
pub use guide::run as guide;
pub use init::{function, wiring};

/// `space/project` for the workspace containing `cwd`, if any. Walks up and reads one TOML; no git.
pub fn prompt_segment(cwd: &Path) -> Option<String> {
    let file = cwd
        .ancestors()
        .map(|d| d.join(".projectash/workspace.toml"))
        .find(|f| f.is_file())?;
    let wt: WorkspaceToml = config::read(&file).ok()?;
    Some(format!("{}/{}", wt.space, wt.project))
}

/// Runs before `App::new`. Prints nothing outside a workspace or on any error; always exits 0.
pub fn prompt() {
    if let Some(seg) = std::env::current_dir()
        .ok()
        .and_then(|d| prompt_segment(&d))
    {
        println!("{seg}");
    }
}

/// The function, then clap's completion script, then the lines attaching it to the function's name.
/// The name is the instance's `views.shortcut`; with no instance (or a broken one) it is `pa`.
/// A shortcut that is not a plain shell identifier is a usage error, checked before anything is printed.
pub fn shell_init(app: &App, a: &ShellInitArgs) -> Result<()> {
    let name = match app.instance() {
        Ok(i) if !init::valid_shortcut(&i.cfg.views.shortcut) => {
            return Err(error::usage(format!(
                "views.shortcut {:?} in {} is not a shell function name → use letters, digits and _, not starting with a digit (e.g. \"pa\")",
                i.cfg.views.shortcut,
                i.root.join("projectash.toml").display()
            )));
        }
        Ok(i) => i.cfg.views.shortcut.clone(),
        Err(_) => "pa".into(),
    };
    let mut text = function(a.shell, &name);
    text.push_str(&completion_script(a.shell)?);
    text.push_str(&wiring(a.shell, &name));
    emit(&text)
}

pub fn completions(_app: &App, a: &CompletionsArgs) -> Result<()> {
    emit(&completion_script(a.shell)?)
}

/// Write to stdout; a closed pipe (`| head`) is not an error.
fn emit(text: &str) -> Result<()> {
    use std::io::Write;
    match std::io::stdout().lock().write_all(text.as_bytes()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        r => r.context("cannot write to stdout"),
    }
}

fn completion_script(kind: ShellKind) -> Result<String> {
    use clap_complete::Shell;
    let shell = match kind {
        ShellKind::Zsh => Shell::Zsh,
        ShellKind::Bash => Shell::Bash,
        ShellKind::Fish => Shell::Fish,
    };
    let mut buf = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), "projectash", &mut buf);
    String::from_utf8(buf).context("clap_complete wrote a non-UTF-8 script; report this as a bug")
}
