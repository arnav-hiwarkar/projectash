//! The generated workspace AGENTS.md (SPEC §10.2): a pure render from plain data, plus the explain report.
//!
//! Gathering (layers, repo rows, budget) lives in the caller; this module only arranges text.

use std::path::PathBuf;

use crate::brain::{Doc, Layer, LayerId, Topic, Workflow};
use crate::config::Name;
use crate::md;

/// One row of the workspace table.
#[derive(Debug, Clone, PartialEq)]
pub struct RepoRow {
    pub folder: String,
    pub slug: String,
    pub branch: String,
    pub base: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContextInput {
    pub project: String,
    pub space: String,
    /// The brain folder, contracted (`~/projectash`).
    pub brain: String,
    pub repos: Vec<RepoRow>,
    /// Every repo registered in the space, for the `add` hint.
    pub space_repos: Vec<Name>,
    /// General → specific.
    pub layers: Vec<Layer>,
    /// `agents.skills_dirs[0]`, relative to the workspace.
    pub skills_dir: String,
    pub budget_bytes: usize,
    /// The read-only `main` overview (no project layer).
    pub overview: bool,
    /// Set for a briefing read without a workspace: the command prefix that selects this instance and
    /// space (`projectash -i main -s demo`).
    pub briefing: Option<String>,
}

/// One brain file and how it ended up in the render.
#[derive(Debug, Clone, PartialEq)]
pub struct Explain {
    pub layer: LayerId,
    /// `rules` or `learnings`.
    pub part: String,
    pub path: PathBuf,
    pub size: u64,
    /// False when the file was replaced by a `See <path>` reference to fit the budget.
    pub inlined: bool,
}

/// A workflow visible in the workspace, with the less specific layers it shadowed.
#[derive(Debug, Clone, PartialEq)]
pub struct WinningWorkflow {
    pub wf: Workflow,
    pub layer: LayerId,
    pub overrides: Vec<LayerId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub text: String,
    pub section_bytes: std::collections::BTreeMap<&'static str, usize>,
    pub report: Vec<Explain>,
    /// Sorted by name.
    pub workflows: Vec<WinningWorkflow>,
    /// Every knowledge topic indexed, general → specific; bodies are never inlined.
    pub topics: Vec<(LayerId, Topic)>,
}

const ASK_FIRST: &str = "- Ask the user before: `push`, `pr`, `done`, `drop`, `repo create`, `setup`, `doctor --fix --trust-hooks`.";
const RUN: &str =
    "- Run something everywhere: `projectash run -- <cmd>`. See state: `projectash status`.";
const RECALL: &str = "- Before editing, run `projectash recall --path <file>` relative to your current folder. Read the matching topics. Search by task with `projectash recall \"<words>\"`.";
const CHECK: &str = "- Check the code before trusting a past finding. If a missing decision changes the work, ask one specific question and explain the tradeoff.";

/// A learnings file larger than this is always replaced by a reference (SPEC §10.2).
const INLINE_MAX: usize = 2 * 1024;

/// Most `##` headings a reference lists; the rest are summarised.
const MAX_SECTIONS: usize = 8;

/// Renders the workspace AGENTS.md. A learnings file over 2 KiB is replaced by a reference in any
/// layer, and any budget left after that is spent general → specific: global, space, repos, project.
/// Rules are never replaced, and a file whose reference would not be shorter than its body stays
/// inline.
pub fn render(input: &ContextInput) -> Rendered {
    let workflows = winning_workflows(&input.layers);
    let mut referenced: Vec<bool> = input
        .layers
        .iter()
        .map(|l| {
            l.learnings
                .as_ref()
                .is_some_and(|d| d.text.len() > INLINE_MAX && cheaper(d))
        })
        .collect();
    let (mut text, mut section_bytes) = compose(input, &workflows, &referenced);
    for (i, l) in input.layers.iter().enumerate() {
        if text.len() <= input.budget_bytes {
            break;
        }
        if let Some(doc) = &l.learnings
            && !referenced[i]
            && cheaper(doc)
        {
            referenced[i] = true;
            (text, section_bytes) = compose(input, &workflows, &referenced);
        }
    }
    let report = report(&input.layers, &referenced);
    let topics = input
        .layers
        .iter()
        .flat_map(|l| l.knowledge.iter().map(|t| (l.id.clone(), t.clone())))
        .collect();
    Rendered {
        text,
        section_bytes,
        report,
        workflows,
        topics,
    }
}

/// A reference pays for itself only when it is shorter than the body it replaces.
fn cheaper(doc: &Doc) -> bool {
    reference(doc).len() < doc.text.len()
}

fn compose(
    input: &ContextInput,
    workflows: &[WinningWorkflow],
    referenced: &[bool],
) -> (String, std::collections::BTreeMap<&'static str, usize>) {
    let mut out: Vec<String> = Vec::new();
    if input.briefing.is_some() {
        out.push(briefing_intro(input));
    } else {
        out.push(intro(input));
    }
    if !input.repos.is_empty() {
        out.push(table(input));
    }
    out.push(
        "Each repo may have its own AGENTS.md/CLAUDE.md; inside that repo, its rules win.\n".into(),
    );
    out.push(working(input));

    let rules_start = out.len();
    let rules: Vec<String> = input
        .layers
        .iter()
        .filter_map(|l| l.rules.as_ref().and_then(|d| embed(&l.id, d)))
        .collect();
    push_section(&mut out, "Rules", rules);

    let learnings_start = out.len();
    let learnings: Vec<String> = input
        .layers
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, l)| {
            let doc = l.learnings.as_ref()?;
            if referenced[i] {
                Some(format!("### {}\n{}\n", l.id.heading(), reference(doc)))
            } else {
                embed(&l.id, doc)
            }
        })
        .collect();
    push_section(&mut out, "Learnings", learnings);
    let knowledge_start = out.len();
    if let Some(k) = knowledge(&input.layers) {
        out.push(k);
    }

    let workflows_start = out.len();
    if !workflows.is_empty() {
        let mut s = String::from("## Workflows\n");
        for w in workflows {
            s.push_str(&workflow_line(&w.wf, input));
            s.push('\n');
        }
        out.push(s);
    }
    let mut text = out.join("\n");
    let trimmed = text.trim_end().len();
    text.truncate(trimmed);
    text.push('\n');
    // Measure rendered blocks, not source docs. Headings inside user content
    // cannot change the accounting. Charge each separator to the previous block.
    let mut start = 0;
    let mut offset = 0;
    let mut section_bytes = std::collections::BTreeMap::new();
    for (key, end) in [
        ("orientation", rules_start),
        ("rules", learnings_start),
        ("learnings", knowledge_start),
        ("knowledge", workflows_start),
        ("workflows", out.len()),
    ] {
        let bytes = out[start..end]
            .iter()
            .map(|part| part.len() + 1)
            .sum::<usize>()
            .min(text.len() - offset);
        section_bytes.insert(key, bytes);
        offset += bytes;
        start = end;
    }
    (text, section_bytes)
}

