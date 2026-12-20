//! Gather the memory layers of a workspace from the brain, general → specific (SPEC §4.2, §10.1).

use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result};

use super::{Doc, Layer, LayerId, Topic, Workflow};
use crate::config::Name;
use crate::locate::{Instance, Space};
use crate::md;
use crate::workspace::Project;

/// Global, Space, one Repo layer per name in `repos` order, then Project when given.
pub fn layers(
    inst: &Instance,
    space: &Space,
    repos: &[Name],
    project: Option<&Project>,
) -> Result<Vec<Layer>> {
    let mut out = vec![
        dir_layer(LayerId::Global, &inst.root.join("global"))?,
        dir_layer(LayerId::Space(space.name.clone()), &space.dir)?,
    ];
    unknown_repos(&mut out[1].knowledge, space);
    for r in repos {
        out.push(dir_layer(
            LayerId::Repo(r.clone()),
            &space.dir.join("repos").join(&**r),
        )?);
    }
    if let Some(p) = project {
        let notes = p.dir.join("notes.md");
        let learnings = doc(&notes)?
            .and_then(|d| md::section_body(&d.text, "Learnings"))
            .filter(|body| !body.trim().is_empty())
            .map(|text| Doc { path: notes, text });
        let mut knowledge = knowledge(&p.dir.join("knowledge"), None)?;
        unknown_repos(&mut knowledge, space);
        out.push(Layer {
            id: LayerId::Project,
            rules: doc(&p.dir.join("rules.md"))?,
            learnings,
            workflows: workflows(&p.dir.join("workflows"))?,
            knowledge,
        });
    }
    Ok(out)
}

/// A space or project topic whose path names a repo the space doesn't have can never match.
fn unknown_repos(topics: &mut [Topic], space: &Space) {
    for t in topics {
        let unknown: Vec<String> = t
            .covers
            .iter()
            .filter_map(|c| c.repo.as_ref())
            .filter(|r| !space.cfg.repos.keys().any(|k| &**k == r.as_str()))
            .cloned()
            .collect();
        for r in unknown {
            t.problems.push(format!(
                "path names repo {r}, which is not in space {}; fix `paths:` or projectash repo add {r}",
                space.name
            ));
        }
    }
}

/// `rules.md`, `learnings.md` and `workflows/*/SKILL.md` in `dir`.
fn dir_layer(id: LayerId, dir: &Path) -> Result<Layer> {
    let repo = match &id {
        LayerId::Repo(r) => Some(r.to_string()),
        _ => None,
    };
    Ok(Layer {
        knowledge: knowledge(&dir.join("knowledge"), repo.as_deref())?,
        id,
        rules: doc(&dir.join("rules.md"))?,
        learnings: doc(&dir.join("learnings.md"))?,
        workflows: workflows(&dir.join("workflows"))?,
    })
}

/// Every non-blank `<dir>/*.md`, sorted by file name. Dotfiles and folders are skipped.
fn knowledge(dir: &Path, layer_repo: Option<&str>) -> Result<Vec<Topic>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", dir.display())),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("cannot read {}", dir.display()))?
            .path();
        let hidden = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if !hidden && path.is_file() && path.extension().is_some_and(|x| x == "md") {
            files.push(path);
        }
    }
    files.sort();
    let mut out = Vec::new();
    for f in files {
        if let Some(d) = doc(&f)? {
            out.push(Topic::parse(d.path, &d.text, layer_repo));
        }
    }
    Ok(out)
}

/// The file's text; `None` when it is missing or blank.
fn doc(path: &Path) -> Result<Option<Doc>> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(None),
        Ok(text) => Ok(Some(Doc {
            path: path.to_path_buf(),
            text,
        })),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Every `<dir>/<folder>/SKILL.md`, sorted by name.
