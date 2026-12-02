---
name: review-pr
description: Review a pull request in its own projectash project. Read the change, record findings in notes, give a verdict, and post nothing without the user's OK.
---

# Review a PR

1. Make the project unless you are already in it: `projectash review <repo> <number> --open`.
   Its notes are seeded with the PR title and link.
2. Inside the repo folder, read the PR: `gh pr view <number> --comments` and `gh pr diff <number>`.
   Read the linked issue if there is one.
3. Build and test it: `projectash run -- <test command>`.
4. Fill `.projectash/notes.md`:
   - Summary: what the PR does, in two or three lines.
   - Concerns: each with `path:line`, why it matters and a suggested fix. Bugs first, then design,
     then style.
   - Verdict: approve, request changes or comment, with a one-line reason.
5. Gotchas about the repo itself: `projectash learn --to repo:<repo> "<one line>"`.
6. Show the user the verdict and concerns. Post a review (`gh pr review`) only when they say so.
7. Finish with `projectash done review-<repo>-<number>`. It is safe: a review has no local commits.
