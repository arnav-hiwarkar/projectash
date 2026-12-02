# Projectash: rules for agents working on this repo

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
- Safety: done/drop/gc --apply/rename --remote refuse dirty/unmerged work with exit 3 unless forced. push/pr/repo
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

## Local dev on this machine (keep it light)
Several agents share one laptop. Always build with the shared target dir and a job cap:

    export CARGO_TARGET_DIR=/Users/ash/Projects/.projectash-target CARGO_BUILD_JOBS=4

- Iterate with `cargo check` and targeted tests (`cargo test --test <file>` or a name filter).
- Before handing back, run once: `cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --all-features`.
- `cargo build --no-default-features` and the macOS+Linux matrix run on GitHub Actions; don't run release builds locally.
