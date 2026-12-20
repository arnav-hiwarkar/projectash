//! Knowledge topics (SPEC §10.1): optional `knowledge/*.md` beside a layer's rules and learnings.
//!
//! A topic's front matter gives a title, a one-line description and the repo-relative paths it
//! covers. The generated AGENTS.md indexes the descriptions; bodies are read on demand. Pure: parsing
//! and path matching take plain text in.

use std::path::{Path, PathBuf};

/// One area a topic covers: a repo (`None`: whichever repo the target is in) and a repo-relative
/// prefix split into segments (empty: the whole repo).
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    pub repo: Option<String>,
    pub prefix: Vec<String>,
    /// As written, normalized: `src/encode`, `libs:video`, `.` for the whole repo.
    pub text: String,
}

/// How a cover relates to a target path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reach {
    /// The target is the covered area or lies inside it.
    Covers,
    /// The covered area lies inside the target (a folder about to change).
    Inside,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Topic {
    pub path: PathBuf,
    pub title: String,
    pub description: String,
    pub covers: Vec<Cover>,
    /// What is wrong with the metadata, each with how to fix it.
    pub problems: Vec<String>,
    pub size: u64,
}

/// Longest description the AGENTS.md index carries; the file holds the rest.
pub const MAX_DESCRIPTION: usize = 200;

