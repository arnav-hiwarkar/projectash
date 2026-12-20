---
name: preflight
description: Check existing work, live repository state and the smallest useful scope before starting a change.
---

# Preflight

1. Run `projectash resume`, `projectash board` and `projectash recall "<topic>"`. Check existing
   projects, assignments, issues and PRs for duplicates; claims are advisory and disconnected brains
   may not show each other. Coordinate overlaps before editing.
2. Read the relevant architecture, contracts and shared code. Check the live repos, branches and
   dependency pins rather than relying on old notes; identify affected consumers and constraints.
3. For a bug, reproduce it and locate the failing boundary. For a feature, identify the smallest
   useful behavior. For cross-repo work, map owners, compatibility and release order.
4. Choose the smallest scope and a test that can distinguish success from failure. Record evidence,
   assumptions and open questions in project notes. Keep a small task with one worker.
5. Obtain permission for external actions in each affected repo; do not publish, message or schedule
   anything implicitly.
