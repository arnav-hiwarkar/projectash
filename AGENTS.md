# Projectash: rules for agents working on this repo

If Projectash is installed, run `projectash prompt` once in the checkout. If it prints a
space/project and you haven't loaded the workspace instructions, run `projectash context --print`
and follow the session steps. Respect this repo's own conventions.

Projectash is a Rust CLI (macOS + Linux): a shared markdown "brain" for coding agents plus disposable
multi-repo git-worktree workspaces. `docs/SPEC.md` is the source of truth for vocabulary, layout,
command behaviour and milestones (§17). Read the sections your task touches before changing code. If
the spec is wrong or missing something, fix it in the same change and say so. Record answered open
questions in SPEC §22. The current milestone plan lives in `docs/plan/`.

## Hard constraints
- Simplicity is the product. Before adding a command, flag, config key, dependency or file, check if an
  existing one does it. Vocabulary is fixed: instance, space, repo, project, layer, inbox, blueprint.
- Gather → model → render (SPEC §16.2). CLI views, `--json` and the TUI render the same `model.rs` structs.
- Never call an LLM. No daemon, async runtime, database or templating engine. std threads (max 8) for parallel git work.
- git/gh only via `git.rs`/`gh.rs` with argument arrays. Never `sh -c`, never user text in a shell string. No git2/gix.
- Mirrors are bare (`repos/<name>.git`) with fetch refspec `+refs/heads/*:refs/remotes/origin/*`. All worktrees come from them.
- Never write inside an existing repo's tracked files (except `repo create`'s initial commit). Never modify the
  user's existing files outside projectash's folders; print the exact line instead.
- Safety: done/drop/gc --apply refuse dirty/unmerged work with exit 3 unless forced. push/pr/repo
  create never run implicitly. Never push or reset a base/default branch. sync never changes project branches.
- Hooks run only when trusted (path + sha256 in user config).
- Every prompt has a flag. With `--yes` or non-TTY stdin, never prompt.
- Brain writes: `craft_atomic::atomic_write` under the brain lock (`std::fs::File::lock`).
- Config `$XDG_CONFIG_HOME/projectash` else `~/.config/projectash`; state `$XDG_STATE_HOME/projectash` else
  `~/.local/state/projectash`. `PROJECTASH_CONFIG` overrides the config file path.

## Rust conventions
- Edition 2024, MSRV 1.95, `#![forbid(unsafe_code)]`.
- No `unwrap`/`expect`/`panic!` outside tests. `anyhow::Context` says what failed and where; errors end with how to fix it.
- Renderers (context.rs, views.rs, memory rendering, blueprint substitution) are pure and snapshot-tested with insta.
- Dates via chrono. Expand `~` only in paths.rs.
- Allowed deps (SPEC §16.1): clap, clap_complete, serde, serde_json, toml, toml_edit, anyhow, chrono, sha2, craft-atomic,
  anstyle/anstream; feature `tui`: ratatui, crossterm; dev: tempfile, assert_cmd, predicates, insta. Nothing else.
- Output: short aligned columns, no box drawing outside the TUI, every view ends with a `→ next` line, a line before
  every network step, `--json` on every read command (schema in docs/json.md). Honour NO_COLOR, PROJECTASH_ASCII, non-TTY.

## Tests
Integration tests (tests/) run the real binary in temp dirs: HOME, XDG_*, PROJECTASH_CONFIG inside the tempdir,
remotes are local bare repos (file://), a stub `gh` first on PATH. Never touch the network or the real home.
Shared helpers live in `tests/common/mod.rs`; reuse them.

## Local dev on this machine (parallel, but within limits)
This Mac (10 cores, 24 GB, shared with other apps) runs several agents at once. Limits, enforced by the orchestrator
and the 10-minute watchdog:
- At most 5 implementer agents at once, each in its own git worktree and branch, owning the files its packet lists.
- Each worktree builds in its own APFS clone of the warm shared target dir, with 3 jobs:

      cp -cR /Users/ash/Projects/.projectash-target /Users/ash/Projects/.projectash-target-<packet>  # once, instant
      export CARGO_TARGET_DIR=/Users/ash/Projects/.projectash-target-<packet> CARGO_BUILD_JOBS=3

  Delete your clone when your PR merges. Agents working in the main checkout use the shared dir (set by an
  untracked .cargo/config.toml at the repo root).
- Load average over 14 or free+inactive memory under 3 GB: the orchestrator starts no new builds until it drops.
- Split compute by size. On this Mac, only cheap and incremental work: `cargo fmt`, `cargo check --all-targets`,
  `cargo clippy --all-targets --all-features -- -D warnings` right before each push (incremental, seconds; saves a CI round trip;
  `scripts/hooks/pre-push` enforces fmt + clippy once hooks are enabled for the clone with
  `git config core.hooksPath <absolute path to scripts/hooks>`; a relative path resolves against the main checkout),
  and the tests for the area you touched (`cargo test --test cli <filter>` / `cargo test --bin projectash <filter>`, under ~1 min).
- Everything heavier runs on GitHub Actions (PRs only, Linux): the full nextest suite, the
  `--no-default-features` build. Push early, open the PR, then wait for it with `gh pr checks <n> --watch` and fix
  what fails. Never run release builds or the full suite locally unless CI is down.
- A one-off heavy job (e.g. timing a release binary, a long stress test) goes in a PR-triggered or
  `workflow_dispatch` step, not on this machine.

## Parallel work
How the dev process runs (roles, packet issues → `p-<id>` → PR → merge, picking up work): docs/plan/process.md.
Work is cut into packets (docs/plan/queue.md): each names its owned files, the shared-file edits it may make,
what it depends on, and its done predicate. Rules that keep packets independent:
- Pure logic (renderers, parsers, graph ordering, substitution, guards) goes in its own module with unit tests and
  takes plain data in, so it can be built before the gathering/wiring code that feeds it exists.
- Edit only files your packet owns. A one-line `mod x;` or dispatch line in a shared file is fine; anything bigger
  in a shared file goes back to the orchestrator as a note in your PR.
- Rebase on origin/main before opening the PR; the orchestrator merges in dependency order once CI is green.

## Branches, PRs and merging
- Every change goes through a branch and a PR, docs included. Branch names: `<packet-or-milestone>-<slug>`
  (e.g. `m2a-workspaces`, `p-context-render`, `docs-plan-m3`). Never commit to main directly.
- Small PRs, one change each. Open them ready for review. Rebase on origin/main before pushing; never force-push main.
- No AI attribution anywhere: no `Co-Authored-By` trailers and no "Generated with" lines in commits, PR titles or bodies.
- After opening a PR, enable auto-merge: `gh pr merge <n> --auto --squash --delete-branch --body ''`. GitHub merges it
  once lint, test and build-minimal pass (required checks on main).
- The merge captain agent owns main: it rebases open PRs, resolves mechanical conflicts (Cargo.lock: take main's and
  re-run `cargo check`; builtin.rs/dispatch: keep both sides; `scripts/resolve_mod_conflicts.py` auto-resolves
  hunks where both sides only add `mod`/`use`/`#[allow]` lines), merges green PRs in dependency order (squash), and
  if main goes red it fixes or reverts first, before anything else merges.
