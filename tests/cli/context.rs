//! `context` and `path`: the generated workspace files, set up by hand (no `new` needed).

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::Env;

struct Fx {
    env: Env,
    brain: PathBuf,
    code: PathBuf,
    ws: PathBuf,
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// `init`, a hand-written space `demo` with repo `libs`, and project `fix-x` with its workspace.toml.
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
            "root = \"{}\"\nowner = \"me\"\n\n[repos.libs]\nurl = \"git@github.com:me/libs.git\"\ndefault = \"main\"\n\n\
             [repos.app]\nurl = \"https://github.com/me/app.git\"\ndefault = \"main\"\n",
            code.display()
        ),
    );
    let p = space.join("projects/fix-x");
    write(
        &p.join("project.toml"),
        "name = \"fix-x\"\ncreated = \"2026-03-01\"\nblueprint = \"fix\"\n\n[repos.libs]\nbase = \"main\"\nbranch = \"fix-x\"\n",
    );
    write(&p.join("notes.md"), "# fix-x\n\n## Status\nstarted\n");
    let ws = code.join("work/fix-x");
    write(
        &ws.join(".projectash/workspace.toml"),
        "instance = \"main\"\nspace = \"demo\"\nproject = \"fix-x\"\n",
    );
    Fx {
        env,
        brain,
        code,
        ws,
    }
}

impl Fx {
    fn context(&self, extra: &[&str]) -> String {
        let ws = self.ws.display().to_string();
        let mut args = vec!["-C", ws.as_str(), "context"];
        args.extend(extra);
        self.env.run(&args)
    }

    fn agents(&self) -> String {
        fs::read_to_string(self.ws.join("AGENTS.md")).unwrap()
    }

    fn skill(&self, dir: &str, name: &str, desc: &str) -> PathBuf {
        let d = self.brain.join(dir).join("workflows").join(name);
        write(
            &d.join("SKILL.md"),
            &format!("---\nname: {name}\ndescription: {desc}\n---\n# {name}\n"),
        );
        d
    }

    /// rules + learnings in every layer.
    fn all_layers(&self) {
        let b = &self.brain;
        write(&b.join("global/rules.md"), "# Rules\n- RULE-GLOBAL\n");
        write(&b.join("global/learnings.md"), "## Git\n- LEARN-GLOBAL\n");
        write(&b.join("spaces/demo/rules.md"), "- RULE-SPACE\n");
        write(&b.join("spaces/demo/learnings.md"), "- LEARN-SPACE\n");
        write(&b.join("spaces/demo/repos/libs/rules.md"), "- RULE-REPO\n");
        write(
            &b.join("spaces/demo/repos/libs/learnings.md"),
            "- LEARN-REPO\n",
        );
        let p = b.join("spaces/demo/projects/fix-x");
        write(&p.join("rules.md"), "- RULE-PROJECT\n");
        write(
            &p.join("notes.md"),
            "# fix-x\n\n## Status\nstarted\n\n## Learnings\n- LEARN-PROJECT\n",
        );
    }
}

fn at(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not in:\n{text}"))
}

#[test]
fn context_writes_workspace_files() {
    let fx = setup();
    let out = fx.context(&[]);
    assert!(out.starts_with("wrote "), "{out}");
    assert!(out.contains("work/fix-x/AGENTS.md ("), "{out}");
    let meta = fx.ws.join(".projectash");
    let notes = fs::read_link(meta.join("notes.md")).unwrap();
    assert!(notes.is_absolute());
    assert_eq!(notes, fx.brain.join("spaces/demo/projects/fix-x/notes.md"));
    let brain = fs::read_link(meta.join("brain")).unwrap();
    assert_eq!(brain, fx.brain);
    assert_eq!(
        fs::read_link(fx.ws.join("CLAUDE.md")).unwrap(),
        fx.ws.join("AGENTS.md")
    );
    let wt = fs::read_to_string(meta.join("workspace.toml")).unwrap();
    assert!(wt.contains("project = \"fix-x\""), "{wt}");
    let t = fx.agents();
    assert!(t.contains("# fix-x · demo\n"), "{t}");
    assert!(t.contains("| libs/ | me/libs | fix-x | main |"), "{t}");
    assert!(t.contains("Repos in this space: app, libs."), "{t}");

    // A stale symlink is replaced; running again is idempotent.
    fs::remove_file(meta.join("brain")).unwrap();
    std::os::unix::fs::symlink(&fx.code, meta.join("brain")).unwrap();
    fx.context(&[]);
    assert_eq!(fs::read_link(meta.join("brain")).unwrap(), fx.brain);
}

