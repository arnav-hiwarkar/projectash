//! M4: blueprint lookup (space → global → built-in → path), space blueprints, blueprint ls/save (SPEC §9.3).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

/// Write `files` (relative path, text) under `dir`.
fn write_tree(dir: &Path, files: &[(&str, &str)]) {
    for (rel, text) in files {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
}

fn chmod_x(p: &Path) {
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

fn project_bp(dir: &Path, desc: &str) {
    write_tree(
        dir,
        &[(
            "blueprint.toml",
            &format!("kind = \"project\"\ndescription = \"{desc}\"\n"),
        )],
    );
}

fn ls_json(env: &Env, args: &[&str]) -> serde_json::Value {
    serde_json::from_str(&env.run(args)).unwrap()
}

/// (origin, shadowed) of every `blueprint ls --json` row named `name`.
fn rows(v: &serde_json::Value, name: &str) -> Vec<(String, bool)> {
    v["blueprints"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["name"] == name)
        .map(|r| {
            (
                r["origin"].as_str().unwrap().to_string(),
                r["shadowed"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[test]
fn lookup_order_space_global_builtin() {
    let env = Env::new();
    env.space("s", &[]);
    let b = brain(&env);
    // Global overrides the built-in `default` space blueprint that `space new` uses.
    write_tree(
        &b.join("global/blueprints/default"),
        &[
            ("blueprint.toml", "kind = \"space\"\n"),
            ("space.toml", "branch_prefix = \"team/\"\n"),
        ],
    );
    env.run(&["space", "new", "t", "--root", "~/t"]);
    let toml = fs::read_to_string(b.join("spaces/t/space.toml")).unwrap();
    assert!(toml.contains("branch_prefix = \"team/\""), "{toml}");
    assert!(toml.contains("root = \"~/t\""), "{toml}");
    // Space beats global beats built-in for the same name.
    project_bp(&b.join("global/blueprints/fix"), "global fix");
    project_bp(&b.join("spaces/s/blueprints/fix"), "space fix");
    let v = ls_json(&env, &["-s", "s", "blueprint", "ls", "--json"]);
    assert_eq!(
        rows(&v, "fix"),
        [
            ("space".to_string(), false),
            ("global".to_string(), true),
            ("builtin".to_string(), true)
        ]
    );
    let v = ls_json(&env, &["-s", "t", "blueprint", "ls", "--json"]);
    assert_eq!(rows(&v, "fix")[0], ("global".to_string(), false));
}

#[test]
fn path_blueprint() {
    let env = Env::new();
    env.run(&["init"]);
    write_tree(
        &env.home.join("bps/mine"),
        &[
            (
                "blueprint.toml",
                "kind = \"space\"\ndescription = \"mine\"\n",
            ),
            ("space.toml", "branch_prefix = \"me/\"\n"),
        ],
    );
    env.run(&[
        "space",
        "new",
        "a",
        "--root",
        "~/a",
        "--blueprint",
        "./bps/mine",
    ]);
    env.run(&[
        "space",
        "new",
        "b",
        "--root",
        "~/b",
        "--blueprint",
        "~/bps/mine",
    ]);
    for s in ["a", "b"] {
        let toml = fs::read_to_string(brain(&env).join(format!("spaces/{s}/space.toml"))).unwrap();
        assert!(toml.contains("branch_prefix = \"me/\""), "{toml}");
    }
    let err = env.fail(
        &[
            "space",
            "new",
            "c",
            "--root",
            "~/c",
            "--blueprint",
            "./bps/none",
        ],
        2,
    );
    assert!(err.contains("no blueprint.toml"), "{err}");
}

#[test]
fn space_blueprint_merges_toml_and_copies_hooks() {
    let env = Env::new();
    env.run(&["init"]);
    let bp = brain(&env).join("global/blueprints/team");
    write_tree(
        &bp,
        &[
            (
                "blueprint.toml",
                "kind = \"space\"\ndescription = \"Team setup\"\n",
            ),
            (
                "space.toml",
                "branch_prefix = \"team/\"\n\n[hooks]\nafter_sync = \"hooks/after.sh\"\n\n\
                 [repos.lib]\nurl = \"file:///tmp/lib.git\"\n",
            ),
            ("rules.md", "# Rules for {{name}}\n"),
            ("learnings.md", "# Learnings\n"),
            ("hooks/after.sh", "#!/bin/sh\necho {{name}}\n"),
            ("workflows/ship.md", "# Ship\n"),
            (
                "blueprints/feat/blueprint.toml",
                "kind = \"project\"\nbranch = \"{{name}}\"\n",
            ),
            ("README.md", "not copied\n"),
        ],
    );
    chmod_x(&bp.join("hooks/after.sh"));
    env.run(&[
        "space",
        "new",
        "s",
        "--root",
        "~/s",
        "--owner",
        "o",
        "--blueprint",
        "team",
    ]);
    let dir = brain(&env).join("spaces/s");
    let toml = fs::read_to_string(dir.join("space.toml")).unwrap();
    for want in [
        "# Space s.",
        "root = \"~/s\"",
        "owner = \"o\"",
        "branch_prefix = \"team/\"",
        "default_blueprint = \"fix\"",
        "after_sync = \"hooks/after.sh\"",
        "[repos.lib]",
    ] {
        assert!(toml.contains(want), "missing {want:?} in\n{toml}");
    }
    let read = |rel: &str| fs::read_to_string(dir.join(rel)).unwrap();
    assert_eq!(read("rules.md"), "# Rules for s\n");
    assert_eq!(read("learnings.md"), "# Learnings\n");
    assert_eq!(read("hooks/after.sh"), "#!/bin/sh\necho {{name}}\n");
    assert_eq!(read("workflows/ship.md"), "# Ship\n");
    assert_eq!(
        read("blueprints/feat/blueprint.toml"),
        "kind = \"project\"\nbranch = \"{{name}}\"\n"
    );
    assert!(!dir.join("README.md").exists() && !dir.join("blueprint.toml").exists());
    let mode = fs::metadata(dir.join("hooks/after.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "exec bit lost: {mode:o}");
    let mode = fs::metadata(dir.join("rules.md"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0);
    // The merged space.toml loads, and its repo is registered.
    let repos = env.run(&["-s", "s", "repo", "ls", "--json"]);
    assert!(repos.contains("\"lib\""), "{repos}");
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");
}

#[test]
fn blueprint_ls_marks_shadowed() {
    let env = Env::new();
    env.space("s", &[]);
    project_bp(
        &brain(&env).join("global/blueprints/feature"),
        "Team feature",
    );
    let out = env.run(&["blueprint", "ls"]);
    let lines: Vec<&str> = out.lines().collect();
    assert!(
        lines.iter().any(|l| l.starts_with("feature")
            && l.contains("global")
            && l.ends_with("Team feature")),
        "{out}"
    );
    assert!(
        lines.iter().any(|l| l.starts_with("feature")
            && l.contains("builtin")
            && l.ends_with("(shadowed)")),
        "{out}"
    );
    assert_eq!(lines.last(), Some(&"→ projectash new NAME --blueprint B"));
}

#[test]
fn blueprint_ls_json() {
    let env = Env::new();
    env.space("s", &[]);
    let v = ls_json(&env, &["blueprint", "ls", "--json"]);
    let fix = v["blueprints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "fix")
        .unwrap();
    let mut keys: Vec<&str> = fix
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(keys, ["description", "kind", "name", "origin", "shadowed"]);
    assert_eq!(fix["kind"], "project");
    assert_eq!(fix["origin"], "builtin");
    assert_eq!(fix["shadowed"], false);
    assert_eq!(v["next"], "projectash new NAME --blueprint B");
}

#[test]
fn basic_is_listed() {
    let env = Env::new();
    env.run(&["init"]);
    let out = env.run(&["blueprint", "ls"]);
    let names: Vec<&str> = out
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    for want in ["basic", "default", "explore", "feature", "fix", "review"] {
        assert!(names.contains(&want), "{want} missing:\n{out}");
    }
    let basic = out.lines().find(|l| l.starts_with("basic")).unwrap();
    assert!(
        basic.contains("repo") && basic.contains("builtin"),
        "{basic}"
    );
}

/// A hand-written project `p1` in space `s` with repos web and api.
fn write_project(env: &Env) -> PathBuf {
    let dir = brain(env).join("spaces/s/projects/p1");
    write_tree(
        &dir,
        &[
            (
                "project.toml",
                "name = \"p1\"\ncreated = \"2026-03-01\"\nblueprint = \"fix\"\n\n\
                 [repos.web]\nbase = \"main\"\n\n[repos.api]\nbase = \"main\"\n",
            ),
            ("rules.md", "# Rules\n\n- keep it small\n"),
            (
                "notes.md",
                "# p1\n\nFix in web\n\n## Status\nhalf done\n\n## Next steps\n- ship\n",
            ),
            ("workflows/check.sh", "#!/bin/sh\nmake check\n"),
        ],
    );
    chmod_x(&dir.join("workflows/check.sh"));
    dir
}

#[test]
fn blueprint_save_then_new_from_it() {
    let env = Env::new();
    env.space("s", &[]);
    write_project(&env);
    let out = env.run(&["-s", "s", "blueprint", "save", "mine", "--from", "p1"]);
    assert!(
        out.starts_with("saved blueprint mine from p1 (2 repos)"),
        "{out}"
    );
    assert!(
        out.ends_with("→ projectash new NAME --blueprint mine\n"),
        "{out}"
    );
    let dir = brain(&env).join("spaces/s/blueprints/mine");
    let read = |rel: &str| fs::read_to_string(dir.join(rel)).unwrap();
    let toml = read("blueprint.toml");
    for want in [
        "kind = \"project\"",
        "description = \"Saved from p1 on ",
        "repos = [\"api\", \"web\"]",
        "ask_repos = true",
        "deps = false",
        "branch = \"{{name}}\"",
        "open = false",
    ] {
        assert!(toml.contains(want), "missing {want:?} in\n{toml}");
    }
    assert_eq!(read("rules.md"), "# Rules\n\n- keep it small\n");
    assert_eq!(
        read("notes.md"),
        "# {{name}}\n\n## Status\n\n## Next steps\n"
    );
    assert_eq!(read("workflows/check.sh"), "#!/bin/sh\nmake check\n");
    let mode = fs::metadata(dir.join("workflows/check.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111);
    assert_eq!(
        env.git(&brain(&env), &["log", "-1", "--format=%s"]),
        "blueprint(mine): save from p1"
    );
    let v = ls_json(&env, &["-s", "s", "blueprint", "ls", "--json"]);
    assert_eq!(rows(&v, "mine"), [("space".to_string(), false)]);
    // `new p2 --blueprint mine` lands with the worktree packet.
}

#[test]
fn blueprint_save_refuses_existing() {
    let env = Env::new();
    env.space("s", &[]);
    write_project(&env);
    env.run(&["-s", "s", "blueprint", "save", "mine", "--from", "p1"]);
    let before = env.git(&brain(&env), &["rev-parse", "HEAD"]);
    let err = env.fail(&["-s", "s", "blueprint", "save", "mine", "--from", "p1"], 1);
    assert!(
        err.contains("blueprint 'mine' already exists in space s"),
        "{err}"
    );
    assert_eq!(env.git(&brain(&env), &["rev-parse", "HEAD"]), before);
    let err = env.fail(
        &["-s", "s", "blueprint", "save", "other", "--from", "nope"],
        1,
    );
    assert!(err.contains("no project 'nope'"), "{err}");
}

#[test]
fn wrong_kind_errors() {
    let env = Env::new();
    env.run(&["init"]);
    let err = env.fail(
        &["space", "new", "s", "--root", "~/s", "--blueprint", "fix"],
        2,
    );
    assert!(
        err.contains("blueprint 'fix' is a project blueprint"),
        "{err}"
    );
    let err = env.fail(
        &["space", "new", "s", "--root", "~/s", "--blueprint", "nope"],
        2,
    );
    assert!(err.contains("unknown blueprint 'nope'"), "{err}");
    assert!(!brain(&env).join("spaces/s").exists());
}

#[test]
fn blueprint_knowledge_roundtrip() {
    let env = Env::new();
    env.space("s", &[("app", &[])]);
    env.run(&["-s", "s", "new", "first", "app"]);
    let project = brain(&env).join("spaces/s/projects/first");
    let literal = "# Example\n\n```rust\nlet name = \"{{name}}\";\n```\n";
    write_tree(
        &project,
        &[
            ("knowledge/example.md", literal),
            ("knowledge/private.log", "secret"),
            ("knowledge/nested/hidden.md", "hidden"),
        ],
    );
    std::os::unix::fs::symlink(
        project.join("knowledge/example.md"),
        project.join("knowledge/link.md"),
    )
    .unwrap();
    env.run(&["-s", "s", "blueprint", "save", "saved", "--from", "first"]);
    let saved = brain(&env).join("spaces/s/blueprints/saved/knowledge");
    assert_eq!(
        fs::read_to_string(saved.join("example.md")).unwrap(),
        literal
    );
    assert!(!saved.join("private.log").exists());
    assert!(!saved.join("nested").exists());
    assert!(!saved.join("link.md").exists());
    env.run(&["-s", "s", "new", "second", "--blueprint", "saved"]);
    assert_eq!(
        fs::read_to_string(brain(&env).join("spaces/s/projects/second/knowledge/example.md"))
            .unwrap(),
        literal
    );

    let bp = env.home.join("bps/knowledge-space");
    write_tree(
        &bp,
        &[
            ("blueprint.toml", "kind = \"space\"\n"),
            ("knowledge/example.md", literal),
            ("knowledge/private.log", "secret"),
            ("knowledge/nested/hidden.md", "hidden"),
        ],
    );
    std::os::unix::fs::symlink(
        bp.join("knowledge/example.md"),
        bp.join("knowledge/link.md"),
    )
    .unwrap();
    env.run(&[
        "space",
        "new",
        "t",
        "--root",
        "~/t",
        "--blueprint",
        "./bps/knowledge-space",
    ]);
    let knowledge = brain(&env).join("spaces/t/knowledge");
    assert_eq!(
        fs::read_to_string(knowledge.join("example.md")).unwrap(),
        literal
    );
    assert!(!knowledge.join("private.log").exists());
    assert!(!knowledge.join("nested").exists());
    assert!(!knowledge.join("link.md").exists());
}
