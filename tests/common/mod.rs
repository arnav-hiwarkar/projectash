//! Shared integration-test harness (docs/plan/architecture.md, "Test harness"). Every milestone reuses it.
//! The real binary runs in a temp dir: HOME, XDG_* and PROJECTASH_CONFIG inside it, PATH = <root>/bin only
//! (a git symlink and a gh stub), remotes are local bare repos. No network, no real home.

pub mod ws;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use tempfile::TempDir;

const GH_STUB: &str = r#"#!/bin/sh
PATH=/usr/bin:/bin
d="$GH_STUB_DIR"
printf '%s\n' "$*" >> "$d/calls.log"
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
exit 1
"#;

/// Where `Env::github_space` registers its repos; git rewrites it to `remotes/`.
pub const GITHUB: &str = "https://github.com/acme/";

static SCRATCH: AtomicUsize = AtomicUsize::new(0);

fn real_git() -> PathBuf {
    let path = std::env::var_os("PATH").expect("PATH is set");
    std::env::split_paths(&path)
        .map(|d| d.join("git"))
        .find(|p| p.is_file())
        .expect("git on PATH")
}

pub struct Env {
    /// Holds the temp dir; dropping the Env deletes it.
    _tmp: TempDir,
    /// Canonicalized (macOS /var → /private/var).
    pub root: PathBuf,
    pub home: PathBuf,
}

impl Env {
    pub fn new() -> Env {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().canonicalize().expect("canonical tempdir");
        let home = root.join("home");
        for d in ["home", "bin", "remotes", "gh/responses"] {
            fs::create_dir_all(root.join(d)).expect("mkdir");
        }
        // `https://github.com/acme/<name>` reaches `remotes/<name>.git`, for repos gh is asked about.
        fs::write(
            home.join(".gitconfig"),
            format!(
                "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n\
                 [protocol \"file\"]\n\tallow = always\n\
                 [url \"file://{}/remotes/\"]\n\tinsteadOf = {GITHUB}\n",
                root.display()
            ),
        )
        .expect("gitconfig");
        std::os::unix::fs::symlink(real_git(), root.join("bin/git")).expect("git symlink");
        let gh = root.join("bin/gh");
        fs::write(&gh, GH_STUB).expect("gh stub");
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("chmod gh");
        Env {
            _tmp: tmp,
            root,
            home,
        }
    }

    pub fn cmd(&self) -> assert_cmd::Command {
        assert_cmd::Command::from(self.std_cmd())
    }

    /// `cmd` as a `std::process::Command`, for a test that spawns the binary and talks to it while it runs.
    pub fn std_cmd(&self) -> std::process::Command {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_projectash"));
        c.env_clear()
            .env("HOME", &self.home)
            .env("PATH", self.root.join("bin"))
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_STATE_HOME", self.home.join(".local/state"))
            .env(
                "PROJECTASH_CONFIG",
                self.home.join(".config/projectash/config.toml"),
            )
            .env("LANG", "en_US.UTF-8")
            .env("NO_COLOR", "1")
            .env("TERM", "dumb")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_EDITOR", "true")
            .env("GH_STUB_DIR", self.root.join("gh"))
            .current_dir(&self.home);
        c
    }

    fn output(&self, dir: &Path, args: &[&str]) -> std::process::Output {
        self.cmd()
            .current_dir(dir)
            .args(args)
            .output()
            .expect("run projectash")
    }

    /// Run in HOME; assert success; return stdout.
    pub fn run(&self, args: &[&str]) -> String {
        self.run_in(&self.home, args)
    }