#[test]
fn context_layers_in_order() {
    let fx = setup();
    fx.all_layers();
    fx.skill("global", "wrap-up", "end of session");
    fx.context(&[]);
    let t = fx.agents();
    let rules = at(&t, "## Rules\n");
    let learn = at(&t, "## Learnings\n");
    assert!(at(&t, "## Working with projectash") < rules);
    let order = ["RULE-GLOBAL", "RULE-SPACE", "RULE-REPO", "RULE-PROJECT"];
    assert!(rules < at(&t, order[0]));
    for w in order.windows(2) {
        assert!(at(&t, w[0]) < at(&t, w[1]), "{w:?}\n{t}");
    }
    assert!(at(&t, "RULE-PROJECT") < learn);
    let order = ["LEARN-PROJECT", "LEARN-REPO", "LEARN-SPACE", "LEARN-GLOBAL"];
    assert!(learn < at(&t, order[0]));
    for w in order.windows(2) {
        assert!(at(&t, w[0]) < at(&t, w[1]), "{w:?}\n{t}");
    }
    assert!(t.contains("### Global\n#### Git\n- LEARN-GLOBAL"), "{t}");
    assert!(at(&t, "LEARN-GLOBAL") < at(&t, "## Workflows\n"));
}

#[test]
fn context_explain_lists_files() {
    let fx = setup();
    fx.all_layers();
    fx.skill("global", "review", "global review");
    fx.skill("spaces/demo/repos/libs", "review", "libs review");
    let out = fx.context(&["--explain"]);
    let first = out.lines().next().unwrap();
    assert!(first.starts_with("Global"), "{out}");
    assert!(first.contains("rules"), "{out}");
    assert!(first.contains("~/projectash/global/rules.md"), "{out}");
    assert!(first.ends_with("inlined"), "{out}");
    assert!(
        out.lines()
            .any(|l| l.starts_with("Repo: libs") && l.contains("learnings")),
        "{out}"
    );
    assert!(
        out.lines().any(|l| l.starts_with("workflow")
            && l.contains("review")
            && l.contains("Repo: libs")
            && l.ends_with("(overrides Global)")),
        "{out}"
    );
    assert!(out.contains("rendered bytes"), "{out}");
    assert!(out.contains("total "), "{out}");
    assert!(out.contains(" of 48 KB"), "{out}");
    assert!(!fx.ws.join("AGENTS.md").exists());
}

#[test]
fn context_budget_references_global_learnings() {
    let fx = setup();
    fx.all_layers();
    let big = format!(
        "## Git\n{}\n## Rust\n- fmt first\n",
        "- LEARN-GLOBAL a long line of advice\n".repeat(60)
    );
    write(&fx.brain.join("global/learnings.md"), &big);
    let cfg = fx.brain.join("projectash.toml");
    let text = fs::read_to_string(&cfg)
        .unwrap()
        .replace("context_kb = 48", "context_kb = 1");
    fs::write(&cfg, text).unwrap();
    fx.context(&[]);
    let t = fx.agents();
    assert!(!t.contains("LEARN-GLOBAL"), "{t}");
    assert!(
        t.contains("See ~/projectash/global/learnings.md (sections: Git, Rust)")
            || t.contains(&format!(
                "See {} (sections: Git, Rust)",
                fx.brain.join("global/learnings.md").display()
            )),
        "{t}"
    );
    assert!(t.contains("RULE-GLOBAL"));
    assert!(t.contains("LEARN-PROJECT"));
    let out = fx.context(&["--explain"]);
    assert!(
        out.lines().any(|l| l.starts_with("Global")
            && l.contains("learnings")
            && l.ends_with("referenced")),
        "{out}"
    );
    assert!(out.contains(" of 1 KB"), "{out}");
}

