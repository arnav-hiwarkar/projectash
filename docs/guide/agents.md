# Using projectash with agents

Open the workspace folder (`projectash open <project>`), not a repo inside it. The agent tool reads
`AGENTS.md` (or `CLAUDE.md`, a symlink to it), which projectash generates with the repo table, the rules
and learnings of every layer, and the workflows. Never edit it by hand: change the brain files, then run
`projectash context`.

## For an agent in a workspace
```sh
projectash resume                          # start here: state, notes, inbox, next command
projectash status                          # per-repo branch, ahead/behind, dirty, PR
projectash note "<next step>"              # append to Next steps in .projectash/notes.md
projectash learn --to repo:<r> "<line>"    # record what a future session needs
projectash recall "<words>"                # search rules, learnings, notes and workflows
projectash add <repo>                      # the code belongs in another repo
projectash run -- <cmd>                    # run in every repo of the workspace
projectash context                         # regenerate AGENTS.md after brain edits
```
These are safe and never prompt without a TTY. Run them from the workspace folder or a repo inside it,
or pass `-C <workspace>`. Add `--json` to `resume`, `status` and `recall` for structured output.
Ask the user before `push`, `pr`, `done`, `drop`, `repo create`, `setup` and `doctor --fix --trust-hooks`.

Useful paths: `.projectash/notes.md` (project notes), `.projectash/brain/` (the whole brain),
`.claude/skills/<workflow>/` (workflows, linked into every `[agents] skills_dirs` entry).
Built-in docs: `projectash guide <concepts|worktrees|memory|blueprints|agents|views>`.

## Workflows
Built-ins: `start-session`, `wrap-up`, `review-pr`, `extract-to-shared`, `triage`. A workflow is
`workflows/<name>/SKILL.md` with `name` and `description` frontmatter, in any layer; the most specific
layer wins a name clash.

## Tools
- Launch command: `[agents] open` in the brain's `projectash.toml`, e.g. `'open -a "T3 Code" {path}'` or
  `"code {path}"` (`setup --open-cmd` sets it), or once with `projectash open <p> --with "<cmd>"`.
  Unset, `open` and `new --open` print the workspace path.
- T3 Code: one project per long-lived projectash project, one for `work/main`, one for the brain (triage,
  editing rules). For short fixes and reviews, `--open`, then delete the T3 project when the work is done.
- Claude Code: reads `CLAUDE.md` and `.claude/skills/`. Global rules everywhere: `setup` links a missing
  `~/.claude/CLAUDE.md` to the brain's `global/rules.md`, or prints `@~/projectash/global/rules.md` to add.
- Codex and others: read `AGENTS.md`. Add their skills folder to `skills_dirs` under `[agents]`.

## Parallel agents
One worktree per agent; two agents must never edit the same worktree. Give the second agent its own
project (`projectash new <other-name> <repos>`); `projectash fork --open` (not yet implemented) will
branch a sibling project from this one's heads. Locks keep two projectash processes from corrupting the
brain or a workspace.
