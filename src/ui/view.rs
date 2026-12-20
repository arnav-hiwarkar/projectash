//! Rendering: one pure function from [`App`] (and the clock) to a frame (SPEC §11.6 layout).

use chrono::{DateTime, Utc};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Tabs, Wrap};

use super::app::{App, Tab};
use crate::brain::Layer;
use crate::model::{Checks, PrState, ProjectSummary, RepoState, SpaceSummary};
use crate::out::{self, Sym, Tone};
use crate::paths;
use crate::views::fmt::age;

const KEYS: [&str; 3] = [
    "o open  n new  a add  u update  s sync  p push  r pr  f fork  d done  l learn  ? help  q quit",
    "e edit in $EDITOR  t triage  l learn  tab switch  ? help  q quit",
    "/ find  l learn  t triage  tab switch  ? help  q quit",
];

const HELP: &[&str] = &[
    "j/k ↑/↓   move            tab 1 2 3   switch tabs",
    "Enter/o   open            n           new project",
    "a         add repos       u           update",
    "s         sync            p           push (asks)",
    "r         pr (asks)       f           fork",
    "d         done (asks)     l           learn",
    "/         find (recall)   e           edit inbox",
    "t         triage prompt   q           quit",
    "",
    "Every action runs the CLI command shown after $.",
];

fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

fn bold() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}

pub fn draw(f: &mut Frame, app: &App, now: DateTime<Utc>) {
    let out_h = if app.running.is_some() || !app.output.is_empty() {
        u16::try_from(app.output.len().clamp(1, 6)).unwrap_or(6) + 2
    } else {
        0
    };
    let [top, body, output, keys, cmd] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(out_h),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

    title(f, top, app);
    match (&app.data, &app.error) {
        (_, Some(e)) => {
            let p = Paragraph::new(vec![
                Line::styled(format!("error: {e}"), Style::new().fg(Color::Red)),
                Line::raw(""),
                Line::styled("the same command line view: projectash board", dim()),
            ])
            .wrap(Wrap { trim: false })
            .block(Block::bordered());
            f.render_widget(p, body);
        }
        _ => match app.tab {
            Tab::Projects => projects(f, body, app, now),
            Tab::Inbox => inbox(f, body, app),
            Tab::Knowledge => knowledge(f, body, app),
        },
    }
    if out_h > 0 {
        output_box(f, output, app);
    }
    f.render_widget(Paragraph::new(KEYS[app.tab as usize]).style(dim()), keys);
    let mut spans = vec![Span::styled(app.footer(), bold())];
    if let Some(n) = &app.note {
        spans.push(Span::styled(
            format!("   {n}"),
            Style::new().fg(Color::Yellow),
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), cmd);

    if let Some(form) = &app.form {
        let mut lines: Vec<Line> = form
            .fields
            .iter()
            .enumerate()
            .map(|(i, (label, value))| {
                let mark = if i == form.at { "› " } else { "  " };
                let cursor = if i == form.at { "_" } else { "" };
                Line::from(vec![
                    Span::raw(mark),
                    Span::styled(format!("{label}: "), dim()),
                    Span::raw(format!("{value}{cursor}")),
                ])
            })
            .collect();
        lines.push(Line::raw(""));
        lines.push(Line::styled(
            "Enter next/run · Tab field · Esc cancel",
            dim(),
        ));
        popup(f, form.title(), lines);
    } else if let Some(c) = &app.confirm {
        let lines = vec![
            Line::raw(c.text.clone()),
            Line::raw(""),
            Line::styled(app.footer(), bold()),
            Line::raw(""),
            Line::styled("y run · any other key cancels", dim()),
        ];
        popup(f, "confirm", lines);
    } else if app.help {
        popup(f, "keys", HELP.iter().map(|l| Line::raw(*l)).collect());
    }
}

fn title(f: &mut Frame, area: Rect, app: &App) {
    let inst = app
        .data
        .as_ref()
        .map_or_else(|| "…".to_string(), |d| d.board.instance.to_string());
    let head = format!(" projectash · {inst} ");
    let w = u16::try_from(head.chars().count()).unwrap_or(u16::MAX);
    let [l, r] = Layout::horizontal([Constraint::Length(w), Constraint::Min(0)]).areas(area);
    f.render_widget(Paragraph::new(head).style(bold()), l);
    let tabs = Tabs::new(Tab::ALL.iter().map(|t| t.title()))
        .select(app.tab as usize)
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    f.render_widget(tabs, r);
}

/// "loading…" before the first gather, else `empty`.
fn placeholder<'a>(app: &App, empty: &'a str) -> Paragraph<'a> {
    let text = if app.data.is_none() {
        "loading…"
    } else {
        empty
    };
    Paragraph::new(Line::styled(text, dim()))
}