    /// Run in `dir`; assert success; return stdout.
    pub fn run_in(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.output(dir, args);
        assert!(
            out.status.success(),
            "projectash {args:?} failed ({:?})\nstdout:\n{}\nstderr:\n{}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Run in HOME; assert exit `code`; return stderr.
    pub fn fail(&self, args: &[&str], code: i32) -> String {
        let out = self.output(&self.home, args);
        assert_eq!(
            out.status.code(),
            Some(code),
            "projectash {args:?}\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    /// Run git with the test environment; panics on failure; returns trimmed stdout.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new(self.root.join("bin/git"))
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", self.root.join("bin"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_EDITOR", "true")
            .current_dir(dir)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} in {} failed:\n{}",
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A bare remote `remotes/<name>.git` (uploadpack.allowFilter) with one commit on main. Returns its file:// URL.
    pub fn remote(&self, name: &str) -> String {
        let dir = self.root.join("remotes").join(format!("{name}.git"));
        fs::create_dir_all(&dir).expect("mkdir remote");
        self.git(&dir, &["init", "-q", "--bare", "-b", "main"]);
        self.git(&dir, &["config", "uploadpack.allowFilter", "true"]);
        self.commit_to(name, "main", "README.md", &format!("# {name}\n"));
        format!("file://{}", dir.display())
    }

    /// Like `remote`, but the remote's default branch (HEAD) and first commit are on `branch`.
    pub fn remote_on(&self, name: &str, branch: &str) -> String {
        let dir = self.root.join("remotes").join(format!("{name}.git"));
        fs::create_dir_all(&dir).expect("mkdir remote");
        self.git(&dir, &["init", "-q", "--bare", "-b", branch]);
        self.git(&dir, &["config", "uploadpack.allowFilter", "true"]);
        self.commit_to(name, branch, "README.md", &format!("# {name}\n"));
        format!("file://{}", dir.display())
    }

    /// An empty bare repo `remotes/<name>.git` (no commits). Returns its file:// URL.
    pub fn bare(&self, name: &str) -> String {
        let dir = self.root.join("remotes").join(format!("{name}.git"));
        fs::create_dir_all(&dir).expect("mkdir remote");
        self.git(&dir, &["init", "-q", "--bare", "-b", "main"]);
        format!("file://{}", dir.display())
    }

    /// `init`, `space new <name> --root <root>/code/<name>`, then one `repo add` per (repo, deps), making
    /// each remote first if it doesn't exist. Returns the space's code root.
    pub fn space(&self, name: &str, repos: &[(&str, &[&str])]) -> PathBuf {
        self.space_with(name, repos, false)
    }

    /// Like `space`, but each repo is registered as `https://github.com/acme/<repo>` (fetched from
    /// `remotes/` through git's insteadOf), so views ask gh about its PRs.
    pub fn github_space(&self, name: &str, repos: &[(&str, &[&str])]) -> PathBuf {
        self.space_with(name, repos, true)
    }

    fn space_with(&self, name: &str, repos: &[(&str, &[&str])], github: bool) -> PathBuf {
        let code = self.root.join("code").join(name);
        self.run(&["init"]);
        self.run(&["space", "new", name, "--root", &code.display().to_string()]);
        for (repo, deps) in repos {
            let dir = self.root.join("remotes").join(format!("{repo}.git"));
            let url = if github {
                if !dir.exists() {
                    self.remote(repo);
                }
                format!("{GITHUB}{repo}")
            } else if dir.exists() {
                format!("file://{}", dir.display())
            } else {
                self.remote(repo)
            };
            let mut args = vec!["-s", name, "repo", "add", url.as_str()];
            let deps = deps.join(",");
            if !deps.is_empty() {
                args.extend(["--deps", deps.as_str()]);
            }
            self.run(&args);
        }
        code
    }

    /// Commit `file` = `text` to `branch` of remote `name` via a scratch clone (creating the branch if needed).
    /// Returns the new commit's sha.
    pub fn commit_to(&self, remote: &str, branch: &str, file: &str, text: &str) -> String {
        let url = format!(
            "file://{}",
            self.root
                .join("remotes")
                .join(format!("{remote}.git"))
                .display()
        );
        let n = SCRATCH.fetch_add(1, Ordering::SeqCst);
        let work = self.root.join(format!("scratch-{n}"));
        self.git(
            &self.root,
            &["clone", "-q", &url, &work.display().to_string()],
        );
        let has_remote_branch = !self
            .git(&work, &["ls-remote", "--heads", "origin", branch])
            .is_empty();
        if has_remote_branch {
            self.git(
                &work,
                &["checkout", "-q", "-B", branch, &format!("origin/{branch}")],
            );
        } else if self.git_ok(&work, &["rev-parse", "--verify", "-q", "HEAD"]) {
            self.git(&work, &["checkout", "-q", "-B", branch]);
        } else {
            self.git(
                &work,
                &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
            );
        }
        let path = work.join(file);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).expect("mkdir");
        }
        fs::write(&path, text).expect("write file");
        self.git(&work, &["add", "-A"]);
        self.git(&work, &["commit", "-q", "-m", &format!("update {file}")]);
        self.git(
            &work,
            &["push", "-q", "origin", &format!("HEAD:refs/heads/{branch}")],
        );
        let sha = self.git(&work, &["rev-parse", "HEAD"]);
        fs::remove_dir_all(&work).expect("remove scratch clone");
        sha
    }

