# This is a projectash brain

A git repo of markdown and TOML: shared, layered memory for coding agents. Docs: `projectash guide memory`.

## Layout
- `projectash.toml`: instance settings. `inbox.md`: learnings waiting for triage.
- `global/`, `spaces/<s>/`, `spaces/<s>/repos/<r>/`, `spaces/<s>/projects/<p>/`: the layers, general → specific.
  Each can hold `rules.md` (short, must-follow), `learnings.md` (facts, gotchas) and `workflows/<name>/SKILL.md`.
- `spaces/<s>/space.toml`: a space's code root and repos. `projects/<p>/notes.md`: project status and decisions.
- `spaces/<s>/imported/<date>/`: memory brought in by `repo import`, waiting for triage.
- `global/workflows/`: starter skills (start-session, wrap-up, review-pr, triage, extract-to-shared, preflight, research-round, optimize, pr-factory, teach-workflow). Edit freely;
  `projectash init` only restores ones that are missing.

## Triage (when asked to maintain this brain)
1. Run `projectash triage` and follow the prompt it prints.
2. File each inbox line into the narrowest true layer; merge duplicates; delete what is stale or wrong.
3. Promote a learning to rules.md only when it is a must-follow instruction.
4. Stay within `[budget]` in projectash.toml (rules 4 KB, learnings 12 KB per file): compress, don't append.
5. Finish with `projectash save -m "triage: …"`.

## Never
- Edit generated workspace files (a workspace's AGENTS.md, CLAUDE.md, `.projectash/`). Change the sources
  here and run `projectash context`.
- Put secrets, tokens or credentials in any file.
