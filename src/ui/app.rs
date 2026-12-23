//! Dashboard state and key handling. Pure: keys change state and may return an [`Action`] for the
//! loop in `mod.rs` to carry out; nothing here touches the terminal, the disk or a process.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::action::{self, Cmd, Msg, Selection};
use crate::brain::{InboxEntry, Layer};
use crate::model::{Board, ProjectSummary, SpaceSummary};

/// Everything one gather produced.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub board: Board,
    pub inbox: Vec<InboxEntry>,
    /// Global, then each space's layer and its repos' layers.
    pub layers: Vec<Layer>,
    /// `views.shortcut`, used in the footer's `$ pa …`.
    pub shortcut: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Projects,
    Inbox,
    Knowledge,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Projects, Tab::Inbox, Tab::Knowledge];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Projects => "Projects",
            Tab::Inbox => "Inbox",
            Tab::Knowledge => "Knowledge",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// What the loop must do after a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Quit,
    /// Run our own binary with this argv on a worker thread.
    Run(Vec<String>),
    /// Open this file in `$EDITOR`, then gather again.
    Edit(PathBuf),
}

/// An inline form (n, a, l, /): labelled one-line fields, Enter to go on, Esc to cancel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    pub kind: FormKind,
    pub fields: Vec<(&'static str, String)>,
    pub at: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    New,
    Add,
    Learn,
    Find,
}

impl Form {
    fn new(kind: FormKind) -> Form {
        let labels: &[&'static str] = match kind {
            FormKind::New => &["name", "repos"],
            FormKind::Add => &["repos"],
            FormKind::Learn => &["learning"],
            FormKind::Find => &["find"],
        };
        Form {
            kind,
            fields: labels.iter().map(|l| (*l, String::new())).collect(),
            at: 0,
        }
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            FormKind::New => "new project",
            FormKind::Add => "add repos",
            FormKind::Learn => "learn",
            FormKind::Find => "find (recall)",
        }
    }

    /// The command these fields make.
    pub fn cmd(&self) -> Cmd {
        let field = |i: usize| self.fields.get(i).map_or("", |f| f.1.as_str()).trim();
        let list = |s: &str| -> Vec<String> {
            s.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|w| !w.is_empty())
                .map(String::from)
                .collect()
        };
        match self.kind {
            FormKind::New => Cmd::New {
                name: field(0).to_string(),
                repos: list(field(1)),
            },
            FormKind::Add => Cmd::Add {
                repos: list(field(0)),
            },
            FormKind::Learn => Cmd::Learn {
                text: field(0).to_string(),
            },
            FormKind::Find => Cmd::Recall {
                query: field(0).to_string(),
            },
        }
    }
}

/// done / push / pr waiting for `y`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub text: String,
    /// The argv that `y` runs (ends in `-y`).
    pub argv: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct App {
    pub tab: Tab,
    /// Selected row per tab.
    pub sel: [usize; 3],
    pub data: Option<Snapshot>,
    /// Why the last gather failed.
    pub error: Option<String>,
    pub form: Option<Form>,
    pub confirm: Option<Confirm>,
    /// The argv of the command now running.
    pub running: Option<Vec<String>>,
    /// The footer line of the last command run, until the selection moves.
    pub last: Option<String>,
    /// Output of the running or last command.
    pub output: Vec<String>,
    pub exit: Option<Option<i32>>,
    pub help: bool,
    /// A one-line hint (e.g. "select a project first").
    pub note: Option<String>,
    /// More than one instance is registered: commands name theirs with `-i`.
    pub multi_instance: bool,
    pub ascii: bool,
    /// Advances while something runs, for the spinner.
    pub ticks: usize,
}

impl App {
    pub fn new(multi_instance: bool, ascii: bool) -> App {
        App {
            multi_instance,
            ascii,
            ..App::default()
        }
    }

    /// Every project, in board order, with its space.
    pub fn projects(&self) -> Vec<(&SpaceSummary, &ProjectSummary)> {
        self.data.as_ref().map_or_else(Vec::new, |d| {
            d.board
                .spaces
                .iter()
                .flat_map(|s| s.projects.iter().map(move |p| (s, p)))
                .collect()
        })
    }

