---
name: pr-factory
description: Coordinate scoped implementation packets, current-head review and release handoff for larger changes.
---

# PR factory

1. Run `projectash board` and preflight. Keep small work with one worker. For larger work, one
   coordinator uses a capable model to design the change; the host chooses models and may use cheaper
   workers to implement. Map contracts, dependencies, acceptance and release gates before assigning.
2. Split independent packets with scoped roles and paths. Create one isolated `projectash fork <new>`
   per writer and record this in each project's notes (use registered repo names):

   ```markdown
   ## Assignment
   - Owner: worker
   - Paths: repo:src/path
   - Depends on: prerequisite-project
   - Acceptance:
     - focused test passes
   ```

   Omit dependencies when none apply. Assignments are advisory, not locks; coordinate overlaps and
   account for disconnected clones. Readers and reviewers need no writing fork.
3. For a bug, include reproduction and regression coverage; for a feature, define behavior and tests;
   for cross-repo work, specify compatibility, pins, dependencies and release order. Integrate packets
   in dependency order and check acceptance with evidence.
4. Review the current head after changes; address findings and repeat review where changes warrant it.
   Check required tests and release gates, then hand off links, heads, evidence, remaining risks and next
   steps. Obtain permission for external actions in each repo; never publish, message or schedule implicitly.