/// The selected row's marker; every list reserves its width.
fn marker(app: &App) -> &'static str {
    if app.ascii { "> " } else { "▸ " }
}

fn sym(app: &App, s: Sym) -> &'static str {
    s.get(app.ascii)
}

fn projects(f: &mut Frame, area: Rect, app: &App, now: DateTime<Utc>) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Min(0)]).areas(area);
    let [list_area, brain_area] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(3)]).areas(left);

    let block = Block::bordered().title(" Spaces / Projects ");
    let mut items = Vec::new();
    let mut selected = None;
    let mut i = 0;
    if let Some(d) = &app.data {
        for s in &d.board.spaces {
            let synced = s.synced.map_or_else(
                || "never synced".into(),
                |t| format!("synced {}", age(t, now)),
            );
            items.push(ListItem::new(Line::from(vec![
                Span::styled(format!("{} ", if app.ascii { "-" } else { "▾" }), dim()),
                Span::styled(s.name.to_string(), bold()),
                Span::styled(format!("  ({synced})"), dim()),
            ])));
            for p in &s.projects {
                if i == app.sel[0] {
                    selected = Some(items.len());
                }
                items.push(ListItem::new(project_line(app, p)));
                i += 1;
            }
        }
    }
    if items.is_empty() {
        f.render_widget(
            placeholder(app, "no projects yet: n makes one").block(block),
            list_area,
        );
    } else {
        let list = List::new(items)
            .block(block)
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
            .highlight_symbol(marker(app));
        let mut state = ListState::default().with_selected(selected);
        f.render_stateful_widget(list, list_area, &mut state);
    }

    let brain = Block::bordered().title(" brain ");
    match &app.data {
        Some(d) => {
            let h = &d.board.brain;
            let mut parts = vec![format!("inbox {}", h.inbox)];
            if !h.over_budget.is_empty() {
                parts.push(format!("over budget {}", h.over_budget.len()));
            }
            if h.unpushed > 0 {
                parts.push(format!("unpushed {}", h.unpushed));
            }
            let sep = format!(" {} ", sym(app, Sym::Dot));
            f.render_widget(Paragraph::new(parts.join(&sep)).block(brain), brain_area);
        }
        None => f.render_widget(placeholder(app, "").block(brain), brain_area),
    }

    match app.project() {
        Some((s, p)) => detail(f, right, app, s, p, now),
        None => f.render_widget(placeholder(app, "").block(Block::bordered()), right),
    }
}

/// `  name  ✓` (merged), `●` (dirty), `stale`, `paused`.
fn project_line<'a>(app: &App, p: &'a ProjectSummary) -> Line<'a> {
    let mut spans = vec![Span::raw("  "), Span::raw(p.name.to_string())];
    let dirty: u32 = p.repos.iter().map(|r| r.dirty).sum();
    if p.merged {
        spans.push(Span::styled(
            format!("  {} merged", sym(app, Sym::Ok)),
            Style::new().fg(Color::Green),
        ));
    } else if p.update_paused.is_some() {
        spans.push(Span::styled("  paused", Style::new().fg(Color::Yellow)));
    } else if dirty > 0 {
        spans.push(Span::styled(
            format!("  {}", sym(app, Sym::Dirty)),
            Style::new().fg(Color::Yellow),
        ));
    } else if p.stale {
        spans.push(Span::styled("  stale", dim()));
    }
    Line::from(spans)
}

fn detail(
    f: &mut Frame,
    area: Rect,
    app: &App,
    s: &SpaceSummary,
    p: &ProjectSummary,
    now: DateTime<Utc>,
) {
    let dot = sym(app, Sym::Dot);
    let title = format!(
        " {} {dot} {} {dot} {} ",
        p.name,
        p.blueprint,
        age(p.touched, now)
    );
    let rows: Vec<Vec<String>> = p.repos.iter().map(|r| repo_row(app, r)).collect();
    let mut lines: Vec<Line> = out::table(&rows).into_iter().map(Line::raw).collect();
    let mut notes = Vec::new();
    if let Some(r) = &p.update_paused {
        notes.push(format!(
            "update paused in {r}: fix it, then {} update --continue",
            app.shortcut()
        ));
    }
    if p.merged {
        notes.push(format!("merged {} d done", sym(app, Sym::Next)));
    } else if p.stale {
        notes.push("stale".into());
    }
    if p.inbox > 0 {
        notes.push(format!("{} inbox entries from this project", p.inbox));
    }
    if !p.issues.is_empty() {
        notes.push(format!("issues: {}", p.issues.join(", ")));
    }
    if !notes.is_empty() {
        lines.push(Line::raw(""));
        lines.extend(notes.into_iter().map(|n| Line::styled(n, dim())));
    }
    // Assignment and the overlaps it is part of (SPEC §11.4); advisory, like on the board.
    let mut assigned: Vec<(Tone, String)> = p
        .assignment
        .as_ref()
        .map(crate::views::board::assignment_lines)
        .unwrap_or_default();
    assigned.extend(
        s.overlaps
            .iter()
            .filter(|x| x.a.project == p.name || x.b.project == p.name)
            .map(|x| (Tone::Warn, crate::views::board::overlap_line(x))),
    );
    if !assigned.is_empty() {
        lines.push(Line::styled("── assignment", dim()));
        lines.extend(assigned.into_iter().map(|(tone, l)| {
            let style = match tone {
                Tone::Warn => Style::new().fg(Color::Yellow),
                _ => dim(),
            };
            Line::styled(l, style)
        }));
    }
    let p = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(Block::bordered().title(title));
    f.render_widget(p, area);
}

