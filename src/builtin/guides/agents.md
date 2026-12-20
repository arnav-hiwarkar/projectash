# Using projectash with agents

Open the projectash workspace folder, not a repo inside it. Its generated `AGENTS.md` contains the
repo table, layered rules and workflow index; `CLAUDE.md` links to it. Change brain files and run
`projectash context`, rather than editing generated context. A host may not read either file or discover
skills automatically. For Muse, Dot, or any host, paste this into its instructions or first message:

> Use projectash for shared memory. First identify the intended instance, space and project; do not
> create or set up anything until those are verified. Read the workspace AGENTS.md, run
> `projectash resume` and `projectash board`, and before editing run `projectash recall --path <path>`
> for each affected path. Read only relevant returned topics. Check board ownership before taking work.
> If this host owns the checkout, use a known paired projectash workspace with `-C` for memory only;
> translate paths and verify the actual checkout's Git branch and HEAD before changing it. Ask before
> setup, publishing, destructive operations or trusting hooks. If a workflow is not discovered, read
> its `SKILL.md` from the workspace's `.claude/skills/<workflow>/` directory and follow it.

## Find or set up the right context

Run `projectash instance ls` and `projectash -i <instance> space ls`, then
`projectash -i <instance> -s <space> board --no-fetch` to verify the intended instance, space and
ownership. Use `--json` on read commands when consuming results programmatically. `board` is a view of
assignments, not a lock; coordinate ownership with the people or agents doing the work.

A guided user can run `projectash setup` interactively. An experienced user or agent should first agree
on the values and obtain permission for setup, then use explicit flags, for example:

```sh
projectash -i <instance> -s <space> setup --yes --brain <brain-path> --remote none --root <space-root> --owner <owner> --import <clones-dir>
```

Use `--from <path-or-url>` instead when rebuilding a trusted existing brain; inspect its origin and
hooks first. Do not pass `--push` or trust hooks implicitly. Setup can partially succeed: inspect its
output and `projectash -i <instance> -s <space> repo ls`, fix reported failures, then rerun the reported
`repo import` command. Already registered repos are skipped; imported memory awaits triage. Check the
inbox and imported batches before repeating memory import so duplicate batches are not mistaken for new
information. Original clones are left in place.

## Start work

```sh
projectash resume                         # bounded current state, notes and next step
projectash board                          # assignments and ownership
projectash recall --path <repo/path>      # relevant topics before editing; repeat --path as needed
projectash recall "<words>"               # search when paths are not enough
projectash status                         # branches, dirty state and PRs
projectash note "<next step>"             # leave a handoff
projectash learn --to repo:<repo> "<line>" # durable knowledge
```

Run these in the workspace or pass `-C <workspace>`; `resume`, `board`, `recall` and `status` support
`--json`. Resume bounds recent notes: consult older journal entries only when needed, never as a startup
requirement. For guided work explain state and the next step; experienced users can proceed under their
existing instructions. Ask before `push`, `pr`, `done`, `drop`, `repo create`, `setup` and
`doctor --fix --trust-hooks`.

## Host-owned worktrees

When the host supplies an external checkout, do not create, remove, update or otherwise operate on it
using projectash workspace commands. Find an existing paired projectash project and verify its instance,
space, project and repo mapping. Run `projectash -C <paired-workspace> resume`, `board` and memory
commands there only; its status and branches describe the paired workspace, not the external checkout.
Translate each external repo-relative path to `<paired-repo>/<path>` for `recall --path`; do not pass an
external absolute path. If no correct pairing exists, use the brain's relevant rules and knowledge files
manually, or ask for the mapping. In the actual external repo, check `git rev-parse --show-toplevel`,
`git branch --show-current`, `git rev-parse HEAD` and `git status --short` before edits; follow the host's
ownership and lifecycle instructions. Never infer the external branch or HEAD from projectash status.

## Workflows and tools

Built-ins: `start-session`, `wrap-up`, `review-pr`, `extract-to-shared`, `triage`, `preflight`,
`research-round`, `optimize`, `pr-factory`. Availability depends on the installed brain version. A
workflow is `workflows/<name>/SKILL.md` in a layer; the most specific layer wins. If the host cannot
discover it, read `.claude/skills/<name>/SKILL.md` or the matching brain file directly. Existing brains
and customized starters are preserved by init: update their workflow files deliberately after comparing
them with the shipped versions; init does not overwrite customizations.

T3 Code can open the workspace as a project. Claude Code can use `CLAUDE.md` and `.claude/skills/`;
other hosts may support `AGENTS.md` or configured `[agents] skills_dirs`. Use the pasted bootstrap and
manual paths when they do not. `projectash guide <concepts|worktrees|memory|blueprints|agents|views>`
provides built-in guides. One worktree per agent: use `projectash fork` for sibling attempts, and never
have two agents edit the same checkout.
