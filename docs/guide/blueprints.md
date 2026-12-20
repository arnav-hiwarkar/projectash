# Blueprints

A blueprint is a folder with a `blueprint.toml` (`kind`, `description`, settings) and template files.
There are three kinds.

| Kind | Used by | Built-ins |
|---|---|---|
| project | `new NAME [REPO…] --blueprint B` (default: the space's `default_blueprint`) | fix, feature, review, explore |
| space | `space new NAME --root DIR --blueprint B` | default |
| repo | `repo create NAME --blueprint B` (needs `gh`) | basic |

```sh
projectash blueprint ls                                   # every blueprint, its kind and origin
projectash new plugin-system effectcraft --blueprint feature
projectash blueprint save suite-feature --from hardware-encoding   # capture a project's shape
projectash new next-thing --blueprint ./path/to/blueprint # a path works too
```

## Lookup
A name containing `/` or starting with `.` or `~` is a folder path. Otherwise:
`spaces/<s>/blueprints/<name>/` → `global/blueprints/<name>/` → built-in. The first match wins, so a
folder with a built-in's name overrides it (`blueprint ls` shows the shadowed ones too).

## Project blueprint (`kind = "project"`)
```toml
kind = "project"
description = "Cross-repo feature: libs + apps"
repos = ["craft-libs"]   # always included
ask_repos = true         # ask for more when interactive
deps = true              # also add each repo's deps
branch = "{{name}}"      # branch template (the space's branch_prefix is added)
open = true              # launch the agent tool after new, when interactive and [agents] open is set
```
Every other file (`notes.md`, `rules.md`, `workflows/…`) is copied, substituted, into the project's brain
folder. `blueprint save` writes a project blueprint into `spaces/<s>/blueprints/<name>/`: the project's
repos, its notes headings, `rules.md`, `workflows/` and direct Markdown files in `knowledge/`.
Knowledge documents are copied literally, including template-like code examples; symlinks and other files are omitted.

## Space blueprint (`kind = "space"`)
`space.toml` is merged into the new space's (repos, owner, branch_prefix, default_blueprint, hooks…);
`root` comes from `--root`. `rules.md` and `learnings.md` are substituted; `workflows/`, `hooks/` and
`blueprints/` are copied as they are, exec bits kept. Direct Markdown files in `knowledge/` are copied literally. Repos listed in `space.toml` get their mirrors on
the next `projectash sync`. Hooks run only after you trust them: run `projectash doctor --fix` in a
terminal to review each one, or `projectash doctor --fix --trust-hooks` (no terminal needed) to print
each one's path, sha256 and first lines and trust it. Example: `examples/artcraft/` in the projectash repo.

## Repo blueprint (`kind = "repo"`)
`files/…` becomes the new repo's first commit. `visibility = "private"` (default) or `"public"`;
`--private`/`--public` override it. Optional `repo.toml` is merged into the space's `[repos.<name>]`, and
optional `rules.md` seeds the repo layer.

## Variables
Plain substitution, no logic. Unknown `{{…}}` is left as it is.
- project: `{{name}}`, `{{space}}`, `{{date}}`, `{{repos}}`, `{{owner}}`, `{{branch}}` (not in `branch`
  itself); review projects also get `{{pr}}`, `{{pr_title}}`, `{{pr_author}}`, `{{pr_url}}` and
  `{{pr_line}}` (`<repo>#<pr> by <author> · <url>`, leaving out what gh could not tell).
- space: `{{name}}`, `{{root}}`, `{{owner}}`.
- repo: `{{name}}`, `{{owner}}`.