fn workflows(dir: &Path) -> Result<Vec<Workflow>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", dir.display())),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("cannot read {}", dir.display()))?;
        let folder = entry.path();
        if !folder.is_dir() {
            continue;
        }
        let Some(skill) = doc(&folder.join("SKILL.md"))? else {
            continue;
        };
        let (name, description) = md::frontmatter(&skill.text);
        let name = name
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
        out.push(Workflow {
            name,
            description: description.unwrap_or_default(),
            dir: folder,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn n(s: &str) -> Name {
        s.parse().unwrap()
    }

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    struct Fixture {
        _tmp: tempfile::TempDir,
        inst: Instance,
        space: Space,
        project: Project,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("brain");
        write(root.join("projectash.toml"), "name = \"main\"\n");
        let inst = Instance::load(n("main"), root).unwrap();
        let space = Space {
            name: n("s"),
            dir: inst.root.join("spaces/s"),
            root: tmp.path().join("code"),
            cfg: toml::from_str("root = \"~/code\"\n[repos.web]\nurl = \"git@h:o/web.git\"")
                .unwrap(),
        };
        let project = Project {
            name: n("p"),
            dir: space.dir.join("projects/p"),
            ws: space.root.join("work/p"),
            cfg: toml::from_str("name = \"p\"\ncreated = \"2026-01-01\"").unwrap(),
        };
        Fixture {
            _tmp: tmp,
            inst,
            space,
            project,
        }
    }

    #[test]
    fn layers_general_to_specific() {
        let f = fixture();
        write(f.inst.root.join("global/rules.md"), "global rules\n");
        write(f.space.dir.join("learnings.md"), "space learnings\n");
        write(f.space.dir.join("repos/web/rules.md"), "web rules\n");
        write(f.project.dir.join("rules.md"), "project rules\n");
        let got = layers(&f.inst, &f.space, &[n("web")], Some(&f.project)).unwrap();
        let ids: Vec<_> = got.iter().map(|l| l.id.label()).collect();
        assert_eq!(ids, ["global", "space:s", "repo:web", "project"]);
        let g = got[0].rules.as_ref().unwrap();
        assert_eq!(g.text, "global rules\n");
        assert_eq!(g.path, f.inst.root.join("global/rules.md"));
        assert_eq!(got[1].learnings.as_ref().unwrap().text, "space learnings\n");
        assert_eq!(got[2].rules.as_ref().unwrap().text, "web rules\n");
        assert_eq!(got[3].rules.as_ref().unwrap().text, "project rules\n");
    }

    #[test]
    fn missing_files_are_none() {
        let f = fixture();
        write(f.space.dir.join("rules.md"), "  \n\n");
        write(f.space.dir.join("workflows/empty/SKILL.md"), "");
        write(f.space.dir.join("workflows/nofile/README.md"), "x");
        let got = layers(&f.inst, &f.space, &[], None).unwrap();
        assert_eq!(got.len(), 2);
        for l in &got {
            assert_eq!(l.rules, None);
            assert_eq!(l.learnings, None);
            assert!(l.workflows.is_empty());
        }
    }

    #[test]
    fn project_learnings_from_notes_section() {
        let f = fixture();
        let notes = f.project.dir.join("notes.md");
        write(
            notes.clone(),
            "# p\n\n## Learnings\n\n- one\n- two\n\n## Log\n\n- x\n",
        );
        let got = layers(&f.inst, &f.space, &[], Some(&f.project)).unwrap();
        let l = got[2].learnings.as_ref().unwrap();
        assert_eq!(l.path, notes);
        assert_eq!(l.text, "- one\n- two");

        write(notes.clone(), "# p\n\n## Learnings\n\n## Log\n\n- x\n");
        let got = layers(&f.inst, &f.space, &[], Some(&f.project)).unwrap();
        assert_eq!(got[2].learnings, None);

        write(notes, "# p\n");
        let got = layers(&f.inst, &f.space, &[], Some(&f.project)).unwrap();
        assert_eq!(got[2].learnings, None);
    }

    #[test]
    fn workflow_name_from_frontmatter_or_folder() {
        let f = fixture();
        let wf = f.inst.root.join("global/workflows");
        write(
            wf.join("zeta/SKILL.md"),
            "---\nname: alpha\ndescription: \"does a\"\n---\nbody\n",
        );
        write(wf.join("beta/SKILL.md"), "no frontmatter\n");
        let got = layers(&f.inst, &f.space, &[], None).unwrap();
        assert_eq!(
            got[0].workflows,
            [
                Workflow {
                    name: "alpha".into(),
                    description: "does a".into(),
                    dir: wf.join("zeta"),
                },
                Workflow {
                    name: "beta".into(),
                    description: String::new(),
                    dir: wf.join("beta"),
                },
            ]
        );
    }

    #[test]
    fn knowledge_per_layer_sorted_and_bound() {
        let f = fixture();
        let k = f.space.dir.join("repos/web/knowledge");
        write(
            k.join("b.md"),
            "---\ntitle: B\ndescription: second\npaths: src/b\n---\n",
        );
        write(k.join("a.md"), "---\ndescription: first\n---\n");
        write(k.join(".hidden.md"), "x");
        write(k.join("notes.txt"), "x");
        write(k.join("blank.md"), "  \n");
        write(k.join("sub/c.md"), "x");
        write(
            f.space.dir.join("knowledge/s.md"),
            "---\ndescription: s\npaths: web:src, ghost:x\n---\n",
        );
        write(
            f.project.dir.join("knowledge/p.md"),
            "---\ndescription: p\n---\n",
        );
        let got = layers(&f.inst, &f.space, &[n("web")], Some(&f.project)).unwrap();
        let titles: Vec<&str> = got[2].knowledge.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["a", "B"]);
        assert_eq!(got[2].knowledge[1].covers[0].repo.as_deref(), Some("web"));
        assert!(got[0].knowledge.is_empty());
        let s = &got[1].knowledge[0];
        assert_eq!(s.problems.len(), 1, "{:?}", s.problems);
        assert!(s.problems[0].contains("repo ghost, which is not in space s"));
        assert_eq!(got[3].knowledge[0].description, "p");
    }

    #[test]
    fn repo_layers_follow_input_order() {
        let f = fixture();
        let got = layers(&f.inst, &f.space, &[n("web"), n("api"), n("core")], None).unwrap();
        let ids: Vec<_> = got[2..].iter().map(|l| l.id.clone()).collect();
        assert_eq!(
            ids,
            [
                LayerId::Repo(n("web")),
                LayerId::Repo(n("api")),
                LayerId::Repo(n("core")),
            ]
        );
    }
}
