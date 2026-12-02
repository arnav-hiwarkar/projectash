//! What the dashboard runs: the exact CLI argv for each action, and the worker thread that runs it
//! with our own binary (SPEC §11.6). The TUI never does anything the CLI can't.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

use crate::config::Name;
use crate::paths;

/// A CLI command the dashboard can run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    Open,
    New { name: String, repos: Vec<String> },
    Add { repos: Vec<String> },
    Update,
    Sync,
    Push,
    Pr,
    Fork,
    Done,
    Learn { text: String },
    Recall { query: String },
    Triage,
}

/// What a command acts on: the highlighted project (or only its space) and, when the user has
/// several, the instance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// Passed as `-i` (only set when more than one instance is registered).
    pub instance: Option<Name>,
    pub space: Option<Name>,
    pub project: Option<Name>,
    /// The project's workspace, passed as `-C`.
    pub ws: Option<PathBuf>,
}

/// Lines from the worker and the gatherer, read by the UI loop.
#[derive(Debug)]
pub enum Msg {
    Gathered(Result<Box<super::app::Snapshot>, String>),
    Line(String),
    /// The command finished; `None` = killed by a signal or never started.
    Exit(Option<i32>),
}

impl Cmd {
    /// Acts on the highlighted project.
    pub fn needs_project(&self) -> bool {
        use Cmd::*;
        matches!(self, Open | Add { .. } | Update | Push | Pr | Fork | Done)
    }

    /// The question for destructive or publishing commands (done, push, pr), asked by the TUI
    /// before it passes `-y`. pr's is the CLI's own; push and done ask nothing in the CLI today.
    pub fn confirm_text(&self, project: &str) -> Option<String> {
        match self {
            Cmd::Done => Some(format!(
                "{project}: clean up and archive? Removes the workspace and worktrees, deletes \
                 merged local branches and archives the notes; unmerged or dirty work is refused."
            )),
            Cmd::Push => Some(format!(
                "{project}: push every branch that is ahead to origin?"
            )),
            Cmd::Pr => Some(format!("{project}: Push and open or update these PRs?")),
            _ => None,
        }
    }
}

/// The exact argv (after the binary name) that runs `cmd` on `sel`. Project commands run in the
/// workspace (`-C`) or name the project and its space; `yes` appends `-y` after the TUI confirmed.
pub fn argv(cmd: &Cmd, sel: &Selection, yes: bool) -> Vec<String> {
    let s = |v: &str| v.to_string();
    let project = sel.project.as_deref().unwrap_or("NAME").to_string();
    let space = || match &sel.space {
        Some(sp) => vec![s("-s"), sp.to_string()],
        None => Vec::new(),
    };
    let in_ws = |rest: Vec<String>| -> Vec<String> {
        let mut a = match &sel.ws {
            Some(w) => vec![s("-C"), w.display().to_string()],
            None => Vec::new(),
        };
        a.extend(rest);
        a
    };
    let mut a = match cmd {
        Cmd::Open => [vec![s("open"), project], space()].concat(),
        Cmd::Done => [vec![s("done"), project], space()].concat(),
        Cmd::New { name, repos } => {
            let mut a = vec![s("new")];
            a.extend(words(
                [name.clone()].into_iter().chain(repos.iter().cloned()),
            ));
            [a, space()].concat()
        }
        Cmd::Add { repos } => in_ws([vec![s("add")], words(repos.iter().cloned())].concat()),
        Cmd::Update => in_ws(vec![s("update")]),
        Cmd::Push => in_ws(vec![s("push")]),
        Cmd::Pr => in_ws(vec![s("pr")]),
        Cmd::Fork => in_ws(vec![s("fork")]),
        Cmd::Sync => [vec![s("sync")], space()].concat(),
        Cmd::Learn { text } if sel.ws.is_some() => {
            in_ws([vec![s("learn")], words([text.clone()])].concat())
        }
        Cmd::Learn { text } => [
            vec![s("learn")],
            space(),
            vec![s("--to"), s("space")],
            words([text.clone()]),
        ]
        .concat(),
        Cmd::Recall { query } => [
            vec![s("recall")],
            space(),
            words(query.split_whitespace().map(String::from)),
        ]
        .concat(),
        Cmd::Triage => vec![s("triage")],
    };
    // `-C` pins the instance already.
    if let Some(i) = &sel.instance
        && a.first().is_none_or(|f| f != "-C")
    {
        a.extend([s("-i"), i.to_string()]);
    }
    if yes {
        a.push(s("-y"));
    }
    a
}

