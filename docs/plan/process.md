# How Projectash is built

Features flow as **issue → branch → PR → merge**. The plan lives in this folder ([queue.md](queue.md) is the source of
truth); GitHub mirrors it so the work in flight is visible: one issue per packet, labelled and grouped by milestone.

## Roles
- **Orchestrator.** Owns the run: starts agents within the machine limits, updates queue.md status, runs
  `scripts/queue_issues.py` after every queue change, and breaks ties.
- **Planner.** Writes the milestone briefs (`M*.md`) from SPEC §17 and the last milestone's reports.
- **Allocator.** Cuts briefs into packets (queue.md rows + `packets/<id>.md`), and refreshes dependent briefs when a PR
  reports "Drift".
- **Critic (GPT 6.2 Sol).** Reviews plans and briefs before they are allocated; the planner applies the review.
- **Implementers.** One per packet, model by tier: **S** = Opus, medium effort; **M** and **L** = Opus, high effort
  (L = one bigger end-to-end packet owning a whole risky area).
- **Merge captain** (every 6 min). Owns main: rebases open PRs, resolves mechanical conflicts, merges green PRs in
  dependency order, and fixes or reverts first if main goes red. Also runs `scripts/queue_issues.py`.
- **Dev-speed watchdog** (every 10 min). Checks machine load and stuck agents (no push, red CI left unfixed) and tells the
  orchestrator what to restart or hold.

## Packet lifecycle
1. **Issue.** `packet <id>: <title>`, labels `packet`, `tier:S|M|L`, `wave:N`, milestone `M0`–`M9`. The body links the
   brief and lists dependencies as issue refs. `blocked` = some dependency is not merged. Edit queue.md, never the issue.
2. **Branch** `p-<id>` from origin/main, in its own worktree (`git worktree add ../projectash-<id> -b p-<id> origin/main`).
   Push it early: a pushed `p-<id>` branch marks the issue `status:running`.
3. **PR**, ready for review, title from the brief, body per worker.md with `Closes #<issue>`. No AI attribution.
   Enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`.
4. **CI** (GitHub Actions, Linux, every PR): `lint` (fmt + clippy -D warnings), `test` (full nextest suite),
   `build-minimal` (`--no-default-features`). All three are required checks on main.
5. **Merge.** Squash, in dependency order (auto-merge or the merge captain). `Closes #n` closes the issue; the script
   also closes any issue whose row says merged or whose `p-<id>` PR merged.

## Machine limits (this Mac: 10 cores, 24 GB, shared)
- At most **5 implementers** at once (every `status:running` issue counts), each in its own worktree and branch.
- Each worktree builds in its own APFS clone of the warm target dir with `CARGO_BUILD_JOBS=3` (AGENTS.md "Local dev");
  delete the clone when the PR merges.
- Load average over 14, or free+inactive memory under 3 GB: no new builds start until it drops.

## Compute split
- **Local (cheap, incremental):** `cargo fmt`, `cargo check --all-targets`, incremental clippy right before each push,
  the tests for your area (under ~1 min).
- **CI (heavy):** the full suite, the minimal build, clippy again, anything long (release timing, stress tests go in a
  PR-triggered or `workflow_dispatch` job). Wait with `gh pr checks <n> --watch` and fix what fails.

## Conflict rules
- Edit only the files your packet owns. Always allowed in shared files: `mod x;` / `pub use x::…;` lines and one
  `mod x;` line in tests/cli.rs. Anything bigger goes back to the orchestrator as a note in the PR.
- Rebase on origin/main before pushing. Mechanical conflicts: Cargo.lock takes main's and re-runs `cargo check`;
  builtin.rs and dispatch lines keep both sides; `scripts/resolve_mod_conflicts.py` resolves hunks where both sides only
  add `mod`/`use`/`#[allow]` lines. Never force-push main.
- If a signature you consume or provide differs from the brief, say so under "Drift" in the PR.

## Picking up the next packet (human or agent)
1. `python3 scripts/queue_issues.py` (refreshes issues from queue.md and GitHub; `--dry-run` shows the changes).
2. Ready = open, not blocked, not running:
   `gh issue list -l packet -S 'sort:created-asc -label:blocked -label:status:running'`.
   Take the one whose row is highest in queue.md: table order is priority order (critical path first).
3. Check the running count is under 5, then push `p-<id>` right away to claim it, read AGENTS.md and the brief,
   and follow steps 2–5 above.