    pub fn project(&self) -> Option<(&SpaceSummary, &ProjectSummary)> {
        self.projects().get(self.sel[0]).copied()
    }

    pub fn layer(&self) -> Option<&Layer> {
        self.data.as_ref()?.layers.get(self.sel[2])
    }

    fn rows(&self, t: Tab) -> usize {
        match t {
            Tab::Projects => self.projects().len(),
            Tab::Inbox => self.data.as_ref().map_or(0, |d| d.inbox.len()),
            Tab::Knowledge => self.data.as_ref().map_or(0, |d| d.layers.len()),
        }
    }

    pub fn shortcut(&self) -> &str {
        self.data.as_ref().map_or("pa", |d| d.shortcut.as_str())
    }

    /// What commands act on: the highlighted project, else the first space.
    pub fn selection(&self) -> Selection {
        let instance = self
            .data
            .as_ref()
            .filter(|_| self.multi_instance)
            .map(|d| d.board.instance.clone());
        match self.project() {
            Some((s, p)) => Selection {
                instance,
                space: Some(s.name.clone()),
                project: Some(p.name.clone()),
                ws: Some(s.root.join("work").join(&*p.name)),
            },
            None => Selection {
                instance,
                space: self
                    .data
                    .as_ref()
                    .and_then(|d| d.board.spaces.first())
                    .map(|s| s.name.clone()),
                project: None,
                ws: None,
            },
        }
    }

    fn inbox_path(&self) -> Option<PathBuf> {
        Some(self.data.as_ref()?.board.brain.root.join("inbox.md"))
    }

    /// The footer's `$ pa …`: what y, Enter or the running command does, else the tab's main command.
    pub fn footer(&self) -> String {
        let f = |argv: &[String]| action::footer(self.shortcut(), argv);
        if let Some(c) = &self.confirm {
            return f(&c.argv);
        }
        if let Some(form) = &self.form {
            return f(&action::argv(&form.cmd(), &self.selection(), false));
        }
        if let Some(r) = &self.running {
            return f(r);
        }
        if let Some(l) = &self.last {
            return l.clone();
        }
        match self.tab {
            Tab::Projects if self.project().is_some() => {
                f(&action::argv(&Cmd::Open, &self.selection(), false))
            }
            Tab::Projects => f(&action::argv(
                &Cmd::New {
                    name: "NAME".into(),
                    repos: vec!["REPO".into()],
                },
                &self.selection(),
                false,
            )),
            Tab::Inbox | Tab::Knowledge => f(&action::argv(&Cmd::Triage, &self.selection(), false)),
        }
    }

