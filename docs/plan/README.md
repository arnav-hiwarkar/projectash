# Projectash milestone plan

[architecture.md](architecture.md) holds the shared types, module ownership, test harness and concurrency rules.
Each milestone is one brief, one branch `mN-<slug>`, and one PR, and it merges green to main (SPEC §17). After each merge
the planner updates this table and writes the next briefs from the implementer's report and the review.

| M | Contents (SPEC §17) | Wave | Status | Plan | PR |
|---|---|---|---|---|---|
| M0 | Skeleton: clap tree, config, init, instance, context, ask, lock, output, prompt | A | in review | [M0.md](M0.md) | [#1](https://github.com/arnav-hiwarkar/projectash/pull/1) |
| M1 | Spaces & mirrors: space, repo add/ls/rm, sync, save | B | planned | [M1.md](M1.md) | — |
| M2a | Workspaces & agent context: new, open, add, path, context (+explain), built-in project blueprints | C | planned | [M2a.md](M2a.md) | — |
| M2b | State & lifecycle: model gather, merged detection, status, ls, done, main, sync refresh | C | planned | [M2b.md](M2b.md) | — |
| M3 | Memory: learn, note, recall, resume, triage, log | D | not planned | — | — |
| M4 | Setup & spawning: setup, import, repo create, blueprints | D | not planned | — | — |
| M5 | Across repos: update, push, pr, run, fork, review, drop, rename (from M2) | D | not planned | — | — |
| M6 | Views & shell: summary, board, --json docs, shell-init, completions, guide | D | not planned | — | — |
| M7 | Maintenance: hooks + trust (from M2), doctor, gc, schedule | D | not planned | — | — |
| M8 | Dashboard (ui) | E | not planned | — | — |
| M9 | Ship: README, guides, install, release, examples; then remove `allow(dead_code)` | E | not planned | — | — |

Waves run in order (A→E). Milestones inside one wave run in parallel git worktrees (architecture.md, Concurrency plan).
Statuses: not planned → planned → in progress → in review → merged.
