# Views

Every view is plain aligned text and ends with a `→` line naming the single most useful next command.
`--json` gives the same data on every read command. Results go to stdout; progress and warnings to stderr.

```sh
projectash            # inside a workspace: status; in a space root: board for it; elsewhere: board for all
projectash status     # the current project, one row per repo
projectash ls         # projects in this space (--stale, --archived, --names)
projectash board      # everything in flight plus brain health (inbox, imports, budgets, unpushed); --all
projectash log        # brain history: learned, noted, triaged (--project P, --layer L, -n N)
projectash resume     # markdown brief for a session start
projectash ui         # interactive dashboard; its footer shows the equivalent CLI command
projectash prompt     # space/project for a shell prompt, under 5 ms
```

## Reading status
```
hardware-encoding · artcraft · feature · created 6d ago · notes updated 1d ago

 repo         branch              ↑   ↓main  local   PR
 craft-libs   hardware-encoding   3   0      clean   #88  open   ✓ checks
 effectcraft  hardware-encoding   5   12     ● 2     #412 draft  ✗ checks

 inbox: 2 from this project
→ effectcraft is 12 behind main: projectash update
```
| Symbol | ASCII | Meaning |
|---|---|---|
| ↑ | `+` | commits ahead of base |
| ↓ | `-` | commits behind base |
| ● | `*` | dirty files |
| ⇅ | `!` | diverged from `origin/<branch>` (after `update`, push uses --force-with-lease) |
| ✓ / ✗ | `ok` / `x` | merged or passing / failing |

`status`, `resume` and `board` first fetch mirrors older than `fetch_ttl_minutes` (`--no-fetch` skips);
`ls` never touches the network. `ls` and `board` read PR state from a cache that `status`, `sync` and `pr`
refresh. Inside `work/main`, `status` and `resume` show the overview: each repo and how far it is behind. A project untouched for `[views] stale_days` (14) is marked stale; a merged one suggests `done`;
one with no commits beyond its bases shows `no changes`.

## Output switches
`NO_COLOR=1` or a non-TTY drops colour. `PROJECTASH_ASCII=1` (or a non-UTF-8 locale) uses the ASCII
symbols. `-q` drops progress lines, confirmations and the `→` line, never a view's rows: `-q status`,
`-q ls` and `-q board` still print them, and `--json` is unchanged. Errors and warnings still go to stderr. JSON shapes are documented in `docs/json.md`.

## Shell
```sh
eval "$(projectash shell-init zsh)"   # adds pa, pa cd [NAME] and command/flag completion (bash, fish too)
pa cd hardware-encoding               # jump into a workspace; pa cd alone: this workspace, else the space root
```
