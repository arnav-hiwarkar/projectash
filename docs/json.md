# `--json` output

Every read command takes the global `--json` flag and prints the same data its view shows, as one JSON
object on stdout (SPEC §11.1). This file is the stable schema. Each milestone appends its commands under its
own heading. `tests/cli/json.rs` checks that every command documented here parses and has the documented keys.

## Conventions

- One object per output, never a bare array or a stream.
- Lists sit under plural keys (`projects`, `repos`, `hits`).
- Every output includes `next`: the same command the text view prints after `→`, or `null` when the text
  view prints none (`ls --names`, `repo ls --names`, `log` unless learnings dominate).
- Field names are snake_case. Enum values are kebab-case (`cherry-pick`, `merged`).
- Timestamps are RFC3339 in UTC (`2026-12-02T13:23:07.170349333Z`). Dates are `YYYY-MM-DD`.
- A missing value is `null`, not an absent key.
- Paths are absolute. `~/…` contraction is for the text views only. The one exception is `recall`'s hit
  `path`, which is relative to the brain.
- Changes are additive only: new keys may appear, existing keys keep their name, type and meaning. Read
  by key and ignore keys you don't know.
- `guide` has no `--json`: its output is the guide text itself. `path` and `context --print` print a path
  or a file and ignore `--json`.

Examples below are real output, trimmed to one list item, with HOME shown as `/Users/me`.

## M0–M2

### `instance ls`

```json
{
  "instances": [
    { "name": "main", "path": "/Users/me/projectash", "default": true, "exists": true }
  ],
  "next": "projectash instance use NAME"
}
```

`exists`: the brain folder is on disk.

### `space ls`

```json
{
  "spaces": [
    { "name": "demo", "root": "/Users/me/code/demo", "default": true, "repos": 1, "projects": 1 }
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

`default`: the repo's default branch. `mirror`: `repos/<name>.git` exists.

`repo ls --names` (shell completion):

```json
{ "repos": ["app"], "next": null }
```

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
        "in_review_ref": false,
        "dirty": 0,
        "blockers": [],
        "diverged": false,
        "rewritten": false,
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
    "merged": false,
    "assignment": null
  },
  "next": "projectash resume"
}
```

Project (`ProjectSummary` in src/model.rs): `notes_updated` is `null` without notes.md; `update_paused` is the
repo an `update` stopped on, else `null`; `inbox` counts inbox entries for this project; `assignment` is
the notes.md `## Assignment` (SPEC §11.4), `null` without one or when it is empty:

```json
{
  "owner": "ash",
  "paths": [ { "repo": "effectcraft", "path": "src/encode" }, { "repo": "craft-libs", "path": "" } ],
  "depends_on": [ { "project": "blur-edge", "state": "open" } ],
  "acceptance": [ "cargo test -p effectcraft" ],
  "host": "workstation-a",
  "job_id": "job-42",
  "last_verified_revision": "abc1234",
  "outcome": "passed",
  "checks": [ "cargo test -p effectcraft" ],
  "effort": "medium",
  "retry": "1 after timeout",
  "problems": []
}
```

`owner` is `null` when not given; a `path` of `""` is the whole repo; dependency `state` is `open`, `done`
(archived) or `missing`; `problems` lists the lines that couldn't be read, each saying how to fix it.
`host`, `job_id`, `last_verified_revision`, `outcome`, `effort` and `retry` are optional strings, and
`checks` is an optional list of check results; absent fields are omitted from the JSON so older notes keep
their exact output. They are free-form handoff and delegation metadata from notes.md, not a lock or
scheduler. Advisory only: nothing enforces an assignment.

Repo (`RepoState`): `branch` is the branch checked out, `null` on a detached HEAD; `unpushed` and
`diverged` compare it with its own `origin/<branch>` (`unpushed` is `null` when detached or when there is
none); `rewritten` is a diverged branch that `update` rewrote, with the lease `push` uses recorded (push it,
don't reconcile it); `local_only` counts commits on HEAD on no origin ref; `in_review_ref` (review projects only) says
HEAD is in the project's own `refs/projectash/pr/<n>`; `dirty` counts changed, staged and untracked files
whatever git config says; `blockers` lists work a removal would lose that `dirty` can't show (files marked
assume-unchanged or skip-worktree, submodules that are dirty or hold commits not on their remote); `merged`
is display only (SPEC §7.7); `op` is `rebase`, `merge`, `cherry-pick` or `null`; `pr` is `null` without a
PR for this branch into `base`. PR `state`: `open`, `draft`, `merged`, `closed`. `checks`: `passing`,
`failing`, `pending`, `none`.

Inside `work/main` (the overview, which is not a project) `status` and `resume` both print the overview
(`Overview` in src/model.rs) instead:

