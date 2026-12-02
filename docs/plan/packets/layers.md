# layers: gather memory layers from the brain
Tier: S (Opus, medium) · Depends on: types, md · Est: 15 min · PR: `feat(brain): gather memory layers`

## Goal
Read rules, learnings and workflows for every layer of a workspace, general → specific, into the `Layer` structs.

## Read
SPEC §4.2 (brain layout), §10.1, §10.3; M2a.md "Files" (brain.rs bullet) and §4 (project learnings, frontmatter);
docs/plan/packets/types.md (`Layer`, `LayerId`, `Doc`, `Workflow`, `Project`).

## Owns
src/brain/layers.rs (new). brain.rs gets `mod layers; pub use layers::layers;`.

## Provides
`pub fn layers(inst: &Instance, space: &Space, repos: &[Name], project: Option<&Project>) -> Result<Vec<Layer>>`, in order:
- Global: `<brain>/global/{rules.md, learnings.md, workflows/*/SKILL.md}`.
- Space: `space.dir/{rules.md, learnings.md, workflows/*/SKILL.md}`.
- One Repo layer per name in `repos` order: `space.dir/repos/<r>/{rules.md, learnings.md, workflows/*/SKILL.md}`.
- Project (when given): `rules.md` and `workflows/` in `project.dir`; learnings = `Doc { path: <dir>/notes.md, text:
  md::section_body(notes, "Learnings") }` only when that body is non-empty.
Missing files contribute `None` / nothing; an empty file counts as missing. Workflow `name` = frontmatter name, else the folder
name; `description` = frontmatter description, else `""`; `dir` = the workflow folder; workflows sorted by name. Read errors
other than NotFound bubble up with the path.

## Consumes
`md::{section_body, frontmatter}`, `brain::{Layer, LayerId, Doc, Workflow}`, `workspace::Project`, `locate::{Instance, Space}`.

## Tests (unit; tempdir brain: `projectash.toml` with `name = "main"`, build `Space`/`Project` directly)
`layers_general_to_specific` · `missing_files_are_none` · `project_learnings_from_notes_section` · `workflow_name_from_frontmatter_or_folder`
· `repo_layers_follow_input_order`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-layers`, worktree `../projectash-layers`, target clone `/Users/ash/Projects/.projectash-target-layers` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
