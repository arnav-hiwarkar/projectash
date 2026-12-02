//! repo import DIR (SPEC §9.2).

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

fn space_toml(env: &Env) -> String {
    fs::read_to_string(brain(env).join("spaces/demo/space.toml")).unwrap()
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// `old/<name>`: a working clone of a fresh remote `<name>`.
fn clone_into(env: &Env, old: &Path, name: &str) {
    let url = env.remote(name);
    env.git(old, &["clone", "-q", &url, name]);
}

/// A folder of existing clones: alpha and beta with origins, `local` without, plus memory files.
fn old_folder(env: &Env) -> PathBuf {
    let old = env.root.join("old");
    fs::create_dir_all(&old).unwrap();
    clone_into(env, &old, "alpha");
    clone_into(env, &old, "beta");
    env.git(&old, &["init", "-q", "local"]);
    write(&old.join("AGENTS.md"), "# agents\n");
    write(&old.join("CLAUDE.md"), "# claude\n");
    write(&old.join("notes/deep/x.md"), "note\n");
    write(&old.join(".claude/memo.md"), "memo\n");
    write(&old.join(".claude/settings.json"), "{}\n");
    write(&old.join("notes/todo.txt"), "not md\n");
    write(&old.join("README.md"), "not memory\n");
    write(&old.join("alpha/notes/inside.md"), "inside a repo\n");
    old
}

/// Every path under `dir` with its kind, size, mtime, mode and (for files) its bytes, sorted.
fn snapshot(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            let m = fs::symlink_metadata(&p).unwrap();
            let head = format!(
                "{} size={} mtime={}.{} mode={:o}",
                p.display(),
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.mode()
            );
            if m.is_dir() {
                out.push(format!("{head} dir"));
                walk(&p, out);
            } else if m.file_type().is_symlink() {
                out.push(format!(
                    "{head} -> {}",
                    fs::read_link(&p).unwrap().display()
                ));
            } else {
                out.push(format!("{head} {:?}", fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out.sort();
    out
}

fn import(env: &Env, args: &[&str]) -> String {
    let mut all = vec!["-s", "demo", "repo", "import"];
    all.extend(args);
    env.run(&all)
}

#[test]
fn import_registers_repos_and_memory() {
    let env = Env::new();
    let code = env.space("demo", &[]);
    let old = old_folder(&env);
    let before = snapshot(&old);

    let o = import(&env, &[&old.display().to_string()]);
    assert_eq!(
        o,
        "registered: alpha, beta\nskipped: local (no origin remote)\n\
         4 memory files waiting for triage\n→ projectash triage\n"
    );
    assert_eq!(snapshot(&old), before, "the imported folder changed");

    let toml = space_toml(&env);
    assert!(
        toml.contains("[repos.alpha]") && toml.contains("[repos.beta]"),
        "{toml}"
    );
    assert!(!toml.contains("[repos.local]"), "{toml}");
    assert!(toml.contains("default = \"main\""), "{toml}");
    for r in ["alpha", "beta"] {
        let m = code.join(format!("repos/{r}.git"));
        assert_eq!(env.git(&m, &["rev-parse", "--is-bare-repository"]), "true");
        assert!(
            !env.git(&m, &["rev-parse", "refs/remotes/origin/main"])
                .is_empty()
        );
    }

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let imported = brain(&env).join(format!("spaces/demo/imported/{today}"));
    assert_eq!(
        fs::read_to_string(imported.join("AGENTS.md")).unwrap(),
        "# agents\n"
    );
    assert_eq!(
        fs::read_to_string(imported.join("CLAUDE.md")).unwrap(),
        "# claude\n"
    );
    assert_eq!(
        fs::read_to_string(imported.join("notes/deep/x.md")).unwrap(),
        "note\n"
    );
    assert_eq!(
        fs::read_to_string(imported.join(".claude/memo.md")).unwrap(),
        "memo\n"
    );
    for absent in [
        ".claude/settings.json",
        "notes/todo.txt",
        "README.md",
        "alpha",
    ] {
        assert!(!imported.join(absent).exists(), "{absent} was imported");
    }

    let inbox = fs::read_to_string(brain(&env).join("inbox.md")).unwrap();
    let line = format!(
        "- [{today}] to=space:demo from=import · 4 files from {} in spaces/demo/imported/{today}/; \
         file them into layers",
        old.display()
    );
    assert!(inbox.lines().any(|l| l == line), "{inbox}");

    assert_eq!(
        env.git(&brain(&env), &["log", "-1", "--format=%s"]),
        format!("repo(demo): import 2 from {}", old.display())
    );
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");
}

#[test]
fn import_skips_no_origin() {
    let env = Env::new();
    env.space("demo", &[]);
    let old = env.root.join("old");
    fs::create_dir_all(&old).unwrap();
    env.git(&old, &["init", "-q", "solo"]);
    fs::create_dir_all(old.join("plain")).unwrap();

    let o = import(&env, &[&old.display().to_string()]);
    assert_eq!(o, "skipped: solo (no origin remote)\n→ projectash main\n");
    assert!(!space_toml(&env).contains("[repos.solo]"));
}

#[test]
fn import_skips_registered() {
    let env = Env::new();
    env.space("demo", &[("alpha", &[])]);
    let old = env.root.join("old");
    fs::create_dir_all(&old).unwrap();
    env.git(
        &old,
        &[
            "clone",
            "-q",
            &format!("file://{}", env.root.join("remotes/alpha.git").display()),
        ],
    );
    clone_into(&env, &old, "beta");

    let o = import(&env, &[&old.display().to_string(), "--no-memory"]);
    assert_eq!(
        o,
        "registered: beta\nskipped: alpha (already registered)\n→ projectash main\n"
    );
}

#[test]
fn import_no_memory_flag() {
    let env = Env::new();
    env.space("demo", &[]);
    let old = old_folder(&env);
    let before = snapshot(&old);

    let o = import(&env, &[&old.display().to_string(), "--no-memory"]);
    assert_eq!(
        o,
        "registered: alpha, beta\nskipped: local (no origin remote)\n→ projectash main\n"
    );
    assert!(!brain(&env).join("spaces/demo/imported").exists());
    let inbox = fs::read_to_string(brain(&env).join("inbox.md")).unwrap();
    assert!(!inbox.contains("from=import"), "{inbox}");
    assert_eq!(snapshot(&old), before);
}

#[test]
fn import_uses_reference_then_dissociates() {
    let env = Env::new();
    let code = env.space("demo", &[]);
    let old = env.root.join("old");
    fs::create_dir_all(&old).unwrap();
    clone_into(&env, &old, "alpha");
    let head = env.git(&old.join("alpha"), &["rev-parse", "HEAD"]);

    import(&env, &[&old.display().to_string()]);
    let mirror = code.join("repos/alpha.git");
    assert!(!mirror.join("objects/info/alternates").exists());
    // Self-contained: the mirror stays whole once the old clone is gone.
    fs::rename(&old, env.root.join("gone")).unwrap();
    env.git(&mirror, &["fsck", "--connectivity-only"]);
    assert_eq!(env.git(&mirror, &["cat-file", "-t", &head]), "commit");
}

/// `old/<name>`: a clone made with `extra` clone flags of a remote whose history holds blobs the
/// latest commit no longer uses, so a partial or shallow clone of it really lacks objects.
fn thin_clone(env: &Env, old: &Path, name: &str, extra: &[&str]) -> String {
    let url = env.remote(name);
    env.commit_to(name, "main", "README.md", "second\n");
    let head = env.commit_to(name, "main", "README.md", "third\n");
    let mut args = vec!["clone", "-q"];
    args.extend(extra);
    args.extend([url.as_str(), name]);
    env.git(old, &args);
    head
}

#[test]
fn import_partial_clone_makes_partial_mirror() {
    let env = Env::new();
    let code = env.space("demo", &[]);
    let old = env.root.join("old");
    fs::create_dir_all(&old).unwrap();
    let head = thin_clone(&env, &old, "alpha", &["--filter=blob:none"]);
    assert_eq!(
        env.git(&old.join("alpha"), &["config", "remote.origin.promisor"]),
        "true"
    );
    let before = snapshot(&old);

    let o = import(&env, &[&old.display().to_string()]);
    assert_eq!(o, "registered: alpha\n→ projectash main\n");
    assert_eq!(snapshot(&old), before, "the imported folder changed");

    let mirror = code.join("repos/alpha.git");
    assert!(!mirror.join("objects/info/alternates").exists());
    assert_eq!(
        env.git(&mirror, &["config", "remote.origin.partialclonefilter"]),
        "blob:none"
    );
    assert_eq!(
        env.git(&mirror, &["rev-parse", "refs/remotes/origin/main"]),
        head
    );
    let toml = space_toml(&env);
    assert!(toml.contains("partial = true"), "{toml}");
}

#[test]
fn import_shallow_clone_clones_from_url() {
    let env = Env::new();
    let code = env.space("demo", &[]);
    let old = env.root.join("old");
    fs::create_dir_all(&old).unwrap();
    let head = thin_clone(&env, &old, "alpha", &["--depth", "1"]);
    assert_eq!(
        env.git(
            &old.join("alpha"),
            &["rev-parse", "--is-shallow-repository"]
        ),
        "true"
    );
    let before = snapshot(&old);

    let o = import(&env, &[&old.display().to_string()]);
    assert_eq!(o, "registered: alpha\n→ projectash main\n");
    assert_eq!(snapshot(&old), before, "the imported folder changed");

    let mirror = code.join("repos/alpha.git");
    assert!(!mirror.join("shallow").exists(), "the mirror is shallow");
    assert_eq!(
        env.git(&mirror, &["rev-parse", "refs/remotes/origin/main"]),
        head
    );
    env.git(&mirror, &["fsck", "--connectivity-only"]);
    assert!(!space_toml(&env).contains("partial = true"));
}

/// Two imports on one day get their own batch folders and inbox lines: the second never overwrites
/// or re-announces the first.
#[test]
fn import_twice_same_day_uses_separate_batches() {
    let env = Env::new();
    env.space("demo", &[]);
    let first = env.root.join("first");
    write(&first.join("AGENTS.md"), "# first\n");
    let second = env.root.join("second");
    write(&second.join("AGENTS.md"), "# second\n");
    write(&second.join("notes/n.md"), "n\n");

    import(&env, &[&first.display().to_string()]);
    import(&env, &[&second.display().to_string()]);

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let imported = brain(&env).join("spaces/demo/imported");
    let a = imported.join(&today);
    let b = imported.join(format!("{today}-2"));
    assert_eq!(
        fs::read_to_string(a.join("AGENTS.md")).unwrap(),
        "# first\n"
    );
    assert!(
        !a.join("notes").exists(),
        "the second import wrote into the first batch"
    );
    assert_eq!(
        fs::read_to_string(b.join("AGENTS.md")).unwrap(),
        "# second\n"
    );
    assert_eq!(fs::read_to_string(b.join("notes/n.md")).unwrap(), "n\n");

    let inbox = fs::read_to_string(brain(&env).join("inbox.md")).unwrap();
    let lines: Vec<&str> = inbox
        .lines()
        .filter(|l| l.contains("from=import"))
        .collect();
    assert_eq!(lines.len(), 2, "{inbox}");
    let want = |n: &str, dir: &Path, batch: &str| {
        format!(
            "{n} from {} in spaces/demo/imported/{batch}/;",
            dir.display()
        )
    };
    assert!(
        lines[0].contains(&want("1 file", &first, &today)),
        "{inbox}"
    );
    assert!(
        lines[1].contains(&want("2 files", &second, &format!("{today}-2"))),
        "{inbox}"
    );
    assert_eq!(env.git(&brain(&env), &["status", "--porcelain"]), "");
}

/// A memory file that can't be read: no inbox line, and no half-filled batch folder.
#[test]
fn import_failed_copy_adds_no_inbox_line() {
    use std::os::unix::fs::PermissionsExt;
    let env = Env::new();
    env.space("demo", &[]);
    let old = env.root.join("old");
    write(&old.join("AGENTS.md"), "# agents\n");
    write(&old.join("notes/secret.md"), "x\n");
    let secret = old.join("notes/secret.md");
    fs::set_permissions(&secret, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&secret).is_ok() {
        eprintln!("skipped: running as a user who can read mode-000 files");
        return;
    }
    let err = env.fail(
        &["-s", "demo", "repo", "import", &old.display().to_string()],
        1,
    );
    assert!(err.contains("secret.md"), "{err}");
    let inbox = fs::read_to_string(brain(&env).join("inbox.md")).unwrap_or_default();
    assert!(!inbox.contains("from=import"), "{inbox}");
    let imported = brain(&env).join("spaces/demo/imported");
    let left: Vec<_> = fs::read_dir(&imported)
        .map(|d| d.collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}