/// Title and orientation of a workspace's AGENTS.md.
fn intro(input: &ContextInput) -> String {
    let mut out: Vec<String> = Vec::new();
    out.push(format!(
        "<!-- Generated by projectash. Do not edit: change the sources in {} and run `projectash context`. -->",
        input.brain
    ));
    if input.overview {
        out.push(format!("# main · {} (overview)\n", input.space));
    } else {
        out.push(format!("# {} · {}\n", input.project, input.space));
    }
    out.push(
        "You are in a projectash workspace: a folder of git worktrees, not a single repo.\n".into(),
    );
    if input.overview {
        out.push(
            "Read-only overview: real changes belong in a project: projectash new NAME REPO\n"
                .into(),
        );
    }
    out.join("\n")
}

/// The same for a briefing: there is no workspace, so say where the text came from instead.
fn briefing_intro(input: &ContextInput) -> String {
    format!(
        "<!-- Printed by projectash from {}; nothing was written. -->\n# {} · {} (briefing)\n\n\
         Read-only briefing from the shared brain. There is no projectash workspace here: work in the checkout your host gave you.\n",
        input.brain, input.project, input.space
    )
}

fn table(input: &ContextInput) -> String {
    let mut s = String::from("| Folder | Repo | Branch | Base |\n|---|---|---|---|\n");
    for r in &input.repos {
        let branch = if input.overview {
            "(detached)"
        } else {
            &r.branch
        };
        s.push_str(&format!(
            "| {}/ | {} | {} | {} |\n",
            r.folder, r.slug, branch, r.base
        ));
    }
    s
}

/// "Working with projectash" without a workspace: only commands that work from the brain alone.
fn briefing_working(input: &ContextInput, cmd: &str) -> String {
    let mut lines = vec!["## Working from this briefing".to_string()];
    lines.push("- Don't run `setup`, `new`, `open`, `main` or `sync` to get a workspace. The table is what the brain records: check your checkout's root, branch, HEAD and status yourself.".into());
    if !input.overview {
        lines.push(format!(
            "- State and next steps: `{cmd} resume {} --no-fetch`.",
            input.project
        ));
    }
    lines.push(format!("- Search by task with `{cmd} recall \"<words>\"`. `recall --path` needs a workspace: compare your files with the paths listed under Knowledge, and read the matching topics."));
    lines.push(
        "- Open only the relevant workflow's SKILL.md, at the path listed under Workflows.".into(),
    );
    lines.push(CHECK.into());
    lines.push("- Before committing, check `git config user.name` and `git config user.email` in your checkout. If they are unset or wrong, ask, then set them with `git config --local`, never `--global`.".into());
    lines.push("- Put decisions and verified findings in your handoff. `learn` commits to the brain: ask first, and never store secrets.".into());
    lines.push(ASK_FIRST.into());
    lines.join("\n") + "\n"
}

