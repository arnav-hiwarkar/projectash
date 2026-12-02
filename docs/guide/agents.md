# Using projectash with agents

Open the workspace folder (`projectash open <project>`), not a repo inside it. The agent tool reads
`AGENTS.md` (or `CLAUDE.md`, a symlink to it), which projectash generates with the repo table, the rules
and learnings of every layer, and the workflows. Never edit it by hand: change the brain files, then run
`projectash context`.

## For an agent in a workspace
```sh
projectash resume                          # start here: state, notes, PRs, next command
projectash status                          # per-repo branch, ahead/behind, dirty, PR
projectash note "<next step>"              # keep .projectash/notes.md current
projectash learn --to repo:<r> "<line>"    # record what a future session needs
projectash recall "<words>"                # search what earlier sessions learned
projectash add <repo>                      # the code belongs in another repo
projectash run -- <cmd>                    # run in every repo of the workspace
projectash context                         # regenerate AGENTS.md after brain edits
```
These are safe and never prompt without a TTY. Ask the user before `push`, `pr`, `done`, `drop`,
`rename --remote`, `repo create` and `setup`.

Useful paths: `.projectash/notes.md` (project notes), `.projectash/brain/` (the whole brain),
`.claude/skills/<workflow>/` (workflows, linked from every `agents.skills_dirs` entry).

## Workflows
Built-ins: `start-session`, `wrap-up`, `review-pr`, `extract-to-shared`, `triage`. A workflow is
`workflows/<name>/SKILL.md` with `name` and `description` frontmatter, in any layer; the most specific
layer wins a name clash.

## Tools
- T3 Code: one project per long-lived projectash project, one for `work/main`, one for the brain (triage,
  editing rules). For short fixes and reviews, `--open` and delete the T3 project after `done`.
- Claude Code: reads `CLAUDE.md` and `.claude/skills/`. Global rules everywhere: add
  `@~/projectash/global/rules.md` to `~/.claude/CLAUDE.md`.
- Codex and others: read `AGENTS.md`. Add their skills folder to `skills_dirs` in `projectash.toml`.
- Launch command: `[agents] open` in `projectash.toml`, e.g. `'open -a "T3 Code" {path}'` or `"code {path}"`,
  or once with `projectash open <p> --with "<cmd>"`.

## Parallel agents
One worktree per agent. For a second agent on the same work, `projectash fork --open` makes a sibling
project on new branches. Locks keep two projectash processes from corrupting the brain or a workspace.
