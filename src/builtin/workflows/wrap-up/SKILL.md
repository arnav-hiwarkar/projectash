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
   Each line carries its evidence: source revision, outcome, applicability and when to recheck, e.g.
   `projectash learn --to repo:effectcraft "Blur needs premultiplied alpha (effectcraft@4f2a1c9: tests pass; recheck on Metal upgrade)"`.
   Record a failed experiment the same way: what was tried, why it failed, what to try instead. Never file a
   guess, a secret, or what the code or its docs already say.
5. A procedure that worked twice is a workflow or blueprint change, not just a learning: name the workflow
   or blueprint, and change it in the brain during triage. For an explicit request to teach or correct a
   procedure, follow `teach-workflow` in the source brain instead.
6. Keep notes bounded: `projectash resume` shows each section's newest 6 entries / 1200 bytes (a fork
   Handoff 18 / 3600), so write short entries and let `projectash fork` build the Handoff from Status and
   Next steps.
7. Commit work in progress on the project branch with a clear message. Do not `push` or `pr` unless
   the user asked.
8. Tell the user what changed, what is left, and the next command (`projectash status` shows it).
