---
name: triage
description: Fold the inbox and imported memory into the brain's rules and learnings, compress, and save. Run in a session opened on the brain folder itself.
---

# Triage the brain

Open the brain folder (default `~/projectash`) in your agent tool, not a workspace.

1. Run `projectash triage`. It prints the full prompt with the current inbox, imported files and
   budgets. Follow it. In short:
2. File every inbox line and every `spaces/<s>/imported/` file into the layer its `to=` names:
   `learnings.md` for facts, `rules.md` only for must-follow instructions.
3. Rewrite each as one crisp line. Merge duplicates. Delete anything contradicted or stale.
4. Promote: a repo learning true for 2+ repos moves to the space; a space learning true for 2+ spaces
   moves to global.
5. Knowledge every contributor to a repo needs: list it as a suggested PR to that repo's own
   AGENTS.md. Do not edit the repo.
6. The same project shape keeps recurring? Suggest `projectash blueprint save <name> --from <project>`.
7. Stay under budget (`projectash doctor` lists files over it): compress, don't append.
8. Remove handled inbox lines and imported folders, then `projectash save -m "triage"`.
9. Tell the user what moved, what was deleted, and any suggested upstream PRs.
