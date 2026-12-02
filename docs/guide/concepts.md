# Concepts

Projectash keeps one shared memory for coding agents (the brain) and makes disposable multi-repo
workspaces to use it in. It never calls an LLM: agents do the thinking, projectash does the plumbing.
`pa` is the shell shortcut for `projectash` (from `projectash shell-init`); agents should type `projectash`.

## The seven words
| Word | What it is | See it |
|---|---|---|
| instance | a brain: one git repo of markdown + TOML, default `~/projectash` | `projectash instance ls` |
| space | an area with its own code root, e.g. `artcraft` → `~/Projects/artCraft` | `projectash space ls` |
| repo | a git repo registered in a space, with one bare mirror shared by every worktree | `projectash repo ls` |
| project | a unit of work: notes in the brain plus a workspace folder of worktrees | `projectash ls` |
| layer | a level of knowledge: global → space → repo → project | `projectash context --explain` |
| inbox | `inbox.md` at the brain root, where learnings wait for triage | `projectash board` |
| blueprint | a starting point for a space, a project or a new repo | `projectash blueprint ls` |

## Where things live
```
~/projectash/                         the brain (git): source of truth
  projectash.toml                     instance settings: [agents] open, [budget], [views]…
  inbox.md                            learnings waiting for triage
  global/{rules,learnings}.md         every workspace sees these
  spaces/<s>/space.toml               root, owner, repos, deps, hooks
  spaces/<s>/repos/<r>/               knowledge about one repo
  spaces/<s>/projects/<p>/notes.md    status, decisions, next steps
~/Projects/<Space>/                   the space root
  repos/<r>.git                       bare mirrors; never work here
  work/main/                          every repo at origin/<default>, for reading
  work/<p>/                           a project workspace: open this folder
    AGENTS.md, CLAUDE.md              generated context (CLAUDE.md is a symlink)
    .projectash/notes.md              symlink to the project's notes in the brain
```

## Three rules
- The brain is the source of truth; workspaces are disposable. `projectash open <p>` rebuilds one.
- Open the workspace folder in your agent tool, never one repo inside it.
- Projectash writes only to the brain, mirrors and workspace roots, never to a repo's tracked files.

## Finding the project
Commands work out the instance, space and project from the current directory (a workspace, a space root
or the brain). Elsewhere pass the project NAME where the command takes one, `-s SPACE`, or
`-C <workspace>` (like git's `-C`). Read commands take `--json`.

## First commands
```sh
projectash setup                      # guided first run (brain, space, repos, agent tool)
projectash new blur-edge effectcraft  # a project from the space's default blueprint
projectash open blur-edge             # (re)build the workspace and launch the agent tool
projectash                            # where am I, what's next
```

More: `projectash guide worktrees`, `memory`, `blueprints`, `agents`, `views`.
