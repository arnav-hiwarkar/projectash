//! Line prompts on stderr. Never prompts without a TTY or with --yes: the default is used,
//! and a missing default is a usage error naming the flag.

use std::io::{BufRead, IsTerminal, Write};

use anyhow::{Context, Result, anyhow};

use crate::error;

#[derive(Debug, Clone)]
pub struct Ask {
    pub interactive: bool,
}

impl Ask {
    pub fn new(yes: bool) -> Ask {
        Ask {
            interactive: std::io::stdin().is_terminal() && !yes,
        }
    }

    fn line(&self, prompt: &str) -> Result<String> {
        eprint!("{prompt}");
        std::io::stderr().flush().ok();
        let mut s = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut s)
            .context("cannot read from stdin")?;
        Ok(s.trim().to_string())
    }

    pub fn text(&self, q: &str, default: Option<&str>, flag: &str) -> Result<String> {
        if !self.interactive {
            return default
                .map(String::from)
                .ok_or_else(|| error::usage(format!("{q}: pass {flag}")));
        }
        loop {
            let a = match default {
                Some(d) => self.line(&format!("{q} [{d}]: "))?,
                None => self.line(&format!("{q}: "))?,
            };
            match (a.is_empty(), default) {
                (false, _) => return Ok(a),
                (true, Some(d)) => return Ok(d.to_string()),
                (true, None) => eprintln!("an answer is needed (or pass {flag})"),
            }
        }
    }

    pub fn confirm(&self, q: &str, default: Option<bool>, flag: &str) -> Result<bool> {
        if !self.interactive {
            return default.ok_or_else(|| error::usage(format!("{q}: pass {flag}")));
        }
        let hint = match default {
            Some(true) => "[Y/n]",
            Some(false) => "[y/N]",
            None => "[y/n]",
        };
        loop {
            let a = self.line(&format!("{q} {hint} "))?.to_ascii_lowercase();
            match (a.as_str(), default) {
                ("y" | "yes", _) => return Ok(true),
                ("n" | "no", _) => return Ok(false),
                ("", Some(d)) => return Ok(d),
                _ => eprintln!("answer y or n"),
            }
        }
    }

    /// Pick several items by number, range, `all`, a glob or name. Enter picks none.
    pub fn pick_many(&self, q: &str, items: &[String], flag: &str) -> Result<Vec<String>> {
        if !self.interactive {
            return Err(error::usage(format!("{q}: pass {flag}")));
        }
        for (i, it) in items.iter().enumerate() {
            eprintln!("{:>3}  {it}", i + 1);
        }
        loop {
            let a = self.line(&format!("{q} (e.g. 1,4,7  2-4  all  craft-*  names): "))?;
            match parse_pick(&a, items) {
                Ok(v) => return Ok(v),
                Err(e) => eprintln!("{e}"),
            }
        }
    }
}

fn glob(pat: &str, s: &str) -> bool {
    match pat.split_once('*') {
        Some((pre, post)) => {
            s.len() >= pre.len() + post.len() && s.starts_with(pre) && s.ends_with(post)
        }
        None => pat == s,
    }
}

/// Parse `1,4,7`, `2-4`, `all`, a glob with one `*`, and names. Returns the picked items in list order.
pub fn parse_pick(input: &str, items: &[String]) -> Result<Vec<String>> {
    let mut picked = vec![false; items.len()];
    let num = |s: &str| -> Result<usize> {
        let n: usize = s.parse().map_err(|_| anyhow!("'{s}' is not a number"))?;
        if n == 0 || n > items.len() {
            return Err(anyhow!("{n} is out of range (1-{})", items.len()));
        }
        Ok(n - 1)
    };
    for tok in input
        .split([',', ' '])
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        if tok == "all" {
            picked.iter_mut().for_each(|p| *p = true);
        } else if tok.bytes().all(|b| b.is_ascii_digit()) {
            picked[num(tok)?] = true;
        } else if let Some((a, b)) = tok.split_once('-')
            && !a.is_empty()
            && !b.is_empty()
            && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
        {
            let (a, b) = (num(a)?, num(b)?);
            if a > b {
                return Err(anyhow!("range {tok} runs backwards"));
            }
            picked[a..=b].iter_mut().for_each(|p| *p = true);
        } else if tok.matches('*').count() == 1 {
            let mut hit = false;
            for (i, it) in items.iter().enumerate() {
                if glob(tok, it) {
                    picked[i] = true;
                    hit = true;
                }
            }
            if !hit {
                return Err(anyhow!("nothing matches '{tok}'"));
            }
        } else {
            let i = items
                .iter()
                .position(|it| it == tok)
                .ok_or_else(|| anyhow!("no item named '{tok}'"))?;
            picked[i] = true;
        }
    }
    Ok(items
        .iter()
        .zip(picked)
        .filter(|(_, p)| *p)
        .map(|(it, _)| it.clone())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<String> {
        [
            "craft-libs",
            "effectcraft",
            "filmcraft",
            "craft-ai",
            "vectorcraft",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn pick(s: &str) -> Vec<String> {
        parse_pick(s, &items()).unwrap()
    }

    #[test]
    fn parse_pick_forms() {
        assert_eq!(pick("1,3"), vec!["craft-libs", "filmcraft"]);
        assert_eq!(pick("2-4"), vec!["effectcraft", "filmcraft", "craft-ai"]);
        assert_eq!(pick("all").len(), 5);
        assert_eq!(pick("craft-*"), vec!["craft-libs", "craft-ai"]);
        assert_eq!(
            pick("*craft"),
            vec!["effectcraft", "filmcraft", "vectorcraft"]
        );
        assert_eq!(pick("vectorcraft, 1"), vec!["craft-libs", "vectorcraft"]);
        assert_eq!(pick("craft-libs"), vec!["craft-libs"]);
        assert!(pick("").is_empty());
        for bad in ["0", "6", "4-2", "nope", "zz*", "1-9"] {
            assert!(parse_pick(bad, &items()).is_err(), "{bad}");
        }
    }

    #[test]
    fn non_interactive_uses_default_or_names_the_flag() {
        let a = Ask { interactive: false };
        assert_eq!(
            a.text("Brain location", Some("~/projectash"), "--brain")
                .unwrap(),
            "~/projectash"
        );
        let e = a.text("Space name", None, "-s NAME").unwrap_err();
        assert_eq!(e.to_string(), "Space name: pass -s NAME");
        assert_eq!(crate::error::exit_code(&e), 2);
        assert!(a.confirm("Clone now?", Some(true), "--no-clone").unwrap());
        assert!(a.pick_many("Repos", &items(), "--repos").is_err());
    }
}
