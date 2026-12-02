//! `recall`: a hand-written brain (global, space, repo, projects, archive), searched from a workspace.

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;

struct Fx {
    env: Env,
    brain: PathBuf,
    ws: PathBuf,
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// No headings in most files, so only line hits show (section hits are covered by their own test).
/// `init`, space `demo` with repo memory for `libs`, project `fix-x` (located, via its workspace) and `other-y`.
fn setup() -> Fx {
    let env = Env::new();
    env.run(&["init"]);
    let brain = env.home.join("projectash").canonicalize().unwrap();
    let code = env.root.join("code/demo");
    fs::create_dir_all(&code).unwrap();
    let space = brain.join("spaces/demo");
    write(
        &space.join("space.toml"),
        &format!(
            "root = \"{}\"\nowner = \"me\"\n\n[repos.libs]\nurl = \"git@github.com:me/libs.git\"\ndefault = \"main\"\n",
            code.display()
        ),
    );
    let p = space.join("projects/fix-x");
    write(
        &p.join("project.toml"),
        "name = \"fix-x\"\ncreated = \"2026-03-01\"\nblueprint = \"fix\"\n\n[repos.libs]\nbase = \"main\"\nbranch = \"fix-x\"\n",
    );
    write(
        &p.join("notes.md"),
        "- blur kernel needs premultiplied alpha\n",
    );
    write(
        &space.join("projects/other-y/notes.md"),
        "- blur kernel is slow in other-y\n",
    );
    write(
        &brain.join("global/learnings.md"),
        "- blur kernel ignores gamma\n",
    );
    write(
        &space.join("rules.md"),
        "- blur kernel tests run on metal\n",
    );
    write(
        &space.join("repos/libs/learnings.md"),
        "- blur kernel lives in libs/fx\n",
    );
    let ws = code.join("work/fix-x");
    write(
        &ws.join(".projectash/workspace.toml"),
        "instance = \"main\"\nspace = \"demo\"\nproject = \"fix-x\"\n",
    );
    Fx { env, brain, ws }
}

impl Fx {
    fn recall(&self, args: &[&str]) -> String {
        let ws = self.ws.display().to_string();
        let mut all = vec!["-C", ws.as_str(), "recall"];
        all.extend(args);
        self.env.run(&all)
    }

    /// The (layer, path:line) of each hit row, without the trailing `→` line.
    fn rows(&self, args: &[&str]) -> Vec<(String, String)> {
        self.recall(args)
            .lines()
            .filter(|l| !l.starts_with('→') && *l != "no hits")
            .map(|l| {
                let mut w = l.split_whitespace();
                (w.next().unwrap().to_string(), w.next().unwrap().to_string())
            })
            .collect()
    }
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn recall_ranks_project_before_global() {
    let fx = setup();
    assert_eq!(
        fx.rows(&["blur", "kernel"]),
        pairs(&[
            ("project", "spaces/demo/projects/fix-x/notes.md:1"),
            ("repo:libs", "spaces/demo/repos/libs/learnings.md:1"),
            ("space:demo", "spaces/demo/rules.md:1"),
            ("global", "global/learnings.md:1"),
            ("project:other-y", "spaces/demo/projects/other-y/notes.md:1"),
        ])
    );
}

#[test]
fn recall_matches_words_across_section() {
    let fx = setup();
    write(
        &fx.brain.join("global/rules.md"),
        "# Rules\n## Encoding\n- use ffmpeg\n- prefer hardware\n## Other\n- hardware\n",
    );
    assert_eq!(
        fx.rows(&["FFMPEG", "hardware"]),
        pairs(&[("global", "global/rules.md:2")])
    );
}

#[test]
fn recall_archive_flag() {
    let fx = setup();
    write(
        &fx.brain
            .join("spaces/demo/projects/_archive/2026-01-02-old/notes.md"),
        "- zebra stripes come from dithering\n",
    );
    let out = fx.recall(&["zebra"]);
    assert!(out.contains("→ projectash recall --archive zebra"), "{out}");
    assert_eq!(
        fx.rows(&["--archive", "zebra"]),
        pairs(&[(
            "archive",
            "spaces/demo/projects/_archive/2026-01-02-old/notes.md:1"
        )])
    );
    let out = fx.recall(&["--archive", "zebra"]);
    assert!(out.ends_with("→ projectash log --project old\n"), "{out}");
}

#[test]
fn recall_scope_repo() {
    let fx = setup();
    assert_eq!(
        fx.rows(&["--scope", "repo:libs", "blur"]),
        pairs(&[("repo:libs", "spaces/demo/repos/libs/learnings.md:1")])
    );
}

#[test]
fn recall_json() {
    let fx = setup();
    let ws = fx.ws.display().to_string();
    let out = fx
        .env
        .run(&["-C", &ws, "--json", "recall", "--scope", "global", "gamma"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"hits": [{
            "layer": "global",
            "path": "global/learnings.md",
            "line": 1,
            "text": "- blur kernel ignores gamma",
        }], "next": "projectash recall --archive gamma"})
    );
}

#[test]
fn recall_limit_n() {
    let fx = setup();
    assert_eq!(
        fx.rows(&["-n", "2", "blur"]),
        pairs(&[
            ("project", "spaces/demo/projects/fix-x/notes.md:1"),
            ("repo:libs", "spaces/demo/repos/libs/learnings.md:1"),
        ])
    );
}

#[test]
fn recall_workflow_description() {
    let fx = setup();
    write(
        &fx.brain.join("spaces/demo/workflows/ship-it/SKILL.md"),
        "---\nname: ship-it\ndescription: Release a tagged build\n---\n\n# Ship\n- tagged build steps\n",
    );
    assert_eq!(
        fx.rows(&["tagged", "build"]),
        pairs(&[("space:demo", "spaces/demo/workflows/ship-it/SKILL.md:3")])
    );
}

#[test]
fn recall_no_hits_suggests_archive() {
    let fx = setup();
    let out = fx.recall(&["nothing", "here"]);
    assert!(out.contains("no hits"), "{out}");
    assert!(
        out.contains("→ projectash recall --archive nothing here"),
        "{out}"
    );
    let out = fx.recall(&["--archive", "xyzzy"]);
    assert!(out.ends_with("no hits\n→ projectash log\n"), "{out}");
}

#[test]
fn recall_hits_end_with_next() {
    let fx = setup();
    let out = fx.recall(&["blur", "kernel"]);
    assert!(
        out.ends_with("→ projectash recall --archive blur kernel\n"),
        "{out}"
    );
}