/// Positional words, preceded by `--` when one looks like a flag (so `learn -- -x is slow` works).
fn words(w: impl IntoIterator<Item = String>) -> Vec<String> {
    let w: Vec<String> = w.into_iter().collect();
    if w.iter().any(|x| x.starts_with('-')) {
        std::iter::once("--".to_string()).chain(w).collect()
    } else {
        w
    }
}

/// `$ pa <args>`, quoted for a POSIX shell; the `-C` path is shown with `~`.
pub fn footer(shortcut: &str, argv: &[String]) -> String {
    let mut line = format!("$ {shortcut}");
    for (i, a) in argv.iter().enumerate() {
        line.push(' ');
        let after_c = i > 0 && argv[i - 1] == "-C";
        let short = if after_c {
            paths::contract(Path::new(a))
        } else {
            a.clone()
        };
        if after_c && !needs_quote(&short) {
            line.push_str(&short);
        } else {
            line.push_str(&quote(a));
        }
    }
    line
}

fn needs_quote(a: &str) -> bool {
    a.is_empty()
        || !a
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+%~".contains(c))
        || a.starts_with('~') && !a.starts_with("~/")
}

fn quote(a: &str) -> String {
    if needs_quote(a) {
        format!("'{}'", a.replace('\'', r"'\''"))
    } else {
        a.to_string()
    }
}

/// Run `exe argv` on a worker thread: each output line becomes a [`Msg::Line`], then one
/// [`Msg::Exit`]. Stdin is closed, so the CLI never prompts.
pub fn spawn(exe: PathBuf, argv: Vec<String>, tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let code = run(&exe, &argv, &tx);
        let _ = tx.send(Msg::Exit(code));
    });
}

fn run(exe: &Path, argv: &[String], tx: &Sender<Msg>) -> Option<i32> {
    let child = Command::new(exe)
        .args(argv)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Line(format!(
                "error: cannot run {}: {e}",
                exe.display()
            )));
            return None;
        }
    };
    let err = child.stderr.take().map(|e| {
        let tx = tx.clone();
        std::thread::spawn(move || pump(e, &tx))
    });
    if let Some(o) = child.stdout.take() {
        pump(o, tx);
    }
    if let Some(t) = err {
        let _ = t.join();
    }
    match child.wait() {
        Ok(st) => st.code(),
        Err(e) => {
            let _ = tx.send(Msg::Line(format!("error: {e}")));
            None
        }
    }
}