    pub fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::Gathered(Ok(s)) => {
                self.data = Some(*s);
                self.error = None;
                for t in Tab::ALL {
                    let n = self.rows(t);
                    self.sel[t.index()] = self.sel[t.index()].min(n.saturating_sub(1));
                }
            }
            Msg::Gathered(Err(e)) => {
                self.error = Some(e);
            }
            Msg::Line(l) => self.output.push(l),
            Msg::Exit(code) => {
                self.last = self
                    .running
                    .take()
                    .map(|a| action::footer(self.shortcut(), &a));
                self.exit = Some(code);
            }
        }
    }

    pub fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
    }

    pub fn on_key(&mut self, k: KeyEvent) -> Option<Action> {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            return Some(Action::Quit);
        }
        if self.help {
            self.help = false;
            return None;
        }
        if let Some(c) = self.confirm.take() {
            if matches!(k.code, KeyCode::Char('y' | 'Y')) {
                return self.run(c.argv);
            }
            self.note = Some("cancelled".into());
            return None;
        }
        if self.form.is_some() {
            return self.form_key(k);
        }
        self.note = None;
        match k.code {
            KeyCode::Char('q') => {
                if self.running.is_some() {
                    self.note = Some("a command is still running; Ctrl-C quits anyway".into());
                    return None;
                }
                return Some(Action::Quit);
            }
            KeyCode::Tab | KeyCode::Right => self.switch(1),
            KeyCode::BackTab | KeyCode::Left => self.switch(Tab::ALL.len() - 1),
            KeyCode::Char(c @ '1'..='3') => {
                self.tab = Tab::ALL[c as usize - '1' as usize];
                self.last = None;
            }
            KeyCode::Char('j') | KeyCode::Down => self.step(1),
            KeyCode::Char('k') | KeyCode::Up => self.step(-1),
            KeyCode::Char('?') => self.help = true,
            KeyCode::Enter | KeyCode::Char('o') => return self.start(Cmd::Open),
            KeyCode::Char('n') => self.open_form(FormKind::New),
            KeyCode::Char('a') => {
                if self.need_project() {
                    self.open_form(FormKind::Add);
                }
            }
            KeyCode::Char('u') => return self.start(Cmd::Update),
            KeyCode::Char('s') => return self.start(Cmd::Sync),
            KeyCode::Char('p') => return self.start(Cmd::Push),
            KeyCode::Char('r') => return self.start(Cmd::Pr),
            KeyCode::Char('f') => return self.start(Cmd::Fork),
            KeyCode::Char('d') => return self.start(Cmd::Done),
            KeyCode::Char('l') => self.open_form(FormKind::Learn),
            KeyCode::Char('/') => self.open_form(FormKind::Find),
            KeyCode::Char('t') => return self.start(Cmd::Triage),
            KeyCode::Char('e') => match self.inbox_path() {
                Some(p) => {
                    self.last = Some(format!("$ $EDITOR {}", crate::paths::contract(&p)));
                    return Some(Action::Edit(p));
                }
                None => self.note = Some("still loading".into()),
            },
            _ => {}
        }
        None
    }

    fn switch(&mut self, by: usize) {
        let i = (self.tab.index() + by) % Tab::ALL.len();
        self.tab = Tab::ALL[i];
        self.last = None;
    }

    fn step(&mut self, d: isize) {
        let t = self.tab;
        let n = self.rows(t);
        let s = &mut self.sel[t.index()];
        *s = s.saturating_add_signed(d).min(n.saturating_sub(1));
        self.last = None;
    }

    fn need_project(&mut self) -> bool {
        if self.project().is_some() {
            return true;
        }
        self.note = Some(if self.data.is_none() {
            "still loading".into()
        } else {
            "select a project first (none yet: n makes one)".into()
        });
        false
    }

    fn open_form(&mut self, kind: FormKind) {
        self.form = Some(Form::new(kind));
    }

    fn form_key(&mut self, k: KeyEvent) -> Option<Action> {
        let form = self.form.as_mut()?;
        match k.code {
            KeyCode::Esc => self.form = None,
            KeyCode::Tab => form.at = (form.at + 1) % form.fields.len(),
            KeyCode::BackTab => form.at = (form.at + form.fields.len() - 1) % form.fields.len(),
            KeyCode::Backspace => {
                form.fields[form.at].1.pop();
            }
            KeyCode::Char(c) => form.fields[form.at].1.push(c),
            KeyCode::Enter if form.at + 1 < form.fields.len() => form.at += 1,
            KeyCode::Enter => {
                if form.fields[0].1.trim().is_empty() {
                    self.note = Some(format!("{} is required", form.fields[0].0));
                    return None;
                }
                let cmd = form.cmd();
                self.form = None;
                return self.start(cmd);
            }
            _ => {}
        }
        None
    }

    /// Run `cmd` on the selection, asking first for done, push and pr.
    fn start(&mut self, cmd: Cmd) -> Option<Action> {
        if self.running.is_some() {
            self.note = Some("wait for the running command to finish".into());
            return None;
        }
        if cmd.needs_project() && !self.need_project() {
            return None;
        }
        let sel = self.selection();
        let project = sel.project.as_deref().unwrap_or_default().to_string();
        if let Some(text) = cmd.confirm_text(&project) {
            self.confirm = Some(Confirm {
                text,
                argv: action::argv(&cmd, &sel, true),
            });
            return None;
        }
        self.run(action::argv(&cmd, &sel, false))
    }

    fn run(&mut self, argv: Vec<String>) -> Option<Action> {
        self.output.clear();
        self.exit = None;
        self.last = None;
        self.running = Some(argv.clone());
        Some(Action::Run(argv))
    }
}