/// `effectcraft  ↑5 ↓12  ● 2  #412 draft ✓`
fn repo_row(app: &App, r: &RepoState) -> Vec<String> {
    if !r.present {
        return vec![r.repo.to_string(), "missing".into()];
    }
    let ab = format!(
        "{}{} {}{}",
        sym(app, Sym::Ahead),
        r.ahead,
        sym(app, Sym::Behind),
        r.behind
    );
    let work = match (r.op, r.dirty) {
        (Some(op), _) => format!("{} in progress", op.name()),
        (None, 0) => "clean".into(),
        (None, n) => format!("{} {n}", sym(app, Sym::Dirty)),
    };
    let pr = r.pr.as_ref().map_or_else(
        || sym(app, Sym::Dash).to_string(),
        |pr| {
            let state = match pr.state {
                PrState::Open => "open",
                PrState::Draft => "draft",
                PrState::Merged => "merged",
                PrState::Closed => "closed",
            };
            let checks = match pr.checks {
                Checks::Passing => sym(app, Sym::Ok),
                Checks::Failing => sym(app, Sym::Fail),
                Checks::Pending => "…",
                Checks::None => "",
            };
            format!("#{} {state} {checks}", pr.number)
                .trim_end()
                .to_string()
        },
    );
    let mut row = vec![r.repo.to_string(), ab, work, pr];
    if r.merged {
        row.push(format!("{} merged", sym(app, Sym::Ok)));
    } else if r.diverged {
        row.push(format!("{} diverged", sym(app, Sym::Diverged)));
    }
    row
}

fn inbox(f: &mut Frame, area: Rect, app: &App) {
    let entries = app.data.as_ref().map(|d| &d.inbox);
    let n = entries.map_or(0, Vec::len);
    let block = Block::bordered().title(format!(" Inbox ({n}) "));
    let Some(entries) = entries.filter(|e| !e.is_empty()) else {
        f.render_widget(placeholder(app, "inbox is empty").block(block), area);
        return;
    };
    let rows: Vec<Vec<String>> = entries
        .iter()
        .map(|e| {
            vec![
                e.date.format("%Y-%m-%d").to_string(),
                e.to.clone(),
                e.from
                    .as_ref()
                    .map_or_else(String::new, |p| format!("from {p}")),
                e.text.clone(),
            ]
        })
        .collect();
    let items: Vec<ListItem> = out::table(&rows).into_iter().map(ListItem::new).collect();
    let list = List::new(items)
        .block(block)
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol(marker(app));
    let mut state = ListState::default().with_selected(Some(app.sel[1]));
    f.render_stateful_widget(list, area, &mut state);
}

fn knowledge(f: &mut Frame, area: Rect, app: &App) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Min(0)]).areas(area);
    let block = Block::bordered().title(" Layers ");
    let layers = app.data.as_ref().map_or(&[][..], |d| &d.layers[..]);
    if layers.is_empty() {
        f.render_widget(placeholder(app, "no layers").block(block), left);
        f.render_widget(placeholder(app, "").block(Block::bordered()), right);
        return;
    }
    let rows: Vec<Vec<String>> = layers.iter().map(|l| layer_row(app, l)).collect();
    let items: Vec<ListItem> = out::table(&rows).into_iter().map(ListItem::new).collect();
    let list = List::new(items)
        .block(block)
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol(marker(app));
    let mut state = ListState::default().with_selected(Some(app.sel[2]));
    f.render_stateful_widget(list, left, &mut state);

    let Some(l) = app.layer() else {
        return;
    };
    let mut lines = Vec::new();
    for doc in [&l.rules, &l.learnings].into_iter().flatten() {
        lines.push(Line::styled(paths::contract(&doc.path), bold()));
        lines.extend(doc.text.lines().map(|t| Line::raw(t.to_string())));
        lines.push(Line::raw(""));
    }
    if !l.workflows.is_empty() {
        lines.push(Line::styled("workflows", bold()));
        for w in &l.workflows {
            lines.push(Line::raw(format!("{}  {}", w.name, w.description)));
        }
    }
    if lines.is_empty() {
        lines.push(Line::styled("nothing here yet: l learn adds to it", dim()));
    }
    let p = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(Block::bordered().title(format!(" {} ", l.id.heading())));
    f.render_widget(p, right);
}