fn pump(r: impl Read, tx: &Sender<Msg>) {
    for line in BufReader::new(r).lines().map_while(Result::ok) {
        if tx.send(Msg::Line(line)).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn sel() -> Selection {
        Selection {
            instance: None,
            space: Some(n("artcraft")),
            project: Some(n("fix-login")),
            ws: Some(PathBuf::from("/code/work/fix-login")),
        }
    }

    #[test]
    fn argv_for_every_action() {
        let space_only = Selection {
            project: None,
            ws: None,
            ..sel()
        };
        let two_instances = Selection {
            instance: Some(n("work")),
            ..sel()
        };
        let s = |v: &str| v.to_string();
        let ws = "/code/work/fix-login";
        let (full, none) = (sel(), Selection::default());
        let cases: Vec<(Cmd, &Selection, bool, Vec<&str>)> = vec![
            (
                Cmd::Open,
                &full,
                false,
                vec!["open", "fix-login", "-s", "artcraft"],
            ),
            (
                Cmd::Done,
                &full,
                true,
                vec!["done", "fix-login", "-s", "artcraft", "-y"],
            ),
            (
                Cmd::New {
                    name: s("blur-edge"),
                    repos: vec![s("web"), s("api")],
                },
                &space_only,
                false,
                vec!["new", "blur-edge", "web", "api", "-s", "artcraft"],
            ),
            (
                Cmd::Add {
                    repos: vec![s("api")],
                },
                &full,
                false,
                vec!["-C", ws, "add", "api"],
            ),
            (Cmd::Update, &full, false, vec!["-C", ws, "update"]),
            (Cmd::Push, &full, true, vec!["-C", ws, "push", "-y"]),
            (Cmd::Pr, &full, true, vec!["-C", ws, "pr", "-y"]),
            (Cmd::Fork, &full, false, vec!["-C", ws, "fork"]),
            (Cmd::Sync, &full, false, vec!["sync", "-s", "artcraft"]),
            (Cmd::Sync, &none, false, vec!["sync"]),
            (
                Cmd::Learn {
                    text: s("tests need --release"),
                },
                &full,
                false,
                vec!["-C", ws, "learn", "tests need --release"],
            ),
            (
                Cmd::Learn {
                    text: s("-x is slow"),
                },
                &space_only,
                false,
                vec![
                    "learn",
                    "-s",
                    "artcraft",
                    "--to",
                    "space",
                    "--",
                    "-x is slow",
                ],
            ),
            (
                Cmd::Recall {
                    query: s("blur  kernel"),
                },
                &space_only,
                false,
                vec!["recall", "-s", "artcraft", "blur", "kernel"],
            ),
            (Cmd::Triage, &full, false, vec!["triage"]),
            // Several instances: name the instance, unless -C already pins it.
            (
                Cmd::Open,
                &two_instances,
                false,
                vec!["open", "fix-login", "-s", "artcraft", "-i", "work"],
            ),
            (Cmd::Update, &two_instances, false, vec!["-C", ws, "update"]),
            (
                Cmd::Triage,
                &two_instances,
                false,
                vec!["triage", "-i", "work"],
            ),
        ];
        for (cmd, sel, yes, want) in cases {
            assert_eq!(argv(&cmd, sel, yes), want, "{cmd:?}");
        }
    }

    #[test]
    fn footer_quotes_and_contracts() {
        let a = argv(
            &Cmd::Learn {
                text: "it's slow".into(),
            },
            &sel(),
            false,
        );
        assert_eq!(
            footer("pa", &a),
            r"$ pa -C /code/work/fix-login learn 'it'\''s slow'"
        );
    }

    #[test]
    fn worker_output_captured() {
        let (tx, rx) = std::sync::mpsc::channel();
        spawn(
            PathBuf::from("/bin/echo"),
            vec!["hello".into(), "world".into()],
            tx,
        );
        let mut lines = Vec::new();
        let code = loop {
            match rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("worker message")
            {
                Msg::Line(l) => lines.push(l),
                Msg::Exit(c) => break c,
                Msg::Gathered(_) => unreachable!(),
            }
        };
        assert_eq!(lines, vec!["hello world".to_string()]);
        assert_eq!(code, Some(0));

        let (tx, rx) = std::sync::mpsc::channel();
        spawn(PathBuf::from("/nonexistent/projectash"), Vec::new(), tx);
        let first = rx.recv_timeout(std::time::Duration::from_secs(10));
        assert!(matches!(first, Ok(Msg::Line(l)) if l.starts_with("error: cannot run")));
        assert!(matches!(
            rx.recv_timeout(std::time::Duration::from_secs(10)),
            Ok(Msg::Exit(None))
        ));
    }
}
