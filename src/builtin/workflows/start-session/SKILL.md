---
name: start-session
description: Start a session with bounded project state and targeted knowledge before editing.
---

# Start a session

1. If workspace instructions are missing, run `projectash prompt`. For a recognized workspace,
   read `projectash context --print` once. Respect read-only overviews. In a project start with
   `projectash resume --no-fetch`. Before parallel work check `projectash board --no-fetch`.
   Check live upstream state before relying on cached results. Use `--json` for structured output.
2. Before editing, run `projectash recall --path <repo/path>` relative to the current directory, and read relevant
   topics. Search with `projectash recall "<words>"` when needed. Resume bounds recent notes; read older
   journal entries only if relevant, never as a required startup step.
3. If the host owns an external worktree, use `projectash -C <paired-workspace>` for memory only. Verify
   the pairing, translate paths to the paired repo, and check the actual external repo's Git root, branch,
   HEAD and status. Do not use projectash to create, update or delete the host's checkout.
4. Explain state and next steps to a user who wants guidance; follow an experienced user's existing
   instructions. If a repo is behind its base, say so before considering `projectash update`; ask first
   when its branch is already pushed. Respect the workspace's approval rules for publishing and setup.
