//! repo create NAME (SPEC §9.4). gh is stubbed: `auth status` exits 0 and `repo create` prints an https URL.
//! A git `insteadOf` maps `git@github.com:<owner>/` to the local remotes dir, so the mirror step clones a
//! pre-made empty bare repo offline.

use std::fs;
use std::path::PathBuf;

use crate::common::Env;

fn brain(env: &Env) -> PathBuf {
    env.home.join("projectash")
}

fn space_toml(env: &Env) -> String {
    fs::read_to_string(brain(env).join("spaces/demo/space.toml")).unwrap()
}

fn tmp_root(env: &Env) -> PathBuf {
    env.home.join(".local/state/projectash/tmp")
}

/// `init` and `space new demo`, with `--owner me` when `owner`.
fn setup(env: &Env, owner: bool) {
    let code = env.root.join("code/demo");
    env.run(&["init"]);
    let mut args = vec!["space", "new", "demo", "--root"];
    let code = code.display().to_string();
    args.push(&code);
    if owner {
        args.extend(["--owner", "me"]);
    }
    env.run(&args);
}

/// Point `git@github.com:<owner>/` at `<root>/remotes/` for git run in HOME.
fn github(env: &Env, owner: &str) {
    let remotes = format!("file://{}/", env.root.join("remotes").display());
    env.git(
        &env.home,
        &[
            "config",
            "--global",
            &format!("url.{remotes}.insteadOf"),
            &format!("git@github.com:{owner}/"),
        ],
    );
}

/// A global repo blueprint `svc` with files/, rules.md and repo.toml.
fn svc_blueprint(env: &Env) {
    let dir = brain(env).join("global/blueprints/svc");
    fs::create_dir_all(dir.join("files")).unwrap();
    fs::write(
        dir.join("blueprint.toml"),
        "kind = \"repo\"\nvisibility = \"public\"\n",
    )
    .unwrap();
    fs::write(dir.join("files/README.md"), "# {{name}} by {{owner}}\n").unwrap();
    fs::write(dir.join("rules.md"), "# {{name}} rules\n").unwrap();
    fs::write(dir.join("repo.toml"), "deps = []\nsubmodules = false\n").unwrap();
}

#[test]
fn repo_create_with_stub_gh() {
    let env = Env::new();
    setup(&env, true);
    svc_blueprint(&env);
    env.bare("svc");
    github(&env, "me");
    env.gh("auth status", "", 0);
    env.gh("repo create", "Created\nhttps://github.com/me/svc\n", 0);

    let out = env.run(&["repo", "create", "svc", "--blueprint", "svc"]);
    assert!(
        out.contains("projectash new <something> svc --open"),
        "{out}"
    );

    let calls = env.gh_calls();
    assert_eq!(calls[0], "auth status");
    let create = calls.iter().find(|c| c.starts_with("repo create")).unwrap();
    assert!(
        create.starts_with("repo create me/svc --public --source ") && create.ends_with(" --push"),
        "{create}"
    );

    let toml = space_toml(&env);
    assert!(toml.contains("[repos.svc]"), "{toml}");
    // The same ssh form `repo add NAME` registers, not the URL gh printed.
    assert!(
        toml.contains("url = \"git@github.com:me/svc.git\""),
        "{toml}"
    );
    assert!(toml.contains("submodules = false"), "{toml}");
    assert!(env.root.join("code/demo/repos/svc.git/HEAD").is_file());
    let rules = fs::read_to_string(brain(&env).join("spaces/demo/repos/svc/rules.md")).unwrap();
    assert_eq!(rules, "# svc rules\n");
    let log = env.git(&brain(&env), &["log", "-1", "--format=%s"]);
    assert_eq!(log, "repo(demo): create svc");
    let left: Vec<_> = fs::read_dir(tmp_root(&env)).unwrap().collect();
    assert!(left.is_empty(), "tmp dir not removed");
}

/// A repo.toml that wouldn't make a valid [repos.<name>] fails before gh publishes anything, and
/// space.toml stays readable.
#[test]
fn repo_create_bad_repo_toml_fails_before_publishing() {
    let env = Env::new();
    setup(&env, true);
    svc_blueprint(&env);
    fs::write(
        brain(&env).join("global/blueprints/svc/repo.toml"),
        "deps = \"app\"\n",
    )
    .unwrap();
    let url = env.bare("svc");
    env.gh("auth status", "", 0);
    env.gh("repo create", &format!("{url}\n"), 0);
    let before = space_toml(&env);
    let err = env.fail(&["repo", "create", "svc", "--blueprint", "svc"], 2);
    assert!(err.contains("repo.toml"), "{err}");
    assert!(err.contains("svc"), "{err}");
    assert!(
        !env.gh_calls().iter().any(|c| c.starts_with("repo create")),
        "{:?}",
        env.gh_calls()
    );
    assert_eq!(space_toml(&env), before);
    env.run(&["repo", "ls"]);
}

#[test]
fn repo_create_defaults_to_basic_private() {
    let env = Env::new();
    setup(&env, true);
    env.bare("app");
    github(&env, "org");
    env.gh("auth status", "", 0);
    env.gh("repo create", "https://github.com/org/app\n", 0);
    env.run(&["repo", "create", "app", "--owner", "org"]);
    let create = env
        .gh_calls()
        .into_iter()
        .find(|c| c.starts_with("repo create"))
        .unwrap();
    assert!(
        create.starts_with("repo create org/app --private --source "),
        "{create}"
    );
    let toml = space_toml(&env);
    assert!(toml.contains("[repos.app]"), "{toml}");
    assert!(
        toml.contains("url = \"git@github.com:org/app.git\""),
        "{toml}"
    );
}

#[test]
fn repo_create_without_gh_errors() {
    let env = Env::new();
    setup(&env, true);
    env.no_gh();
    let err = env.fail(&["repo", "create", "svc"], 2);
    assert!(err.contains("gh auth login"), "{err}");

    let env = Env::new();
    setup(&env, true);
    env.gh("auth status", "", 1);
    let err = env.fail(&["repo", "create", "svc"], 2);
    assert!(err.contains("not logged in"), "{err}");
    assert!(!env.gh_calls().iter().any(|c| c.starts_with("repo create")));
}

#[test]
fn repo_create_needs_owner() {
    let env = Env::new();
    setup(&env, false);
    env.gh("auth status", "", 0);
    let err = env.fail(&["repo", "create", "svc"], 2);
    assert!(err.contains("--owner"), "{err}");
    assert!(!env.gh_calls().iter().any(|c| c.starts_with("repo create")));
}

#[test]
fn repo_create_wrong_kind_errors() {
    let env = Env::new();
    setup(&env, true);
    env.gh("auth status", "", 0);
    let err = env.fail(&["repo", "create", "svc", "--blueprint", "feature"], 2);
    assert!(err.contains("kind = \"repo\""), "{err}");
    assert!(!env.gh_calls().iter().any(|c| c.starts_with("repo create")));
}

#[test]
fn repo_create_cleans_tmp_on_failure() {
    let env = Env::new();
    setup(&env, true);
    env.gh("auth status", "", 0);
    env.gh("repo create", "", 1);
    env.fail(&["repo", "create", "svc"], 1);
    assert!(env.gh_calls().iter().any(|c| c.starts_with("repo create")));
    let left: Vec<_> = fs::read_dir(tmp_root(&env)).unwrap().collect();
    assert!(left.is_empty(), "tmp dir not removed");
    assert!(!space_toml(&env).contains("[repos.svc]"));
}
