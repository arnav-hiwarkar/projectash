# Using projectash with agents

Open the workspace root so the host can read its generated `AGENTS.md` or `CLAUDE.md`. For
Muse, Dot, or any host that starts inside a repo, save this once in its agent instructions:

> If Projectash is installed, run `projectash prompt` once in the checkout. If it prints a
> space/project and you haven't loaded the workspace instructions, run `projectash context --print`
> and follow the session steps. Respect this repo's own conventions.

The check works in a nested source folder. Empty output means skip automatic discovery.
`context --print` reads the current brain without writing files. If a host restricts parent access, open the workspace root or use a verified pairing
as described below. If the CLI is unavailable, read the workspace instructions directly and report
the missing capability. Never guess which brain to use or initialize one on an unrelated checkout.

For example, from `editor/src`, use `projectash recall --path render.rs`. From the workspace root use
`projectash recall --path editor/src/render.rs`. Both select the same topics, even before a file exists.
Read only the relevant topic or workflow. When guidance is missing, search by task, then check the
implementation and tests. Ask about unresolved choices that affect the result. Record the answer and
reason with `projectash note --section decisions "…"`. Capture a reusable finding with evidence via
`projectash learn --to repo:editor "…"`. Repo, space and global findings wait for review in the inbox.

## Cloud and disposable machines

When the host already gives you a checkout and a clone of the brain, two commands are enough. Neither
prompts, uses the network, or creates a workspace, mirror or code root:

```sh
projectash instance add <instance> <brain-path> --default
projectash -i <instance> -s <space> context --project <project> --print
```

The first registers the clone and makes it the default instance, writing only this machine's Projectash
config. Running it again is safe. If git refuses a clone another user owns, it shows git's own fix.
Don't run `init` on an existing brain: it can add starter files and commit them. The second prints the
project's rules, learnings, topic index and workflows with absolute paths to their source files. Use
`--explain` instead to see where each part came from. Without a workspace, `resume <project> --no-fetch`
and `recall "<words>"` work with the same `-i` and `-s`; `recall --path` and `note` do not.

Reading is enough for most workers. Give a worker the outcome, owned paths, actual checkout
revision and acceptance checks. Keep the job ID with the host. When coordination spans hosts,
record only the needed fields in the project's optional `## Assignment` section, e.g. Host, Job ID,
Last verified revision, Outcome and Checks. Recheck the live job and branch before taking over.

A lead with permission to contribute can search curated memory and pending observations separately.
Review evidence before filing. Choose any short non-secret contributor label, or omit `--by`.

```sh
projectash recall "query"
projectash recall --pending "query"
git -C "$BRAIN" status --short
git -C "$BRAIN" var GIT_AUTHOR_IDENT
git -C "$BRAIN" var GIT_COMMITTER_IDENT
projectash -s demo learn --to repo:editor --by lead-a "Finding, evidence and recheck condition"
```

Set `BRAIN` to the registered clone. If an identity is missing, use the approved name and email
in that clone with `git -C "$BRAIN" config --local user.name "<name>"` and the equivalent
`user.email`. Projectash never sets an identity. With autocommit enabled, `learn` and `note`
commit only the destination file. Review the whole brain diff and outgoing commits before any
authorized `projectash save`. It can commit all changes and publish them. Background sync can
also publish local commits. Without permission to contribute, return evidence to the lead.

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
projectash resume --no-fetch              # local state, notes and next step
projectash board --no-fetch               # before taking parallel work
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
`research-round`, `optimize`, `pr-factory`, `teach-workflow`. Availability depends on the installed brain version. A
workflow is `workflows/<name>/SKILL.md` in a layer; the most specific layer wins. If the host cannot
discover it, read `.claude/skills/<name>/SKILL.md` or the matching brain file directly. Existing brains
and customized starters are preserved by init: update their workflow files deliberately after comparing
them with the shipped versions; init does not overwrite customizations.

To teach an agent, say e.g. “Remember how we compare results in this repo. Reuse our existing
measurement workflow, report the before/after evidence and stop before publishing.” Open
`teach-workflow` for that request. Give the new workflow a short trigger in the user's language.
A later session can ask for the comparison alone or include it in a larger workflow by name.
Resolve references against the workspace list at use time. `projectash recall "<name or words>"`
also finds workflows outside this workspace, so check `projectash context --explain` before use.
Keep the procedure in the repo layer for other projects to share updates. Project workflows are
copied at fork time. Record one-off exceptions in notes and propose inferred changes at triage.

T3 Code can open the workspace as a project. Claude Code can use `CLAUDE.md` and `.claude/skills/`;
other hosts may support `AGENTS.md` or configured `[agents] skills_dirs`. Use the pasted bootstrap and
manual paths when they do not. `projectash guide <concepts|worktrees|memory|blueprints|agents|views>`
provides built-in guides. One worktree per agent: use `projectash fork` for sibling attempts, and never
have two agents edit the same checkout.
