# Memory

Knowledge lives in the brain as plain markdown, in four layers. A workspace's generated AGENTS.md
inlines the layers that apply to it, so every agent session starts with them.

| Layer | Files | Seen by |
|---|---|---|
| global | `global/{rules,learnings}.md`, `global/workflows/` | every workspace |
| space | `spaces/<s>/{rules,learnings}.md`, `workflows/` | workspaces in that space |
| repo | `spaces/<s>/repos/<r>/…` | workspaces containing that repo |
| project | `projects/<p>/{rules.md,notes.md,workflows/}` | that project |

- `rules.md`: short, must-follow instructions. Curated; rarely changes.
- `learnings.md`: facts and gotchas. Grows; triage compresses it.
- `notes.md`: the project's Status, Decisions, Open questions, Next steps, Learnings.
The more specific layer wins a conflict. Inside a repo, that repo's own AGENTS.md wins for its conventions.

## During work
```sh
projectash resume                                  # first thing every session: newest notes, live state
projectash note "wire the encoder into the export path"   # appends to Next steps
projectash note --section status "encoder works in libs; app wiring next"
projectash learn "fixture X needs FFMPEG_PATH"     # project scope: notes ## Learnings
projectash learn --to repo:effectcraft "Blur kernel assumes premultiplied alpha"
projectash recall "premultiplied"                  # search rules, learnings, notes, workflows
```
`--section` takes `status`, `decisions`, `open-questions`, `next-steps` (default) or `learnings`.
Pick the narrowest scope that is true: `project` (default), `repo:<name>`, `space`, `global`. Project
learnings go straight into notes.md. Other scopes go to `inbox.md` as
`- [date] to=<scope> from=<project> · text` (`--to space` writes `to=space:<name>`) and reach their
layer, and `recall`, only after triage. A learning is one line of at most 300 chars. Duplicates are
skipped, and anything that looks like a credential is refused.

`recall` matches every word, case-insensitively, within a line or a markdown section, most specific
layer first: `--scope <layer>`, `--archive` for archived projects, `-n` for the limit (30).

## The loop
1. Capture: `learn` and `note` while working.
2. Wrap up: the `wrap-up` workflow updates notes and files learnings before the session ends.
3. Triage weekly: open the brain folder in your agent tool and run `projectash triage`. It prints a
   prompt; the agent files the inbox and imported memory into the layers, merges duplicates, promotes
   what is shared, and runs `projectash save -m triage`.

## Budgets and sharing
- Soft limits in `projectash.toml` `[budget]` (rules 4 KB, learnings 12 KB, context 48 KB). A
  learnings file over 2 KiB is linked in AGENTS.md instead of inlined; over the context budget, the
  remaining learnings are linked general → specific. Rules stay inline.
- `projectash context --explain` shows which files went into a workspace's AGENTS.md and their sizes.
- The brain autocommits (`[git] autocommit`). `projectash save [-m MSG]` commits anything left and, with
  `[git] push = true` and a remote, pulls (rebase) and pushes; `sync` does the same before it regenerates
  contexts. `inbox.md` and `learnings.md` merge with `merge=union`, and save re-merges them so lines
  triaged on one machine stay gone while appends from the other are kept.
- Any other conflict (say `rules.md` edited on both machines): save undoes the rebase, keeps your commits,
  pushes nothing, exits 3 and prints the git commands to resolve it. A push that lost a race with the
  other machine is retried.
- `projectash log` shows what was learned, noted and triaged, and when
  (`--project P`, `--layer repo:<r>`, `-n N`).
