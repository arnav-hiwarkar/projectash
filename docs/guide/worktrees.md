# Worktrees and syncing

Every repo has one bare mirror at `<root>/repos/<name>.git`. Every workspace is a plain folder of git
worktrees made from those mirrors, so a new workspace costs only its checked-out files, and a branch made
in one workspace is visible in all the others.

## A project's life
```sh
projectash new fix-x app              # branch fix-x in app, from origin/<default>
projectash new big app --deps         # also add app's deps (libs first)
projectash add libs                   # grow the current project; same branch name
projectash open fix-x                 # rebuild missing worktrees, refresh AGENTS.md, launch
projectash run -- cargo test          # run in every repo, dependency order (no shell)
projectash update                     # rebase every repo onto its base, libs first
projectash push && projectash pr      # push branches, open linked PRs in merge order
projectash done fix-x                 # remove worktrees and archive notes, once safe
```
If `origin/<branch>` already exists, `new`/`open` track it, so pushed work comes back on another machine.

## Other shapes
```sh
projectash review app 412 --open      # project review-app-412 with the PR checked out
projectash fork                       # sibling project branched from this one's heads
projectash drop libs                  # remove one repo (refuses unmerged work)
projectash rename new-name [--remote] # rename folders and branches
projectash main                       # work/main: every repo detached at origin/<default>
```
Two agents must never edit the same worktree. Give the second one a `fork`; bring the winner back with
plain git: `cd app && git merge fix-x-2`.

## Keeping current
- `projectash sync` fetches every mirror, refreshes `work/main` and every workspace's AGENTS.md. It never
  changes a project branch. `--all` covers every space.
- `projectash update` pauses with exit 4 on a conflict or when git stops. Fix it, then
  `projectash update --continue` (or `--skip` this repo, or `--abort`). Leave the paused repo on its
  project branch: update refuses to continue or abort a rebase/merge it didn't start.
- A rebased branch that was already pushed shows `⇅`; the next `push` uses `--force-with-lease`.

## Safety
- `done`, `drop`, `rename --remote` and `gc --apply` refuse dirty or unmerged work with exit 3.
  `--force` overrides after listing what would be lost.
- A branch counts as merged when its PR merged, it is an ancestor of `origin/<base>`, or
  `git cherry` shows nothing left.
- Base and default branches are never pushed to or reset. Mirrors keep a reflog.
- Workspace folder deleted by hand? `projectash open <p>` rebuilds it. Root moved? `projectash doctor --fix`.
