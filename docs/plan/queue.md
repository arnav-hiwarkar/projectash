# Packet queue

The milestone briefs (M*.md) say *what* to build; this file cuts them into packets that run at the same time. A packet is
one agent, one branch `p-<id>`, one PR. A milestone is done when all of its packets are merged. Briefs: `packets/<id>.md`.

## How to run
- **At most 5 implementers at once**, counting every `running` row below (AGENTS.md "Local dev"). Each works in
  `git worktree add ../projectash-<id> -b p-<id> origin/main` with its own target clone `.projectash-target-<id>`.
- **Lifecycle:** `queued → running → PR → merged`. The orchestrator updates the status column when it starts an agent, when
  the PR opens and when it merges (through a PR like every other change, AGENTS.md "Branches, PRs and merging").
- **Start rule:** a packet starts only when *every* packet in its "depends on" column is merged on main. Among ready packets,
  start them in table order: the table is sorted by priority, critical path first.
- **Kickoff** for an implementer: `Read /Users/ash/.claude/skills/poteto-mode/worker.md before anything else. Then read
  AGENTS.md and docs/plan/packets/<id>.md and do that packet.` The tier picks the model and effort.
- **Tiers.** S = Opus, medium effort: mechanical or fully specified work (fixed-format renderers, parsers, TOML plumbing,
  docs). M = Opus, high effort: normal features with some judgment (most wiring). L = Opus, high effort, as one bigger
  end-to-end packet with more time and a stricter test list. The split is deliberate: three L packets each own one whole risky
  area (worktree lifecycle + locks; state + merged/safe-to-remove + done; update + leases + push), so risky code has no seams
  between agents. Everything else is many small S packets that start early and run in parallel.
- **Pure first.** Pure packets take plain data (architecture.md types, landed by the `types` packet), live in their own
  submodule file `src/<parent>/<x>.rs`, and are unit- or insta-tested. They start right after M0 or `types`, long before the
  wiring that feeds them. Wiring packets gather from git/gh/fs and call them.
- **Shared files.** Edit only what the brief lists. Always allowed: `mod x;` / `pub use x::…;` lines in the parent module,
  and one `mod x;` line in tests/cli.rs for a new test module. Two packets adding such lines at the same spot conflict
  trivially: keep both. Anything bigger in a shared file goes back to the orchestrator as a note in the PR.
- **Done (every packet):** locally (AGENTS.md "Local dev": cheap work only) `cargo fmt --check`, `cargo check --all-targets`
  and the tests for your area (`cargo test --bin projectash <filter>` / `cargo test --test cli <filter>`) pass; the brief's named tests
  exist; the branch is rebased on origin/main; the PR is open, ready for review (title from the brief, body per worker.md, no AI
  attribution); and CI on the PR (clippy -D warnings, the full suite, `--no-default-features`) is green
  (`gh pr checks <n> --watch`, fix what fails). If a signature you consume or provide differs from the brief, say so under
  "Drift" in the PR; the allocator updates the dependent briefs.

## Packets
Est. = minutes of agent time. Every packet has a brief; the allocator refreshes a brief when an upstream signature drifts.

