# memtext: learn checks (secret guard, dedupe)
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(memory): secret guard and dedupe`

## Goal
The pure checks `learn` and `note` run before anything is written to the brain.

## Read
SPEC §10.4, §14; M3.md §1 (length rule, the exact secret-guard rule and messages, dedupe) and §2.

## Owns
src/memory/text.rs (new). memory.rs gets `mod text;` (plus `pub use` of what you export).

## Provides
- `pub fn check_learning(text: &str) -> Result<()>`: one line (no `\n`) and ≤ 300 chars, else error
  `too long; put details in notes: projectash note …` (plain error, exit 1).
- `pub fn looks_secret(text: &str) -> bool`, no regex. Split into words on whitespace and on `= : , ; " '`. True when any word
  starts with `ghp_`, `gho_`, `github_pat_`, `sk-`, `xoxb-`, `xoxp-` or `AKIA`; or the text contains `-----BEGIN`; or a word of
  ≥ 32 chars from `[A-Za-z0-9+/_=-]` containing both letters and digits sits within 3 words of `key`, `token`, `secret` or
  `password` (case-insensitive; the keyword may be part of a word like `api_key`).
- `pub fn check_secret(text: &str) -> Result<()>` → error `that looks like a credential; rephrase without it`.
- `pub fn normalize(s: &str) -> String`: lowercase, whitespace runs collapsed to one space, trimmed.
- `pub fn known_in(doc: &str, text: &str) -> bool`: some line of `doc`, normalized, contains `normalize(text)`.

## Tests (unit)
`check_learning_cases` (300 ok, 301 err, newline err) · `looks_secret_true_table` (each prefix; `-----BEGIN`;
`api_key=<40 mixed chars>`; `token is <40 mixed chars>`) · `looks_secret_false_table` (a 40-char hex sha with no keyword nearby,
`sk-` inside a word like `task-list`, plain prose, a long all-letters word next to `key`) · `normalize_cases` · `known_in_ignores_case_and_spacing`.

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-memtext`, worktree `../projectash-memtext`, target clone `/Users/ash/Projects/.projectash-target-memtext` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