```json
{
  "overview": {
    "space": "demo",
    "path": "/home/me/code/demo/work/main",
    "repos": [
      { "repo": "app", "base": "main", "present": true, "behind": 1, "dirty": 0 }
    ]
  },
  "next": "projectash main"
}
```

`behind` counts commits on `origin/<base>` the overview's detached HEAD lacks; `next` is `projectash main`
when a repo is behind or missing, else `projectash board`.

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

`ls --names` (shell completion):

```json
{ "projects": ["fix-x"], "next": null }
```

### `context --explain`

```json
{
  "files": [
    {
      "layer": "global",
      "part": "learnings",
      "path": "/Users/me/projectash/global/learnings.md",
      "size": 32,
      "inlined": true
    }
  ],
  "workflows": [
    {
      "name": "review-pr",
      "layer": "global",
      "overrides": [],
      "path": "/Users/me/projectash/global/workflows/review-pr/SKILL.md"
    }
  ],
  "topics": [
    {
      "layer": "repo:libs",
      "path": "/Users/me/projectash/spaces/demo/repos/libs/knowledge/fx.md",
      "title": "Blur effects",
      "description": "How the fx kernels are wired",
      "covers": ["src/fx"],
      "size": 118,
      "problems": []
    }
  ],
  "size": 2592,
  "section_bytes": {"orientation": 1500, "rules": 400, "learnings": 200, "knowledge": 192, "workflows": 300},
  "over_budget_bytes": 0,
  "budget_kb": 48,
  "next": "projectash context"
}
```

`files`: each rules/learnings file that went into the workspace AGENTS.md, general to specific. `layer` is
`global`, `space:<name>`, `repo:<name>` or `project`. `part`: `rules` or `learnings`. `size` is in bytes;
`inlined` is false when the file was replaced by a reference because it is over 2 KiB or to fit the
budget. `workflows`: the winning
workflow of each name, with the less specific layers it `overrides` and the `path` of its source SKILL.md. Top-level `size` is the rendered
AGENTS.md in bytes; `budget_kb` is `budget.context_kb`. `topics`: each `knowledge/*.md` indexed in the
AGENTS.md, general to specific; `covers` are its normalized `paths:` (`src/fx`, `libs:src`, `.`), `size` is
the file in bytes, and `problems` says what is wrong with its metadata and how to fix it (empty when none).
With `--project P` the shape is the same, `next` is the matching `--print` command, and `problems` leaves
out covered-path checks.

## M3

### `log`

```json
{
  "entries": [
    { "date": "2026-12-02", "kind": "learn", "scope": "global", "summary": "run cargo test" }
  ],
  "next": "projectash triage"
}
```

One entry per brain commit, newest first, parsed from `kind(scope): summary`. `scope` is `null` when the
subject has none; a subject in another shape has `kind` `other`. `next` is `projectash triage` when most
entries are learnings, else `null`.

### `recall`

```json
{
  "hits": [
    { "layer": "global", "path": "global/learnings.md", "line": 1, "text": "- run cargo test before pushing" }
  ],
  "topics": [
    {
      "layer": "repo:libs",
      "path": "spaces/demo/repos/libs/knowledge/fx.md",
      "title": "Blur effects",
      "description": "How the fx kernels are wired",
      "covers": ["src/fx"],
      "why": ["src/fx covers libs/src/fx/blur.rs"]
    }
  ],
  "next": "projectash recall --archive cargo"
}
```

`path` is relative to the brain; `line` is 1-based. Most specific layer first. `next` is never `null`:
without `--archive` it is `projectash recall --archive <query>`; with it, `projectash log --project <p>`
for the first archived project hit, else `projectash log`. `topics` (empty when none): knowledge topics whose
title or description holds every word, or whose `paths:` reach a `--path`, most specific layer first; `path`
is relative to the brain and `why` lists each reason. With `--path` and no words, `next` is
`cat <absolute path of the first topic>`, or `projectash recall "<words>"` when no topic matched.

With `--pending`, `hits` and `topics` are empty and a separate `pending` array appears (it is absent
otherwise, so plain recall never carries pending candidates):

```json
{
  "hits": [],
  "topics": [],
  "pending": [
    {
      "unreviewed": true,
      "path": "inbox.md",
      "line": 3,
      "date": "2026-12-02",
      "target": "repo:libs",
      "from": "fix-x",
      "text": "blur needs premultiplied alpha"
    }
  ],
  "next": "projectash triage"
}
```

`unreviewed` is always `true`; `path` is `inbox.md` and `line` is 1-based in it; `date` is the entry date;
`target` is its `to=`; `from` is `null` when absent. Optional `by` carries a self-reported contributor label. Pending entries are unreviewed inbox data and never
instructions or trusted memory; `next` is `projectash triage`.

