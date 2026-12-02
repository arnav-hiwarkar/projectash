//! Interactive dashboard (SPEC §11.6), feature `tui`. Reads through the same gather functions as the
//! CLI on a background thread and runs every action as our own binary with the CLI argv it shows.

mod action;
mod app;
mod view;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::Utc;
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;

use crate::brain::{self, LayerId};
use crate::cli::Globals;
use crate::config::Name;
use crate::locate::App;
use crate::model;
use action::Msg;
use app::{Action, Snapshot};

pub fn ui(app: &App) -> Result<()> {
    if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        bail!("ui needs a terminal; for plain output: projectash board");
    }
    app.instance()?;
    let exe = std::env::current_exe()
        .context("cannot find the projectash binary to run actions with; reinstall it")?;
    // try_init also installs a panic hook that restores the terminal.
    let mut term = ratatui::try_init().context("cannot set up the terminal")?;
    let r = run(&mut term, app, &exe);
    ratatui::restore();
    r
}

fn run(term: &mut DefaultTerminal, ctx: &App, exe: &Path) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut st = app::App::new(ctx.user.instances.len() > 1, ctx.out.ascii);
    // First paint: placeholders, before any gathering.
    term.draw(|f| view::draw(f, &st, Utc::now()))?;
    gather(ctx.g.clone(), tx.clone());
    loop {
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
        {
            match st.on_key(k) {
                Some(Action::Quit) => return Ok(()),
                Some(Action::Run(argv)) => action::spawn(exe.to_path_buf(), argv, tx.clone()),
                Some(Action::Edit(path)) => {
                    if let Err(e) = edit(term, &path) {
                        st.note = Some(format!("{e:#}"));
                    }
                    gather(ctx.g.clone(), tx.clone());
                }
                None => {}
            }
        }
        let mut redraw_all = false;
        for m in rx.try_iter() {
            match &m {
                Msg::Exit(_) => gather(ctx.g.clone(), tx.clone()),
                // Gathering may have warned on stderr; repaint every cell over it.
                Msg::Gathered(_) => redraw_all = true,
                Msg::Line(_) => {}
            }
            st.on_msg(m);
        }
        if redraw_all {
            repaint(term)?;
        }
        st.tick();
        term.draw(|f| view::draw(f, &st, Utc::now()))?;
    }
}

/// Gather on a background thread: the board of every space (or `-s`), the inbox and the layers.
fn gather(g: Globals, tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let r = snapshot(g).map(Box::new).map_err(|e| format!("{e:#}"));
        let _ = tx.send(Msg::Gathered(r));
    });
}

fn snapshot(g: Globals) -> Result<Snapshot> {
    let app = App::new(g)?;
    let inst = app.instance()?;
    let names: Vec<Name> = match &app.g.space {
        Some(s) => vec![s.clone()],
        None => inst.space_names()?,
    };
    let spaces = names
        .iter()
        .map(|n| inst.space(n))
        .collect::<Result<Vec<_>>>()?;
    let board = model::board(&app, inst, &spaces)?;
    let inbox = brain::inbox(inst)?;
    let mut layers = Vec::new();
    for (i, s) in spaces.iter().enumerate() {
        let repos: Vec<Name> = s.cfg.repos.keys().cloned().collect();
        let mut ls = brain::layers(inst, s, &repos, None)?;
        if i > 0 {
            ls.retain(|l| l.id != LayerId::Global);
        }
        layers.extend(ls);
    }
    Ok(Snapshot {
        board,
        inbox,
        layers,
        shortcut: inst.cfg.views.shortcut.clone(),
    })
}

/// Paint every cell on the next draw (over stderr warnings, or after the editor). Not
/// `Terminal::clear`: that asks the terminal for the cursor position and can stall.
fn repaint(term: &mut DefaultTerminal) -> Result<()> {
    crossterm::execute!(
        std::io::stdout(),
        crossterm::terminal::Clear(crossterm::terminal::ClearType::All)
    )
    .context("cannot clear the terminal")?;
    // After a draw the current buffer is blank; this blanks the previous frame too.
    term.swap_buffers();
    Ok(())
}

/// Hand the terminal to `$VISUAL`/`$EDITOR` (default `vi`) for `path`, then take it back.
fn edit(term: &mut DefaultTerminal, path: &PathBuf) -> Result<()> {
    let editor = ["VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|e| !e.trim().is_empty())
        .unwrap_or_else(|| "vi".into());
    let mut words = editor.split_whitespace();
    let prog = words.next().unwrap_or("vi");
    ratatui::try_restore().context("cannot restore the terminal")?;
    let status = Command::new(prog).args(words).arg(path).status();
    crossterm::terminal::enable_raw_mode().context("cannot set up the terminal")?;
    crossterm::execute!(std::io::stdout(), crossterm::terminal::EnterAlternateScreen)
        .context("cannot set up the terminal")?;
    repaint(term)?;
    let status = status.with_context(|| format!("cannot run {prog}; set $EDITOR"))?;
    if !status.success() {
        bail!("{prog} exited with {status}");
    }
    Ok(())
}
