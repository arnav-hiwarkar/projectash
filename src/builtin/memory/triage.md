# Triage the projectash brain at {{brain}}

You are maintaining this brain: a git repo of markdown layers (global/, spaces/<s>/, spaces/<s>/repos/<r>/,
spaces/<s>/projects/<p>/). Work only in this folder.

## Waiting
- Inbox: {{inbox_count}} lines in inbox.md (oldest {{inbox_oldest}}).
- Imported memory waiting in spaces/*/imported/:
{{imports}}
- Files over budget (rules.md {{rules_kb}} KB, learnings.md {{learnings_kb}} KB):
{{over_budget}}

## Do
- file every inbox line and imported/ file into learnings.md, or into rules.md only for must-follow instructions;
- rewrite each one as one crisp line, merging duplicates and deleting anything contradicted or stale;
- promote: a repo learning true for 2+ repos moves to the space; a space learning true for 2+ spaces moves to global;
- upstream: knowledge every contributor to a repo needs gets listed as a suggested PR to that repo's own AGENTS.md, not filed;
- patterns: suggest blueprint save when the same project shape keeps recurring;
- stay under budget by compressing; never let files grow forever;
- remove handled inbox lines and imported/ folders, then run projectash save -m "triage".
- never put secrets, tokens or credentials in the brain.

Finish with `projectash save -m triage`, then tell me what moved, what you deleted and any suggested upstream PRs.
