//! Output: colour, symbols with ASCII fallbacks, aligned tables and the `→ next` line (SPEC §11.1).
//! Stdout carries only results; progress, warnings and errors go to stderr.

use std::io::IsTerminal;

use anstyle::{AnsiColor, Style};
use anyhow::{Context, Result};
use serde::Serialize;

use crate::cli::Globals;

#[derive(Debug, Clone, Default)]
pub struct Out {
    pub color: bool,
    pub ascii: bool,
    pub quiet: bool,
    pub json: bool,
    /// Drop `→` next lines: setup sets it on the apps it runs child commands with, so only its own prints.
    pub no_hints: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sym {
    Ahead,
    Behind,
    Dirty,
    Diverged,
    Ok,
    Fail,
    Next,
    Dot,
    Dash,
}

impl Sym {
    pub fn get(self, ascii: bool) -> &'static str {
        let (uni, asc) = match self {
            Sym::Ahead => ("↑", "+"),
            Sym::Behind => ("↓", "-"),
            Sym::Dirty => ("●", "*"),
            Sym::Diverged => ("⇅", "!"),
            Sym::Ok => ("✓", "ok"),
            Sym::Fail => ("✗", "x"),
            Sym::Next => ("→", "->"),
            Sym::Dot => ("·", "-"),
            Sym::Dash => ("—", "-"),
        };
        if ascii { asc } else { uni }
    }
}

/// Green ok, yellow attention, red problem, dim secondary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Bad,
    Dim,
}

impl Out {
    pub fn new(g: &Globals) -> Out {
        let var = |k: &str| std::env::var(k).ok();
        Out {
            color: color_enabled(
                std::io::stdout().is_terminal(),
                var("NO_COLOR").as_deref(),
                var("TERM").as_deref(),
            ),
            ascii: ascii_only(
                var("PROJECTASH_ASCII").as_deref(),
                [var("LC_ALL"), var("LC_CTYPE"), var("LANG")],
            ),
            quiet: g.quiet,
            json: g.json,
            no_hints: false,
        }
    }

    pub fn sym(&self, s: Sym) -> &'static str {
        s.get(self.ascii)
    }

    /// A line of what a command did (`created …`, `saved …`, sync's per-space report); silent with -q.
    pub fn say(&self, s: &str) {
        if !self.quiet {
            println!("{s}");
        }
    }

    /// A result row of a read command (status, ls, board, resume, …): printed even with -q, which
    /// drops only progress, confirmations and hints (SPEC §6).
    pub fn row(&self, s: &str) {
        println!("{s}");
    }

    /// One line on stderr before every network step; silent with -q.
    pub fn step(&self, s: &str) {
        if !self.quiet {
            eprintln!("{s}");
        }
    }

    pub fn warn(&self, s: &str) {
        eprintln!("{}{s}", self.paint(Tone::Warn, "warning: "));
    }

    /// The closing `→ cmd` line of a view; skipped with -q, --json or `no_hints`.
    pub fn next(&self, cmd: &str) {
        if !self.quiet && !self.json && !self.no_hints {
            println!(
                "{}",
                self.paint(Tone::Dim, &format!("{} {cmd}", self.sym(Sym::Next)))
            );
        }
    }

    pub fn json<T: Serialize>(&self, v: &T) -> Result<()> {
        let s = serde_json::to_string_pretty(v).context("cannot serialize --json output")?;
        println!("{s}");
        Ok(())
    }

    pub fn paint(&self, tone: Tone, s: &str) -> String {
        if !self.color {
            return s.to_string();
        }
        let style = match tone {
            Tone::Ok => Style::new().fg_color(Some(AnsiColor::Green.into())),
            Tone::Warn => Style::new().fg_color(Some(AnsiColor::Yellow.into())),
            Tone::Bad => Style::new().fg_color(Some(AnsiColor::Red.into())),
            Tone::Dim => Style::new().dimmed(),
        };
        format!("{style}{s}{style:#}")
    }
}

/// Colour only on a TTY, with NO_COLOR unset or empty and TERM not `dumb`.
pub fn color_enabled(tty: bool, no_color: Option<&str>, term: Option<&str>) -> bool {
    tty && no_color.is_none_or(str::is_empty) && term != Some("dumb")
}

/// ASCII when PROJECTASH_ASCII=1, or the first non-empty of LC_ALL/LC_CTYPE/LANG is missing or not UTF-8.
pub fn ascii_only(flag: Option<&str>, locale: [Option<String>; 3]) -> bool {
    if flag == Some("1") {
        return true;
    }
    let loc = locale.into_iter().flatten().find(|v| !v.is_empty());
    match loc {
        Some(l) => {
            let l = l.to_ascii_lowercase();
            !(l.contains("utf-8") || l.contains("utf8"))
        }
        None => true,
    }
}

/// Visible width: ANSI escapes stripped, one column per char.
fn width(s: &str) -> usize {
    let mut n = 0;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            n += 1;
        }
    }
    n
}

/// Pad columns by visible width, two spaces apart, trailing space trimmed.
pub fn table(rows: &[Vec<String>]) -> Vec<String> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..cols)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|s| width(s))
                .max()
                .unwrap_or(0)
        })
        .collect();
    rows.iter()
        .map(|r| {
            let mut line = String::new();
            for (c, cell) in r.iter().enumerate() {
                if c > 0 {
                    line.push_str("  ");
                }
                line.push_str(cell);
                if c + 1 < r.len() {
                    line.push_str(&" ".repeat(widths[c].saturating_sub(width(cell))));
                }
            }
            line.trim_end().to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn table_aligns_painted_cells() {
        let out = Out {
            color: true,
            ..Out::default()
        };
        let green = out.paint(Tone::Ok, "ok");
        assert_ne!(green, "ok");
        let rows = vec![
            vec![green.clone(), "a".into(), "".into()],
            s(&["longer", "bb", ""]),
        ];
        let t = table(&rows);
        assert_eq!(t[0], format!("{green}      a"));
        assert_eq!(t[1], "longer  bb");
    }

    #[test]
    fn table_handles_ragged_rows() {
        let t = table(&[s(&["a", "b", "c"]), s(&["dd"])]);
        assert_eq!(t, vec!["a   b  c", "dd"]);
    }

    #[test]
    fn sym_ascii_fallback() {
        assert_eq!(Sym::Next.get(true), "->");
        assert_eq!(Sym::Next.get(false), "→");
        assert_eq!(Sym::Ok.get(true), "ok");
        assert_eq!(Sym::Dirty.get(true), "*");
        let out = Out {
            ascii: true,
            ..Out::default()
        };
        assert_eq!(out.sym(Sym::Ahead), "+");
    }

    #[test]
    fn color_and_ascii_detection() {
        assert!(color_enabled(true, None, Some("xterm")));
        assert!(color_enabled(true, Some(""), None));
        assert!(!color_enabled(true, Some("1"), None));
        assert!(!color_enabled(true, None, Some("dumb")));
        assert!(!color_enabled(false, None, None));

        let l = |a: Option<&str>, b: Option<&str>, c: Option<&str>| {
            [
                a.map(String::from),
                b.map(String::from),
                c.map(String::from),
            ]
        };
        assert!(!ascii_only(None, l(None, None, Some("en_US.UTF-8"))));
        assert!(!ascii_only(None, l(Some(""), None, Some("C.utf8"))));
        assert!(ascii_only(None, l(Some("C"), None, Some("en_US.UTF-8"))));
        assert!(ascii_only(None, l(None, None, None)));
        assert!(ascii_only(Some("1"), l(None, None, Some("en_US.UTF-8"))));
    }
}