#[test]
fn workflow_specific_layer_wins() {
    let fx = setup();
    fx.skill("global", "review", "global review");
    let repo = fx.skill("spaces/demo/repos/libs", "review", "libs review");
    fx.skill("spaces/demo/repos/app", "app-only", "not in this project");
    fx.context(&[]);
    let link = fx.ws.join(".claude/skills/review");
    assert_eq!(fs::read_link(&link).unwrap(), repo);
    assert!(!fx.ws.join(".claude/skills/app-only").exists());
    let t = fx.agents();
    assert!(
        t.contains("- `review`: libs review (skill: .claude/skills/review)"),
        "{t}"
    );
}

#[test]
fn refresh_removes_stale_skill_links_keeps_real_files() {
    let fx = setup();
    fx.skill("global", "keep", "kept");
    let gone = fx.skill("global", "gone", "removed later");
    fx.context(&[]);
    let skills = fx.ws.join(".claude/skills");
    assert_eq!(fs::read_link(skills.join("gone")).unwrap(), gone);
    fs::remove_dir_all(&gone).unwrap();
    // A real folder where a link belongs, and a foreign link: both left alone.
    fs::remove_file(skills.join("keep")).unwrap();
    write(&skills.join("keep/SKILL.md"), "mine\n");
    std::os::unix::fs::symlink(&fx.code, skills.join("foreign")).unwrap();

    let out = fx
        .env
        .cmd()
        .args(["-C", &fx.ws.display().to_string(), "context"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("keep is a real file"), "{err}");
    assert!(skills.join("gone").symlink_metadata().is_err());
    assert_eq!(
        fs::read_to_string(skills.join("keep/SKILL.md")).unwrap(),
        "mine\n"
    );
    assert_eq!(fs::read_link(skills.join("foreign")).unwrap(), fx.code);
}

#[test]
fn skills_dirs_never_escape_workspace() {
    let fx = setup();
    fx.skill("global", "review", "review");
    let abs = fx.env.root.join("abs-skills");
    let cfg = fx.brain.join("projectash.toml");
    let text = fs::read_to_string(&cfg).unwrap().replace(
        "skills_dirs = [\".claude/skills\"]",
        &format!(
            "skills_dirs = [\"../escape\", \"{}\", \".agents/skills\", \".claude/skills\"]",
            abs.display()
        ),
    );
    fs::write(&cfg, text).unwrap();
    let outside = fx.env.root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&fx.ws).unwrap();
    std::os::unix::fs::symlink(&outside, fx.ws.join(".agents")).unwrap();

    let out = fx
        .env
        .cmd()
        .args(["-C", &fx.ws.display().to_string(), "context"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    for entry in ["../escape", &abs.display().to_string(), ".agents/skills"] {
        assert!(
            err.contains(&format!("agents.skills_dirs entry '{entry}'")),
            "{err}"
        );
    }
    assert!(!fx.code.join("work/escape").exists());
    assert!(!outside.join("skills").exists());
    assert!(!abs.exists());
    assert!(
        fx.ws
            .join(".claude/skills/review")
            .symlink_metadata()
            .is_ok()
    );
    assert!(fx.agents().contains("(skill: .claude/skills/review)"));
}

#[test]
fn context_print_writes_nothing() {
    let fx = setup();
    let out = fx.context(&["--print"]);
    assert!(out.starts_with("<!-- Generated by projectash."), "{out}");
    assert!(out.contains("# fix-x · demo\n"));
    assert!(!fx.ws.join("AGENTS.md").exists());
    assert!(!fx.ws.join("CLAUDE.md").exists());
    assert!(!fx.ws.join(".projectash/brain").exists());
}

#[test]
fn context_outside_workspace_errors() {
    let fx = setup();
    let err = fx.env.fail(&["-s", "demo", "context"], 1);
    assert!(
        err.contains("no workspace here; cd into one or pass -C"),
        "{err}"
    );
}

#[test]
fn path_variants() {
    let fx = setup();
    let path = |dir: &Path, args: &[&str]| fx.env.run_in(dir, args).trim().to_string();
    let home = fx.env.home.clone();
    assert_eq!(
        path(&home, &["-s", "demo", "path", "fix-x"]),
        fx.ws.display().to_string()
    );
    assert_eq!(
        path(&home, &["-s", "demo", "path", "main"]),
        fx.code.join("work/main").display().to_string()
    );
    assert_eq!(
        path(&home, &["-s", "demo", "path"]),
        fx.code.display().to_string()
    );
    assert_eq!(path(&fx.ws, &["path"]), fx.ws.display().to_string());

    let out = fx
        .env
        .cmd()
        .args(["-s", "demo", "path", "nope"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        fx.code.join("work/nope").display().to_string()
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("does not exist → projectash open nope"),
        "{err}"
    );
}

#[test]
fn context_indexes_knowledge_and_explains_problems() {
    let fx = setup();
    fx.all_layers();
    let libs = fx.brain.join("spaces/demo/repos/libs/knowledge");
    write(
        &libs.join("fx.md"),
        "---\ntitle: Blur effects\ndescription: How the fx kernels are wired\npaths: src/fx, src/gone\n---\nBODY-ON-DEMAND\n",
    );
    write(&libs.join("bare.md"), "# Bare\n\nno front matter\n");
    write(
        &fx.brain.join("spaces/demo/knowledge/x.md"),
        "---\ndescription: d\npaths: ../up, ghost:src\n---\n",
    );
    fs::create_dir_all(fx.ws.join("libs/src/fx")).unwrap();
    fx.context(&[]);
    let agents = fx.agents();
    let k = at(&agents, "## Knowledge");
    assert!(at(&agents, "## Learnings") < k, "{agents}");
    assert!(
        agents.contains(&format!(
            "- Blur effects: How the fx kernels are wired (covers src/fx, src/gone; read {})",
            libs.join("fx.md").display()
        )),
        "{agents}"
    );
    assert!(agents.contains("- Bare (read "), "{agents}");
    assert!(!agents.contains("BODY-ON-DEMAND"), "{agents}");
    assert!(
        agents.contains("projectash recall --path <file>"),
        "{agents}"
    );

    let out = fx.context(&["--explain"]);
    assert!(
        out.lines()
            .any(|l| l.starts_with("Repo: libs") && l.contains("topic") && l.ends_with("indexed")),
        "{out}"
    );
    let problems: Vec<&str> = out.lines().filter(|l| l.starts_with("problem")).collect();
    assert!(
        problems
            .iter()
            .any(|l| l.contains("bare.md") && l.contains("no description")),
        "{out}"
    );
    assert!(
        problems
            .iter()
            .any(|l| l.contains("covers src/gone, which is not in this workspace")),
        "{out}"
    );
    assert!(
        !problems.iter().any(|l| l.contains("covers src/fx,")),
        "{out}"
    );
    assert!(
        problems.iter().any(|l| l.contains("'../up' ignored")),
        "{out}"
    );
    assert!(
        problems
            .iter()
            .any(|l| l.contains("repo ghost, which is not in space demo")),
        "{out}"
    );

    let ws = fx.ws.display().to_string();
    let v: serde_json::Value =
        serde_json::from_str(&fx.env.run(&["-C", &ws, "--json", "context", "--explain"])).unwrap();
    let t = &v["topics"][0];
    assert_eq!(t["layer"], "space:demo");
    let fx_topic = v["topics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Blur effects")
        .unwrap();
    assert_eq!(
        fx_topic["covers"],
        serde_json::json!(["src/fx", "src/gone"])
    );
    assert_eq!(fx_topic["path"], libs.join("fx.md").display().to_string());
    assert_eq!(fx_topic["problems"].as_array().unwrap().len(), 1);
}

#[test]
fn context_without_knowledge_has_no_section() {
    let fx = setup();
    fx.all_layers();
    fx.context(&[]);
    assert!(!fx.agents().contains("## Knowledge"));
}

#[test]
fn context_references_long_learnings_in_repo_and_project_layers() {
    let fx = setup();
    fx.all_layers();
    let repo_long = format!(
        "## Builds\n{}\n## Testing\n- REPO-LONG-TAIL\n",
        "- REPO-LONG-BODY a long line of repo advice\n".repeat(70)
    );
    write(
        &fx.brain.join("spaces/demo/repos/libs/learnings.md"),
        &repo_long,
    );
    let project_long = format!(
        "# fix-x\n\n## Status\nstarted\n\n## Learnings\n### 学び\n{}\n",
        "- プロジェクトの長い学びの行をここに書く。\n".repeat(90)
    );
    write(
        &fx.brain.join("spaces/demo/projects/fix-x/notes.md"),
        &project_long,
    );
    fx.context(&[]);
    let t = fx.agents();
    assert!(!t.contains("REPO-LONG-BODY"), "{t}");
    assert!(!t.contains("プロジェクトの長い学び"), "{t}");
    let repo_ref = format!(
        "See {} (sections: Builds, Testing)",
        fx.brain
            .join("spaces/demo/repos/libs/learnings.md")
            .display()
    );
    assert!(t.contains(&repo_ref), "{t}");
    let project_ref = format!(
        "See {}",
        fx.brain
            .join("spaces/demo/projects/fix-x/notes.md")
            .display()
    );
    assert!(t.contains(&format!("### Project\n{project_ref}\n")), "{t}");
    // Short learnings and every rule stay inline.
    for keep in [
        "LEARN-GLOBAL",
        "LEARN-SPACE",
        "RULE-GLOBAL",
        "RULE-SPACE",
        "RULE-REPO",
        "RULE-PROJECT",
    ] {
        assert!(t.contains(keep), "{keep}\n{t}");
    }
    let out = fx.context(&["--explain"]);
    for layer in ["Repo: libs", "Project"] {
        assert!(
            out.lines().any(|l| l.starts_with(layer)
                && l.contains("learnings")
                && l.ends_with("referenced")),
            "{out}"
        );
    }
    for layer in ["Global", "Space: demo"] {
        assert!(
            out.lines()
                .any(|l| l.starts_with(layer) && l.contains("learnings") && l.ends_with("inlined")),
            "{out}"
        );
    }
    let ws = fx.ws.display().to_string();
    let v: serde_json::Value =
        serde_json::from_str(&fx.env.run(&["-C", &ws, "--json", "context", "--explain"])).unwrap();
    let inlined = |layer: &str| {
        v["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["layer"] == layer && f["part"] == "learnings")
            .unwrap()["inlined"]
            .as_bool()
            .unwrap()
    };
    assert!(!inlined("repo:libs"));
    assert!(!inlined("project"));
    assert!(inlined("global"));
    assert!(inlined("space:demo"));
}

#[test]
fn context_budget_spends_global_through_project_across_repos() {
    let fx = setup();
    fx.all_layers();
    let cfg = fx.brain.join("spaces/demo/projects/fix-x/project.toml");
    let text = fs::read_to_string(&cfg).unwrap();
    fs::write(
        &cfg,
        format!("{text}\n[repos.app]\nbase = \"main\"\nbranch = \"fix-x\"\n"),
    )
    .unwrap();
    let body = |tag: &str| {
        format!(
            "## Notes\n- {tag} {}\n## More\n- {tag} tail\n",
            "long advice line ".repeat(20)
        )
    };
    write(&fx.brain.join("global/learnings.md"), &body("GLOBAL-LONG"));
    write(
        &fx.brain.join("spaces/demo/learnings.md"),
        &body("SPACE-LONG"),
    );
    write(
        &fx.brain.join("spaces/demo/repos/app/learnings.md"),
        &body("APP-LONG"),
    );
    write(
        &fx.brain.join("spaces/demo/repos/libs/learnings.md"),
        &body("LIBS-LONG"),
    );
    write(
        &fx.brain.join("spaces/demo/projects/fix-x/notes.md"),
        &format!(
            "# fix-x\n\n## Status\nstarted\n\n## Learnings\n### Notes\n- PROJECT-LONG {}\n### More\n- PROJECT-LONG tail\n",
            "long advice line ".repeat(20)
        ),
    );
    // Under the default 48 KB budget every medium learning stays inline.
    fx.context(&[]);
    let t = fx.agents();
    for keep in [
        "GLOBAL-LONG",
        "SPACE-LONG",
        "APP-LONG",
        "LIBS-LONG",
        "PROJECT-LONG",
    ] {
        assert!(t.contains(keep), "{keep}\n{t}");
    }
    // A 1 KB budget references all five, general → specific.
    let p = fx.brain.join("projectash.toml");
    let cfg = fs::read_to_string(&p).unwrap();
    fs::write(&p, cfg.replace("context_kb = 48", "context_kb = 1")).unwrap();
    fx.context(&[]);
    let t = fx.agents();
    for gone in [
        "GLOBAL-LONG",
        "SPACE-LONG",
        "APP-LONG",
        "LIBS-LONG",
        "PROJECT-LONG",
    ] {
        assert!(!t.contains(gone), "{gone}\n{t}");
    }
    for keep in ["RULE-GLOBAL", "RULE-SPACE", "RULE-REPO", "RULE-PROJECT"] {
        assert!(t.contains(keep), "{keep}\n{t}");
    }
    let out = fx.context(&["--explain"]);
    let lines: Vec<&str> = out.lines().collect();
    let mut last = 0;
    for layer in [
        "Global",
        "Space: demo",
        "Repo: app",
        "Repo: libs",
        "Project",
    ] {
        let at = lines
            .iter()
            .position(|l| {
                l.starts_with(layer) && l.contains("learnings") && l.ends_with("referenced")
            })
            .unwrap_or_else(|| panic!("{layer} not referenced:\n{out}"));
        assert!(at > last, "{layer} out of order:\n{out}");
        last = at;
    }
    let ws = fx.ws.display().to_string();
    let v: serde_json::Value =
        serde_json::from_str(&fx.env.run(&["-C", &ws, "--json", "context", "--explain"])).unwrap();
    let learnings: Vec<(&str, bool)> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["part"] == "learnings")
        .map(|f| {
            (
                f["layer"].as_str().unwrap(),
                f["inlined"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        learnings,
        [
            ("global", false),
            ("space:demo", false),
            ("repo:app", false),
            ("repo:libs", false),
            ("project", false),
        ],
        "{v}"
    );
}

#[test]
fn nested_agent_discovers_context_and_records_a_decision_without_repo_edits() {
    let fx = setup();
    // `new` commits the project it creates; this one is written by hand.
    fx.env.run(&["save"]);
    let repo = fx.ws.join("libs");
    let src = repo.join("src");
    fs::create_dir_all(&src).unwrap();
    write(&repo.join("AGENTS.md"), "Repo instructions\n");
    assert!(fx.env.run(&["prompt"]).trim().is_empty());
    assert_eq!(fx.env.run_in(&src, &["prompt"]).trim(), "demo/fix-x");
    let intro = fx.env.run_in(&src, &["context", "--print"]);
    for step in [
        "resume --no-fetch",
        "recall --path <file>",
        "guide agents",
        "note --section decisions",
        "learn --to repo:<name>",
    ] {
        assert!(intro.contains(step), "{step}: {intro}");
    }
    assert!(!fx.ws.join("AGENTS.md").exists());
    write(
        &fx.brain.join("spaces/demo/repos/libs/knowledge/render.md"),
        "---\ndescription: Read before rendering\npaths: src\n---\n# Renderer\nFull history stays here.\n",
    );
    let hit = fx.env.run_in(&src, &["recall", "--path", "new.rs"]);
    assert!(
        hit.contains("Read before rendering") && !hit.contains("Full history"),
        "{hit}"
    );
    fx.env.run_in(
        &src,
        &[
            "note",
            "--section",
            "decisions",
            "Keep output stable for consumers",
        ],
    );
    fx.env.run_in(
        &src,
        &[
            "learn",
            "--to",
            "repo:libs",
            "Fixtures require linear color",
        ],
    );
    let notes = fs::read_to_string(fx.brain.join("spaces/demo/projects/fix-x/notes.md")).unwrap();
    assert!(notes.contains("Keep output stable for consumers"));
    let inbox = fs::read_to_string(fx.brain.join("inbox.md")).unwrap();
    assert!(inbox.contains("to=repo:libs") && inbox.contains("Fixtures require linear color"));
    assert_eq!(
        fs::read_to_string(repo.join("AGENTS.md")).unwrap(),
        "Repo instructions\n"
    );
}

#[test]
fn context_reports_actual_rendered_bytes_even_over_budget() {
    let fx = setup();
    fx.all_layers();
    let config = fx.brain.join("projectash.toml");
    let cfg = fs::read_to_string(&config).unwrap();
    fs::write(config, cfg.replace("context_kb = 48", "context_kb = 1")).unwrap();
    fs::write(
        fx.brain.join("global/rules.md"),
        format!("# Rules\n## Knowledge\n{}", "界".repeat(600)),
    )
    .unwrap();
    let ws = fx.ws.to_str().unwrap();
    let v: serde_json::Value =
        serde_json::from_str(&fx.env.run(&["-C", ws, "--json", "context", "--explain"])).unwrap();
    let parts = v["section_bytes"].as_object().unwrap();
    assert_eq!(
        parts.values().map(|v| v.as_u64().unwrap()).sum::<u64>(),
        v["size"]
    );
    assert!(parts["rules"].as_u64().unwrap() >= 1800);
    assert_eq!(parts["knowledge"], 0);
    assert_eq!(v["over_budget_bytes"], v["size"].as_u64().unwrap() - 1024);
    assert!(fx.context(&["--explain"]).contains("over budget by"));
}

/// Paths (and file bytes) under `dir`, links not followed.
fn snapshot(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    for e in fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if e.file_type().unwrap().is_dir() {
            out.insert(p.clone(), Vec::new());
            out.extend(snapshot(&p));
        } else {
            out.insert(p.clone(), fs::read(&p).unwrap_or_default());
        }
    }
    out
}

/// A cloud machine: the brain is there, the space's code root is not, and the cwd is a plain checkout.
fn cloud() -> (Fx, PathBuf) {
    let fx = setup();
    fx.all_layers();
    fs::remove_dir_all(fx.env.root.join("code")).unwrap();
    let checkout = fx.env.home.join("checkout");
    fs::create_dir_all(&checkout).unwrap();
    (fx, checkout)
}

#[test]
fn context_project_briefs_without_a_workspace() {
    let (fx, checkout) = cloud();
    fx.skill("global", "review", "review a branch");
    // The folder and the front matter name differ: the pointer must follow the folder.
    let d = fx.brain.join("spaces/demo/repos/libs/workflows/bench-dir");
    write(
        &d.join("SKILL.md"),
        "---\nname: bench\ndescription: compare timings\n---\n",
    );
    let before = snapshot(&fx.env.root);
    let brief = ["-s", "demo", "context", "--project", "fix-x", "--print"];
    let t = fx.env.run_in(&checkout, &brief);

    assert!(t.contains("# fix-x · demo (briefing)\n"), "{t}");
    assert!(t.contains("| libs/ | me/libs | fix-x | main |"), "{t}");
    for s in ["GLOBAL", "SPACE", "REPO", "PROJECT"] {
        assert!(t.contains(&format!("RULE-{s}")), "{s}: {t}");
        assert!(t.contains(&format!("LEARN-{s}")), "{s}: {t}");
    }
    let skill = d.join("SKILL.md");
    assert!(
        t.contains(&format!(
            "- `bench`: compare timings (read {})",
            skill.display()
        )),
        "{t}"
    );
    for line in t.lines().filter(|l| l.contains("SKILL.md)")) {
        let path = line.rsplit_once("(read ").unwrap().1.trim_end_matches(')');
        assert!(Path::new(path).is_file(), "{line}");
    }
    // Nothing that only holds inside a workspace.
    for no in [
        ".claude/skills",
        "You are in a projectash workspace",
        "projectash path",
        ".projectash/",
    ] {
        assert!(!t.contains(no), "{no}: {t}");
    }
    // The commands it names work from here, without a code root.
    for cmd in [
        "projectash -i main -s demo resume fix-x --no-fetch",
        "projectash -i main -s demo recall \"<words>\"",
    ] {
        assert!(t.contains(cmd), "{cmd}: {t}");
    }
    assert_eq!(snapshot(&fx.env.root), before, "a briefing wrote something");
    fx.env.run_in(
        &checkout,
        &["-i", "main", "-s", "demo", "resume", "fix-x", "--no-fetch"],
    );
    fx.env.run_in(
        &checkout,
        &["-i", "main", "-s", "demo", "recall", "LEARN-REPO"],
    );
    assert!(!fx.code.exists());
}

#[test]
fn context_project_explains_without_a_workspace() {
    let (fx, checkout) = cloud();
    let skill = fx.skill("global", "review", "review a branch");
    write(
        &fx.brain.join("spaces/demo/repos/libs/knowledge/fx.md"),
        "---\ndescription: Kernels\npaths: src/fx\n---\n# Fx\n",
    );
    let before = snapshot(&fx.env.root);
    let args = ["-s", "demo", "context", "--project", "fix-x", "--explain"];
    let next = "projectash -i main -s demo context --project fix-x --print";
    let t = fx.env.run_in(&checkout, &args);
    assert!(t.trim_end().ends_with(&format!("→ {next}")), "{t}");
    assert!(
        t.contains("~/projectash/global/workflows/review/SKILL.md"),
        "{t}"
    );
    // Without a checkout, a covered path can't be called missing.
    assert!(!t.contains("problem"), "{t}");

    let json = fx.env.run_in(&checkout, &[&args[..], &["--json"]].concat());
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["next"], next);
    assert_eq!(v["topics"][0]["problems"], serde_json::json!([]));
    let review = v["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"] == "review")
        .unwrap();
    assert_eq!(review["path"], skill.join("SKILL.md").display().to_string());
    assert_eq!(snapshot(&fx.env.root), before, "explain wrote something");
}

#[test]
fn context_project_is_read_only_and_needs_a_real_project() {
    let (fx, _) = cloud();
    // Writing needs a workspace, so --project alone is a usage error.
    let err = fx
        .env
        .fail(&["-s", "demo", "context", "--project", "fix-x"], 2);
    assert!(
        err.contains("--print") && err.contains("--explain"),
        "{err}"
    );
    let err = fx.env.fail(
        &["-s", "demo", "context", "--project", "nope", "--print"],
        1,
    );
    assert!(err.contains("no project 'nope' in space demo"), "{err}");
    assert!(!fx.code.exists());
}
