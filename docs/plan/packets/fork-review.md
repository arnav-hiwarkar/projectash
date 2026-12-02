# fork-review: fork and review
Tier: M (Opus, high) · Depends on: worktree, state, done, run-fmt · Est: 25 min · PR: `feat(multi): fork and review`

## Goal
`fork` starts a sibling attempt from a project's current heads; `review REPO PR` checks a PR out as its own project.

## Read
SPEC §8.4, §8.5; M5.md §7; M2a.md "Files" (`NewSpec`, `spawn`, `Start`) and §2 (`Start::Pr`, `Existing`); docs/plan/packets/run-fmt.md.

## Owns
multi.rs: the `fork` and `review` handlers (bodies may go in src/multi/fork.rs). tests/cli/fork.rs (new) + its line in tests/cli.rs.

## Behaviour
M5.md §7 exactly. fork: needs a project; NEW = arg or `fmt::fork_name`; `spawn(NewSpec { name: NEW, repos: parent repos,
blueprint: parent's (via `find`), branch: Some(NEW), bases: parent bases, starts: `Start::At(<sha of the parent's local branch
in the mirror>)` per repo, forked_from: Some(parent), extra_vars: [], reuse_branch: false })`; then under the brain lock write
notes.md (`# NEW\n\nForked from <p> at <date>.\n\n## Status\n\n## Next steps\n`), copy the parent's rules.md if present, commit
`fork(NEW): from <p>`, `refresh`; `--open` launches. Next `projectash open NEW`, plus the line telling the user the parent
merges the winner with `git merge NEW` inside its repo folder. review: name `fmt::review_name`; metadata via `gh pr view <pr>
--repo <owner/repo> --json title,author,url` when gh is available (else empty vars); `spawn` with the `review` blueprint,
`starts: Start::Pr(pr)`, `extra_vars` pr, pr_title, pr_author, pr_url.

## Tests (tests/cli/fork.rs)
`fork_branches_from_parent_head` (a parent commit shows in the fork; `git merge <fork branch>` in the parent works) ·
`fork_default_name_increments` (`-2`, then `-3`) · `fork_rebuild_uses_existing` (delete the fork's folder; `open` recreates it)
· `review_checks_out_pr_head` (push `refs/pull/7/head`; `done` succeeds without `--force`) · `review_without_gh_uses_empty_vars`
· `review_notes_seeded_from_pr` (gh stub returns title/author/url).

## Done when
The queue.md done rule holds and the tests above pass.

## Ship
Branch `p-fork-review`, worktree `../projectash-fork-review`, target clone `/Users/ash/Projects/.projectash-target-fork-review` (AGENTS.md "Local dev").
Rebase on origin/main before opening the PR, and open it ready for review. No AI attribution anywhere: no `Co-Authored-By`
trailers and no "Generated with" lines in commits, the PR title or the PR body.