    fn git_ok(&self, dir: &Path, args: &[&str]) -> bool {
        std::process::Command::new(self.root.join("bin/git"))
            .env_clear()
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(dir)
            .args(args)
            .output()
            .expect("run git")
            .status
            .success()
    }

    /// Queue a gh stub response: calls whose args start with `args_prefix` print `stdout` and exit `code`.
    /// The first matching response (in the order added) wins; no match exits 1.
    pub fn gh(&self, args_prefix: &str, stdout: &str, code: i32) {
        let dir = self.root.join("gh/responses");
        let n = fs::read_dir(&dir)
            .expect("gh responses")
            .filter(|e| {
                e.as_ref()
                    .is_ok_and(|e| e.path().extension().is_some_and(|x| x == "args"))
            })
            .count();
        let base = dir.join(format!("{n:03}"));
        fs::write(base.with_extension("args"), args_prefix).expect("gh args");
        fs::write(base.with_extension("out"), stdout).expect("gh out");
        fs::write(base.with_extension("code"), code.to_string()).expect("gh code");
    }

    /// Every gh invocation so far, one line of args each.
    pub fn gh_calls(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("gh/calls.log"))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    /// Make the gh stub answer every call the way a gh that isn't logged in does: exit 4 with its
    /// "To get started with GitHub CLI" text on stderr. Calls are still logged.
    pub fn gh_logged_out(&self) {
        let gh = self.root.join("bin/gh");
        fs::write(
            &gh,
            "#!/bin/sh\nPATH=/usr/bin:/bin\nprintf '%s\\n' \"$*\" >> \"$GH_STUB_DIR/calls.log\"\n\
             echo 'To get started with GitHub CLI, please run:  gh auth login' >&2\n\
             echo 'Alternatively, populate the GH_TOKEN environment variable with a GitHub API authentication token.' >&2\n\
             exit 4\n",
        )
        .expect("gh stub");
    }

    /// Remove the gh stub, as if gh weren't installed.
    pub fn no_gh(&self) {
        fs::remove_file(self.root.join("bin/gh")).expect("remove gh stub");
    }

    /// Replace the temp root with `<ROOT>` and today's date with `<DATE>`, for snapshots.
    pub fn redact(&self, s: &str) -> String {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        s.replace(&self.root.display().to_string(), "<ROOT>")
            .replace(&today, "<DATE>")
    }
}

/// Replace every compact age (`0m`, `13h`, `3d`: a space-separated word of digits and one unit) with `<AGE>`,
/// so a slow runner crossing a minute can't change a snapshot.
pub fn redact_ages(s: &str) -> String {
    let is_age = |w: &str| {
        w.strip_suffix(['m', 'h', 'd'])
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    s.lines()
        .map(|l| {
            l.split(' ')
                .map(|w| if is_age(w) { "<AGE>" } else { w })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}
