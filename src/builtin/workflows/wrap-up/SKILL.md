---
name: wrap-up
description: End of a session. Bring project notes up to date and record what a future session needs, so the next agent starts where you stopped.
---

# Wrap up a session

1. Status, one line: `projectash note --section status "<where things stand>"`
2. Next steps, most important first: `projectash note "<next action>"` (the default section).
3. Decisions made this session, with the reason:
   `projectash note --section decisions "<decision>, because <reason>"`
4. Learnings. For each non-obvious finding, use the narrowest scope that is true:
   - this project only: `projectash learn "<one line>"`
   - a repo: `projectash learn --to repo:<name> "<one line>"`
   - the whole space or everywhere: `--to space` / `--to global`
   One line each, at most 300 chars, never a secret. Skip what the code or its docs already say.
5. Commit work in progress on the project branch with a clear message. Do not `push` or `pr` unless
   the user asked.
6. Tell the user what changed, what is left, and the next command (`projectash status` shows it).
