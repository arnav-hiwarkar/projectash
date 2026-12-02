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
projectash push && projectash pr      # push branches, open linked PRs in merge order (pr needs gh)
projectash done fix-x                 # remove worktrees and archive notes, once safe (not yet implemented)
```
`new` also takes `--branch BR`, `--base REF`, `--blueprint B`, `--open` and `--reuse-branch`. If
`origin/<branch>` already exists, `new`/`open` track it, so pushed work comes back on another machine.
`run` takes `--repos a,b`, `--parallel` and `--keep-going`; `push` and `pr` take `--repos`; `pr --ready`
marks the PRs ready for review.

## Other shapes
```sh
projectash main                       # work/main: every repo detached at origin/<default>
projectash review app 412 --open      # project review-app-412 with the PR checked out (not yet implemented)
projectash fork                       # sibling project from this one's heads (not yet implemented)
projectash drop libs                  # remove one repo, refusing unmerged work
```
Two agents must never edit the same worktree. Give the second one its own project; bring a winning
branch back with plain git: `cd app && git merge fix-x-2`.

## Keeping current
- `projectash sync` fetches every mirror (cloning missing ones), refreshes `work/main` and every
  workspace's AGENTS.md. It never changes a project branch. `--all` covers every space; for background
  sync, add `projectash sync --all --quiet` to crontab (`setup` and `doctor` print the line).
- `projectash update` refuses (exit 3) when a repo's worktree is missing, detached, on another branch or
  mid rebase/merge. It pauses with exit 4 on a conflict or when git stops. Fix it, then
  `projectash update --continue` (or `--skip` this repo, or `--abort`). Leave the paused repo on its
  project branch: update refuses to continue or abort a rebase/merge it didn't start. `--merge` merges
  instead of rebasing; `--autostash` stashes dirty changes around it.
- A branch that `update` rebased after it was pushed shows `⇅`; the next `push` uses `--force-with-lease`
  with the lease `update` recorded, and `status`/`resume` say "rewritten by update → projectash push".
  Any other divergence from `origin/<branch>`: `push` refuses it; reconcile by hand.

## Safety
- `done` and `drop` refuse with exit 3 unless the worktree is clean and every
  commit is on origin (or merged); `--force` overrides, and commits only a removed worktree had are kept
  under `refs/projectash/archive/`. `done` and `gc --apply` delete a local branch only when its tip is an
  ancestor of `origin/<base>`.
- `merged` in status, ls and board means the branch reached `origin/<base>` through a merge commit, or
  `gh` reports its PR merged at the current tip. It is a display hint, never a reason to delete.
- Base and default branches are never pushed to or reset. Mirrors keep a reflog.
- Workspace folder deleted by hand? `projectash open <p>` rebuilds it. Stale worktrees, broken links or
  mirror config? `projectash doctor --fix`.
