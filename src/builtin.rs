//! Starter files embedded in the binary (src/builtin/**). Each milestone appends to its own section.
//! Dotfiles are stored without the dot (`gitattributes`) so they don't apply to this repo.

// One entry per line, sections kept apart, so parallel milestones append without conflicts.
#[rustfmt::skip]
static FILES: &[(&str, &str)] = &[
    // M0 brain
    ("brain/AGENTS.md", include_str!("builtin/brain/AGENTS.md")),
    ("brain/gitattributes", include_str!("builtin/brain/gitattributes")),
    ("brain/global/rules.md", include_str!("builtin/brain/global/rules.md")),
    ("brain/inbox.md", include_str!("builtin/brain/inbox.md")),
    ("brain/projectash.toml", include_str!("builtin/brain/projectash.toml")),

    // M1 space blueprints
    ("blueprints/default/blueprint.toml", include_str!("builtin/blueprints/default/blueprint.toml")),
    ("blueprints/default/rules.md", include_str!("builtin/blueprints/default/rules.md")),
    ("blueprints/default/space.toml", include_str!("builtin/blueprints/default/space.toml")),

    // M2 project blueprints
    ("blueprints/fix/blueprint.toml", include_str!("builtin/blueprints/fix/blueprint.toml")),
    ("blueprints/fix/notes.md", include_str!("builtin/blueprints/fix/notes.md")),
    ("blueprints/fix/rules.md", include_str!("builtin/blueprints/fix/rules.md")),
    ("blueprints/feature/blueprint.toml", include_str!("builtin/blueprints/feature/blueprint.toml")),
    ("blueprints/feature/notes.md", include_str!("builtin/blueprints/feature/notes.md")),
    ("blueprints/review/blueprint.toml", include_str!("builtin/blueprints/review/blueprint.toml")),
    ("blueprints/review/notes.md", include_str!("builtin/blueprints/review/notes.md")),
    ("blueprints/review/rules.md", include_str!("builtin/blueprints/review/rules.md")),
    ("blueprints/explore/blueprint.toml", include_str!("builtin/blueprints/explore/blueprint.toml")),
    ("blueprints/explore/notes.md", include_str!("builtin/blueprints/explore/notes.md")),
    ("blueprints/explore/rules.md", include_str!("builtin/blueprints/explore/rules.md")),

    // M3 memory
    ("memory/triage.md", include_str!("builtin/memory/triage.md")),
    ("brain/global/workflows/extract-to-shared/SKILL.md", include_str!("builtin/workflows/extract-to-shared/SKILL.md")),
    ("brain/global/workflows/review-pr/SKILL.md", include_str!("builtin/workflows/review-pr/SKILL.md")),
    ("brain/global/workflows/start-session/SKILL.md", include_str!("builtin/workflows/start-session/SKILL.md")),
    ("brain/global/workflows/triage/SKILL.md", include_str!("builtin/workflows/triage/SKILL.md")),
    ("brain/global/workflows/wrap-up/SKILL.md", include_str!("builtin/workflows/wrap-up/SKILL.md")),

    // M10 playbooks
    ("brain/global/workflows/preflight/SKILL.md", include_str!("builtin/workflows/preflight/SKILL.md")),
    ("brain/global/workflows/research-round/SKILL.md", include_str!("builtin/workflows/research-round/SKILL.md")),
    ("brain/global/workflows/optimize/SKILL.md", include_str!("builtin/workflows/optimize/SKILL.md")),
    ("brain/global/workflows/teach-workflow/SKILL.md", include_str!("builtin/workflows/teach-workflow/SKILL.md")),
    ("brain/global/workflows/pr-factory/SKILL.md", include_str!("builtin/workflows/pr-factory/SKILL.md")),

    // M4 repo blueprints
    ("blueprints/basic/blueprint.toml", include_str!("builtin/blueprints/basic/blueprint.toml")),
    ("blueprints/basic/files/.gitignore", include_str!("builtin/blueprints/basic/files/.gitignore")),
    ("blueprints/basic/files/AGENTS.md", include_str!("builtin/blueprints/basic/files/AGENTS.md")),
    ("blueprints/basic/files/README.md", include_str!("builtin/blueprints/basic/files/README.md")),

    // M6 guides
    ("guides/concepts.md", include_str!("builtin/guides/concepts.md")),
    ("guides/worktrees.md", include_str!("builtin/guides/worktrees.md")),
    ("guides/memory.md", include_str!("builtin/guides/memory.md")),
    ("guides/blueprints.md", include_str!("builtin/guides/blueprints.md")),
    ("guides/agents.md", include_str!("builtin/guides/agents.md")),
    ("guides/views.md", include_str!("builtin/guides/views.md")),
];

pub fn get(path: &str) -> Option<&'static str> {
    FILES.iter().find(|(p, _)| *p == path).map(|(_, t)| *t)
}

/// Every file under `prefix`, as (path relative to it, text).
pub fn dir(prefix: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let prefix = prefix.trim_end_matches('/').to_string() + "/";
    FILES
        .iter()
        .filter_map(move |(p, t)| p.strip_prefix(prefix.as_str()).map(|rel| (rel, *t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_and_dir() {
        assert!(get("brain/inbox.md").is_some_and(|t| t.starts_with("# Inbox")));
        assert!(get("brain/nope").is_none());
        let rels: Vec<&str> = dir("brain").map(|(r, _)| r).collect();
        assert!(rels.contains(&"global/rules.md"));
        assert!(rels.contains(&"gitattributes"));
        assert!(dir("brai").next().is_none());
    }

    #[test]
    fn brain_starters_are_short_and_parse() {
        let agents = get("brain/AGENTS.md").unwrap_or_default();
        assert!(agents.lines().count() <= 25);
        let toml = get("brain/projectash.toml")
            .unwrap_or_default()
            .replace("{{name}}", "main");
        let cfg: crate::config::InstanceConfig = toml::from_str(&toml).unwrap();
        assert!(cfg.default_space.is_none());
        assert_eq!(
            get("brain/global/rules.md")
                .unwrap_or_default()
                .matches("\n- ")
                .count(),
            5
        );
    }
}
