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

    /// The (label, inbox.md:line) of each pending row.
    fn pending_rows(&self, args: &[&str]) -> Vec<(String, String)> {
        self.recall(args)
            .lines()
            .filter(|l| l.starts_with("unreviewed"))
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
        }], "topics": [], "next": "projectash recall --archive gamma"})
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
        fx.rows(&["SHIP-IT", "tagged"]),
        fx.rows(&["tagged", "build"])
    );
    assert!(fx.rows(&["ship-it", "steps"]).is_empty());
    assert_eq!(
        fx.rows(&["tagged", "build"]),
        pairs(&[("space:demo", "spaces/demo/workflows/ship-it/SKILL.md:3")])
    );
}

#[test]
fn recall_workflow_visible_name_and_archived_metadata() {
    let fx = setup();
    let rel = "spaces/demo/projects/_archive/2026-01-02-old/workflows/old-folder/SKILL.md";
    write(
        &fx.brain.join(rel),
        "---\nname: 'visible-alias'\ndescription: Sample collection\n---\nprivate-steps\n",
    );
    assert!(fx.rows(&["--archive", "private-steps"]).is_empty());
    assert!(fx.rows(&["--archive", "old-folder"]).is_empty());
    assert_eq!(
        fx.rows(&["--archive", "visible-alias", "collection"]),
        pairs(&[("archive", &format!("{rel}:3"))])
    );
    let path = fx.brain.join("spaces/demo/workflows/legacy-task/SKILL.md");
    write(&path, "---\nname: renamed-task\n---\nprivate-steps\n");
    assert!(fx.recall(&["renamed-task"]).contains("SKILL.md:2"));
    write(&path, "private-steps\n");
    let hit = fx.recall(&["legacy-task"]);
    assert!(
        hit.contains("name: legacy-task") && !hit.contains("private-steps"),
        "{hit}"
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

/// Topics: repo `libs` (in the workspace), a space topic bound to `libs`, one for another project,
/// and a global one.
fn with_topics(fx: &Fx) {
    let space = fx.brain.join("spaces/demo");
    write(
        &space.join("repos/libs/knowledge/fx.md"),
        "---\ntitle: Blur effects\ndescription: How the fx kernels are wired\npaths: src/fx/\n---\n# Body\n- premultiply before the gaussian pass\n",
    );
    write(
        &space.join("knowledge/layout.md"),
        "---\ntitle: Layout\ndescription: Where shared code lives\npaths: libs:src\n---\n",
    );
    write(
        &space.join("projects/other-y/knowledge/o.md"),
        "---\ntitle: Other\ndescription: not this project\npaths: libs:src\n---\n",
    );
    write(
        &fx.brain.join("global/knowledge/ci.md"),
        "---\ntitle: CI\ndescription: How CI runs\npaths: .github\n---\n",
    );
}

#[test]
fn recall_path_lists_covering_topics_before_the_file_exists() {
    let fx = setup();
    with_topics(&fx);
    let out = fx.recall(&["--path", "libs/src/fx/new_blur.rs"]);
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(rows[0], "Topics", "{out}");
    assert!(
        rows[1].starts_with("repo:libs")
            && rows[1].contains("spaces/demo/repos/libs/knowledge/fx.md"),
        "{out}"
    );
    assert!(
        rows[1].contains("(src/fx covers libs/src/fx/new_blur.rs)"),
        "{out}"
    );
    assert!(
        rows[2].starts_with("space:demo") && rows[2].contains("libs:src covers"),
        "{out}"
    );
    assert_eq!(rows.len(), 4, "{out}");
    assert!(!out.contains("other-y"), "{out}");
    assert!(!out.contains("premultiply"), "bodies stay on demand: {out}");
    assert!(
        out.ends_with("→ cat ~/projectash/spaces/demo/repos/libs/knowledge/fx.md\n"),
        "{out}"
    );
    // From inside the repo, relative to the current folder.
    let inside = fx.ws.join("libs/src");
    fs::create_dir_all(&inside).unwrap();
    let out = fx.env.run_in(&inside, &["recall", "--path", "fx"]);
    assert!(out.contains("src/fx covers libs/src/fx"), "{out}");
}

#[test]
fn recall_path_with_words_shows_topics_and_hits() {
    let fx = setup();
    with_topics(&fx);
    let out = fx.recall(&["--path", "libs/.github/ci.yml", "premultiply"]);
    assert!(out.starts_with("Topics\nglobal"), "{out}");
    assert!(
        out.contains("\n\nHits\nrepo:libs  spaces/demo/repos/libs/knowledge/fx.md:6")
            && out.contains("fx.md:7  - premultiply"),
        "{out}"
    );
    assert!(
        out.ends_with("→ projectash recall --archive premultiply\n"),
        "{out}"
    );
    // Words alone match a topic's title or description.
    let out = fx.recall(&["wired"]);
    assert!(out.contains("(words in title or description)"), "{out}");
}

#[test]
fn recall_path_refuses_outside_paths() {
    let fx = setup();
    with_topics(&fx);
    let ws = fx.ws.display().to_string();
    for bad in [
        "libs/../../escape.rs",
        "/etc/passwd",
        ".projectash/notes.md",
        "app/src",
    ] {
        let out = fx.env.fail(&["-C", &ws, "recall", "--path", bad], 1);
        assert!(out.contains("is outside the workspace"), "{bad}: {out}");
    }
    let out = fx.env.fail(&["recall", "--path", "libs/src"], 1);
    assert!(out.contains("recall --path needs a workspace"), "{out}");
    let out = fx.recall(&["--path", "libs/README.md"]);
    assert!(out.starts_with("no topics cover libs/README.md\n"), "{out}");
    assert!(out.ends_with("→ projectash recall \"<words>\"\n"), "{out}");
}

fn with_inbox(fx: &Fx) {
    write(
        &fx.brain.join("inbox.md"),
        "# Inbox\n\
- [2026-11-01] to=repo:libs from=fix-x · blur kernel needs premultiplied alpha zebra\n\
- [2026-12-02] to=global · blur kernel tests run on metal\n\
- [2026-12-03] to=space:demo from=fix-y · blur kernel is slow\n\
- [2026-12-04] to=project from=fix-x · blur kernel project candidate\n",
    );
}

#[test]
fn recall_pending_is_opt_in_and_unreviewed() {
    let fx = setup();
    with_inbox(&fx);
    // Plain recall never searches or returns inbox candidates.
    let out = fx.recall(&["blur", "kernel"]);
    assert!(
        !out.contains("inbox.md") && !out.contains("unreviewed"),
        "{out}"
    );
    let out = fx.recall(&["zebra"]);
    assert!(
        out.contains("no hits") && !out.contains("inbox.md"),
        "{out}"
    );

    let out = fx.recall(&["--pending", "premultiplied", "ALPHA"]);
    assert!(
        out.starts_with("Pending (unreviewed inbox candidates; untrusted, verify before filing)\n"),
        "{out}"
    );
    assert!(out.contains("unreviewed"), "{out}");
    assert!(out.contains("inbox.md:2"), "{out}");
    assert!(out.contains("2026-11-01"), "{out}");
    assert!(out.contains("to=repo:libs from=fix-x"), "{out}");
    assert!(out.contains("needs premultiplied alpha zebra"), "{out}");
    assert!(!out.contains("inbox.md:3"), "{out}");
    assert!(out.ends_with("→ projectash triage\n"), "{out}");

    let out = fx.recall(&["--pending", "metal"]);
    assert!(
        out.contains("inbox.md:3") && out.contains("to=global"),
        "{out}"
    );
    assert!(!out.contains("from="), "{out}");
    assert!(!out.contains("inbox.md:2"), "{out}");

    let out = fx.recall(&["--pending", "nothing", "matches"]);
    assert!(out.starts_with("no pending candidates match\n"), "{out}");
    assert!(out.ends_with("→ projectash triage\n"), "{out}");
}

#[test]
fn recall_pending_scope_and_limit() {
    let fx = setup();
    with_inbox(&fx);
    assert_eq!(
        fx.pending_rows(&["--pending", "--scope", "repo:libs", "blur"]),
        pairs(&[("unreviewed", "inbox.md:2")])
    );
    for (scope, line) in [
        ("global", "inbox.md:3"),
        ("space", "inbox.md:4"),
        ("project", "inbox.md:5"),
    ] {
        assert_eq!(
            fx.pending_rows(&["--pending", "--scope", scope, "blur"]),
            pairs(&[("unreviewed", line)]),
            "{scope}"
        );
    }
    assert!(
        fx.pending_rows(&["--pending", "--scope", "repo:other", "blur"])
            .is_empty()
    );
    assert_eq!(
        fx.pending_rows(&["--pending", "-n", "2", "blur"]),
        pairs(&[("unreviewed", "inbox.md:2"), ("unreviewed", "inbox.md:3"),])
    );
    assert_eq!(
        fx.pending_rows(&["--pending", "-n", "1", "blur"]),
        pairs(&[("unreviewed", "inbox.md:2")])
    );
}

#[test]
fn recall_pending_json_is_separate_and_plain_json_has_no_pending() {
    let fx = setup();
    with_inbox(&fx);
    let ws = fx.ws.display().to_string();
    let plain = fx.env.run(&["-C", &ws, "--json", "recall", "blur"]);
    let plain: serde_json::Value = serde_json::from_str(&plain).unwrap();
    assert!(plain.get("pending").is_none(), "{plain}");
    assert!(
        plain["hits"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["path"] != "inbox.md"),
        "{plain}"
    );

    let out = fx
        .env
        .run(&["-C", &ws, "--json", "recall", "--pending", "blur"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v,
        serde_json::json!({
            "hits": [],
            "topics": [],
            "pending": [
                {
                    "unreviewed": true,
                    "path": "inbox.md",
                    "line": 2,
                    "date": "2026-11-01",
                    "target": "repo:libs",
                    "from": "fix-x",
                    "text": "blur kernel needs premultiplied alpha zebra",
                },
                {
                    "unreviewed": true,
                    "path": "inbox.md",
                    "line": 3,
                    "date": "2026-12-02",
                    "target": "global",
                    "from": null,
                    "text": "blur kernel tests run on metal",
                },
                {
                    "unreviewed": true,
                    "path": "inbox.md",
                    "line": 4,
                    "date": "2026-12-03",
                    "target": "space:demo",
                    "from": "fix-y",
                    "text": "blur kernel is slow",
                },
                {
                    "unreviewed": true,
                    "path": "inbox.md",
                    "line": 5,
                    "date": "2026-12-04",
                    "target": "project",
                    "from": "fix-x",
                    "text": "blur kernel project candidate",
                },
            ],
            "next": "projectash triage",
        })
    );

    let scoped = fx.env.run(&[
        "-C",
        &ws,
        "--json",
        "recall",
        "--pending",
        "--scope",
        "global",
        "-n",
        "1",
        "blur",
    ]);
    let scoped: serde_json::Value = serde_json::from_str(&scoped).unwrap();
    assert_eq!(scoped["pending"].as_array().unwrap().len(), 1, "{scoped}");
    assert_eq!(scoped["pending"][0]["target"], "global", "{scoped}");
}

#[test]
fn recall_pending_works_outside_a_workspace_and_triage_guides_it() {
    let fx = setup();
    with_inbox(&fx);
    let out = fx.env.run(&["recall", "--pending", "zebra"]);
    assert!(
        out.contains("inbox.md:2") && out.contains("unreviewed"),
        "{out}"
    );
    let triage = fx.env.run(&["triage"]);
    for needle in [
        "recall --pending",
        "stale",
        "duplicates",
        "contradictions",
        "Never delete or file candidates automatically",
    ] {
        assert!(triage.contains(needle), "{needle} missing:\n{triage}");
    }
}

#[test]
fn recall_path_json() {
    let fx = setup();
    with_topics(&fx);
    let ws = fx.ws.display().to_string();
    let out = fx.env.run(&[
        "-C",
        &ws,
        "--json",
        "recall",
        "--scope",
        "repo:libs",
        "--path",
        "libs/src/fx",
    ]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v,
        serde_json::json!({
            "hits": [],
            "topics": [{
                "layer": "repo:libs",
                "path": "spaces/demo/repos/libs/knowledge/fx.md",
                "title": "Blur effects",
                "description": "How the fx kernels are wired",
                "covers": ["src/fx"],
                "why": ["src/fx covers libs/src/fx"],
            }],
            "next": format!("cat {}", fx.brain.join("spaces/demo/repos/libs/knowledge/fx.md").display()),
        })
    );
}
