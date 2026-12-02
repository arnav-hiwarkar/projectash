# import: repo import
Tier: M (Opus, high) · Depends on: m1, setup-plan, inbox · Est: 20 min · PR: `feat(setup): repo import`

## Goal
`projectash repo import DIR [--no-memory]` registers every git repo under an existing folder (cloning mirrors with the local
repo as a reference) and copies its loose memory files into the brain for triage, without ever writing to DIR.

## Read
SPEC §9.2, §7.1; M4.md §2; M1.md §3 (`ensure_mirrors`, `MirrorReq.reference`, `register_repo`); docs/plan/packets/setup-plan.md
(`memory_files`), inbox.md.

## Owns
setup.rs: the `repo_import` handler (body may go in src/setup/import.rs). tests/cli/import.rs (new) + its line in tests/cli.rs.

## Behaviour
M4.md §2 exactly: each direct subdir where `git -C sub rev-parse --git-dir` succeeds and `remote.origin.url` is set; name =
`Name::slug(folder)`; skip registered names (`already registered`) and subdirs without origin (`no origin remote`).
`ensure_mirrors` with `reference: Some(sub)` for the rest (one `step`). Under the BrainLock (re-read space.toml):
`register_repo` each success with the detected default, `record_fetch`, commit `repo(<s>): import N from <DIR>`. Memory (unless
`--no-memory`): `setup::plan::memory_files` over DIR's files (excluding the repo subdirs) copied to `spaces/<s>/imported/<date>/`
keeping relative paths, plus one inbox line `to=space from=import · N files from <DIR> in spaces/<s>/imported/<date>/; file them
into layers`. Report `registered: a, b` / `skipped: c (no origin remote)` / `N memory files waiting for triage`; next
`projectash triage` if files were imported, else `projectash main`.

## Tests (tests/cli/import.rs)
`import_registers_repos_and_memory` (DIR byte-identical before and after: compare a recursive listing with sizes and mtimes;
inbox line; imported files) · `import_skips_no_origin` · `import_skips_registered` · `import_no_memory_flag` ·
`import_uses_reference_then_dissociates` (mirror has no `objects/info/alternates`).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-import`, worktree `../projectash-import`, target clone `/Users/ash/Projects/.projectash-target-import` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