fn working(input: &ContextInput) -> String {
    if let Some(cmd) = &input.briefing {
        return briefing_working(input, cmd);
    }
    let mut lines = vec!["## Working with projectash".to_string()];
    if !input.overview {
        lines.push("- Start with `projectash resume --no-fetch`. Check `projectash board --no-fetch` before taking parallel work.".into());
    }
    lines.push(RECALL.into());
    lines.push("- Open only the relevant workflow's SKILL.md. Paths here start at the workspace root (`projectash path`). For help run `projectash guide agents`.".into());
    lines.push(CHECK.into());
    if !input.overview {
        lines.push("- Before handoff, record decisions with `projectash note --section decisions \"<choice and why>\"` and leave `projectash note \"<next step>\"` in `.projectash/notes.md`.".into());
        lines.push("- Save a verified, reusable finding once with `projectash learn --to repo:<name> \"<finding and evidence>\"`. Use project for local facts, space or global only when proven more broadly. Never store secrets.".into());
        lines.push(
            "- Code belongs in another repo? `projectash add <repo>`, then put it there.".into(),
        );
        if let Some(line) = space_repos_line(&input.space_repos) {
            lines.push(line);
        }
    }
    lines.push(RUN.into());
    lines.push(ASK_FIRST.into());
    lines.join("\n") + "\n"
}

/// Most repo names the "Working with projectash" section lists; the rest are one `repo ls` away.
const MAX_SPACE_REPOS: usize = 12;

fn space_repos_line(repos: &[Name]) -> Option<String> {
    if repos.is_empty() {
        return None;
    }
    let names: Vec<&str> = repos.iter().take(MAX_SPACE_REPOS).map(|n| &**n).collect();
    let rest = repos.len() - names.len();
    Some(if rest == 0 {
        format!("  Repos in this space: {}.", names.join(", "))
    } else {
        format!(
            "  Repos in this space: {} … and {rest} more (projectash repo ls).",
            names.join(", ")
        )
    })
}

const KNOWLEDGE_INTRO: &str = "Read the listed files on demand.\n";

