# `--json` output

Every read command takes the global `--json` flag and prints the same data its view shows, as one JSON
object on stdout (SPEC §11.1). This file is the stable schema. Each milestone appends its commands under its
own heading. `tests/cli/json.rs` checks that every command documented here parses and has the documented keys.

## Conventions

- One object per output, never a bare array or a stream.
- Lists sit under plural keys (`projects`, `repos`, `hits`).
- Views include `next`: the same command the text view prints after `→`.
- Field names are snake_case. Enum values are kebab-case (`cherry-pick`, `merged`).
- Timestamps are RFC3339 in UTC (`2026-12-02T13:23:07.170349333Z`). Dates are `YYYY-MM-DD`.
- A missing value is `null`, not an absent key.
- Paths under HOME are written `~/…` where the view writes them that way (`instance ls`, `space ls`); in
  `status`/`ls` repo `path` is absolute.
- Changes are additive only: new keys may appear, existing keys keep their name, type and meaning. Read
  by key and ignore keys you don't know.
- `guide` has no `--json`: its output is the guide text itself.

Examples below are real output, trimmed to one list item, with paths shortened to `~/…`.

## M0–M2

### `instance ls`

```json
{
  "instances": [
    { "name": "main", "path": "~/projectash", "default": true, "exists": true }
  ],
  "next": "projectash instance use NAME"
}
```

`exists`: the brain folder is on disk.

### `space ls`

```json
{
  "spaces": [
    { "name": "demo", "root": "~/code/demo", "default": true, "repos": 1, "projects": 1 }
  ],
  "next": "projectash new NAME REPO"
}
```

`repos` and `projects` are counts.

### `repo ls`

```json
{
  "repos": [
    {
      "name": "app",
      "url": "git@github.com:me/app.git",
      "default": "main",
      "deps": [],
      "partial": false,
      "submodules": true,
      "mirror": true
    }
  ],
  "next": "projectash new NAME app"
}
```

`default`: the repo's default branch. `mirror`: `repos/<name>.git` exists. `--names` has no effect with
`--json`; the full rows are printed.

### `blueprint ls`

```json
{
  "blueprints": [
    {
      "name": "fix",
      "kind": "project",
      "origin": "builtin",
      "description": "Small fix, usually in one repo",
      "shadowed": false
    }
  ],
  "next": "projectash new NAME --blueprint B"
}
```

`kind`: `project`, `space` or `repo`. `origin`: `space`, `global` or `builtin`. `shadowed`: a blueprint of
the same name from an earlier origin wins.

### `status`

```json
{
  "project": {
    "space": "demo",
    "name": "fix-x",
    "blueprint": "fix",
    "created": "2026-12-02",
    "touched": "2026-12-02T13:23:07.170349333Z",
    "notes_updated": "2026-12-02T13:23:07.170349333Z",
    "repos": [
      {
        "repo": "app",
        "path": "/Users/me/code/demo/work/fix-x/app",
        "present": true,
        "branch": "fix-x",
        "tip": "2709b7e39e6c18f66532e3d6b4c92330169e3824",
        "base": "main",
        "ahead": 0,
        "behind": 0,
        "unpushed": null,
        "local_only": 0,
        "dirty": 0,
        "diverged": false,
        "merged": false,
        "op": null,
        "pr": {
          "number": 12,
          "url": "https://github.com/me/app/pull/12",
          "state": "open",
          "checks": "passing",
          "head_oid": "2709b7e39e6c18f66532e3d6b4c92330169e3824"
        }
      }
    ],
    "issues": [],
    "inbox": 0,
    "update_paused": null,
    "stale": false,
    "merged": false
  },
  "next": "projectash resume"
}
```

Project (`ProjectSummary` in src/model.rs): `notes_updated` is `null` without notes.md; `update_paused` is the
repo an `update` stopped on, else `null`; `inbox` counts inbox entries for this project.

Repo (`RepoState`): `branch` is `null` on a detached HEAD; `unpushed` is `null` when there is no
`origin/<branch>`; `local_only` counts commits on no origin ref; `dirty` counts changed files; `op` is
`rebase`, `merge`, `cherry-pick` or `null`; `pr` is `null` without a PR. PR `state`: `open`, `draft`,
`merged`, `closed`. `checks`: `passing`, `failing`, `pending`, `none`.

### `ls`

```json
{
  "projects": [ { "space": "demo", "name": "fix-x", "…": "same fields as status.project" } ],
  "next": "projectash open fix-x"
}
```

`ls --stale` has the same shape. `ls --archived`:

```json
{ "archived": ["2026-11-30-old-fix"], "next": "projectash ls" }
```

`ls --names` (shell completion; no `next`):

```json
{ "projects": ["fix-x"] }
```

## M3

### `log`

```json
{
  "entries": [
    { "date": "2026-12-02", "kind": "learn", "scope": "global", "summary": "run cargo test" }
  ]
}
```

One entry per brain commit, newest first, parsed from `kind(scope): summary`. `scope` is `""` when the
subject has none; a subject in another shape has `kind` `other`. No `next`.

### `recall`

```json
{
  "hits": [
    { "layer": "global", "path": "global/learnings.md", "line": 1, "text": "- run cargo test before pushing" }
  ]
}
```

`path` is relative to the brain; `line` is 1-based. Most specific layer first. No `next`.

## M4

## M5

## M6

## M7

### `doctor`

```json
{
  "checks": [
    { "status": "fail", "name": "mirrors", "detail": "missing: demo/app", "fix": "projectash sync --all" }
  ],
  "next": "projectash sync --all"
}
```

`status` is `ok`, `warn` or `fail`; `fix` is the command to run, or `null`. A name can repeat (one `config` row
per file that failed to load). Exit 1 when any check is `fail`, with the JSON still printed. `--fix --json` runs
the repairs first, then prints the re-run checks.
