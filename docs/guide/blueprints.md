# Blueprints

A blueprint is a folder with a `blueprint.toml` and template files. There are three kinds.

| Kind | Used by | Built-ins |
|---|---|---|
| project | `new --blueprint B` (default: the space's `default_blueprint`) | fix, feature, review, explore |
| space | `space new NAME --root DIR --blueprint B` | default |
| repo | `repo create NAME --blueprint B` | basic |

```sh
projectash blueprint ls                                   # every blueprint, and where it comes from
projectash new plugin-system --blueprint feature
projectash blueprint save suite-feature --from hardware-encoding   # capture a project's shape
projectash new next-thing --blueprint ./path/to/blueprint # a path works too
```

## Lookup
`spaces/<s>/blueprints/<name>/` → `global/blueprints/<name>/` → built-in. The first match wins, so a
folder with a built-in's name overrides it.

## Project blueprint
```toml
kind = "project"
description = "Cross-repo feature: libs + apps"
repos = ["craft-libs"]   # always included
ask_repos = true         # ask for more when interactive
deps = true              # also add each repo's deps
branch = "{{name}}"
open = true              # launch the agent tool after new
```
Optional files, copied into the project's brain folder: `notes.md`, `rules.md`, `workflows/`.

## Space blueprint (`kind = "space"`)
`space.toml` (merged into the new space: repos, branch_prefix, hooks…), `rules.md`, `learnings.md`,
`workflows/`, `hooks/`, `blueprints/`. One folder recreates a whole setup.

## Repo blueprint (`kind = "repo"`, `visibility = "private"`)
`files/…` becomes the new repo's first commit. Optional `repo.toml` is merged into the space's
`[repos.<name>]`, and optional `rules.md` seeds the repo layer.

## Variables
Plain substitution, no logic: `{{name}}`, `{{space}}`, `{{date}}`, `{{branch}}`, `{{repos}}`, `{{owner}}`,
and for review only `{{pr}}`, `{{pr_title}}`, `{{pr_url}}`. Unknown `{{…}}` is left as it is.
