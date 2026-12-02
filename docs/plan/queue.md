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
- **Done (every packet):** `cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test
  --all-features` passes in the worktree, the brief's named tests exist and pass, the branch is rebased on origin/main, and
  the PR is open, ready for review (title from the brief, body per worker.md, no AI attribution). If a signature you consume
  or provide differs from the brief, say so under "Drift" in the PR; the allocator updates the dependent briefs.

## Packets
Est. = minutes of agent time. Rows marked *stub* get a full brief when their dependencies are close to landing.

| id | title | tier | depends on | owns | may edit (shared) | est. | status |
|---|---|---|---|---|---|---|---|
| m0 | M0 skeleton ([M0.md](M0.md)) | — | — | — | — | — | merged (#1) |
| p-content | starter markdown: blueprints, workflows, guides, docs/guide, examples/artcraft | — | — | src/builtin/{blueprints,workflows,guides}/**, docs/guide/**, examples/** | — | — | merged (#3) |
| p-ship | README, licenses, install.sh, release workflow | — | — | README.md, LICENSE-*, install.sh, .github/workflows/release.yml | — | — | merged (#2) |
| m1 | M1 spaces & mirrors as one milestone ([M1.md](M1.md)), branch `m1-spaces` | — | m0 | space.rs, sync.rs, git.rs mirror fns, brain.rs `save`, blueprint.rs core, tests/cli/space.rs | tests/common/mod.rs, builtin.rs M1 | — | running |
| **Wave 1: ready now (needs only m0)** | | | | | | | |
| [types](packets/types.md) | shared plain-data types: model, layers, Project, hooks seam, age | S | m0 | model.rs, brain/layer.rs, views/fmt.rs, hooks.rs | workspace.rs (`Project`), mod lines | 15 | queued |
| [md](packets/md.md) | markdown section helpers | S | m0 | md.rs | main.rs mod line | 20 | queued |
| [topo](packets/topo.md) | dependency order, transitive deps, cycle check | S | m0 | multi/topo.rs | mod line | 15 | queued |
| [cmdline](packets/cmdline.md) | opener command splitter + `{path}` | S | m0 | workspace/cmdline.rs | mod line | 10 | queued |
| [inbox](packets/inbox.md) | inbox parse/format, `inbox()`, `over_budget()` | S | m0 | brain/inbox.rs | mod line | 20 | queued |
| [memtext](packets/memtext.md) | learn checks: secret guard, normalize, dedupe | S | m0 | memory/text.rs | mod line | 15 | queued |
| [recall-match](packets/recall-match.md) | recall matcher and ranking | M | m0 | memory/recall.rs | mod line | 20 | queued |
| [shell-init-text](packets/shell-init-text.md) | `pa` function text for zsh/bash/fish | S | m0 | shell/init.rs | mod line | 15 | queued |
| [pr-block](packets/pr-block.md) | managed PR block, title, body | S | m0 | multi/prblock.rs | mod line | 15 | queued |
| [log-parse](packets/log-parse.md) | brain log subject parsing, filters, rows | S | m0 | memory/log.rs | mod line | 15 | queued |
| [run-fmt](packets/run-fmt.md) | run summary table, fork/review names | S | m0 | multi/fmt.rs | mod line | 10 | queued |
| [doctor-checks](packets/doctor-checks.md) | doctor Check rows, renderer, git version parse | S | m0 | doctor/checks.rs | mod line | 20 | queued |
| [gc-report](packets/gc-report.md) | gc report model, sizes, renderer | S | m0 | gc/report.rs | mod line | 15 | queued |
| [setup-plan](packets/setup-plan.md) | setup decisions: openers, skills dirs, rc line, import file filter | S | m0 | setup/plan.rs | mod line | 15 | queued |
| **Wave 2: needs types / md / m1** | | | | | | | |
| [context-render](packets/context-render.md) | pure AGENTS.md renderer + `repo_slug` | M | types, md | context.rs | main.rs mod line | 25 | queued |
| [layers](packets/layers.md) | gather memory layers from the brain | S | types, md | brain/layers.rs | mod line | 15 | queued |
| [bp-project](packets/bp-project.md) | project blueprint accessors + built-ins | S | m1 | blueprint.rs accessor block | builtin.rs M2 | 10 | queued |
| [views-render](packets/views-render.md) | status/ls renderers, `next_for` | S | types | views/render.rs | mod line | 25 | queued |
| [gh-parse](packets/gh-parse.md) | gh JSON → `Pr`, checks rollup, PR cache, URL helpers | S | types | gh.rs (pure part) | main.rs mod line | 15 | queued |
| [shell](packets/shell.md) | `shell-init`, `completions` commands | S | m0, shell-init-text | shell.rs handlers; tests/cli/shell.rs | Cargo.toml (+clap_complete) | 15 | queued |
| [resume-render](packets/resume-render.md) | resume renderer and warnings | S | types | memory/resume.rs | mod line | 20 | queued |
| [board-render](packets/board-render.md) | board renderer, `next_for_board` | S | types | views/board.rs | mod line | 20 | queued |
| [trust](packets/trust.md) | hook trust decision, env, preview | S | types | hooks/trust.rs | mod line | 15 | queued |
| [bp-merge](packets/bp-merge.md) | TOML merge, blueprint listing + shadowing | S | m1 | blueprint/merge.rs | mod line | 20 | queued |
| **Wave 3: M2a/M2b wiring** | | | | | | | |
| [context](packets/context.md) | `refresh`, `context` (+print/explain), `path` | M | m1, types, layers, context-render | workspace/refresh.rs; tests/cli/context.rs | workspace.rs stub bodies, tests/cli.rs line | 25 | queued |
| [worktree](packets/worktree.md) | `new`, `open`, `add`: spawn, create, locks | L | m1, context, topo, bp-project, cmdline, types | workspace.rs new/open/add, `Start`, `NewSpec`, `spawn`, `create`; tests/cli/workspace.rs | cli.rs `AddArgs` | 45 | queued |
| [state](packets/state.md) | gather, merged + safe-to-remove, gh wiring, `status`, `done` | L | worktree, gh-parse, views-render, inbox | model.rs gather; gh.rs wiring; views.rs `status`; workspace.rs `done`; tests/cli/{views,done}.rs | tests/cli.rs line | 50 | queued |
| [ls](packets/ls.md) | `ls` | S | state | views.rs `ls`; tests/cli/ls.rs | tests/cli.rs line | 15 | queued |
| [main](packets/main.md) | `main` overview, `open main`, sync refresh | M | state, context | workspace.rs `overview` + open-main branch; sync.rs `// M2:`; tests/cli/main.rs | tests/cli.rs line | 25 | queued |
| [json-m2](packets/json-m2.md) | docs/json.md conventions + M0–M2 | S | ls | docs/json.md | — | 10 | queued |
| **Wave 4: wave D wiring** | | | | | | | |
| [update](packets/update.md) | `update` state machine + leases + `push` | L | state, topo | sync/update_state.rs, multi/lease.rs, sync.rs `update`, multi.rs `push`; tests/cli/update.rs | — | 50 | queued |
| learn-note | *stub* M3 §1–2: learn, note | M | state, memtext, md | memory.rs learn/note; tests/cli/memory.rs | — | 20 | queued |
| recall | *stub* M3 §3: recall gather + handler | S | state, recall-match | memory.rs recall; tests/cli/recall.rs | — | 15 | queued |
| resume | *stub* M3 §4: resume wiring | S | state, resume-render, md | memory.rs resume; tests/cli/resume.rs | — | 15 | queued |
| triage-log | *stub* M3 §5: triage, log | S | state, log-parse, inbox | memory.rs triage/log, src/builtin/memory/triage.md; tests/cli/triage.rs | cli.rs `TriageArgs`, builtin.rs M3 | 20 | queued |
| starter | *stub* M3 §6: register workflows, `init` adds missing starter files | S | m1 | brain.rs `init`; tests/cli/starter.rs | builtin.rs M3 | 15 | queued |
| bp-lookup | *stub* M4 §1: lookup order, space blueprints in `space new`, `blueprint ls/save`, `basic` | M | state, bp-merge | blueprint.rs; tests/cli/blueprint.rs | space.rs `space_new`, builtin.rs M4 | 30 | queued |
| import | *stub* M4 §2: `repo import` | M | state, setup-plan | setup.rs import; tests/cli/import.rs | — | 20 | queued |
| repo-create | *stub* M4 §3: `repo create` | M | bp-lookup, gh-parse | setup.rs create; tests/cli/create.rs | — | 20 | queued |
| setup | *stub* M4 §4: `setup` | M | import, bp-lookup, setup-plan | setup.rs setup; tests/cli/setup.rs | cli.rs `SetupArgs` | 30 | queued |
| pr | *stub* M5 §4: `pr` | M | update, pr-block | multi.rs pr; gh.rs create/edit; tests/cli/pr.rs | — | 25 | queued |
| run | *stub* M5 §5: `run` | M | state, run-fmt | multi.rs run; tests/cli/multi.rs | — | 20 | queued |
| drop | *stub* M5 §6: `drop` + remove `rename` | M | state | workspace.rs drop; tests/cli/drop.rs | cli.rs, main.rs (rename removal) | 20 | queued |
| fork-review | *stub* M5 §7: `fork`, `review` | M | state, run-fmt | multi.rs fork/review; tests/cli/fork.rs | — | 25 | queued |
| board | *stub* M6 §1–3: board gather + handler, no-arg summary | M | state, board-render | model.rs M6 section, views.rs board/summary; tests/cli/board.rs | — | 25 | queued |
| json-m6 | *stub* M6 §5: docs/json.md conventions + `--json` audit | S | board, json-m2 | docs/json.md | — | 10 | queued |
| hooks | *stub* M7 §1: hooks + trust | M | state, trust | hooks.rs; tests/cli/maint.rs | Cargo.toml (+sha2) | 20 | queued |
| doctor | *stub* M7 §2: `doctor [--fix]` + remove `schedule` | M | hooks, doctor-checks | doctor.rs; tests/cli/doctor.rs | cli.rs, main.rs, schedule.rs (removal) | 25 | queued |
| gc | *stub* M7 §3: `gc [--apply]` | M | state, gc-report | gc.rs; tests/cli/gc.rs | — | 20 | queued |
| tui | *stub* M8: dashboard app loop | L | board and the M3–M7 wiring | ui/** | Cargo.toml (+ratatui, crossterm) | 60 | queued |
| guide | *stub* M9: `guide` command over the embedded guides | S | shell | shell.rs guide | builtin.rs M6 guides | 15 | queued |
| cleanup | *stub* M9: remove `allow(dead_code)` and leftovers | S | everything | any | — | 20 | queued |

## Waves and critical path
- **First wave (now; m1 holds one slot, so 4 free):** types, md, topo, cmdline; then inbox, memtext, recall-match,
  shell-init-text and the other wave-1 pure packets as slots free.
- **Second wave:** context-render and layers (after types + md), views-render, gh-parse, bp-project and bp-merge (after m1),
  shell; then resume-render, board-render, trust.
- **Critical path** (≈ 3.5 h of agent time after m1): m1 → context → worktree (L) → state (L) → update (L) → pr.
  types and md, then context-render and layers, must land while m1 runs so context can start the moment m1 merges.