/// The topic index, specific layer first: title, description, covered paths and the file to read.
/// `None` when no layer has a topic.
fn knowledge(layers: &[Layer]) -> Option<String> {
    let parts: Vec<String> = layers
        .iter()
        .rev()
        .filter(|l| !l.knowledge.is_empty())
        .map(|l| {
            let lines: Vec<String> = l.knowledge.iter().map(topic_line).collect();
            format!("### {}\n{}\n", l.id.heading(), lines.join("\n"))
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    Some(format!(
        "## Knowledge\n\n{KNOWLEDGE_INTRO}\n{}",
        parts.join("\n")
    ))
}

fn topic_line(t: &Topic) -> String {
    let desc = t.short_description();
    let mut s = if desc.is_empty() {
        format!("- {}", t.title)
    } else {
        format!("- {}: {desc}", t.title)
    };
    let covers: Vec<&str> = t.covers.iter().map(|c| c.text.as_str()).collect();
    if covers.is_empty() {
        s.push_str(&format!(" (read {})", t.path.display()));
    } else {
        s.push_str(&format!(
            " (covers {}; read {})",
            covers.join(", "),
            t.path.display()
        ));
    }
    s
}

fn push_section(out: &mut Vec<String>, heading: &str, parts: Vec<String>) {
    if !parts.is_empty() {
        out.push(format!("## {heading}\n"));
        out.extend(parts);
    }
}

/// `### <layer>` followed by the file, its title dropped and headings demoted under it.
/// `None` when nothing but a title is left. A fence left open at the end of the file is closed here,
/// so it can't swallow the rest of the render.
fn embed(id: &LayerId, doc: &Doc) -> Option<String> {
    let mut body = md::demote(&doc.text, 2);
    if let Some(close) = md::unclosed_fence(&doc.text) {
        body = format!("{}\n{close}", body.trim_end());
    }
    let body = body.trim();
    (!body.is_empty()).then(|| format!("### {}\n{}\n", id.heading(), body))
}

fn reference(doc: &Doc) -> String {
    let sections = md::h2_headings(&doc.text);
    let shown: Vec<&str> = sections
        .iter()
        .take(MAX_SECTIONS)
        .map(String::as_str)
        .collect();
    let more = sections.len() - shown.len();
    if shown.is_empty() {
        format!("See {}", doc.path.display())
    } else if more > 0 {
        format!(
            "See {} (sections: {}, … and {more} more)",
            doc.path.display(),
            shown.join(", ")
        )
    } else {
        format!(
            "See {} (sections: {})",
            doc.path.display(),
            shown.join(", ")
        )
    }
}

fn workflow_line(wf: &Workflow, input: &ContextInput) -> String {
    // The skill links exist only in a workspace; a briefing points at the source.
    let at = if input.briefing.is_some() {
        format!("read {}", wf.dir.join("SKILL.md").display())
    } else {
        let dir = input.skills_dir.trim_end_matches('/');
        format!("skill: {dir}/{}", wf.name)
    };
    let desc = wf.description.trim();
    if desc.is_empty() {
        format!("- `{}` ({at})", wf.name)
    } else {
        format!("- `{}`: {desc} ({at})", wf.name)
    }
}

/// Workflows from every layer by name; a later (more specific) layer wins and records whom it shadowed.
fn winning_workflows(layers: &[Layer]) -> Vec<WinningWorkflow> {
    let mut won: Vec<WinningWorkflow> = Vec::new();
    for l in layers {
        for wf in &l.workflows {
            match won.iter_mut().find(|w| w.wf.name == wf.name) {
                Some(w) => {
                    let beaten = std::mem::replace(&mut w.layer, l.id.clone());
                    w.overrides.push(beaten);
                    w.wf = wf.clone();
                }
                None => won.push(WinningWorkflow {
                    wf: wf.clone(),
                    layer: l.id.clone(),
                    overrides: Vec::new(),
                }),
            }
        }
    }
    won.sort_by(|a, b| a.wf.name.cmp(&b.wf.name));
    won
}

fn report(layers: &[Layer], referenced: &[bool]) -> Vec<Explain> {
    let mut rows = Vec::new();
    for (i, l) in layers.iter().enumerate() {
        let parts = [
            ("rules", &l.rules, true),
            ("learnings", &l.learnings, !referenced[i]),
        ];
        for (part, doc, inlined) in parts {
            if let Some(d) = doc {
                rows.push(Explain {
                    layer: l.id.clone(),
                    part: part.into(),
                    path: d.path.clone(),
                    size: d.text.len() as u64,
                    inlined,
                });
            }
        }
    }
    rows
}

/// `owner/repo` from a remote URL: scp-like `git@host:o/r`, `ssh://`, `https://` and `file://` URLs
/// (last two path segments, `.git` dropped). Anything else gives its last path segment.
pub fn repo_slug(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    let u = u.strip_suffix(".git").unwrap_or(u);
    let path = match u.split_once("://") {
        Some((_, rest)) => rest.split_once('/').map(|(_, p)| p),
        None => u
            .split_once(':')
            .filter(|(host, _)| !host.is_empty() && !host.contains('/'))
            .map(|(_, p)| p),
    };
    let segs: Vec<&str> = path
        .unwrap_or(u)
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    match (path, segs.len()) {
        (_, 0) => u.to_string(),
        (Some(_), n) if n >= 2 => segs[n - 2..].join("/"),
        (_, n) => segs[n - 1].to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn doc(path: &str, text: &str) -> Option<Doc> {
        Some(Doc {
            path: PathBuf::from(path),
            text: text.into(),
        })
    }

    fn wf(name: &str, desc: &str, dir: &str) -> Workflow {
        Workflow {
            name: name.into(),
            description: desc.into(),
            dir: PathBuf::from(dir),
        }
    }

    fn layer(id: LayerId) -> Layer {
        Layer {
            id,
            rules: None,
            learnings: None,
            workflows: Vec::new(),
            knowledge: Vec::new(),
        }
    }

    fn topic(path: &str, text: &str, repo: Option<&str>) -> Topic {
        Topic::parse(PathBuf::from(path), text, repo)
    }

    fn row(folder: &str, slug: &str, branch: &str) -> RepoRow {
        RepoRow {
            folder: folder.into(),
            slug: slug.into(),
            branch: branch.into(),
            base: "main".into(),
        }
    }

    fn full_layers() -> Vec<Layer> {
        let b = "/home/me/projectash";
        vec![
            Layer {
                rules: doc(
                    &format!("{b}/global/rules.md"),
                    "# Global rules\n\n- Never commit secrets.\n- Prefer small PRs.\n",
                ),
                learnings: doc(
                    &format!("{b}/global/learnings.md"),
                    "# Learnings\n\n## Git\n- `git worktree prune` fixes stale worktree errors.\n\n## Rust\n- Run `cargo fmt` before committing.\n",
                ),
                workflows: vec![
                    wf(
                        "wrap-up",
                        "end-of-session notes and learnings",
                        &format!("{b}/global/workflows/wrap-up"),
                    ),
                    wf(
                        "review",
                        "review a branch",
                        &format!("{b}/global/workflows/review"),
                    ),
                ],
                ..layer(LayerId::Global)
            },
            Layer {
                rules: doc(
                    &format!("{b}/spaces/artcraft/rules.md"),
                    "Shared code goes in craft-libs, never copied into an app.\n",
                ),
                learnings: doc(
                    &format!("{b}/spaces/artcraft/learnings.md"),
                    "## Builds\n- Apps pin craft-libs by git rev; bump the rev after merging a lib change.\n",
                ),
                ..layer(LayerId::Space(name("artcraft")))
            },
            Layer {
                rules: doc(
                    &format!("{b}/spaces/artcraft/repos/effectcraft/rules.md"),
                    "# effectcraft\n\n## Testing\n- Snapshot tests: `cargo insta review`.\n",
                ),
                learnings: doc(
                    &format!("{b}/spaces/artcraft/repos/effectcraft/learnings.md"),
                    "- Metal shaders recompile on first run; the first frame is slow.\n",
                ),
                workflows: vec![wf(
                    "review",
                    "review with effectcraft's perf checklist",
                    &format!("{b}/spaces/artcraft/repos/effectcraft/workflows/review"),
                )],
                ..layer(LayerId::Repo(name("effectcraft")))
            },
            Layer {
                learnings: doc(
                    &format!("{b}/spaces/artcraft/repos/craft-libs/learnings.md"),
                    "- `VideoEncoder` is not Send; keep it on the encode thread.\n",
                ),
                ..layer(LayerId::Repo(name("craft-libs")))
            },
            Layer {
                rules: doc(
                    &format!("{b}/spaces/artcraft/projects/hardware-encoding/rules.md"),
                    "- Target macOS 14+ only (VideoToolbox).\n\n# Bench\n````sh\ncargo bench\n```\n",
                ),
                learnings: doc(
                    &format!("{b}/spaces/artcraft/projects/hardware-encoding/notes.md"),
                    "- [2026-12-01] HEVC needs the main10 profile for HDR.\n",
                ),
                workflows: vec![wf(
                    "bench",
                    "",
                    &format!("{b}/spaces/artcraft/projects/hardware-encoding/workflows/bench"),
                )],
                ..layer(LayerId::Project)
            },
        ]
    }

    fn full_input() -> ContextInput {
        ContextInput {
            project: "hardware-encoding".into(),
            space: "artcraft".into(),
            brain: "~/projectash".into(),
            repos: vec![
                row("craft-libs", "storytold/craft-libs", "hardware-encoding"),
                row("effectcraft", "storytold/effectcraft", "hardware-encoding"),
            ],
            space_repos: vec![
                name("craft-libs"),
                name("effectcraft"),
                name("filmcraft"),
                name("vectorcraft"),
            ],
            layers: full_layers(),
            skills_dir: ".claude/skills".into(),
            budget_bytes: 48 * 1024,
            overview: false,
            briefing: None,
        }
    }

    #[test]
    fn space_repos_truncated_after_twelve() {
        let many: Vec<Name> = (1..=20).map(|i| name(&format!("r{i:02}"))).collect();
        let line = space_repos_line(&many).unwrap();
        assert_eq!(
            line,
            "  Repos in this space: r01, r02, r03, r04, r05, r06, r07, r08, r09, r10, r11, r12 \
             … and 8 more (projectash repo ls)."
        );
        let few: Vec<Name> = ["a", "b", "c", "d", "e"].iter().map(|n| name(n)).collect();
        assert_eq!(
            space_repos_line(&few).unwrap(),
            "  Repos in this space: a, b, c, d, e."
        );
        assert_eq!(space_repos_line(&[]), None);
        let mut input = full_input();
        input.space_repos = many;
        assert!(
            render(&input)
                .text
                .contains("… and 8 more (projectash repo ls).")
        );
    }

    #[test]
    fn render_full_snapshot() {
        let r = render(&full_input());
        insta::assert_snapshot!(r.text);
        assert!(r.report.iter().all(|e| e.inlined));
    }

    #[test]
    fn render_overview_snapshot() {
        let mut input = full_input();
        input.project = "main".into();
        input.overview = true;
        input.layers.pop();
        input.repos = vec![
            row("craft-libs", "storytold/craft-libs", "ignored"),
            row("effectcraft", "storytold/effectcraft", "ignored"),
        ];
        let r = render(&input);
        insta::assert_snapshot!(r.text);
        assert!(!r.text.contains("ignored"));
        assert!(!r.text.contains("### Project"));
    }

    #[test]
    fn render_briefing_snapshot() {
        let mut input = full_input();
        input.briefing = Some("projectash -i main -s artcraft".into());
        insta::assert_snapshot!(render(&input).text);
    }

    #[test]
    fn empty_sections_omitted() {
        let mut input = full_input();
        input.layers = vec![
            Layer {
                rules: doc("/b/global/rules.md", "# Only a title\n\n"),
                ..layer(LayerId::Global)
            },
            layer(LayerId::Project),
        ];
        let t = render(&input).text;
        assert!(!t.contains("## Rules"));
        assert!(!t.contains("## Learnings"));
        assert!(!t.contains("## Workflows"));
        assert!(t.contains("## Working with projectash"));
        assert!(t.ends_with("`doctor --fix --trust-hooks`.\n"));
    }

    #[test]
    fn learnings_order_specific_first() {
        let t = render(&full_input()).text;
        let learn = &t[t.find("## Learnings").unwrap()..];
        let at = |h: &str| learn.find(&format!("### {h}\n")).unwrap();
        assert!(at("Project") < at("Repo: craft-libs"));
        assert!(at("Repo: craft-libs") < at("Repo: effectcraft"));
        assert!(at("Repo: effectcraft") < at("Space: artcraft"));
        assert!(at("Space: artcraft") < at("Global"));
        let rules = &t[t.find("## Rules").unwrap()..t.find("## Learnings").unwrap()];
        let at = |h: &str| rules.find(&format!("### {h}\n")).unwrap();
        assert!(at("Global") < at("Space: artcraft"));
        assert!(at("Space: artcraft") < at("Repo: effectcraft"));
        assert!(at("Repo: effectcraft") < at("Project"));
    }

    #[test]
    fn workflow_specific_wins_and_reports_override() {
        let r = render(&full_input());
        let names: Vec<&str> = r.workflows.iter().map(|w| w.wf.name.as_str()).collect();
        assert_eq!(names, ["bench", "review", "wrap-up"]);
        let review = &r.workflows[1];
        assert_eq!(review.layer, LayerId::Repo(name("effectcraft")));
        assert_eq!(review.overrides, [LayerId::Global]);
        assert!(
            review
                .wf
                .dir
                .ends_with("repos/effectcraft/workflows/review")
        );
        assert!(r.workflows[2].overrides.is_empty());
        assert!(r.text.contains(
            "- `review`: review with effectcraft's perf checklist (skill: .claude/skills/review)"
        ));
        assert!(!r.text.contains("review a branch"));
    }

    #[test]
    fn budget_references_global_then_space() {
        let input = full_input();
        let full = render(&input).text.len();
        let global = "See /home/me/projectash/global/learnings.md (sections: Git, Rust)";
        let space = "See /home/me/projectash/spaces/artcraft/learnings.md (sections: Builds)";

        let mut tight = input.clone();
        tight.budget_bytes = full - 1;
        let r = render(&tight);
        assert!(r.text.contains(&format!("### Global\n{global}\n")));
        assert!(!r.text.contains(space));
        assert!(r.text.contains("bump the rev"));
        let inlined = |r: &Rendered, layer: &str| {
            r.report
                .iter()
                .find(|e| e.layer.heading() == layer && e.part == "learnings")
                .unwrap()
                .inlined
        };
        assert!(!inlined(&r, "Global"));
        assert!(inlined(&r, "Space: artcraft"));

        tight.budget_bytes = 100;
        let r = render(&tight);
        assert!(r.text.contains(global));
        assert!(r.text.contains(space));
        assert!(!inlined(&r, "Space: artcraft"));
        assert!(inlined(&r, "Repo: effectcraft"));
        assert!(inlined(&r, "Project"));
        assert!(r.text.contains("Never commit secrets"));
        assert!(r.text.contains("main10 profile"));
        assert!(
            r.report
                .iter()
                .filter(|e| e.part == "rules")
                .all(|e| e.inlined)
        );
    }

    #[test]
    fn long_learnings_referenced_in_every_layer() {
        let mut input = full_input();
        let marks = ["GLOBAL", "SPACE", "EFFECT", "CRAFT", "PROJECT"];
        for (l, mark) in input.layers.iter_mut().zip(marks) {
            let lines = format!("- {mark}-BODY detail line\n").repeat(120);
            let body = format!("## Notes\n{lines}");
            l.learnings = doc(&format!("/home/me/projectash/{mark}/learnings.md"), &body);
        }
        input.budget_bytes = 1024 * 1024;
        let r = render(&input);
        for (l, mark) in input.layers.iter().zip(marks) {
            assert!(
                !r.text.contains(&format!("{mark}-BODY")),
                "{mark} body should be referenced:\n{}",
                r.text
            );
            let path = l.learnings.as_ref().unwrap().path.display();
            assert!(
                r.text.contains(&format!(
                    "### {}\nSee {path} (sections: Notes)\n",
                    l.id.heading()
                )),
                "{mark}:\n{}",
                r.text
            );
        }
        for rule in [
            "Never commit secrets",
            "Shared code goes in craft-libs",
            "Snapshot tests",
            "Target macOS 14+",
        ] {
            assert!(r.text.contains(rule), "{rule}\n{}", r.text);
        }
        for e in &r.report {
            assert_eq!(
                e.inlined,
                e.part == "rules",
                "{} {}",
                e.layer.heading(),
                e.part
            );
        }
        let learn = &r.text[r.text.find("## Learnings").unwrap()..];
        let at = |h: &str| learn.find(&format!("### {h}\n")).unwrap();
        assert!(at("Project") < at("Repo: craft-libs"));
        assert!(at("Repo: craft-libs") < at("Repo: effectcraft"));
        assert!(at("Repo: effectcraft") < at("Space: artcraft"));
        assert!(at("Space: artcraft") < at("Global"));
    }

    #[test]
    fn reference_caps_heading_list() {
        let mut body = String::from("# T\n");
        for i in 1..=12 {
            body.push_str(&format!(
                "## Section {i}\n- body line for section {i} padded out\n"
            ));
        }
        body.push_str(&"- filler line\n".repeat(150));
        assert!(body.len() > INLINE_MAX);
        let mut input = full_input();
        input.layers = vec![Layer {
            learnings: doc("/b/global/learnings.md", &body),
            ..layer(LayerId::Global)
        }];
        let r = render(&input);
        assert!(
            r.text.contains(
                "See /b/global/learnings.md (sections: Section 1, Section 2, Section 3, Section 4, \
                 Section 5, Section 6, Section 7, Section 8, … and 4 more)"
            ),
            "{}",
            r.text
        );
        assert!(!r.text.contains("Section 9"));
        assert!(!r.text.contains("body line for section"));
        let plain = Doc {
            path: PathBuf::from("/b/x.md"),
            text: "just lines\n".into(),
        };
        assert_eq!(reference(&plain), "See /b/x.md");
    }

    #[test]
    fn unicode_learnings_referenced_and_short_kept_intact() {
        let long_body = format!(
            "## 日本語の見出し\n{}\n",
            "- 学びの詳細な行をここに書く。\n".repeat(100)
        );
        assert!(long_body.len() > INLINE_MAX);
        let mut input = full_input();
        input.budget_bytes = 1;
        input.layers = vec![
            Layer {
                learnings: doc("/b/global/learnings.md", &long_body),
                ..layer(LayerId::Global)
            },
            Layer {
                learnings: doc("/b/project/notes.md", "## メモ\n- 短い学び ✓\n"),
                ..layer(LayerId::Project)
            },
        ];
        let r = render(&input);
        assert!(!r.text.contains("学びの詳細な行"), "{}", r.text);
        assert!(
            r.text
                .contains("See /b/global/learnings.md (sections: 日本語の見出し)"),
            "{}",
            r.text
        );
        assert!(r.text.contains("#### メモ\n- 短い学び ✓\n"), "{}", r.text);
        let e = r
            .report
            .iter()
            .find(|e| e.part == "learnings" && e.layer == LayerId::Global)
            .unwrap();
        assert!(!e.inlined);
        assert_eq!(e.size, long_body.len() as u64);
        let short = r
            .report
            .iter()
            .find(|e| e.part == "learnings" && e.layer == LayerId::Project)
            .unwrap();
        assert!(
            short.inlined,
            "short unicode doc kept over a longer reference"
        );
    }

    #[test]
    fn short_learnings_stay_inline_when_reference_is_longer() {
        let mut input = full_input();
        input.budget_bytes = 1;
        input.layers = vec![
            Layer {
                rules: doc("/b/global/rules.md", "- RULE\n"),
                learnings: doc("/b/global/learnings.md", "- tiny\n"),
                ..layer(LayerId::Global)
            },
            Layer {
                learnings: doc("/b/project/notes.md", "- tiny project\n"),
                ..layer(LayerId::Project)
            },
        ];
        let r = render(&input);
        assert!(r.text.contains("- tiny\n"), "{}", r.text);
        assert!(r.text.contains("- tiny project\n"), "{}", r.text);
        assert!(r.text.contains("- RULE\n"), "{}", r.text);
        assert!(r.report.iter().all(|e| e.inlined), "{:?}", r.report);
    }

    #[test]
    fn budget_spends_general_to_specific() {
        let mut input = full_input();
        input.budget_bytes = usize::MAX;
        let tags = [
            ("global", "Global"),
            ("space", "Space: artcraft"),
            ("repo-effectcraft", "Repo: effectcraft"),
            ("repo-craft-libs", "Repo: craft-libs"),
            ("project", "Project"),
        ];
        for (l, (tag, _)) in input.layers.iter_mut().zip(tags) {
            let body = format!(
                "## One\n- {tag} {}\n## Two\n- {tag} tail\n",
                "advice ".repeat(30)
            );
            l.learnings = doc(&format!("/home/me/projectash/{tag}/learnings.md"), &body);
        }
        let mut budget = render(&input).text.len();
        let mut expect: Vec<&str> = Vec::new();
        for (_, heading) in tags {
            budget -= 1;
            input.budget_bytes = budget;
            let r = render(&input);
            expect.push(heading);
            let referenced: Vec<String> = r
                .report
                .iter()
                .filter(|e| e.part == "learnings" && !e.inlined)
                .map(|e| e.layer.heading())
                .collect();
            assert_eq!(referenced, expect, "budget {budget}");
            budget = r.text.len();
        }
        let r = render(&input);
        for rule in [
            "Never commit secrets",
            "Shared code goes in craft-libs",
            "Snapshot tests",
            "Target macOS 14+",
        ] {
            assert!(r.text.contains(rule), "{rule}\n{}", r.text);
        }
        assert!(
            r.report
                .iter()
                .filter(|e| e.part == "rules")
                .all(|e| e.inlined)
        );
    }

    #[test]
    fn report_lists_every_file_with_size() {
        let r = render(&full_input());
        let rows: Vec<(String, &str, u64)> = r
            .report
            .iter()
            .map(|e| (e.layer.heading(), e.part.as_str(), e.size))
            .collect();
        let expect = |l: &Layer, part: &str| {
            let d = if part == "rules" {
                &l.rules
            } else {
                &l.learnings
            };
            d.as_ref().map(|d| (l.id.heading(), d.text.len() as u64))
        };
        let layers = full_layers();
        let mut want = Vec::new();
        for l in &layers {
            for part in ["rules", "learnings"] {
                if let Some((h, n)) = expect(l, part) {
                    want.push((h, part, n));
                }
            }
        }
        assert_eq!(rows, want);
        assert_eq!(rows.len(), 9);
        assert!(r.report[0].path.ends_with("global/rules.md"));
    }

    #[test]
    fn embedded_headings_demoted() {
        let t = render(&full_input()).text;
        assert!(t.contains("#### Testing\n"));
        assert!(t.contains("#### Git\n"));
        assert!(!t.contains("Global rules"));
        assert!(!t.contains("# effectcraft\n"));
        let mut input = full_input();
        input.layers = vec![Layer {
            rules: doc(
                "/b/r.md",
                "# T\n\n# Second\n#### Deep\n```md\n## fenced\n```\n",
            ),
            ..layer(LayerId::Global)
        }];
        let t = render(&input).text;
        assert!(t.contains("### Global\n#### Second\n###### Deep\n```md\n## fenced\n```\n"));
    }

    #[test]
    fn unclosed_fence_closed_at_layer_end() {
        let t = render(&full_input()).text;
        assert!(
            t.contains("#### Bench\n````sh\ncargo bench\n```\n````\n"),
            "{t}"
        );
        assert_eq!(
            md::h2_headings(&t).last().map(String::as_str),
            Some("Workflows")
        );
        let learn = md::section_body(&t, "Learnings").unwrap();
        assert!(learn.contains("### Project\n"), "{learn}");
    }

    fn with_topics() -> ContextInput {
        let b = "/home/me/projectash";
        let mut input = full_input();
        input.layers[0].knowledge = vec![topic(
            &format!("{b}/global/knowledge/git.md"),
            "---\ntitle: Git hygiene\ndescription: Rebase, never merge main into a branch\n---\nlong body: SECRET-BODY\n",
            None,
        )];
        input.layers[2].knowledge = vec![
            topic(
                &format!("{b}/spaces/artcraft/repos/effectcraft/knowledge/encode.md"),
                "---\ntitle: Video encoding\ndescription: How the encode pipeline is wired\npaths: src/encode/, src/hdr\n---\nbody: SECRET-BODY\n",
                Some("effectcraft"),
            ),
            topic(
                &format!("{b}/spaces/artcraft/repos/effectcraft/knowledge/stale.md"),
                "# Stale\n",
                Some("effectcraft"),
            ),
        ];
        input
    }

    #[test]
    fn knowledge_index_snapshot() {
        let r = render(&with_topics());
        let k = &r.text[r.text.find("## Knowledge").unwrap()..r.text.find("## Workflows").unwrap()];
        insta::assert_snapshot!(k);
        assert!(!r.text.contains("SECRET-BODY"));
        assert_eq!(r.topics.len(), 3);
        assert_eq!(r.topics[0].0, LayerId::Global);
        assert!(r.topics[2].1.problems[0].starts_with("no description"));
        // Rules and learnings are unchanged by topics.
        let plain = render(&full_input()).text;
        assert!(!plain.contains("## Knowledge"));
        let before = |t: &str| t[..t.find("## Workflows").unwrap()].to_string();
        assert!(before(&r.text).starts_with(&before(&plain)));
    }

    #[test]
    fn knowledge_never_displaces_rules_under_budget() {
        let mut input = with_topics();
        input.budget_bytes = 100;
        let r = render(&input);
        assert!(r.text.contains("Never commit secrets"));
        assert!(
            r.text
                .contains("- Video encoding: How the encode pipeline is wired")
        );
        assert!(
            r.report
                .iter()
                .filter(|e| e.part == "rules")
                .all(|e| e.inlined)
        );
    }

    #[test]
    fn repo_slug_table() {
        for (url, want) in [
            (
                "git@github.com:storytold/effectcraft.git",
                "storytold/effectcraft",
            ),
            (
                "git@github.com:storytold/effectcraft",
                "storytold/effectcraft",
            ),
            (
                "https://github.com/storytold/effectcraft.git",
                "storytold/effectcraft",
            ),
            (
                "https://github.com/storytold/effectcraft",
                "storytold/effectcraft",
            ),
            (
                "https://github.com/storytold/effectcraft/",
                "storytold/effectcraft",
            ),
            (
                "ssh://git@github.com/storytold/effectcraft.git",
                "storytold/effectcraft",
            ),
            (
                "ssh://git@host.example:2222/storytold/effectcraft.git",
                "storytold/effectcraft",
            ),
            ("file:///tmp/remotes/me/libs.git", "me/libs"),
            ("file:///libs.git", "libs"),
            ("/srv/git/libs.git", "libs"),
            ("libs", "libs"),
        ] {
            assert_eq!(repo_slug(url), want, "{url}");
        }
    }
}