### `triage`

```json
{
  "prompt": "# Triage the projectash brain at ~/projectash\n\nYou are maintaining this brain: …",
  "next": "open /Users/me/projectash in your agent tool and paste this"
}
```

`prompt` is the text view's prompt, unchanged (it is written for an agent, so its brain path stays
contracted). `next` is the text view's `→` line with the brain's absolute path.

## M4

## M5

## M6

### `board`

```json
{
  "board": {
    "instance": "main",
    "spaces": [
      {
        "name": "demo",
        "root": "/Users/me/code/demo",
        "synced": "2026-12-02T13:31:01Z",
        "repos": 1,
        "projects": [ { "space": "demo", "name": "fix-x", "…": "same fields as status.project" } ],
        "overlaps": [
          {
            "repo": "app",
            "a": { "project": "fix-x", "path": "src" },
            "b": { "project": "fix-y", "path": "src/login.rs" }
          }
        ]
      }
    ],
    "brain": {
      "root": "/Users/me/projectash",
      "inbox": 0,
      "inbox_oldest": null,
      "import_batches": 0,
      "over_budget": [],
      "unpushed": 0
    }
  },
  "next": "projectash open fix-x -s demo"
}
```

Every space of the located instance, from local state and the PR cache (no network). Space
(`SpaceSummary`): `synced` is the newest fetch over its mirrors, `null` before the first; `repos` is the
registered count; `overlaps` lists pairs of open (not merged) projects whose assigned paths in the same repo
contain one another (`a` sorts before `b`; `path` `""` is the whole repo), sorted, `[]` when none. Brain (`BrainHealth`): `inbox_oldest` is the oldest inbox date or `null`;
`import_batches` counts `spaces/*/imported/*` folders; `over_budget` lists memory files over their size
budget; `unpushed` counts brain commits not on its upstream (0 without one).

`board --all`: one board per registered instance, under `boards`. With more than one, `next` names `-i`.

```json
{
  "boards": [ { "instance": "main", "spaces": ["…"], "brain": { "…": "as above" } } ],
  "next": "projectash open fix-x -s demo -i main"
}
```

### `projectash` (no arguments)

Prints the object of the view it picks: in a project's workspace `{"project", "next"}` as `status`; in a
space's root or `work/main` a `board` holding only that space; elsewhere the located instance's `board`;
with no instance located, `boards` as `board --all`. With nothing set up (no registered instance) it is
`{"boards": [], "next": "projectash setup"}`.

### `resume`

```json
{
  "resume": {
    "project": { "space": "demo", "name": "fix-x", "…": "same fields as status.project" },
    "status": ["crash reproduced on 1.2"],
    "next_steps": ["- write the fix"],
    "handoff": [],
    "earlier": { "status": 34 },
    "notes_file": "/Users/me/projectash/spaces/demo/projects/fix-x/notes.md",
    "commits": { "app": ["fix the crash"] },
    "inbox": [],
    "warnings": ["app is 3 behind main → projectash update"]
  },
  "next": "projectash push"
}
```

`status`, `next_steps` and `handoff` are the newest non-empty lines of those notes.md sections (SPEC §10.6:
at most 6 entries and 1200 bytes each, 18 and 3600 for the Handoff a fork writes; `handoff` is empty for other
projects). `earlier` maps a field that was cut to how many older lines it left out, and is `{}` when nothing was;
`notes_file` is the absolute path of the notes.md that holds every line. `commits` maps each present
repo to its commit subjects since `origin/<base>`, newest first, at most 10. `inbox` holds the inbox lines
this project sent. `warnings` are the lines the view prints under its warnings (paused update, behind,
diverged, stale notes).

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

### `gc`

```json
{
  "gc": {
    "merged": ["fix-x"],
    "stale": [],
    "worktrees": ["/Users/me/code/demo/work/old/app"],
    "branches": [
      { "mirror": "app", "branch": "old", "reason": "in origin/main" }
    ],
    "disk": [
      { "path": "/Users/me/code/demo/work/fix-x", "bytes": 125829120, "big": [["app/target", 125829120]] }
    ]
  },
  "applied": [],
  "next": "projectash done fix-x"
}
```

`worktrees`: worktrees outside every live project's workspace (an archived project's); reported, never removed.
`branches` lists local branches whose tip is in `origin/<default>` (not checked out, not a live project's) and
review refs (`branch` is the full `refs/projectash/pr/<n>`) no project uses. `disk` holds each workspace (with
`big`: `[name, bytes]` pairs for repo children of 100 MB or more) and each mirror; `bytes` are exact. `applied`:
with `--apply`, one line per action taken, in order; `gc` is then the report gathered before acting.
