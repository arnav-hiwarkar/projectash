# M2b: State, views, lifecycle
Branch `m2b-state`, PR `feat(m2b): status, ls, done, main, merged detection`. Starts from main with M2a merged. Read AGENTS.md,
docs/plan/architecture.md (model.rs is binding), SPEC §7.3, §7.4, §7.6 (done only), §7.7, §7.8, §11.1–11.3. About 30 minutes.
Dogfooding starts once this merges. `drop` moves to M5, hooks + trust to M7, and `rename` to SPEC §20.

## Goal
Every project's live state (ahead, behind, dirty, PR, merged) is gathered once into `model.rs` and rendered by `status` and
`ls` (text and `--json`). `done` cleans up safely, and `main` plus `sync` keep the overview workspace and every context current.

## Files
- model.rs: the M2 part of architecture.md exactly (including `tip`, `local_only`, `Pr.head_oid` and `is_safe_to_remove`), plus
  `pub fn repo_state(space: &Space, p: &Project, repo: &Name, pr: Option<Pr>) -> Result<RepoState>`,
  `pub fn project(app: &App, space: &Space, p: &Project, net: bool) -> Result<ProjectSummary>` (repos via `git::par_map`),
  `pub fn projects(app: &App, space: &Space, net: bool) -> Result<Vec<ProjectSummary>>`.
  Gather fns take explicit targets and never call `app.loc()` (the TUI gathers for whatever it highlights; SPEC §11.6).
  Leave a `// --- M6: Board` section at the end.
- gh.rs: `available() -> bool` (cached `OnceLock`; an executable `gh` on PATH, no spawn), `run(dir, args) -> Result<Option<String>>` (stdout;
  `Ok(None)` when gh is absent; M4/M5 build on it), `pr_for_branch(dir, branch) -> Result<Option<Pr>>` (`gh pr list --head <b>
  --state all --limit 1 --json number,url,state,isDraft,statusCheckRollup,headRefOid`; `Ok(None)` without gh;
  on gh failure, warn once and return `Ok(None)`), and a PR cache `state_dir()/prs.json` keyed `"<mirror>#<branch>"`
  (`cached(mirror, branch)`, `store(entries)`). Checks: any FAILURE/ERROR → Failing, any PENDING/null → Pending,
  all SUCCESS/NEUTRAL/SKIPPED → Passing, empty → None.
- brain.rs: `InboxEntry { date: NaiveDate, to: String, from: Option<Name>, text: String }`, `inbox(inst) -> Result<Vec<InboxEntry>>`
  (parses `- [YYYY-MM-DD] to=<scope> [from=<p>] · <text>`, ignoring other lines), `inbox_line(&InboxEntry) -> String`,
  `over_budget(inst) -> Result<Vec<(PathBuf, u64 /*bytes*/, u32 /*limit kb*/)>>` over every rules.md and learnings.md
  (M3, M6 and M7 consume these).
- views.rs: the `status` and `ls` handlers, plus pure `render_status(&ProjectSummary, now) -> Vec<String>`,
  `render_ls(&[ProjectSummary], now) -> Vec<String>`, `next_for(&ProjectSummary) -> String`, `age(then, now) -> String`
  (`12m`, `3h`, `6d`).
- workspace.rs: the `done` and `overview` (`main`) handlers, and wiring `open main`. sync.rs: the `// M2:` extension.
- docs/json.md: shared conventions (one object per output, a plural key for lists, `next`), then sections `## M0–M2`
  (instance ls, space ls, repo ls, status, ls), and empty `## M3` … `## M7` for wave D.
- tests: status/ls go in tests/cli/views.rs, done/main/sync in tests/cli/workspace.rs.

## 1. repo_state (run in the worktree; `present = false` and zeros if the folder is missing)
- `b` and `base` come from project.toml. `branch`: `git symbolic-ref --short -q HEAD`; `tip`: `rev-parse HEAD`.
  `behind`/`ahead`: `git rev-list --left-right --count origin/<base>...HEAD`. `local_only`: `git rev-list --count HEAD --not
  --remotes=origin` (no review refs). `in_review_ref`: review projects only (`pr = N` in project.toml), HEAD is an ancestor of
  `refs/projectash/pr/<N>`.