#[cfg(test)]
pub mod tests {
    use std::path::PathBuf;

    use chrono::{DateTime, NaiveDate, Utc};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::brain::{Doc, LayerId, Workflow};
    use crate::config::Name;
    use crate::model::{BrainHealth, Checks, Pr, PrState, RepoState};

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    pub fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-03-08T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn repo(name: &str, ahead: u32, behind: u32, dirty: u32, pr: Option<Pr>) -> RepoState {
        RepoState {
            repo: n(name),
            path: PathBuf::from(format!("/code/work/x/{name}")),
            present: true,
            branch: Some("ash/x".into()),
            tip: "abc1234".into(),
            base: "main".into(),
            ahead,
            behind,
            unpushed: None,
            local_only: ahead,
            in_review_ref: false,
            dirty,
            blockers: Vec::new(),
            diverged: false,
            rewritten: false,
            merged: false,
            op: None,
            pr,
        }
    }

    fn project(name: &str, days: i64, repos: Vec<RepoState>) -> ProjectSummary {
        ProjectSummary {
            space: n("artcraft"),
            name: n(name),
            blueprint: "feature".into(),
            created: NaiveDate::from_ymd_opt(2026, 2, 27).unwrap(),
            touched: now() - chrono::Duration::days(days),
            notes_updated: None,
            repos,
            issues: Vec::new(),
            inbox: 0,
            update_paused: None,
            stale: false,
            merged: false,
            assignment: None,
        }
    }

    /// A fixed two-space board, an inbox and some layers.
    pub fn snapshot() -> Snapshot {
        let pr = |number, state| Pr {
            number,
            url: format!("https://github.com/o/r/pull/{number}"),
            state,
            checks: Checks::Passing,
            head_oid: "abc1234".into(),
        };
        let mut blur = project("blur-edge", 2, vec![repo("effectcraft", 0, 0, 0, None)]);
        blur.merged = true;
        blur.repos[0].merged = true;
        let mut hw = project(
            "hardware-encoding",
            0,
            vec![
                repo("craft-libs", 3, 0, 0, Some(pr(88, PrState::Open))),
                repo("effectcraft", 5, 12, 2, Some(pr(412, PrState::Draft))),
            ],
        );
        hw.inbox = 2;
        hw.update_paused = Some(n("effectcraft"));
        let effectcraft_src = crate::model::assignment::AssignedPath {
            repo: n("effectcraft"),
            path: "src".into(),
        };
        hw.assignment = Some(crate::model::Assignment {
            owner: Some("ash".into()),
            paths: vec![effectcraft_src.clone()],
            acceptance: vec!["VT smoke test".into()],
            ..crate::model::Assignment::default()
        });
        blur.assignment = Some(crate::model::Assignment {
            paths: vec![effectcraft_src],
            ..crate::model::Assignment::default()
        });
        let claim = |p: &str| crate::model::Claim {
            project: n(p),
            path: "src".into(),
        };
        let overlap = crate::model::Overlap {
            repo: n("effectcraft"),
            a: claim("blur-edge"),
            b: claim("hardware-encoding"),
        };
        let board = Board {
            instance: n("main"),
            spaces: vec![
                SpaceSummary {
                    name: n("artcraft"),
                    root: PathBuf::from("/code/artcraft"),
                    synced: Some(now() - chrono::Duration::minutes(12)),
                    repos: 3,
                    projects: vec![blur, hw],
                    overlaps: vec![overlap],
                },
                SpaceSummary {
                    name: n("personal"),
                    root: PathBuf::from("/code/personal"),
                    synced: None,
                    repos: 1,
                    projects: vec![project("site", 20, vec![repo("blog", 0, 0, 0, None)])],
                    overlaps: vec![],
                },
            ],
            brain: BrainHealth {
                root: PathBuf::from("/brain"),
                inbox: 2,
                inbox_oldest: NaiveDate::from_ymd_opt(2026, 3, 1),
                import_batches: 0,
                over_budget: vec![PathBuf::from("/brain/global/learnings.md")],
                unpushed: 1,
            },
        };
        let entry = |to: &str, from: Option<&str>, text: &str| InboxEntry {
            date: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
            to: to.into(),
            by: None,
            from: from.map(n),
            text: text.into(),
        };
        let doc = |p: &str, t: &str| {
            Some(Doc {
                path: PathBuf::from(p),
                text: t.into(),
            })
        };
        Snapshot {
            board,
            inbox: vec![
                entry(
                    "repo:effectcraft",
                    Some("hardware-encoding"),
                    "blur kernel assumes premultiplied alpha",
                ),
                entry("global", None, "prefer rg over grep in scripts"),
            ],
            layers: vec![
                Layer {
                    id: LayerId::Global,
                    rules: doc("/brain/global/rules.md", "# Rules\n- Small PRs.\n"),
                    learnings: None,
                    workflows: vec![Workflow {
                        name: "wrap-up".into(),
                        description: "Update notes at session end".into(),
                        dir: PathBuf::from("/brain/global/workflows/wrap-up"),
                    }],
                    knowledge: Vec::new(),
                },
                Layer {
                    id: LayerId::Space(n("artcraft")),
                    rules: None,
                    learnings: doc(
                        "/brain/spaces/artcraft/learnings.md",
                        "- Build with -j3 on the laptop.\n",
                    ),
                    workflows: Vec::new(),
                    knowledge: Vec::new(),
                },
                Layer {
                    id: LayerId::Repo(n("effectcraft")),
                    rules: doc(
                        "/brain/spaces/artcraft/repos/effectcraft/rules.md",
                        "- Run the GPU tests before pushing.\n",
                    ),
                    learnings: None,
                    workflows: Vec::new(),
                    knowledge: Vec::new(),
                },
            ],
            shortcut: "pa".into(),
        }
    }

