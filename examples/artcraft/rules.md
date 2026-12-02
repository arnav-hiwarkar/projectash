# Rules

## Conventions
- Code used by two or more apps belongs in craft-libs. `projectash add craft-libs`, then put it there
  (workflow: extract-to-shared).
- Every app pins one craft-libs rev. Bump it only after the craft-libs PR merges.
- Merge order is craft-libs first, then the apps; `projectash pr` links the PRs in that order.
- Test across the suite with `projectash run -- cargo test`; search it from `work/main` with
  `projectash run -- rg <pattern>`.

## Gotchas
- `<workspace>/.cargo/config.toml` is written by the link-local-libs hook so apps build against the
  workspace's craft-libs. It is outside every repo; never copy it into one.