impl Topic {
    /// Parse a topic file. `layer_repo` is the repo of a repo layer: its paths belong to that repo.
    pub fn parse(path: PathBuf, text: &str, layer_repo: Option<&str>) -> Topic {
        let mut problems = Vec::new();
        let (fields, body) = match front_matter(text) {
            Front::Closed(fields, body) => (fields, body),
            Front::None => (Vec::new(), text),
            Front::Open => {
                problems.push("front matter has no closing ---; add one".to_string());
                (Vec::new(), text)
            }
        };
        let get = |k: &str| {
            fields
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_slice())
        };
        let one = |k: &str| {
            get(k)
                .map(|v| v.join(" ").trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let title = one("title")
            .or_else(|| first_h1(body))
            .unwrap_or_else(|| stem(&path));
        let description = one("description").unwrap_or_default();
        if description.is_empty() {
            problems.push(
                "no description; add `description:` to its front matter so agents know when to read it"
                    .to_string(),
            );
        }
        let mut covers = Vec::new();
        for entry in get("paths").unwrap_or_default() {
            match cover(entry, layer_repo) {
                Ok(c) => covers.push(c),
                Err(e) => problems.push(e),
            }
        }
        Topic {
            path,
            title,
            description,
            covers,
            problems,
            size: text.len() as u64,
        }
    }

    /// The description cut to `MAX_DESCRIPTION` characters.
    pub fn short_description(&self) -> String {
        cut(&self.description, MAX_DESCRIPTION)
    }

    /// Every cover that reaches `rel` inside `repo`, with how.
    pub fn reach(&self, repo: &str, rel: &[String]) -> Vec<(&Cover, Reach)> {
        self.covers
            .iter()
            .filter_map(|c| reach(c, repo, rel).map(|r| (c, r)))
            .collect()
    }

    /// All lowercased `words` occur in the title or the description.
    pub fn matches_words(&self, words: &[String]) -> bool {
        let hay = format!("{}\n{}", self.title, self.description).to_lowercase();
        !words.is_empty() && words.iter().all(|w| hay.contains(w.as_str()))
    }
}

fn reach(c: &Cover, repo: &str, rel: &[String]) -> Option<Reach> {
    if c.repo.as_deref().is_some_and(|r| r != repo) {
        return None;
    }
    if rel.starts_with(&c.prefix) {
        Some(Reach::Covers)
    } else if c.prefix.starts_with(rel) {
        Some(Reach::Inside)
    } else {
        None
    }
}

/// Repo-relative path segments: `./` and `.` dropped, `/` separators. `None` for an absolute path,
/// `~`, a `..` segment or a glob.
pub fn segments(path: &str) -> Option<Vec<String>> {
    let p = path.trim();
    if p.starts_with('/') || p.starts_with('~') || p.contains('*') || p.contains('\\') {
        return None;
    }
    let mut out = Vec::new();
    for s in p.split('/') {
        match s {
            "" | "." => {}
            ".." => return None,
            s => out.push(s.to_string()),
        }
    }
    Some(out)
}

/// One `paths:` entry: `prefix` or `repo:prefix`.
fn cover(entry: &str, layer_repo: Option<&str>) -> Result<Cover, String> {
    let entry = unquote(entry.trim());
    let (repo, prefix) = match entry.split_once(':') {
        Some((r, p)) if valid_repo(r.trim()) => (Some(r.trim()), p),
        _ => (None, entry),
    };
    if let (Some(r), Some(l)) = (repo, layer_repo)
        && r != l
    {
        return Err(format!(
            "path '{entry}' names repo {r} in repo {l}'s layer; move the topic to repos/{r}/knowledge or drop '{r}:'"
        ));
    }
    let Some(segs) = segments(prefix) else {
        return Err(format!(
            "path '{entry}' ignored: use a repo-relative folder or file, without .., globs or a leading /"
        ));
    };
    let joined = if segs.is_empty() {
        ".".to_string()
    } else {
        segs.join("/")
    };
    let text = match repo.filter(|_| layer_repo.is_none()) {
        Some(r) => format!("{r}:{joined}"),
        None => joined,
    };
    Ok(Cover {
        repo: repo.or(layer_repo).map(str::to_string),
        prefix: segs,
        text,
    })
}

fn valid_repo(r: &str) -> bool {
    !r.is_empty()
        && r.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

enum Front<'a> {
    None,
    Open,
    /// Keys with their values (a list for `- item` lines or `[a, b]`), and the body after the block.
    Closed(Vec<(String, Vec<String>)>, &'a str),
}

fn front_matter(text: &str) -> Front<'_> {
    let mut lines = text.split_inclusive('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return Front::None;
    }
    let mut at = text.find('\n').map_or(text.len(), |i| i + 1);
    let mut fields: Vec<(String, Vec<String>)> = Vec::new();
    for line in lines {
        at += line.len();
        let l = line.trim_end();
        if l == "---" {
            return Front::Closed(fields, &text[at..]);
        }
        if let Some(v) = l.trim_start().strip_prefix("- ")
            && let Some((_, vals)) = fields.last_mut()
        {
            vals.push(v.trim().to_string());
            continue;
        }
        if let Some((k, v)) = l.split_once(':')
            && !l.starts_with(char::is_whitespace)
        {
            fields.push((k.trim().to_string(), values(k.trim(), v.trim())));
        }
    }
    Front::Open
}

/// `paths:` takes `a, b` or `[a, b]`; other keys keep the whole value.
fn values(key: &str, v: &str) -> Vec<String> {
    if v.is_empty() {
        return Vec::new();
    }
    if key != "paths" {
        return vec![unquote(v).to_string()];
    }
    let v = v
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(v);
    v.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn unquote(v: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = v.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return inner;
        }
    }
    v
}

