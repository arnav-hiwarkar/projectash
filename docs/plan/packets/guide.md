# guide: the guide command (M9)
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(shell): guide`

## Goal
`projectash guide [TOPIC]` prints the embedded guides, the same text as docs/guide/*.md, for humans and agents.

## Read
SPEC §12 (guide), §19 (guides list); src/builtin/guides/*.md and docs/guide/*.md (p-content wrote both).

## Owns
src/shell/guide.rs (new; the handler body). shell.rs: `mod guide;` and the `guide` stub becomes a one-line call. builtin.rs
`// M6 guides` section: `("guides/<topic>.md", include_str!("builtin/guides/<topic>.md"))` for concepts, worktrees, memory,
blueprints, agents, views. tests/cli/guide.rs (new) + its line in tests/cli.rs.

## Behaviour
No TOPIC: list the topics with each guide's first `# ` heading, then `→ projectash guide concepts`. TOPIC: print that guide to
stdout. Unknown topic: usage error (exit 2) listing the topics. Works without any instance (no `App::instance` call).

## Tests (tests/cli/guide.rs)
`guide_lists_topics` · `guide_prints_concepts` · `guide_unknown_topic_exit_2` · `guide_works_without_setup` ·
`embedded_guides_match_docs` (each `src/builtin/guides/<t>.md` is byte-identical to `docs/guide/<t>.md`; read both from
`env!("CARGO_MANIFEST_DIR")`).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-guide`, worktree `../projectash-guide`, target clone `/Users/ash/Projects/.projectash-target-guide` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
