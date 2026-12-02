---
name: extract-to-shared
description: Move code from an app repo into a shared library repo as its own PR, with the same behaviour and tests, then bump the consumer to use it.
---

# Extract code into a shared repo

1. Add the shared repo to this project: `projectash add <shared-repo>`. It appears beside the others,
   on the same branch.
2. In the shared repo, move the code and its tests as they are: no behaviour changes, no renames beyond
   what the move needs. It must build and pass on its own:
   `projectash run --repos <shared-repo> -- <test command>`.
3. In the consumer, delete the old copy, use the shared code, and run the consumer's tests. A local
   link (such as a hook-written `.cargo/config.toml` at the workspace root) is for building only;
   never commit one.
4. Record it: `projectash note --section decisions "extract <thing> to <shared-repo>"`.
5. Ask the user, then `projectash push` and `projectash pr`. PRs open in dependency order: the shared
   repo first, and the consumer's PR says to merge after it.
6. After the shared PR merges, bump the consumer to the merged revision (one pinned rev), drop any
   local link, and run its tests again before marking its PR ready (`projectash pr --ready`).