fn first_h1(body: &str) -> Option<String> {
    crate::md::scan(body)
        .into_iter()
        .filter(|(_, md)| *md)
        .find_map(|(l, _)| l.strip_prefix("# ").map(|t| t.trim().to_string()))
        .filter(|t| !t.is_empty())
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn cut(s: &str, n: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= n {
        return t.to_string();
    }
    let mut out: String = t.chars().take(n - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str, repo: Option<&str>) -> Topic {
        Topic::parse(PathBuf::from("/b/knowledge/encode.md"), text, repo)
    }

    fn segs(s: &str) -> Vec<String> {
        segments(s).unwrap()
    }

    #[test]
    fn front_matter_fields_and_inline_paths() {
        let t = parse(
            "---\ntitle: \"Video encoding\"\ndescription: How encode is wired\npaths: [src/encode/, ./src/hdr]\n---\n# Ignored\nbody\n",
            Some("effectcraft"),
        );
        assert_eq!(t.title, "Video encoding");
        assert_eq!(t.description, "How encode is wired");
        let texts: Vec<&str> = t.covers.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["src/encode", "src/hdr"]);
        assert!(
            t.covers
                .iter()
                .all(|c| c.repo.as_deref() == Some("effectcraft"))
        );
        assert!(t.problems.is_empty(), "{:?}", t.problems);
    }

    #[test]
    fn block_list_paths_and_qualified_repo() {
        let t = parse(
            "---\ndescription: d\npaths:\n  - libs:video/\n  - Cargo.toml\n- .\n---\n",
            None,
        );
        let got: Vec<(Option<&str>, &str)> = t
            .covers
            .iter()
            .map(|c| (c.repo.as_deref(), c.text.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (Some("libs"), "libs:video"),
                (None, "Cargo.toml"),
                (None, ".")
            ]
        );
        assert_eq!(t.covers[2].prefix, Vec::<String>::new());
    }

    #[test]
    fn title_falls_back_to_h1_then_file_name() {
        assert_eq!(
            parse("---\ndescription: d\n---\n# Encode\n", None).title,
            "Encode"
        );
        assert_eq!(parse("```\n# not a title\n```\n", None).title, "encode");
    }

    #[test]
    fn problems_name_the_fix() {
        let t = parse(
            "---\npaths: ../up, /abs, src/*.rs, other:src\n---\n",
            Some("web"),
        );
        assert!(t.covers.is_empty());
        assert_eq!(t.problems.len(), 5, "{:?}", t.problems);
        assert!(t.problems[0].starts_with("no description"));
        assert!(t.problems[1].contains("'../up' ignored"));
        assert!(t.problems[2].contains("'/abs' ignored"));
        assert!(t.problems[3].contains("'src/*.rs' ignored"));
        assert!(t.problems[4].contains("move the topic to repos/other/knowledge"));
        let open = parse("---\ndescription: d\n", None);
        assert!(open.problems[0].contains("no closing ---"));
        assert!(open.description.is_empty());
    }

    #[test]
    fn reach_respects_repo_and_segments() {
        let t = parse(
            "---\ndescription: d\npaths: src/encode, libs:video\n---\n",
            None,
        );
        let how = |repo: &str, rel: &str| -> Vec<(String, Reach)> {
            t.reach(repo, &segs(rel))
                .into_iter()
                .map(|(c, r)| (c.text.clone(), r))
                .collect()
        };
        assert_eq!(
            how("web", "src/encode/a.rs"),
            [("src/encode".into(), Reach::Covers)]
        );
        assert_eq!(how("web", "src/encoder.rs"), []);
        assert_eq!(how("web", "src"), [("src/encode".into(), Reach::Inside)]);
        assert_eq!(how("web", "video/x.rs"), []);
        assert_eq!(
            how("libs", "video/x.rs"),
            [("libs:video".into(), Reach::Covers)]
        );
        // A repo layer's paths never reach another repo.
        let r = parse("---\ndescription: d\npaths: src\n---\n", Some("web"));
        assert_eq!(r.reach("libs", &segs("src/a.rs")).len(), 0);
        assert_eq!(r.reach("web", &segs("src/a.rs")).len(), 1);
    }

    #[test]
    fn segments_reject_traversal() {
        assert_eq!(segs("./a//b/"), ["a", "b"]);
        assert_eq!(segs("."), Vec::<String>::new());
        for bad in ["../a", "a/../b", "/a", "~/a", "a/*", "a\\b"] {
            assert_eq!(segments(bad), None, "{bad}");
        }
    }

    #[test]
    fn words_hit_title_or_description() {
        let t = parse(
            "---\ntitle: Video encoding\ndescription: HDR profiles\n---\nbody metal\n",
            None,
        );
        let w = |s: &str| -> Vec<String> { s.split(' ').map(String::from).collect() };
        assert!(t.matches_words(&w("video hdr")));
        assert!(!t.matches_words(&w("metal")));
        assert!(!t.matches_words(&[]));
    }

    #[test]
    fn long_description_cut() {
        let t = parse(
            &format!("---\ndescription: {}\n---\n", "a".repeat(300)),
            None,
        );
        let s = t.short_description();
        assert_eq!(s.chars().count(), MAX_DESCRIPTION);
        assert!(s.ends_with('…'));
    }
}
