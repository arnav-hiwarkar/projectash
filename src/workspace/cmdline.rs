//! Opener command splitter (SPEC §14, §4.2): `agents.open` / `open --with` text to an argv, no shell.

use anyhow::{Result, bail};

/// Split `cmd` into words. Whitespace separates words; `'…'` is literal; `"…"` allows `\"` and `\\`;
/// quotes join with adjacent text (`a"b c"` → `ab c`).
pub fn split(cmd: &str) -> Result<Vec<String>> {
    let unterminated =
        || anyhow::anyhow!("unterminated quote in '{cmd}'; close the quote in the opener command");
    let mut args = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = cmd.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    args.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next().ok_or_else(unterminated)? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next().ok_or_else(unterminated)? {
                        '"' => break,
                        '\\' => match chars.next().ok_or_else(unterminated)? {
                            e @ ('"' | '\\') => word.push(e),
                            e => {
                                word.push('\\');
                                word.push(e);
                            }
                        },
                        c => word.push(c),
                    }
                }
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        args.push(word);
    }
    if args.is_empty() {
        bail!("empty command; set agents.open or pass --with \"<cmd> {{path}}\"");
    }
    Ok(args)
}

/// Replace every `{path}` in each arg; if none had it, append `path` as the last arg.
pub fn with_path(args: Vec<String>, path: &str) -> Vec<String> {
    let mut found = false;
    let mut out: Vec<String> = args
        .into_iter()
        .map(|a| {
            if a.contains("{path}") {
                found = true;
                a.replace("{path}", path)
            } else {
                a
            }
        })
        .collect();
    if !found {
        out.push(path.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn split_table() {
        let cases: &[(&str, &[&str])] = &[
            ("code {path}", &["code", "{path}"]),
            (
                "open -a \"T3 Code\" {path}",
                &["open", "-a", "T3 Code", "{path}"],
            ),
            ("'a b' c", &["a b", "c"]),
            ("a\"b c\"", &["ab c"]),
            (r#""say \"hi\" \\ \n""#, &[r#"say "hi" \ \n"#]),
            ("'a\\\"b'", &["a\\\"b"]),
            ("\tcode\t\t{path}  ", &["code", "{path}"]),
            ("x '' y", &["x", "", "y"]),
        ];
        for (input, want) in cases {
            assert_eq!(split(input).unwrap(), v(want), "input: {input}");
        }
    }

    #[test]
    fn split_errors() {
        for bad in ["code 'abc", "code \"abc", "code \"abc\\"] {
            let e = split(bad).unwrap_err().to_string();
            assert!(
                e.starts_with(&format!("unterminated quote in '{bad}'")),
                "{e}"
            );
        }
        for empty in ["", "   ", "\t\n"] {
            let e = split(empty).unwrap_err().to_string();
            assert!(e.starts_with("empty command"), "{e}");
        }
    }

    #[test]
    fn with_path_replaces_and_appends() {
        assert_eq!(
            with_path(v(&["code", "--folder={path}", "{path}/x"]), "/w"),
            v(&["code", "--folder=/w", "/w/x"])
        );
        assert_eq!(
            with_path(v(&["code", "-n"]), "/w"),
            v(&["code", "-n", "/w"])
        );
    }
}