/// `repo:web  rules · learnings · 2 workflows`
fn layer_row(app: &App, l: &Layer) -> Vec<String> {
    let mut parts = Vec::new();
    if l.rules.is_some() {
        parts.push("rules".to_string());
    }
    if l.learnings.is_some() {
        parts.push("learnings".to_string());
    }
    match l.workflows.len() {
        0 => {}
        1 => parts.push("1 workflow".into()),
        n => parts.push(format!("{n} workflows")),
    }
    let parts = if parts.is_empty() {
        "empty".to_string()
    } else {
        parts.join(&format!(" {} ", sym(app, Sym::Dot)))
    };
    vec![l.id.label(), parts]
}

fn output_box(f: &mut Frame, area: Rect, app: &App) {
    let title = match (&app.running, app.exit) {
        (Some(_), _) => {
            const UNI: [&str; 8] = ["⠋", "⠙", "⠸", "⠴", "⠦", "⠇", "⠏", "⠹"];
            const ASC: [&str; 4] = ["|", "/", "-", "\\"];
            let s = if app.ascii {
                ASC[app.ticks % ASC.len()]
            } else {
                UNI[app.ticks % UNI.len()]
            };
            format!(" {s} running ")
        }
        (None, Some(Some(0))) => format!(" {} done ", sym(app, Sym::Ok)),
        (None, Some(Some(c))) => format!(" {} exit {c} ", sym(app, Sym::Fail)),
        (None, _) => format!(" {} failed ", sym(app, Sym::Fail)),
    };
    let h = usize::from(area.height.saturating_sub(2));
    let from = app.output.len().saturating_sub(h);
    let lines: Vec<Line> = app.output[from..]
        .iter()
        .map(|l| Line::raw(l.clone()))
        .collect();
    f.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(title)),
        area,
    );
}

/// A centered box over the body.
fn popup(f: &mut Frame, title: &str, lines: Vec<Line>) {
    let area = f.area();
    let w = area.width.saturating_sub(4).min(72);
    let h = u16::try_from(lines.len() + 2)
        .unwrap_or(u16::MAX)
        .min(area.height);
    let r = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(Block::bordered().title(format!(" {title} "))),
        r,
    );
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::super::app::tests::{loaded, now};
    use super::*;

    fn frame(app: &App) -> String {
        let mut t = Terminal::new(TestBackend::new(100, 22)).unwrap();
        t.draw(|f| draw(f, app, now())).unwrap();
        t.backend().to_string()
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn placeholder_before_gather() {
        let app = App::new(false, false);
        let f = frame(&app);
        assert!(f.contains("loading…"), "{f}");
        assert!(f.contains("projectash · …"), "{f}");
        assert!(f.contains("$ pa new NAME REPO"), "{f}");
    }

    #[test]
    fn projects_frame_snapshot() {
        let mut app = loaded();
        app.on_key(key('j'));
        insta::assert_snapshot!(frame(&app));
    }

    #[test]
    fn projects_frame_with_output_and_confirm() {
        let mut app = loaded();
        app.on_key(key('j'));
        app.on_key(key('u'));
        app.on_msg(super::super::action::Msg::Line(
            "effectcraft: rebased onto origin/main".into(),
        ));
        app.on_msg(super::super::action::Msg::Exit(Some(0)));
        app.on_key(key('p'));
        insta::assert_snapshot!(frame(&app));
    }

    #[test]
    fn inbox_frame_snapshot() {
        let mut app = loaded();
        app.on_key(key('2'));
        insta::assert_snapshot!(frame(&app));
    }

    #[test]
    fn knowledge_frame_snapshot() {
        let mut app = loaded();
        app.on_key(key('3'));
        insta::assert_snapshot!(frame(&app));
    }

    #[test]
    fn error_frame_names_the_cli() {
        let mut app = App::new(false, false);
        app.on_msg(super::super::action::Msg::Gathered(Err(
            "no projectash brain yet → projectash setup".into(),
        )));
        let f = frame(&app);
        assert!(f.contains("error: no projectash brain yet"), "{f}");
    }
}