- `branch` is the branch checked out (`None` = detached). `unpushed`: `rev-list --count origin/<branch>..HEAD` if that exists,
  else `None` (always `None` when detached). `diverged`: it exists and both sides are non-zero.
- `dirty`: entries of `git status --porcelain=v1 -z --untracked-files=all --ignore-submodules=none` (explicit flags beat user
  config). `blockers`: `N files marked assume-unchanged` / `N files marked skip-worktree` (`git ls-files -v -s -z`: lowercase
  tag / `S`), and per initialized submodule (recursively) `submodule <path>: N dirty files`, `…: N commits not on its remote`
  (`rev-list --count HEAD --branches --not --remotes`), `…: <op> in progress`. `op`: under the git dir, `rebase-merge/` or
  `rebase-apply/` → Rebase, `MERGE_HEAD` → Merge, `CHERRY_PICK_HEAD` → CherryPick. All of this is `model/safety.rs::scan`.
- `merged` (§7.7, display and UX only, never authorizes a delete): `ahead == 0` and the tip is not on `origin/<base>`'s
  first-parent line (it came in through a merge commit), or the PR (from `gh pr list --head <b> --base <base>`, same repo, not a
  fork) is merged with `head_oid == tip`. No `git cherry`, no reflog heuristics; a fresh branch shows "no changes".
- `is_safe_to_remove(&state, Cleanup::Done | Cleanup::Drop)`: reasons `N dirty files`, `<op> in progress`, every blocker, and
  `N commits exist only here` (`local_only`, unless merged, or `Done` with `in_review_ref`). `Ok` only if there are none.
  Removal order for done/drop (gc deletes branches only): check → hooks → `recheck(&state)` → `preserve(mirror, project, repo,
  &state.path)` → `git worktree remove` → `delete_merged_branch(mirror, project, repo, branch, base)` after a fetch.
- `net = true`: call `gh::pr_for_branch` in parallel and `store` the results (under `prs.lock`). `net = false`: use the cache
  (keyed `<mirror>#<branch>:<base>`). `status` uses
  net unless `--no-fetch`. `ls` never touches the network (SPEC §11.3 updated: ls/board show cached PR state).
- ProjectSummary: `touched` = max(notes.md mtime, newest worktree HEAD reflog mtime across repos, else `git log -1 --format=%ct`); `notes_updated` = notes mtime;
  `inbox` = inbox entries with `from == name`; `update_paused` = `repo` in `.projectash/update.toml` if that file exists;
  `stale` = touched older than `views.stale_days`; `merged` = at least one repo and every repo merged.

## 2. status (§11.2)
Needs a project. Header `fix-x · demo · fix · 6d · notes updated 1d ago`. Table columns: `repo  branch  ↑  ↓<base>  local  PR`.
Use `↓main` when every base is the same, else `↓base`. local = `clean` / `● 2` / `missing` / `rebase in progress`. PR =
`#88  open  ✓ checks` / `—`. Then a footer `inbox: N from this project · issues: …` (only the parts that exist), then
`→ next_for`. `next_for` priority: update paused → `projectash update --continue`; missing worktree → `projectash open <p>`;
op in progress → `finish the <op> in <repo>, then: projectash status`; merged → `projectash done <p>`; behind > 0 →
`<repo> is N behind <base>: projectash update`; unpushed > 0 or (no remote branch and ahead > 0) → `projectash push`; ahead > 0
with no PR → `projectash pr`; else `projectash resume`. `--json`: `{"project": ProjectSummary, "next": "…"}`.

## 3. ls [--archived] [--stale] [--names] (§11.3)
`--names`: project names only, with no gathering (used by shell completion). `--archived`: `_archive` folder names, newest
first. Otherwise gather with `net = false` and print `project  blueprint  repos  ↑(sum ahead)  local(clean|● n)  PRs  touched`,
plus a trailing `→ done` (merged) or `stale`. PRs: `1 open 1 dr` / `✓ merged` / `—`. `--stale` keeps only stale or merged rows.
Next: the first merged → `projectash done <p>`; no projects → `projectash new NAME REPO`; else `projectash open <most recent>`.
`--json`: `{"projects": [ProjectSummary], "next"}`.

