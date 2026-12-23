//! SPEC §18 playbooks, end to end. Each test drives the real binary through one user flow that crosses
//! packets, and checks what a user sees: files on disk, git state of mirrors and worktrees, stdout and the
//! `→ next` line, exit codes.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::common::Env;

/// `agents.open`: leaves a marker in the workspace, so a test can see the agent tool was launched.
const OPENER: &str = "/usr/bin/touch {path}/.opened";

// ---- running steps ----

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Out {
    fn all(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }
}

fn exec(env: &Env, args: &[&str]) -> Out {
    let o = env
        .cmd()
        .args(args)
        .write_stdin("")
        .timeout(Duration::from_secs(120))
        .output()
        .expect("run projectash");
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// Run one playbook step expecting exit `code`.
fn step_code(env: &Env, args: &[&str], code: i32) -> Out {
    let o = exec(env, args);
    assert_eq!(
        o.code, code,
        "projectash {args:?}\nstdout:\n{}\nstderr:\n{}",
        o.stdout, o.stderr
    );
    o
}

/// Run one playbook step expecting success; returns stdout.
fn step(env: &Env, args: &[&str]) -> String {
    step_code(env, args, 0).stdout
}

/// The `→ next` line (last one wins). Every view ends with one.
fn next_line(text: &str) -> &str {
    text.lines()
        .rev()
        .find(|l| l.starts_with("→ "))
        .unwrap_or_else(|| panic!("no `→ next` line in:\n{text}"))
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn edit(p: &Path, from: &str, to: &str) {
    let text = read(p);
    assert!(
        text.contains(from),
        "{from:?} not in {}:\n{text}",
        p.display()
    );
    fs::write(p, text.replacen(from, to, 1)).unwrap();
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Commit `file` = `text` in a worktree (as an agent would); returns the new sha.
fn commit(env: &Env, dir: &Path, file: &str, text: &str, msg: &str) -> String {
    write(&dir.join(file), text);
    env.git(dir, &["add", "-A"]);
    env.git(dir, &["commit", "-q", "-m", msg]);
    env.git(dir, &["rev-parse", "HEAD"])
}

fn head(env: &Env, dir: &Path) -> String {
    env.git(dir, &["rev-parse", "HEAD"])
}

fn branch(env: &Env, dir: &Path) -> String {
    env.git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
}

fn is_ancestor(env: &Env, dir: &Path, a: &str, b: &str) -> bool {
    std::process::Command::new(env.root.join("bin/git"))
        .env_clear()
        .env("HOME", &env.home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(dir)
        .args(["merge-base", "--is-ancestor", a, b])
        .status()
        .expect("run git")
        .success()
}

/// `refs/heads/<b>` of a bare repo, or None.
fn ref_of(env: &Env, bare: &Path, b: &str) -> Option<String> {
    let out = env.git(
        bare,
        &[
            "for-each-ref",
            "--format=%(objectname)",
            &format!("refs/heads/{b}"),
        ],
    );
    (!out.is_empty()).then_some(out)
}

fn toml(p: &Path) -> toml::Value {
    toml::from_str(&read(p)).unwrap_or_else(|e| panic!("parse {}: {e}", p.display()))
}

// ---- fixture ----

/// A gh stub that behaves like GitHub for these flows. Queued `Env::gh` responses still win; then:
/// `auth status` ok, `api user` → me, `pr list` → [], `pr view` → gh/pr-view.json if present, `pr create`
/// → the next PR URL (#88, #89, … per call, for the repo named by `--repo` or the cwd), `pr edit`/`pr ready`
/// ok, and `repo create OWNER/NAME [--source DIR]` makes `remotes/NAME.git`, pushes DIR's HEAD to main, adds
/// it as DIR's origin and prints its file:// URL. Every call is logged to calls.log (`Env::gh_calls`) and,
/// with the cwd's folder name, to where.log. A git `insteadOf` sends `git@github.com:storytold/` (the URL
/// `repo create` registers) to those remotes.
fn github(env: &Env) {
    const SCRIPT: &str = r#"#!/bin/sh
PATH=/usr/bin:/bin
d="$GH_STUB_DIR"
printf '%s\n' "$*" >> "$d/calls.log"
printf '%s: %s\n' "${PWD##*/}" "$*" >> "$d/where.log"
for f in "$d"/responses/*.args; do
  [ -e "$f" ] || continue
  prefix=$(cat "$f")
  case "$*" in
    "$prefix"*)
      b="${f%.args}"
      [ -f "$b.out" ] && cat "$b.out"
      code=0
      [ -f "$b.code" ] && code=$(cat "$b.code")
      exit "$code"
      ;;
  esac
done
case "$1 $2" in
  "auth status") exit 0 ;;
  "api user") echo me; exit 0 ;;
  "pr list") echo '[]'; exit 0 ;;
  "pr edit"|"pr ready") exit 0 ;;
  "pr view") [ -f "$d/pr-view.json" ] && cat "$d/pr-view.json" && exit 0; exit 1 ;;
  "pr create")
    repo="${PWD##*/}"; prev=""
    for a in "$@"; do
      if [ "$prev" = "--repo" ] || [ "$prev" = "-R" ]; then repo="${a##*/}"; fi
      prev="$a"
    done
    n=88
    [ -f "$d/created.log" ] && n=$((88 + $(wc -l < "$d/created.log")))
    echo "$repo" >> "$d/created.log"
    echo "https://github.com/storytold/$repo/pull/$n"
    exit 0 ;;
  "repo create")
    name="${3##*/}"; src=""; prev=""
    for a in "$@"; do
      [ "$prev" = "--source" ] && src="$a"
      case "$a" in --source=*) src="${a#--source=}" ;; esac
      prev="$a"
    done
    remote="@REMOTES@/$name.git"
    git init -q --bare -b main "$remote" || exit 1
    if [ -n "$src" ]; then
      git -C "$src" push -q "$remote" HEAD:refs/heads/main || exit 1
      git -C "$src" remote add origin "file://$remote" 2>/dev/null
    fi
    echo "https://github.com/$3"
    echo "file://$remote"
    exit 0 ;;
esac
exit 1
"#;
    let gh = env.root.join("bin/gh");
    fs::write(
        &gh,
        SCRIPT.replace("@REMOTES@", &s(&env.root.join("remotes"))),
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let remotes = format!("file://{}/", s(&env.root.join("remotes")));
    env.git(
        &env.home,
        &[
            "config",
            "--global",
            &format!("url.{remotes}.insteadOf"),
            "git@github.com:storytold/",
        ],
    );
}

/// What `github` logged as `<cwd folder>: <args>`.
fn gh_where(env: &Env) -> Vec<String> {
    fs::read_to_string(env.root.join("gh/where.log"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

/// Remotes craft-libs (with a crate), effectcraft, filmcraft and scratch, cloned into the user's old
/// `~/Projects/artCraft/common` folder next to its agent memory files. Returns that folder.
fn common_folder(env: &Env) -> PathBuf {
    let common = env.home.join("Projects/artCraft/common");
    fs::create_dir_all(&common).unwrap();
    for r in ["craft-libs", "effectcraft", "filmcraft", "scratch"] {
        let url = env.remote(r);
        if r == "craft-libs" {
            env.commit_to(
                r,
                "main",
                "crates/blur/Cargo.toml",
                "[package]\nname = \"craft-blur\"\nversion = \"0.1.0\"\n",
            );
        }
        env.git(&common, &["clone", "-q", &url, r]);
    }
    write(
        &common.join("AGENTS.md"),
        "# artCraft\n- Shared code goes in craft-libs.\n",
    );
    write(
        &common.join(".claude/memory/encoding.md"),
        "- VideoToolbox needs a session per thread.\n",
    );
    common
}

struct Pb {
    env: Env,
    brain: PathBuf,
    /// The space root, `~/Projects/artCraft`.
    root: PathBuf,
}

impl Pb {
    fn ws(&self, p: &str) -> PathBuf {
        self.root.join("work").join(p)
    }
    fn project(&self, p: &str) -> PathBuf {
        self.brain.join("spaces/artcraft/projects").join(p)
    }
    fn archive(&self, p: &str) -> PathBuf {
        self.brain
            .join("spaces/artcraft/projects/_archive")
            .join(format!("{}-{p}", today()))
    }
    fn mirror(&self, r: &str) -> PathBuf {
        self.root.join("repos").join(format!("{r}.git"))
    }
    fn remote(&self, r: &str) -> PathBuf {
        self.env.root.join("remotes").join(format!("{r}.git"))
    }
    fn space_toml(&self) -> PathBuf {
        self.brain.join("spaces/artcraft/space.toml")
    }

    /// Install the shipped example hook (examples/artcraft/hooks/link-local-libs.sh) as the space's
    /// after_workspace hook, trust it, and give it the tools it needs on the test PATH.
    fn link_local_libs(&self) {
        let env = &self.env;
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/artcraft/hooks/link-local-libs.sh");
        let text = read(&src);
        let hook = self.brain.join("spaces/artcraft/hooks/link-local-libs.sh");
        write(&hook, &text);
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        edit(
            &self.space_toml(),
            "after_workspace = \"\"",
            "after_workspace = \"hooks/link-local-libs.sh\"",
        );
        let cfg = env.home.join(".config/projectash/config.toml");
        let mut c = read(&cfg);
        c.push_str(&format!(
            "\n[trust]\n\"{}\" = \"{}\"\n",
            s(&hook),
            sha256(&hook)
        ));
        fs::write(&cfg, c).unwrap();
        let path = std::env::var_os("PATH").expect("PATH");
        for tool in ["sed", "awk", "mkdir", "mv", "rm"] {
            let real = std::env::split_paths(&path)
                .map(|d| d.join(tool))
                .find(|p| p.is_file())
                .unwrap_or_else(|| panic!("{tool} on PATH"));
            std::os::unix::fs::symlink(real, env.root.join("bin").join(tool)).unwrap();
        }
        assert_eq!(
            env.run(&["save", "-m", "link-local-libs hook"]),
            "saved brain (committed)\n"
        );
    }
}

fn sha256(p: &Path) -> String {
    for (cmd, args) in [("sha256sum", &[][..]), ("shasum", &["-a", "256"][..])] {
        if let Ok(o) = std::process::Command::new(cmd).args(args).arg(p).output()
            && o.status.success()
        {
            let out = String::from_utf8_lossy(&o.stdout);
            return out.split_whitespace().next().unwrap().to_string();
        }
    }
    panic!("need sha256sum or shasum");
}

/// The manual first run every other playbook starts from: init, space artcraft, import the old common
/// folder (dropping a scratch clone), deps and the opener edited by hand, save, sync.
fn artcraft() -> Pb {
    let env = Env::new();
    github(&env);
    let common = common_folder(&env);
    let brain = env.home.join("projectash");
    let root = env.home.join("Projects/artCraft");

    assert_eq!(
        env.run(&["init"]),
        "created brain ~/projectash (instance main)\n→ projectash space new NAME --root DIR\n"
    );
    assert!(
        env.run(&["instance", "ls"])
            .starts_with("* main  ~/projectash\n"),
        "instance ls"
    );
    assert_eq!(
        env.run(&[
            "space",
            "new",
            "artcraft",
            "--root",
            &s(&root),
            "--owner",
            "storytold"
        ]),
        "created space artcraft (root ~/Projects/artCraft)\n→ projectash repo add URL|NAME\n"
    );
    let before = read(&common.join("AGENTS.md"));
    let out = env.run(&["repo", "import", &s(&common)]);
    assert!(
        out.contains("registered: craft-libs, effectcraft, filmcraft, scratch\n"),
        "{out}"
    );
    assert!(out.contains("2 memory files waiting for triage"), "{out}");
    assert_eq!(next_line(&out), "→ projectash triage");
    assert_eq!(read(&common.join("AGENTS.md")), before);
    let imported = brain.join(format!("spaces/artcraft/imported/{}", today()));
    assert_eq!(read(&imported.join("AGENTS.md")), before);
    assert!(imported.join(".claude/memory/encoding.md").is_file());
    assert!(read(&brain.join("inbox.md")).contains("imported/"));

    assert_eq!(
        env.run(&["repo", "rm", "scratch"]),
        "removed scratch from artcraft\n→ projectash repo ls\n"
    );
    assert!(!root.join("repos/scratch.git").exists());

    // deps and the agent tool, edited by hand as space.toml and projectash.toml invite.
    let space = brain.join("spaces/artcraft/space.toml");
    for app in ["effectcraft", "filmcraft"] {
        edit(
            &space,
            &format!("[repos.{app}]\n"),
            &format!("[repos.{app}]\ndeps = [\"craft-libs\"]\n"),
        );
    }
    edit(
        &brain.join("projectash.toml"),
        "open = \"\"",
        &format!("open = \"{OPENER}\""),
    );
    assert_eq!(
        env.run(&["save", "-m", "deps and agent tool"]),
        "saved brain (committed)\n"
    );
    assert_eq!(env.git(&brain, &["status", "--porcelain"]), "");

    assert_eq!(
        env.run(&["repo", "ls", "--names"]),
        "craft-libs\neffectcraft\nfilmcraft\n"
    );
    for r in ["craft-libs", "effectcraft", "filmcraft"] {
        let m = root.join(format!("repos/{r}.git"));
        assert_eq!(env.git(&m, &["rev-parse", "--is-bare-repository"]), "true");
        assert_eq!(
            env.git(&m, &["rev-parse", "refs/remotes/origin/main"]),
            env.git(&common.join(r), &["rev-parse", "origin/main"])
        );
    }
    let out = env.run(&["sync"]);
    assert!(out.starts_with("artcraft\n"), "{out}");
    for r in ["craft-libs", "effectcraft", "filmcraft"] {
        assert!(
            out.lines()
                .any(|l| l.contains(r) && l.contains("up to date")),
            "{r}: {out}"
        );
    }
    next_line(&out);
    assert_eq!(env.run(&["path"]).trim_end(), s(&root));
    let init = env.run(&["shell-init", "zsh"]);
    assert!(init.contains("pa() {"), "{init}");
    assert!(!env.run(&["guide", "worktrees"]).is_empty());
    assert!(env.run(&["completions", "zsh"]).contains("projectash"));

    Pb { env, brain, root }
}

// ---- playbooks ----

/// §18 "First run (migrating from a common folder)".
#[test]
fn first_run() {
    let env = Env::new();
    github(&env);
    let common = common_folder(&env);
    let brain = env.home.join("projectash");
    let root = env.home.join("Projects/artCraft");
    let before = read(&common.join("AGENTS.md"));
    let setup = [
        "-y",
        "setup",
        "--brain",
        &s(&brain),
        "--remote",
        "github",
        "--push",
        "--open-cmd",
        OPENER,
        "-s",
        "artcraft",
        "--root",
        &s(&root),
        "--owner",
        "storytold",
        "--import",
        &s(&common),
    ];
    let out = step(&env, &setup);
    assert!(out.contains("eval \"$(projectash shell-init"), "{out}");
    assert!(out.contains("sync --all --quiet"), "{out}");
    let cfg = read(&env.home.join(".config/projectash/config.toml"));
    assert!(cfg.contains("main = \"~/projectash\""), "{cfg}");
    let p = toml(&brain.join("projectash.toml"));
    assert_eq!(p["agents"]["open"].as_str(), Some(OPENER));
    assert_eq!(p["git"]["push"].as_bool(), Some(true));
    assert_eq!(p["default_space"].as_str(), Some("artcraft"));
    // the brain's private GitHub remote
    assert!(
        env.gh_calls()
            .iter()
            .any(|c| c.starts_with("repo create me/projectash-brain") && c.contains("--private")),
        "{:?}",
        env.gh_calls()
    );
    let brain_remote = env.root.join("remotes/projectash-brain.git");
    let pushed = ref_of(&env, &brain_remote, "main").expect("brain pushed to its new remote");
    assert!(is_ancestor(&env, &brain, &pushed, "HEAD"));
    // repos imported, memory waiting for triage, old folder untouched
    let space = toml(&brain.join("spaces/artcraft/space.toml"));
    for r in ["craft-libs", "effectcraft", "filmcraft"] {
        assert!(space["repos"].get(r).is_some(), "{r} registered");
        let main = root.join("work/main").join(r);
        assert_eq!(branch(&env, &main), "HEAD", "work/main/{r} is detached");
        assert_eq!(
            head(&env, &main),
            env.git(
                &root.join(format!("repos/{r}.git")),
                &["rev-parse", "refs/remotes/origin/main"]
            )
        );
    }
    let imported = brain.join(format!("spaces/artcraft/imported/{}", today()));
    assert_eq!(read(&imported.join("AGENTS.md")), before);
    assert!(read(&brain.join("inbox.md")).contains("imported/"));
    assert_eq!(read(&common.join("AGENTS.md")), before);
    assert_eq!(
        env.git(&common.join("effectcraft"), &["status", "--porcelain"]),
        ""
    );

    // Re-running skips the finished steps.
    step(&env, &setup);
    assert_eq!(
        env.gh_calls()
            .iter()
            .filter(|c| c.starts_with("repo create"))
            .count(),
        1,
        "setup re-created the brain remote"
    );

    // pa open main
    step(&env, &["open", "main"]);
    let main = root.join("work/main");
    assert!(main.join(".opened").is_file(), "agent tool launched");
    assert!(read(&main.join("AGENTS.md")).contains("# main · artcraft (overview)"));
    assert_eq!(
        env.run_in(&main.join("effectcraft"), &["prompt"]),
        "artcraft/main\n"
    );

    // Then open ~/projectash in the agent tool and run pa triage.
    let out = step(&env, &["-C", &s(&brain), "triage"]);
    assert!(out.contains("imported"), "{out}");
    // The agent files the imported memory and cleans up.
    write(
        &brain.join("spaces/artcraft/learnings.md"),
        "- VideoToolbox needs a session per thread.\n",
    );
    fs::remove_dir_all(brain.join("spaces/artcraft/imported")).unwrap();
    fs::write(brain.join("inbox.md"), "# Inbox\n\n").unwrap();
    let out = step(&env, &["save", "-m", "triage"]);
    assert!(out.contains("pushed to origin"), "{out}");
    assert_eq!(
        env.git(&brain_remote, &["log", "-1", "--format=%s", "main"]),
        "save: triage"
    );
}

/// §18 "Quick single-repo fix that grows".
#[test]
fn quick_fix_that_grows() {
    let pb = artcraft();
    let env = &pb.env;
    pb.link_local_libs();
    let ws = pb.ws("blur-edge");
    let w = s(&ws);

    // pa new blur-edge effectcraft --open
    let out = step(env, &["new", "blur-edge", "effectcraft", "--open"]);
    next_line(&out);
    let fx = ws.join("effectcraft");
    assert_eq!(branch(env, &fx), "blur-edge");
    assert_eq!(
        head(env, &fx),
        env.git(
            &pb.mirror("effectcraft"),
            &["rev-parse", "refs/remotes/origin/main"]
        )
    );
    assert_eq!(
        env.git(&fx, &["config", "branch.blur-edge.merge"]),
        "refs/heads/blur-edge"
    );
    assert!(!ws.join("craft-libs").exists());
    assert!(
        ws.join(".opened").is_file(),
        "--open launched the agent tool"
    );
    let agents = read(&ws.join("AGENTS.md"));
    assert!(agents.contains("# blur-edge · artcraft\n"), "{agents}");
    assert!(agents.contains("| effectcraft/ |"), "{agents}");
    assert_eq!(read(&ws.join("CLAUDE.md")), agents);
    let project = toml(&pb.project("blur-edge").join("project.toml"));
    assert_eq!(project["blueprint"].as_str(), Some("fix"));
    assert_eq!(
        project["repos"]["effectcraft"]["base"].as_str(),
        Some("main")
    );
    assert!(read(&pb.project("blur-edge").join("notes.md")).contains("## Problem"));
    assert_eq!(env.git(&pb.brain, &["status", "--porcelain"]), "");
    assert_eq!(env.run_in(&fx, &["prompt"]), "artcraft/blur-edge\n");
    assert_eq!(env.run(&["path", "blur-edge"]).trim_end(), w);
    let out = env.run(&["-C", &w, "context"]);
    assert!(out.starts_with("wrote "), "{out}");

    // …the agent works; it realises the kernel belongs in craft-libs…
    let fx_sha = commit(env, &fx, "src/blur.rs", "fn blur() {}\n", "Fix blur edge");
    // pa add craft-libs: appears in the open folder, same branch; the hook links local libs.
    let out = step(env, &["-C", &s(&fx), "add", "craft-libs"]);
    next_line(&out);
    let libs = ws.join("craft-libs");
    assert_eq!(branch(env, &libs), "blur-edge");
    assert_eq!(head(env, &fx), fx_sha, "add left effectcraft alone");
    assert!(read(&ws.join("AGENTS.md")).contains("| craft-libs/ |"));
    assert!(
        toml(&pb.project("blur-edge").join("project.toml"))["repos"]
            .get("craft-libs")
            .is_some()
    );
    let cargo = read(&ws.join(".cargo/config.toml"));
    assert!(
        cargo.contains(&format!(
            "craft-blur = {{ path = \"{}\" }}",
            s(&libs.join("crates/blur"))
        )),
        "{cargo}"
    );
    commit(
        env,
        &libs,
        "crates/blur/src/kernel.rs",
        "pub fn kernel() {}\n",
        "Premultiplied blur kernel",
    );

    // pa run -- cargo test (any command: here one that needs no toolchain)
    let out = step(env, &["-C", &w, "run", "--", "/bin/cat", "README.md"]);
    let (l, a) = (
        out.find("# craft-libs").expect(&out),
        out.find("# effectcraft").expect(&out),
    );
    assert!(l < a, "craft-libs runs first (deps):\n{out}");

    // pa push && pa pr
    let mains: Vec<_> = ["craft-libs", "effectcraft"]
        .iter()
        .map(|r| ref_of(env, &pb.remote(r), "main"))
        .collect();
    step(env, &["-C", &w, "push"]);
    for (r, main) in ["craft-libs", "effectcraft"].iter().zip(&mains) {
        assert_eq!(
            ref_of(env, &pb.remote(r), "blur-edge"),
            Some(head(env, &ws.join(r))),
            "{r} pushed"
        );
        assert_eq!(
            &ref_of(env, &pb.remote(r), "main"),
            main,
            "{r} main untouched"
        );
    }
    let out = step(env, &["-C", &w, "-y", "pr"]);
    next_line(&out);
    assert_eq!(
        read(&env.root.join("gh/created.log")),
        "craft-libs\neffectcraft\n",
        "craft-libs PR first: {:?}",
        gh_where(env)
    );
    // PR bodies span several lines of calls.log; the managed block is one line of its own.
    let calls = env.gh_calls().join("\n");
    let block = calls
        .lines()
        .rev()
        .find(|l| l.contains("craft-libs#88") && l.contains("effectcraft#89"))
        .unwrap_or_else(|| panic!("no managed block links both PRs:\n{calls}"));
    assert!(
        block.find("craft-libs#88") < block.find("effectcraft#89"),
        "merge order craft-libs → effectcraft: {block}"
    );

    // after both merge:
    for r in ["craft-libs", "effectcraft"] {
        env.git(
            &pb.remote(r),
            &["update-ref", "refs/heads/main", "refs/heads/blur-edge"],
        );
    }
    let out = step(env, &["done", "blur-edge"]);
    next_line(&out);
    assert!(!ws.exists(), "workspace removed");
    assert!(!pb.project("blur-edge").exists());
    assert!(read(&pb.archive("blur-edge").join("notes.md")).contains("## Closed"));
    for r in ["craft-libs", "effectcraft"] {
        assert_eq!(
            ref_of(env, &pb.mirror(r), "blur-edge"),
            None,
            "{r}: merged branch deleted"
        );
        assert!(
            ref_of(env, &pb.remote(r), "blur-edge").is_some(),
            "{r}: remote branch kept"
        );
    }
    assert_eq!(env.git(&pb.brain, &["status", "--porcelain"]), "");
}

/// §18 "Long cross-repo project".
#[test]
fn long_cross_repo_project() {
    let pb = artcraft();
    let env = &pb.env;
    let ws = pb.ws("hardware-encoding");
    let w = s(&ws);
    let repos = ["craft-libs", "effectcraft", "filmcraft"];

    // pa new hardware-encoding effectcraft filmcraft --blueprint feature (+ craft-libs via deps)
    let out = step(
        env,
        &[
            "new",
            "hardware-encoding",
            "effectcraft",
            "filmcraft",
            "--blueprint",
            "feature",
        ],
    );
    next_line(&out);
    for r in repos {
        assert_eq!(branch(env, &ws.join(r)), "hardware-encoding", "{r}");
    }
    let notes = read(&pb.project("hardware-encoding").join("notes.md"));
    assert!(
        notes.contains("## Goal") && notes.contains("## Next steps"),
        "{notes}"
    );
    commit(
        env,
        &ws.join("craft-libs"),
        "crates/enc/lib.rs",
        "pub trait Encoder {}\n",
        "Encoder trait",
    );
    commit(
        env,
        &ws.join("effectcraft"),
        "src/encode.rs",
        "fn encode() { vt() }\n",
        "Hardware encode path",
    );
    commit(
        env,
        &ws.join("filmcraft"),
        "src/export.rs",
        "fn export() {}\n",
        "Export via encoder",
    );

    // pa resume: every session starts here
    let out = step(env, &["-C", &w, "resume"]);
    assert!(out.contains("hardware-encoding"), "{out}");
    for r in repos {
        assert!(out.contains(r), "{r}: {out}");
    }
    assert!(out.contains("Hardware encode path"), "{out}");
    next_line(&out);

    // pa update: libs rebased first, then apps
    env.commit_to("craft-libs", "main", "CHANGELOG.md", "- 0.2\n");
    let out = step(env, &["-C", &w, "update"]);
    let row = |r: &str| {
        out.lines()
            .find(|l| l.trim_start().starts_with(r))
            .unwrap_or_else(|| panic!("no {r} row:\n{out}"))
            .to_string()
    };
    assert!(row("craft-libs").contains("updated"), "{out}");
    assert!(row("effectcraft").contains("already current"), "{out}");
    let libs = ws.join("craft-libs");
    assert!(is_ancestor(env, &libs, "origin/main", "HEAD"));
    assert_eq!(branch(env, &libs), "hardware-encoding");
    assert!(
        env.git(&libs, &["log", "--format=%s"])
            .contains("Encoder trait")
    );

    // on conflict: fix → pa update --continue
    env.commit_to("craft-libs", "main", "CHANGELOG.md", "- 0.3\n");
    env.commit_to(
        "effectcraft",
        "main",
        "src/encode.rs",
        "fn encode() { sw() }\n",
    );
    let o = step_code(env, &["-C", &w, "update"], 4);
    let all = o.all();
    assert!(
        all.contains("effectcraft: conflict in src/encode.rs"),
        "{all}"
    );
    assert!(all.contains("update --continue"), "{all}");
    assert!(ws.join(".projectash/update.toml").is_file());
    assert!(
        is_ancestor(env, &libs, "origin/main", "HEAD"),
        "libs before apps"
    );
    let fx = ws.join("effectcraft");
    write(&fx.join("src/encode.rs"), "fn encode() { vt_or_sw() }\n");
    env.git(&fx, &["add", "src/encode.rs"]);
    let out = step(env, &["-C", &w, "update", "--continue"]);
    next_line(&out);
    assert!(!ws.join(".projectash/update.toml").exists());
    assert_eq!(branch(env, &fx), "hardware-encoding");
    assert!(is_ancestor(env, &fx, "origin/main", "HEAD"));
    assert_eq!(
        read(&fx.join("src/encode.rs")),
        "fn encode() { vt_or_sw() }\n"
    );
    assert_eq!(env.git(&fx, &["status", "--porcelain"]), "");

    // pa status
    let out = step(env, &["-C", &w, "status"]);
    for r in repos {
        assert!(out.contains(r), "{r}: {out}");
    }
    next_line(&out);
}

/// §18 "Two agents, two approaches".
#[test]
fn two_agents_two_approaches() {
    let pb = artcraft();
    let env = &pb.env;
    let ws = pb.ws("hardware-encoding");
    step(
        env,
        &[
            "new",
            "hardware-encoding",
            "effectcraft",
            "--blueprint",
            "feature",
        ],
    );
    let fx = ws.join("effectcraft");
    let parent = commit(
        env,
        &fx,
        "src/encode.rs",
        "fn encode() {}\n",
        "Encoder skeleton",
    );

    // pa fork hardware-encoding-vt --open: agent B tries VideoToolbox-first
    let out = step(
        env,
        &["-C", &s(&ws), "fork", "hardware-encoding-vt", "--open"],
    );
    next_line(&out);
    let fws = pb.ws("hardware-encoding-vt");
    let ffx = fws.join("effectcraft");
    assert_eq!(branch(env, &ffx), "hardware-encoding-vt");
    assert_eq!(head(env, &ffx), parent, "fork starts at the parent's head");
    assert_eq!(branch(env, &fws.join("craft-libs")), "hardware-encoding-vt");
    assert!(fws.join(".opened").is_file());
    let project = toml(&pb.project("hardware-encoding-vt").join("project.toml"));
    assert_eq!(project["forked_from"].as_str(), Some("hardware-encoding"));
    assert!(
        read(&pb.project("hardware-encoding-vt").join("notes.md"))
            .contains("Forked from hardware-encoding")
    );
    let vt = commit(env, &ffx, "src/vt.rs", "fn vt() {}\n", "VideoToolbox first");

    // winner chosen: in the parent's effectcraft worktree: git merge hardware-encoding-vt
    env.git(&fx, &["merge", "-q", "--no-edit", "hardware-encoding-vt"]);
    assert_eq!(head(env, &fx), vt);

    // Its work exists only locally, so done refuses without --force.
    let o = step_code(env, &["done", "hardware-encoding-vt"], 3);
    assert!(o.stderr.contains("effectcraft"), "{}", o.stderr);
    assert!(fws.exists());
    // pa done hardware-encoding-vt --force: its branches are already merged into the parent
    step(env, &["-y", "done", "hardware-encoding-vt", "--force"]);
    assert!(!fws.exists());
    assert!(pb.archive("hardware-encoding-vt").is_dir());
    assert_eq!(head(env, &fx), vt, "parent keeps the merged work");
    assert!(fx.join("src/vt.rs").is_file());
    assert_eq!(branch(env, &fx), "hardware-encoding");
}

/// §18 "PR review".
#[test]
fn pr_review() {
    let pb = artcraft();
    let env = &pb.env;
    let remote = pb.remote("effectcraft");
    let pr = env.commit_to(
        "effectcraft",
        "alice-timeline",
        "src/timeline.rs",
        "fn faster() {}\n",
    );
    env.git(&remote, &["update-ref", "refs/pull/412/head", &pr]);
    env.git(&remote, &["branch", "-D", "alice-timeline"]);
    fs::write(
        env.root.join("gh/pr-view.json"),
        r#"{"title":"Speed up timeline","author":{"login":"alice"},"url":"https://github.com/storytold/effectcraft/pull/412","number":412}"#,
    )
    .unwrap();

    // pa review effectcraft 412 --open
    let out = step(env, &["review", "effectcraft", "412", "--open"]);
    next_line(&out);
    let ws = pb.ws("review-effectcraft-412");
    assert_eq!(
        head(env, &ws.join("effectcraft")),
        pr,
        "PR head checked out"
    );
    assert!(ws.join(".opened").is_file());
    let project = toml(&pb.project("review-effectcraft-412").join("project.toml"));
    assert_eq!(project["blueprint"].as_str(), Some("review"));
    let notes = read(&pb.project("review-effectcraft-412").join("notes.md"));
    assert!(notes.contains("# Review: Speed up timeline"), "{notes}");
    assert!(
        notes.contains("https://github.com/storytold/effectcraft/pull/412"),
        "{notes}"
    );

    // pa learn --to repo:effectcraft "Timeline tests need FFMPEG_PATH set"
    let out = step(
        env,
        &[
            "-C",
            &s(&ws.join("effectcraft")),
            "learn",
            "--to",
            "repo:effectcraft",
            "Timeline tests need FFMPEG_PATH set",
        ],
    );
    assert!(out.contains("repo:effectcraft"), "{out}");
    let inbox = read(&pb.brain.join("inbox.md"));
    assert!(
        inbox.contains(&format!(
            "- [{}] to=repo:effectcraft from=review-effectcraft-412 · Timeline tests need FFMPEG_PATH set",
            today()
        )),
        "{inbox}"
    );
    assert_eq!(env.git(&pb.brain, &["status", "--porcelain"]), "");

    // pa done review-effectcraft-412: safe without --force, nothing was committed locally
    let out = step(env, &["done", "review-effectcraft-412"]);
    assert!(!ws.exists());
    assert!(pb.archive("review-effectcraft-412").is_dir());
    assert!(
        out.contains("triage"),
        "done suggests triage for the inbox entry:\n{out}"
    );
}

/// §18 "Make a pattern reusable".
#[test]
fn make_a_pattern_reusable() {
    let pb = artcraft();
    let env = &pb.env;
    step(
        env,
        &[
            "new",
            "hardware-encoding",
            "effectcraft",
            "filmcraft",
            "--blueprint",
            "feature",
        ],
    );
    let rules = "# Rules\n- Encode on a worker thread, never the UI thread.\n";
    let p = pb.project("hardware-encoding");
    write(&p.join("rules.md"), rules);
    write(
        &p.join("workflows/encode-check/SKILL.md"),
        "---\nname: encode-check\ndescription: compare encoder output across apps\n---\n# encode-check\n",
    );
    assert_eq!(
        env.run(&["save", "-m", "hardware-encoding rules"]),
        "saved brain (committed)\n"
    );

    // pa blueprint save suite-feature --from hardware-encoding
    let out = step(
        env,
        &[
            "blueprint",
            "save",
            "suite-feature",
            "--from",
            "hardware-encoding",
        ],
    );
    assert!(
        next_line(&out).contains("--blueprint suite-feature"),
        "{out}"
    );
    let bp = pb.brain.join("spaces/artcraft/blueprints/suite-feature");
    let t = toml(&bp.join("blueprint.toml"));
    assert_eq!(t["kind"].as_str(), Some("project"));
    let listed: Vec<&str> = t["repos"]
        .as_array()
        .expect("repos")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    for r in ["craft-libs", "effectcraft", "filmcraft"] {
        assert!(listed.contains(&r), "{r} in {listed:?}");
    }
    assert_eq!(read(&bp.join("rules.md")), rules);
    assert!(bp.join("workflows/encode-check/SKILL.md").is_file());
    let notes = read(&bp.join("notes.md"));
    assert!(notes.contains("## Goal"), "{notes}");
    assert!(
        notes.lines().all(|l| l.is_empty() || l.starts_with('#')),
        "headings only:\n{notes}"
    );
    assert_eq!(env.git(&pb.brain, &["status", "--porcelain"]), "");

    // pa new plugin-system --blueprint suite-feature
    step(
        env,
        &["new", "plugin-system", "--blueprint", "suite-feature"],
    );
    let ws = pb.ws("plugin-system");
    for r in ["craft-libs", "effectcraft", "filmcraft"] {
        assert_eq!(branch(env, &ws.join(r)), "plugin-system", "{r}");
    }
    assert_eq!(read(&pb.project("plugin-system").join("rules.md")), rules);
    assert!(read(&ws.join("AGENTS.md")).contains("Encode on a worker thread"));
    assert!(ws.join(".claude/skills/encode-check/SKILL.md").is_file());
}

/// §18 "Spawn a new repo".
#[test]
fn spawn_a_new_repo() {
    let pb = artcraft();
    let env = &pb.env;
    let bp = pb.brain.join("spaces/artcraft/blueprints/rust-app");
    write(
        &bp.join("blueprint.toml"),
        "kind = \"repo\"\ndescription = \"Rust binary on craft-libs\"\nvisibility = \"private\"\n",
    );
    write(
        &bp.join("files/Cargo.toml"),
        "[package]\nname = \"{{name}}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(&bp.join("files/src/main.rs"), "fn main() {}\n");
    write(&bp.join("repo.toml"), "deps = [\"craft-libs\"]\n");
    write(&bp.join("rules.md"), "# Rules\n- Errors use anyhow.\n");
    assert_eq!(
        env.run(&["save", "-m", "rust-app blueprint"]),
        "saved brain (committed)\n"
    );

    // pa repo create texturecraft-cli --blueprint rust-app
    let out = step(
        env,
        &[
            "repo",
            "create",
            "texturecraft-cli",
            "--blueprint",
            "rust-app",
        ],
    );
    assert!(next_line(&out).contains("texturecraft-cli"), "{out}");
    assert!(
        env.gh_calls()
            .iter()
            .any(|c| c.starts_with("repo create storytold/texturecraft-cli")
                && c.contains("--private")),
        "{:?}",
        env.gh_calls()
    );
    let remote = pb.remote("texturecraft-cli");
    assert_eq!(
        env.git(&remote, &["log", "-1", "--format=%s", "main"]),
        "Initial commit from projectash blueprint rust-app"
    );
    assert!(
        env.git(&remote, &["show", "main:Cargo.toml"])
            .contains("name = \"texturecraft-cli\"")
    );
    let space = toml(&pb.space_toml());
    let repo = &space["repos"]["texturecraft-cli"];
    assert_eq!(
        repo["deps"].as_array().map(|a| a.len()),
        Some(1),
        "{repo:?}"
    );
    assert_eq!(repo["deps"][0].as_str(), Some("craft-libs"));
    let mirror = pb.mirror("texturecraft-cli");
    assert_eq!(
        env.git(&mirror, &["rev-parse", "--is-bare-repository"]),
        "true"
    );
    assert!(
        pb.brain
            .join("spaces/artcraft/repos/texturecraft-cli/rules.md")
            .is_file()
    );
    assert_eq!(env.git(&pb.brain, &["status", "--porcelain"]), "");

    // pa new first-cut texturecraft-cli --deps --open
    step(
        env,
        &["new", "first-cut", "texturecraft-cli", "--deps", "--open"],
    );
    let ws = pb.ws("first-cut");
    for r in ["texturecraft-cli", "craft-libs"] {
        assert_eq!(branch(env, &ws.join(r)), "first-cut", "{r}");
    }
    assert!(ws.join("texturecraft-cli/Cargo.toml").is_file());
    assert!(ws.join(".opened").is_file());
}

/// §18 "Second machine": setup --from the brain, then open brings pushed branches back.
#[test]
fn second_machine() {
    let a = artcraft();
    let env = &a.env;
    let url = env.bare("projectash-brain");
    edit(
        &a.brain.join("projectash.toml"),
        "push = false",
        "push = true",
    );
    env.git(&a.brain, &["remote", "add", "origin", &url]);
    let out = env.run(&["save", "-m", "publish brain"]);
    assert!(out.contains("pushed to origin"), "{out}");

    let ws = a.ws("hardware-encoding");
    step(
        env,
        &[
            "new",
            "hardware-encoding",
            "effectcraft",
            "--blueprint",
            "feature",
        ],
    );
    let pushed = commit(
        env,
        &ws.join("effectcraft"),
        "src/encode.rs",
        "fn encode() {}\n",
        "Encoder",
    );
    step(env, &["-C", &s(&ws), "push"]);
    env.run(&["save"]);
    let remote = env.root.join("remotes/projectash-brain.git");
    env.git(
        &remote,
        &[
            "cat-file",
            "-e",
            "main:spaces/artcraft/projects/hardware-encoding/project.toml",
        ],
    );

    // machine B
    let b = Env::new();
    let out = step(&b, &["-y", "setup", "--from", &url]);
    assert!(out.contains("hardware-encoding"), "{out}");
    assert!(out.contains("open hardware-encoding"), "{out}");
    let root = b.home.join("Projects/artCraft");
    for r in ["craft-libs", "effectcraft", "filmcraft"] {
        let m = root.join(format!("repos/{r}.git"));
        assert_eq!(
            b.git(&m, &["rev-parse", "--is-bare-repository"]),
            "true",
            "{r}"
        );
    }
    step(&b, &["open", "hardware-encoding"]);
    let bws = root.join("work/hardware-encoding");
    let fx = bws.join("effectcraft");
    assert_eq!(branch(&b, &fx), "hardware-encoding");
    assert_eq!(head(&b, &fx), pushed, "pushed branch came back");
    assert_eq!(
        b.git(&fx, &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/hardware-encoding"
    );
    assert_eq!(branch(&b, &bws.join("craft-libs")), "hardware-encoding");
    assert!(bws.join(".opened").is_file());
}

/// §18 "Non-artCraft work": a second space; global knowledge applies there, artcraft knowledge stays out.
#[test]
fn non_artcraft_work() {
    let pb = artcraft();
    let env = &pb.env;
    // Knowledge a triage session filed into layers.
    let global = pb.brain.join("global/rules.md");
    let mut g = read(&global);
    g.push_str("- GLOBAL-RULE: keep commits small.\n");
    fs::write(&global, g).unwrap();
    write(
        &pb.brain.join("spaces/artcraft/rules.md"),
        "# Rules\n- ARTCRAFT-RULE: shared code lives in craft-libs.\n",
    );
    assert_eq!(
        env.run(&["save", "-m", "triage"]),
        "saved brain (committed)\n"
    );

    // pa space new personal --root ~/Projects/personal
    let personal = env.home.join("Projects/personal");
    assert_eq!(
        env.run(&["space", "new", "personal", "--root", &s(&personal)]),
        "created space personal (root ~/Projects/personal)\n→ projectash repo add URL|NAME\n"
    );
    let ls = env.run(&["space", "ls"]);
    assert!(
        ls.starts_with("* artcraft  "),
        "artcraft stays the default:\n{ls}"
    );
    assert!(ls.contains("\n  personal  "), "{ls}");
    let url = env.remote("site");
    let out = env.run(&["-s", "personal", "repo", "add", &url]);
    assert!(out.starts_with("site  main  "), "{out}");
    assert_eq!(next_line(&out), "→ projectash new NAME site");
    assert_eq!(
        env.run(&["-s", "personal", "repo", "ls", "--names"]),
        "site\n"
    );
    assert_eq!(
        env.run(&["repo", "ls", "--names"]),
        "craft-libs\neffectcraft\nfilmcraft\n"
    );
    let out = env.run(&["-s", "personal", "sync"]);
    assert!(out.starts_with("personal\n  site  up to date\n"), "{out}");
    assert!(!out.contains("effectcraft"), "{out}");
    assert_eq!(env.run_in(&personal, &["path"]).trim_end(), s(&personal));

    step(env, &["-s", "personal", "new", "site-redesign", "site"]);
    let ws = personal.join("work/site-redesign");
    assert_eq!(branch(env, &ws.join("site")), "site-redesign");
    let agents = read(&ws.join("AGENTS.md"));
    assert!(agents.contains("# site-redesign · personal\n"), "{agents}");
    assert!(
        agents.contains("GLOBAL-RULE"),
        "global knowledge applies:\n{agents}"
    );
    assert!(
        !agents.contains("ARTCRAFT-RULE"),
        "artcraft knowledge stays out:\n{agents}"
    );
    assert!(agents.contains("Repos in this space: site."), "{agents}");
    assert_eq!(
        env.run_in(&ws.join("site"), &["prompt"]),
        "personal/site-redesign\n"
    );
    let explain = env.run(&["-C", &s(&ws), "context", "--explain"]);
    assert!(explain.contains("global/rules.md"), "{explain}");
    assert!(!explain.contains("artcraft"), "{explain}");
}

/// A worker hands off bounded context, then a curated learning reaches a fresh machine.
#[test]
fn acceptance_cold_start_shared_learning() {
    let a = Env::new();
    let libs = a.remote("libs");
    let app = a.remote("app");
    let root = a.home.join("code/demo");
    let brain = a.home.join("projectash");
    step(
        &a,
        &[
            "setup",
            "-y",
            "--brain",
            &s(&brain),
            "-s",
            "demo",
            "--root",
            &s(&root),
            "--owner",
            "tester",
            "--repos",
            &format!("{libs},{app}"),
        ],
    );
    step(&a, &["-s", "demo", "new", "feature", "libs", "app"]);
    let ws = root.join("work/feature");
    let notes = brain.join("spaces/demo/projects/feature/notes.md");
    let history = (1..=40)
        .map(|i| format!("- attempt {i:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    write(
        &notes,
        &format!("# feature\n\n## Status\n{history}\n\n## Next steps\n- inspect libs/src/encode\n"),
    );
    write(
        &brain.join("global/rules.md"),
        "# Rules\n- Always verify the shared contract.\n",
    );
    write(
        &brain.join("spaces/demo/repos/libs/knowledge/encode.md"),
        "---\ntitle: Encoding\ndescription: Encoder contract\npaths: src/encode\n---\n# Encoding\n- unrelated private body marker\n",
    );
    step(&a, &["-C", &s(&ws), "fork", "worker"]);
    let child = root.join("work/worker");
    let child_notes = brain.join("spaces/demo/projects/worker/notes.md");
    let handoff = read(&child_notes);
    assert!(
        handoff.contains("attempt 40") && !handoff.contains("attempt 01"),
        "{handoff}"
    );
    let mut assignment = handoff;
    assignment.push_str("\n## Assignment\nOwner: worker\nPaths: libs:src/encode\nAcceptance: preserve the contract\n");
    write(&child_notes, &assignment);
    let board = step(&a, &["-s", "demo", "board"]);
    assert!(
        board.contains("worker") && board.contains("src/encode"),
        "{board}"
    );
    let topics = step(
        &a,
        &[
            "-C",
            &s(&child),
            "recall",
            "--path",
            "libs/src/encode/new.rs",
        ],
    );
    assert!(
        topics.contains("Encoder contract") && !topics.contains("unrelated private body marker"),
        "{topics}"
    );
    step(
        &a,
        &[
            "-C",
            &s(&child),
            "learn",
            "--to",
            "repo:libs",
            "Encoder requires a session per thread",
        ],
    );
    let inbox = brain.join("inbox.md");
    assert!(read(&inbox).contains("Encoder requires a session per thread"));
    let url = a.bare("brain");
    a.git(&brain, &["remote", "add", "origin", &url]);
    edit(
        &brain.join("projectash.toml"),
        "push = false",
        "push = true",
    );
    // The user teaches a procedure after the fork. Both parts should reach the existing worker.
    let compare = brain.join("spaces/demo/repos/libs/workflows/compare/SKILL.md");
    write(
        &compare,
        "---\nname: compare\ndescription: Compare encoder results\n---\nUse measure for the baseline.\n",
    );
    let measure = brain.join("spaces/demo/workflows/measure/SKILL.md");
    write(
        &measure,
        "---\nname: measure\ndescription: Collect samples\n---\nTake two readings.\n",
    );
    step(&a, &["save", "-m", "initial handoff"]);
    for repo in ["libs", "app"] {
        a.git(&child.join(repo), &["push", "-q", "origin", "worker"]);
    }
    let b = Env::new();
    let second = b.home.join("projectash");
    step(&b, &["setup", "-y", "--from", &url, "--brain", &s(&second)]);
    step(&b, &["-s", "demo", "open", "worker"]);
    let second_ws = b.home.join("code/demo/work/worker");
    let skills = second_ws.join(".claude/skills");
    let index = step(&b, &["-C", &s(&second_ws), "context", "--print"]);
    for trigger in [
        "teach-workflow",
        "Compare encoder results",
        "Collect samples",
    ] {
        assert!(index.contains(trigger), "{index}");
    }
    assert!(
        !index.contains("Use measure for the baseline") && !index.contains("Take two readings")
    );
    assert!(read(&skills.join("compare/SKILL.md")).contains("Use measure for the baseline"));
    assert!(read(&skills.join("measure/SKILL.md")).contains("Take two readings"));
    assert!(!skills.join("summarize-run").exists());
    write(
        &brain.join("spaces/demo/workflows/report/SKILL.md"),
        "---\nname: summarize-run\ndescription: Compare the samples\n---\nOnly report verified results.\n",
    );
    edit(&measure, "Take two readings", "Take three readings");
    edit(&measure, "Collect samples", "Collect repeated samples");
    // A human moves the inbox observation into the topic and publishes it.
    write(&inbox, "# Inbox\n\n");
    write(
        &brain.join("spaces/demo/repos/libs/knowledge/encode.md"),
        "---\ntitle: Encoding\ndescription: Encoder contract\npaths: src/encode\n---\n# Encoding\n- Encoder requires a session per thread.\n",
    );
    step(&a, &["save", "-m", "curate encoder learning"]);
    step(&b, &["-s", "demo", "sync"]);
    let refreshed = read(&second_ws.join("AGENTS.md"));
    assert_eq!(refreshed.matches("- `measure`:").count(), 1);
    assert!(
        refreshed.contains("Collect repeated samples")
            && !refreshed.contains("Take three readings")
    );
    assert!(read(&skills.join("summarize-run/SKILL.md")).contains("Only report verified results"));
    assert!(!refreshed.contains("Only report verified results"));
    for (name, trigger) in [
        ("summarize-run", "Compare the samples"),
        ("measure", "Collect repeated samples"),
    ] {
        let results = step(&b, &["-C", &s(&second_ws), "recall", name]);
        assert!(results.contains(trigger), "{results}");
    }
    let updated = read(&skills.join("measure/SKILL.md"));
    assert!(updated.contains("Take three readings") && !updated.contains("Take two readings"));
    let found = step(
        &b,
        &[
            "-C",
            &s(&second_ws),
            "recall",
            "--path",
            "libs/src/encode/new.rs",
        ],
    );
    assert!(found.contains("Encoder contract"), "{found}");
    assert!(
        read(&second.join("spaces/demo/repos/libs/knowledge/encode.md"))
            .contains("Encoder requires a session per thread")
    );
    assert!(read(&second_ws.join("AGENTS.md")).contains("Always verify the shared contract"));
}
