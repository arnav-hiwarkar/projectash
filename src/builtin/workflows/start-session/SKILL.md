---
name: start-session
description: Start of every session in a projectash workspace. Load live state and notes, then confirm the plan with the user before changing code.
---

# Start a session

1. Run `projectash resume`. It prints branches, ahead/behind, dirty files, PRs, recent commits, inbox
   entries from this project, warnings and one suggested next command.
2. Read `.projectash/notes.md` in full: Status, Decisions, Open questions, Next steps.
3. If a repo is behind its base, say so. `projectash update` rebases every repo onto its base; ask
   first when the branch is already pushed.
4. Looking for earlier knowledge? `projectash recall "<words>"` before guessing.
5. Tell the user in three lines or fewer: where things stand, what you plan to do next, anything
   blocking. Wait for a yes or a correction before editing code.