## 4. done [NAME] [--force] (§7.6)
`project_name` → load → brain lock → workspace lock → `step("fetching…")` and `git fetch origin --prune` on the project's mirrors
(no TTL) → gather with `net = true` → `is_safe_to_remove(s, Cleanup::Done)` per repo. If any repo is unsafe and there's no `--force`:
`error::safety` listing `repo: reason` per line, ending `→ push them, or projectash done <p> --force` (exit 3). With `--force`,
print the list, and when interactive `confirm(…, false, "--force")`. Then `hooks::run(BeforeDone)`. For each repo:
`model::recheck(s)?` (anything changed since the check → exit 3), `model::preserve(mirror, project, repo, &s.path)?`, then
`git worktree remove --force <path>` (`--force` also handles submodules and untracked build dirs), then
`model::delete_merged_branch(mirror, project, repo, branch, base)?` (ancestry of the fetched `origin/<base>` only; never
`git branch -D` on `merged`). Remove the workspace folder. Under the BrainLock, move the project
dir to `projects/_archive/<YYYY-MM-DD>-<name>/`, append `## Closed\n- <date>: merged|not merged; PRs #1, #2` to its notes.md,
and commit `done(<name>): archived`. Print `archived fix-x`, then `inbox: N entries from fix-x`. Next:
`projectash triage` if N > 0, else `projectash ls`.

## 5. main and the sync extension (§7.3, §7.4)
- `main` (`workspace::overview`, under the brain lock, then `lock::workspace(space, main)`): for each space repo, if `<root>/work/main/<r>` is missing,
  `git worktree add --detach <path> origin/<default>` (prune first). If it's present and clean and HEAD ≠ origin/<default>,
  `git checkout --detach origin/<default>`. If dirty, warn and leave it. Write workspace.toml (project `main`) and AGENTS.md
  through `context::render` with an overview flag: title `# main · <space> (overview)`, table branch `(detached)`, no project layer,
  all repos' layers, and one line: `Read-only overview: real changes belong in a project: projectash new NAME REPO`.
  `open main` = `overview` + launch.
- sync, after fetching: if work/main exists, refresh it (no creation); regenerate the context of every `work/*` that has
  `.projectash/workspace.toml` (skip on error with a warning); gather all projects with `net = true`, then print
  `behind: a (app 3)`, `merged: b → projectash done b`; `hooks::run(AfterSync)`; then the existing save.

## 6. Tests
views.rs: `status_clean_snapshot` (insta, `env.redact`) · `status_counts_ahead_behind_dirty` · `status_shows_pr_from_gh`
(stub `pr list` JSON, checks ✓) · `status_json` · `status_rebase_in_progress` · `status_missing_worktree_next_open` ·
`merged_by_merge` (a merge commit) · `merged_by_rebase_needs_the_pr` · `merged_by_gh_squash` · `fresh_branch_not_merged` ·
`ls_columns_names_archived_stale` (`stale_days = 0`) · `ls_makes_no_gh_calls` (`gh_calls()` empty).
workspace.rs: `done_archives_merged_project` (folder gone, local branch deleted, `_archive/<date>-fix-x/notes.md` has
`## Closed`) · `done_refuses_unpushed_exit_3` · `done_refuses_dirty_then_force` · `done_safe_when_commits_on_origin` ·
`merged_pr_with_new_local_commits_is_unsafe` (gh stub headRefOid ≠ tip) · `main_creates_detached_overview` ·
`sync_moves_clean_main_skips_dirty` · `sync_regenerates_contexts` (edit global/rules.md, sync, AGENTS.md changes) ·
`sync_reports_merged_projects`.
Unit: `next_for` priority table, `age`, inbox line round-trip, checks rollup mapping, `render_status` with a fixed `now`.

## Done when
- The AGENTS.md check commands and `cargo check --no-default-features` pass, and CI is green.
- Smoke (continuing M2a's): commit in `$T/code/work/fix-x/libs`, then `p status --no-fetch -C $T/code/work/fix-x` → a row
  `libs  fix-x  1  0  clean  —` and `→ projectash push` · `p ls` → a `fix-x` row · `p done fix-x; echo $?` → 3 with
  `libs: 1 commits exist only here` · `p done fix-x --force -y` → `archived fix-x` · `p main && ls $T/code/work/main`.
- Report as in M0. Also say whether the model.rs types changed (wave D depends on them). If they did, update architecture.md.