| id | title | tier | depends on | owns | may edit (shared) | est. | status |
|---|---|---|---|---|---|---|---|
| m0 | M0 skeleton ([M0.md](M0.md)) | — | — | — | — | — | merged (#1) |
| p-content | starter markdown: blueprints, workflows, guides, docs/guide, examples/artcraft | — | — | src/builtin/{blueprints,workflows,guides}/**, docs/guide/**, examples/** | — | — | merged (#3) |
| p-ship | README, licenses, install.sh, release workflow | — | — | README.md, LICENSE-*, install.sh, .github/workflows/release.yml | — | — | merged (#2) |
| m1 | M1 spaces & mirrors as one milestone ([M1.md](M1.md)), branch `m1-spaces` | — | m0 | space.rs, sync.rs, git.rs mirror fns, brain.rs `save`, blueprint.rs core, tests/cli/space.rs | tests/common/mod.rs, builtin.rs M1 | — | merged (#8) |
| p-m0fix | critic fixes to M0: brain validation, init recovery, config lock path, locks at `<state>/locks/<space>/<project>.lock`, context selection, git env scrub, paths | — | m0 | M0 files it fixes | — | — | merged (#13) |
| **Wave 1: needs only m0** | | | | | | | |
| [types](packets/types.md) | shared plain-data types: model, layers, Project, hooks seam, age | S | m0 | model.rs, brain/layer.rs, views/fmt.rs, hooks.rs | workspace.rs (`Project`), mod lines | 15 | merged (#12) |
| [md](packets/md.md) | markdown section helpers | S | m0 | md.rs | main.rs mod line | 20 | merged (#10) |
| [topo](packets/topo.md) | dependency order, transitive deps, cycle check | S | m0 | multi/topo.rs | mod line | 15 | merged (#11) |
| [cmdline](packets/cmdline.md) | opener command splitter + `{path}` | S | m0 | workspace/cmdline.rs | mod line | 10 | merged (#9) |
| [bp-project](packets/bp-project.md) | project blueprint accessors + built-in project blueprints | S | m1 | blueprint.rs accessor block | builtin.rs M2 | 10 | merged (#16) |
| [inbox](packets/inbox.md) | inbox parse/format, `inbox()`, `over_budget()` | S | m0 | brain/inbox.rs | mod line | 20 | merged (#18) |
| [memtext](packets/memtext.md) | learn checks: secret guard, normalize, dedupe | S | m0 | memory/text.rs | mod line | 15 | merged (#17) |
| [recall-match](packets/recall-match.md) | recall matcher and ranking | M | m0 | memory/recall.rs | mod line | 20 | merged (#19) |
| [shell-init-text](packets/shell-init-text.md) | `pa` function text for zsh/bash/fish | S | m0 | shell/init.rs | mod line | 15 | merged (#76) |
| [pr-block](packets/pr-block.md) | managed PR block, title, body | S | m0 | multi/prblock.rs | mod line | 15 | merged (#15) |
| [log-parse](packets/log-parse.md) | brain log subject parsing, filters, rows | S | m0 | memory/log.rs | mod line | 15 | merged (#74) |
| [run-fmt](packets/run-fmt.md) | run summary table, fork/review names | S | m0 | multi/fmt.rs | mod line | 10 | merged (#82) |
| [bp-merge](packets/bp-merge.md) | TOML merge, blueprint listing + shadowing | S | m0 | blueprint/merge.rs | mod line | 20 | merged (#20) |
| [doctor-checks](packets/doctor-checks.md) | doctor Check rows, renderer, git version parse | S | m0 | doctor/checks.rs | mod line | 20 | merged (#84) |
| [gc-report](packets/gc-report.md) | gc report model, sizes, renderer | S | m0 | gc/report.rs | mod line | 15 | merged (#88) |
| [setup-plan](packets/setup-plan.md) | setup decisions: openers, skills dirs, rc line, import file filter | S | m0 | setup/plan.rs | mod line | 15 | merged (#77) |
| [guide](packets/guide.md) | `guide [TOPIC]` over the embedded guides | S | m0 | shell/guide.rs; tests/cli/guide.rs | shell.rs stub line, builtin.rs M6 guides | 15 | merged (#83) |
| **Wave 2: needs types / md / shell-init-text** | | | | | | | |
| [context-render](packets/context-render.md) | pure AGENTS.md renderer + `repo_slug` | M | types, md | context.rs | main.rs mod line | 25 | merged (#78) |
| [layers](packets/layers.md) | gather memory layers from the brain | S | types, md | brain/layers.rs | mod line | 15 | merged (#71) |
| [views-render](packets/views-render.md) | status/ls renderers, `next_for` | S | types | views/render.rs | mod line | 25 | merged (#73) |
| [gh-parse](packets/gh-parse.md) | gh JSON → `Pr`, checks rollup, PR cache, URL helpers | S | types | gh.rs (pure part) | main.rs mod line | 15 | merged (#68) |
| [context](packets/context.md) | `refresh`, `context` (+print/explain), `path`; tests hand-write the space, so no m1 needed | M | types, layers, context-render | workspace/refresh.rs; tests/cli/context.rs | workspace.rs stub bodies, tests/cli.rs line | 25 | merged (#90) |
| [shell](packets/shell.md) | `shell-init`, `completions` commands | S | shell-init-text | shell.rs handlers; tests/cli/shell.rs | Cargo.toml (+clap_complete) | 15 | merged (#85) |
| [resume-render](packets/resume-render.md) | resume renderer and warnings | S | types | memory/resume.rs | mod line | 20 | merged (#75) |
| [board-render](packets/board-render.md) | board renderer, `next_for_board` | S | types | views/board.rs | mod line | 20 | merged (#81) |
| [trust](packets/trust.md) | hook trust decision, env, preview | S | types | hooks/trust.rs | mod line | 15 | merged (#80) |
| **Wave 3: after m1; worktree and state run side by side** | | | | | | | |
| [worktree](packets/worktree.md) | `new`, `open`, `add`: spawn, create, locks | L | m1, context, topo, bp-project, cmdline, types | workspace.rs new/open/add, `Start`, `NewSpec`, `spawn`, `create`; tests/cli/workspace.rs | cli.rs `AddArgs` | 45 | merged (#101) |
| [state](packets/state.md) | gather, merged + safe-to-remove, gh wiring, `status`; tests build workspaces by hand | L | m1, types, gh-parse, views-render, inbox | model.rs gather; gh.rs wiring; views.rs `status`; tests/common/ws.rs; tests/cli/views.rs | tests/common/mod.rs line | 40 | merged (#93) |
| [import](packets/import.md) | `repo import` | M | m1, setup-plan, inbox | setup.rs import; tests/cli/import.rs | tests/cli.rs line | 20 | merged (#87) |
| **Wave 4: after worktree + state** | | | | | | | |
| [update](packets/update.md) | `update` state machine + leases + `push` | L | state, worktree, topo | sync/update_state.rs, multi/lease.rs, sync.rs `update`, multi.rs `push`; tests/cli/update.rs | — | 50 | merged (#115) |
| [done](packets/done.md) | `done`: safe finish and archive | L | state, worktree | workspace.rs `done`; tests/cli/done.rs | tests/cli.rs line | 25 | merged (#110) |
| [main](packets/main.md) | `main` overview, `open main`, sync refresh | M | state, context, worktree | workspace.rs `overview` + open-main branch; sync.rs `// M2:`; tests/cli/main.rs | tests/cli.rs line | 25 | merged (#114) |
| [ls](packets/ls.md) | `ls` | S | state, worktree | views.rs `ls`; tests/cli/ls.rs | tests/cli.rs line | 15 | merged (#93, with state) |
| [learn-note](packets/learn-note.md) | `learn`, `note` | M | memtext, md, inbox | memory.rs learn/note; tests/cli/memory.rs | — | 20 | merged (#98) |
| [run](packets/run.md) | `run` | M | m1, topo, run-fmt | multi.rs run; tests/cli/multi.rs | — | 20 | merged (#97) |
| [hooks](packets/hooks.md) | hooks + trust | M | worktree, trust | hooks.rs; tests/cli/maint.rs | Cargo.toml (+sha2) | 20 | merged (#108) |
| [bp-lookup](packets/bp-lookup.md) | lookup order, space blueprints, `blueprint ls/save`, `basic` | M | bp-merge, bp-project | blueprint.rs; tests/cli/blueprint.rs | space.rs `space::create`, builtin.rs M4 | 30 | merged (#100) |
| [recall](packets/recall.md) | `recall` | S | recall-match | memory.rs recall; tests/cli/recall.rs | tests/cli.rs line | 15 | merged (#95) |
| [resume](packets/resume.md) | `resume` | S | state, worktree, resume-render, md, inbox | memory.rs resume; tests/cli/resume.rs | tests/cli.rs line | 15 | merged (#107) |
| [triage-log](packets/triage-log.md) | `triage`, `log` | S | log-parse, inbox | memory.rs triage/log, src/builtin/memory/triage.md; tests/cli/triage.rs | cli.rs `TriageArgs`/`LogArgs`, builtin.rs M3 | 20 | merged (#94) |
| [starter](packets/starter.md) | starter workflows in every brain; `init` adds missing files | S | p-m0fix | brain.rs `init`, src/builtin/brain/AGENTS.md; tests/cli/starter.rs | builtin.rs M3 | 15 | merged (#96) |
| [drop](packets/drop.md) | `drop` + remove `rename` | M | state, worktree | workspace.rs drop; tests/cli/drop.rs | cli.rs, main.rs (rename removal) | 20 | merged (#127) |
| [board](packets/board.md) | board gather + handler, no-arg summary | M | state, worktree, board-render, inbox | model.rs M6 section, views.rs board/summary; tests/cli/board.rs | tests/cli.rs line | 25 | merged (#111) |
| [json-m2](packets/json-m2.md) | docs/json.md conventions + M0–M2 | S | ls | docs/json.md | — | 10 | merged (#112) |
| **Wave 5: after wave-4 packets** | | | | | | | |
| [pr](packets/pr.md) | `pr` | M | update, pr-block, gh-parse | multi.rs pr; gh.rs create/edit helpers; tests/cli/pr.rs | tests/cli.rs line | 25 | merged (#120) |
| [fork-review](packets/fork-review.md) | `fork`, `review` | M | worktree, state, done, run-fmt | multi.rs fork/review; tests/cli/fork.rs | tests/cli.rs line | 25 | merged (#128) |
| [gc](packets/gc.md) | `gc [--apply]` | M | state, done, gc-report | gc.rs; tests/cli/gc.rs | tests/cli.rs line | 20 | merged (#129) |
| [doctor](packets/doctor.md) | `doctor [--fix]` + remove `schedule` | M | hooks, doctor-checks, context, inbox, m1 | doctor.rs; tests/cli/doctor.rs | cli.rs, main.rs, schedule.rs (removal) | 25 | merged (#116) |
| [repo-create](packets/repo-create.md) | `repo create` | M | bp-lookup, state, gh-parse | setup.rs create; tests/cli/create.rs | tests/cli.rs line | 20 | merged (#113) |
| [setup](packets/setup.md) | `setup` | M | import, bp-lookup, setup-plan, main, doctor-checks | setup.rs setup; tests/cli/setup.rs | cli.rs `SetupArgs` | 30 | merged (#119) |
| [json-m6](packets/json-m6.md) | docs/json.md board + `--json` audit | S | board, json-m2 | docs/json.md | — | 10 | merged (#117) |
| [tui](packets/tui.md) | M8 dashboard | L | board, layers, inbox | src/ui/** | Cargo.toml (+ratatui, crossterm) | 60 | merged (#122) |
| [cleanup](packets/cleanup.md) | remove `allow(dead_code)`, last | S | every other packet | any (deletions only) | — | 20 | merged (#131) |
| **Wave 6 — M10 shared memory** | | | | | | | |
| [brief](packets/brief.md) | M10 Current state and fork handoff | L | — | memory resume, multi/fork, SPEC §8.5 and §10.6 | CLI, JSON docs and focused tests as needed | 45 | merged (#153, #157) |
| [topics](packets/topics.md) | M10 Discover subsystem knowledge | L | — | brain/layers, context, recall, SPEC §10.2 and §10.5 | CLI, JSON docs and focused tests as needed | 45 | merged (#154) |
| [sharing](packets/sharing.md) | M10 Converge shared brain clones | L | — | brain.rs save, sync.rs, SPEC §10.8 | CLI, JSON docs and focused tests as needed | 45 | merged (#156) |
| [assignments](packets/assignments.md) | M10 Coordinate parallel work | L | — | board gather/model/views, SPEC §11 board | CLI, JSON docs and focused tests as needed | 45 | merged (#155) |
| [restore](packets/restore.md) | M10 Isolate second-machine setup | M | — | setup/run.rs and tests | sync_space visibility, SPEC §9.1 | 15 | merged (#147) |
| [reuse](packets/reuse.md) | M10 Carry curated knowledge in blueprints | M | — | blueprint.rs and SPEC §9.3 | focused tests and related guides | 25 | merged (#152) |
| [compact](packets/compact.md) | M10 Bound inline learning history | M | topics | context.rs and SPEC §10.2 | focused tests and related guides | 25 | merged (#159) |
| [health](packets/health.md) | M10 Find stale guidance | M | topics | doctor and SPEC §15.1 | focused tests and related guides | 25 | merged (#158) |
| [playbooks](packets/playbooks.md) | M10 Portable factory and learning workflows | L | brief, topics, sharing, assignments | builtin workflows, guides, blueprints, SPEC §19 | CLI, JSON docs and focused tests as needed | 45 | merged (#160, #161, #162) |
| [acceptance](packets/acceptance.md) | M10 Verify cold starts and upgrades | L | playbooks, compact, reuse, health, restore | CLI acceptance tests, README, SPEC §18 | CLI, JSON docs and focused tests as needed | 45 | merged (#163) |

## State
All [M10 packets](M10.md) have merged. Every v1 packet is merged, and v1 is feature-complete on main. Fixes and polish outside the packet table, also
merged: content and git safety (#104, #105), the end-to-end playbooks (#106), flaky-lock fix (#109), worktree guards (#121),
#102 consistency batches (#123, #130), safe-remove and update hardening (#124, #125), docs accuracy (#126).
