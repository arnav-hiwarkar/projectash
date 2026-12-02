//! The shipped examples/ blueprints work end to end (SPEC §19).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::common::Env;

const APPS: &[&str] = &[
    "effectcraft",
    "filmcraft",
    "photocraft",
    "vectorcraft",
    "pdfcraft",
    "lightcraft",
    "designcraft",
];

/// `space new --blueprint examples/artcraft`, then its suite-feature project blueprint with the trusted
/// link-local-libs hook: the space, its rules, the project notes and the hook's cargo patch file.
#[test]
fn artcraft_space_blueprint() {
    let env = Env::new();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/artcraft");
    let root = env.root.join("code/artCraft");
    env.run(&["init"]);
    let out = env.run(&[
        "space",
        "new",
        "artcraft",
        "--root",
        &root.display().to_string(),
        "--blueprint",
        &example.display().to_string(),
    ]);
    assert!(out.contains("created space artcraft"), "{out}");
    // The blueprint registered repos without mirrors: sync clones them, not repo add.
    assert!(out.ends_with("→ projectash sync\n"), "{out}");

    let dir = env.home.join("projectash/spaces/artcraft");
    let toml_path = dir.join("space.toml");
    let toml = fs::read_to_string(&toml_path).unwrap();
    for want in [
        "owner = \"storytold\"",
        "default_blueprint = \"fix\"",
        "after_workspace = \"hooks/link-local-libs.sh\"",
        "[repos.craft-libs]\nurl = \"git@github.com:storytold/craft-libs.git\"",
    ] {
        assert!(toml.contains(want), "missing {want:?} in\n{toml}");
    }
    for app in APPS {
        let want = format!(
            "[repos.{app}]\nurl = \"git@github.com:storytold/{app}.git\"\ndeps = [\"craft-libs\"]"
        );
        assert!(toml.contains(&want), "missing {want:?} in\n{toml}");
    }
    assert_eq!(
        fs::read_to_string(dir.join("rules.md")).unwrap(),
        fs::read_to_string(example.join("rules.md")).unwrap()
    );
    let hook = dir.join("hooks/link-local-libs.sh");
    assert_ne!(fs::metadata(&hook).unwrap().permissions().mode() & 0o111, 0);
    let ls: serde_json::Value =
        serde_json::from_str(&env.run(&["-s", "artcraft", "blueprint", "ls", "--json"])).unwrap();
    let suite = ls["blueprints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "suite-feature")
        .unwrap_or_else(|| panic!("no suite-feature in {ls}"));
    assert_eq!(
        (&suite["kind"], &suite["origin"]),
        (&"project".into(), &"space".into())
    );

    // Point the repos at local remotes (craft-libs with one crate), trust the hook, give it its tools.
    env.remote("craft-libs");
    env.commit_to(
        "craft-libs",
        "main",
        "crates/color/Cargo.toml",
        "[package]\nname = \"craft-color\"\nversion = \"0.1.0\"\n",
    );
    for app in APPS {
        env.remote(app);
    }
    let remotes = format!("file://{}/", env.root.join("remotes").display());
    fs::write(
        &toml_path,
        toml.replace("git@github.com:storytold/", &remotes),
    )
    .unwrap();
    let cfg = env.home.join(".config/projectash/config.toml");
    let sha: String = Sha256::digest(fs::read(&hook).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut c = fs::read_to_string(&cfg).unwrap();
    c.push_str(&format!("\n[trust]\n\"{}\" = \"{sha}\"\n", hook.display()));
    fs::write(&cfg, c).unwrap();
    let path = std::env::var_os("PATH").expect("PATH");
    for tool in ["sed", "awk", "mkdir", "mv", "rm"] {
        let real = std::env::split_paths(&path)
            .map(|d| d.join(tool))
            .find(|p| p.is_file())
            .unwrap_or_else(|| panic!("{tool} on PATH"));
        std::os::unix::fs::symlink(real, env.root.join("bin").join(tool)).unwrap();
    }

    env.run(&["-s", "artcraft", "sync"]);
    env.run(&[
        "-s",
        "artcraft",
        "new",
        "plugin-system",
        "effectcraft",
        "--blueprint",
        "suite-feature",
    ]);
    let ws = root.join("work/plugin-system");
    assert!(ws.join("craft-libs/crates/color").is_dir());
    assert!(ws.join("effectcraft").is_dir());
    let project = dir.join("projects/plugin-system");
    let notes = fs::read_to_string(project.join("notes.md")).unwrap();
    assert!(
        notes.starts_with(
            "# plugin-system\n\nSuite feature in craft-libs, effectcraft · branch plugin-system"
        ),
        "{notes}"
    );
    assert!(project.join("rules.md").is_file());
    let patch = fs::read_to_string(ws.join(".cargo/config.toml")).unwrap();
    let want = format!(
        "craft-color = {{ path = \"{}\" }}",
        ws.join("craft-libs/crates/color").display()
    );
    assert!(patch.contains(&want), "missing {want:?} in\n{patch}");
}