    pub fn loaded() -> App {
        let mut a = App::new(false, false);
        a.on_msg(Msg::Gathered(Ok(Box::new(snapshot()))));
        a
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    fn code(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    fn typed(a: &mut App, s: &str) {
        for c in s.chars() {
            assert_eq!(a.on_key(key(c)), None);
        }
    }

    #[test]
    fn keys_move_and_switch_tabs() {
        let mut a = loaded();
        assert_eq!(a.tab, Tab::Projects);
        assert_eq!(a.project().unwrap().1.name.as_ref() as &str, "blur-edge");
        a.on_key(key('j'));
        a.on_key(code(KeyCode::Down));
        assert_eq!(&*a.project().unwrap().1.name, "site");
        // Clamped at the end, and at the top.
        a.on_key(key('j'));
        assert_eq!(a.sel[0], 2);
        for _ in 0..5 {
            a.on_key(key('k'));
        }
        assert_eq!(a.sel[0], 0);
        a.on_key(code(KeyCode::Up));
        assert_eq!(a.sel[0], 0);

        a.on_key(code(KeyCode::Tab));
        assert_eq!(a.tab, Tab::Inbox);
        a.on_key(key('j'));
        assert_eq!(a.sel, [0, 1, 0]);
        a.on_key(code(KeyCode::Tab));
        assert_eq!(a.tab, Tab::Knowledge);
        a.on_key(code(KeyCode::Tab));
        assert_eq!(a.tab, Tab::Projects);
        a.on_key(code(KeyCode::BackTab));
        assert_eq!(a.tab, Tab::Knowledge);
        a.on_key(key('2'));
        assert_eq!(a.tab, Tab::Inbox);

        a.on_key(key('?'));
        assert!(a.help);
        assert_eq!(a.on_key(key('q')), None, "any key closes help");
        assert!(!a.help);
        assert_eq!(a.on_key(key('q')), Some(Action::Quit));
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(loaded().on_key(ctrl_c), Some(Action::Quit));
    }

    #[test]
    fn destructive_actions_need_confirm() {
        for c in ['d', 'p', 'r'] {
            let mut a = loaded();
            assert_eq!(a.on_key(key(c)), None, "{c} runs nothing yet");
            let confirm = a.confirm.clone().expect("confirmation shown");
            assert!(confirm.text.contains("blur-edge"), "{}", confirm.text);
            assert!(a.running.is_none());
            // Anything but y cancels.
            assert_eq!(a.on_key(key('n')), None);
            assert!(a.confirm.is_none() && a.running.is_none());
        }
        for c in ['u', 's', 'f', 't', 'o'] {
            let mut a = loaded();
            assert!(
                matches!(a.on_key(key(c)), Some(Action::Run(_))),
                "{c} runs at once"
            );
            assert!(a.confirm.is_none());
        }
    }

    #[test]
    fn confirm_adds_yes() {
        let mut a = loaded();
        a.on_key(key('d'));
        assert_eq!(a.footer(), "$ pa done blur-edge -s artcraft -y");
        let got = a.on_key(key('y'));
        let want: Vec<String> = ["done", "blur-edge", "-s", "artcraft", "-y"]
            .map(String::from)
            .to_vec();
        assert_eq!(got, Some(Action::Run(want.clone())));
        assert_eq!(a.running, Some(want));

        let mut a = loaded();
        a.on_key(key('p'));
        let Some(Action::Run(argv)) = a.on_key(key('y')) else {
            panic!("push runs after y");
        };
        assert_eq!(argv.last().map(String::as_str), Some("-y"));
        assert!(argv.contains(&"push".to_string()));
    }

    #[test]
    fn footer_shows_cli_command() {
        let mut a = loaded();
        a.on_key(key('j'));
        assert_eq!(a.footer(), "$ pa open hardware-encoding -s artcraft");
        let Some(Action::Run(argv)) = a.on_key(key('u')) else {
            panic!("u runs update");
        };
        let shown = "$ pa -C /code/artcraft/work/hardware-encoding update";
        assert_eq!(a.footer(), shown);
        assert_eq!(super::action::footer("pa", &argv), shown);
        // The footer keeps the last command until the selection moves.
        a.on_msg(Msg::Line("updated".into()));
        a.on_msg(Msg::Exit(Some(0)));
        assert_eq!(a.footer(), shown);
        a.on_key(key('k'));
        assert_eq!(a.footer(), "$ pa open blur-edge -s artcraft");
        // The inline form previews its command as you type.
        a.on_key(key('n'));
        typed(&mut a, "demo");
        a.on_key(code(KeyCode::Enter));
        typed(&mut a, "web api");
        assert_eq!(a.footer(), "$ pa new demo web api -s artcraft");
        let Some(Action::Run(argv)) = a.on_key(code(KeyCode::Enter)) else {
            panic!("Enter on the last field runs new");
        };
        assert_eq!(argv, ["new", "demo", "web", "api", "-s", "artcraft"]);
        // Inbox and Knowledge default to triage.
        let mut a = loaded();
        a.on_key(key('3'));
        assert_eq!(a.footer(), "$ pa triage");
    }

    #[test]
    fn one_command_at_a_time_and_project_needed() {
        let mut a = loaded();
        assert!(a.on_key(key('u')).is_some());
        assert_eq!(a.on_key(key('s')), None);
        assert!(a.note.as_deref().unwrap_or("").contains("wait"));
        assert_eq!(a.on_key(key('q')), None, "q waits for the running command");

        let mut empty = App::new(false, false);
        let mut s = snapshot();
        for sp in &mut s.board.spaces {
            sp.projects.clear();
        }
        empty.on_msg(Msg::Gathered(Ok(Box::new(s))));
        assert_eq!(empty.on_key(key('u')), None);
        assert!(
            empty
                .note
                .as_deref()
                .unwrap_or("")
                .contains("select a project")
        );
        assert_eq!(
            empty.on_key(key('s')),
            Some(Action::Run(vec![
                "sync".into(),
                "-s".into(),
                "artcraft".into()
            ]))
        );
    }

    #[test]
    fn edit_opens_the_inbox() {
        let mut a = App::new(false, false);
        assert_eq!(
            a.on_key(key('e')),
            None,
            "nothing to edit before the gather"
        );
        let mut a = loaded();
        assert_eq!(
            a.on_key(key('e')),
            Some(Action::Edit(PathBuf::from("/brain/inbox.md")))
        );
    }
}
