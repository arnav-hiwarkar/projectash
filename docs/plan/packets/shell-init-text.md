# shell-init-text: the `pa` function for zsh, bash, fish
Tier: S (Opus, medium) · Depends on: m0 · Est: 15 min · PR: `feat(shell): shell-init function text`

## Goal
The exact shell text `shell-init` prints around the completion script, snapshot-tested per shell.

## Read
SPEC §12; M6.md §4 (the function bodies and completion wiring for each shell, verbatim).

## Owns
src/shell/init.rs (new). shell.rs gets `mod init;` (plus `pub use` of what you export).

## Provides
- `pub fn function(kind: ShellKind, name: &str) -> String`: the `<name>()` / `function <name>` definition with the `cd`
  branch, exactly as M6.md §4 gives it, with `pa` replaced by `name`.
- `pub fn wiring(kind: ShellKind, name: &str) -> String`: the lines after the completion script: zsh
  `(( $+functions[compdef] )) || { autoload -Uz compinit && compinit; }` + `compdef <name>=projectash`; bash
  `complete -o bashdefault -o default -F _projectash <name>`; fish `complete -c <name> -w projectash`.
The `shell` packet prints `function`, then the clap_complete script, then `wiring`.

## Tests (unit + insta)
`function_snapshots` (zsh, bash, fish) · `wiring_snapshots` · `custom_name` (`px`) · `bash_syntax_ok` and `zsh_syntax_ok`
(run `/bin/bash -n` / `zsh -n` on `function + wiring` via `std::process::Command` with the text on stdin; skip when the shell
is missing).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-shell-init-text`, worktree `../projectash-shell-init-text`, target clone `/Users/ash/Projects/.projectash-target-shell-init-text` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
