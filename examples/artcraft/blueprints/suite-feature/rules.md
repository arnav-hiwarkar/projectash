# Rules

- Land the craft-libs change before the apps depend on it; keep the craft-libs PR reviewable on its own.
- Run `projectash update` before every push: craft-libs is rebased first, then the apps.
- An app PR stays draft until it points at a merged craft-libs rev (`projectash pr --ready` after the bump).
