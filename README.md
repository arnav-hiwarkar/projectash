# projectash

Shared, self-improving memory for coding agents, and one-command multi-repo workspaces to use it in.

projectash is a CLI for macOS and Linux. It keeps your agents' rules, learnings, workflows and project
notes in one git repo of plain markdown (the *brain*), and builds disposable workspaces of git worktrees
across 1..n repos, each with a generated `AGENTS.md`, so every agent session starts with the right context.
It never calls an LLM: agents do the thinking, projectash is the plumbing.

> **Status:** v1 is feature-complete (pre-1.0: interfaces may still change). Every command below works.
> [docs/SPEC.md](docs/SPEC.md) is the design; [docs/plan/README.md](docs/plan/README.md) records how it was built.

## Why

- **Agents forget.** What one session learns ("the blur kernel assumes premultiplied alpha") is gone by the
  next. projectash gives every session the same layered memory (global → space → repo → project) and a
  one-line way to write back to it (`pa learn`).
- **Real work spans repos.** A fix that starts in an app ends up in a shared library. projectash puts all the
  repos for a piece of work in one folder on one branch, rebases them in dependency order and opens linked
  PRs in merge order.
- **Workspaces are disposable.** Worktrees come from shared bare mirrors, so a new workspace is cheap and
  deleting one loses nothing: the brain is the source of truth, and a new machine rebuilds from it.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/arnav-hiwarkar/projectash/main/install.sh | sh
```

This downloads the latest release for your platform (macOS on Apple Silicon, or Linux on x86_64 or aarch64), verifies its
sha256 and installs `projectash` to `~/.local/bin`. Set `PROJECTASH_INSTALL_DIR` to install elsewhere and
`PROJECTASH_VERSION=v0.1.0` to pin a release. From source (Rust 1.95+):

```sh
cargo install --locked --git https://github.com/arnav-hiwarkar/projectash projectash
```

Homebrew: a tap is planned; until then use the script or cargo.

Then add shell integration (the `pa` shortcut, `pa cd`, command and flag completion) to your rc file
yourself; `setup` prints this line but never edits the file:

```sh
eval "$(projectash shell-init zsh)"    # or bash; fish: projectash shell-init fish | source
```

Requires `git`; `gh` is used for PRs and reviews when present.


### macOS: signing and Gatekeeper

Release binaries are ad-hoc signed (enough for Apple Silicon). `install.sh` downloads with `curl`, which doesn't
set the quarantine flag, so they run as is. If you download a tarball in a browser, clear the flag once:
`xattr -d com.apple.quarantine ~/.local/bin/projectash`. Releases are signed with a Developer ID and notarized
automatically once the repository has the `MACOS_*`/`APPLE_*` secrets listed in `.github/workflows/release.yml`.

## The one-minute tour

```sh
projectash setup                                  # brain, first space, repos, agent tool — guided
pa new blur-edge effectcraft --open               # project from the "fix" blueprint, opens in your agent tool
pa add craft-libs                                 # turns out the fix belongs in libs too
pa learn --to repo:effectcraft "Blur kernel assumes premultiplied alpha"
pa update                                         # rebase every repo onto latest main, libs first
pa push && pa pr                                  # push all, open linked PRs in merge order
pa                                                # where am I, what's next
pa done blur-edge                                 # safe cleanup once merged
pa triage                                         # weekly: agents fold learnings into the brain
```

Vocabulary: an **instance** (brain) holds **spaces** (a code root such as `~/Projects/artCraft`), which hold
**repos** and **projects**. Knowledge lives in **layers**; agents append to the **inbox**; **blueprints** are
reusable starting points for spaces, projects and new repos.

## Playbooks

**First run.** `projectash setup` walks you through the brain location and remote, your agent tool, a
space, and its repos (URLs, names, or `--import DIR` for existing clones plus the memory files beside
them), then builds `work/main`. It prints the shell-init line and a crontab line for background sync
for you to add; it never edits your rc file or crontab. Without a TTY, pass everything as flags:
`projectash setup --yes -s artcraft --root ~/Projects/artCraft --owner storytold --repos craft-libs,effectcraft`.
Then `pa open main`, open the brain in your agent tool and run `pa triage` to file the imported memory.

**A fix that grows into a cross-repo change.**

```sh
pa new blur-edge effectcraft --open
pa add craft-libs                 # same branch, appears in the open folder
pa run -- cargo test              # run in every repo of the project
pa push && pa pr                  # craft-libs PR first; effectcraft's says "merge after craft-libs#88"
pa done blur-edge                 # after both merge
```

**Long cross-repo project.**

```sh
pa new hardware-encoding effectcraft filmcraft --blueprint feature
pa resume                         # every session starts here
pa update                         # libs first, then apps; on conflict: fix → pa update --continue
pa status
```

**Two agents, two approaches.** `pa fork hardware-encoding-vt --open`
gives agent B its own worktrees; merge the winner into the parent with plain git, then
`pa done hardware-encoding-vt --force`.

**PR review.**

```sh
pa review effectcraft 412 --open
pa learn --to repo:effectcraft "Timeline tests need FFMPEG_PATH set"
pa done review-effectcraft-412
```

**Reuse a pattern.** `pa blueprint save suite-feature --from hardware-encoding`, then
`pa new plugin-system --blueprint suite-feature`. A whole space setup can be a blueprint too: see
[examples/artcraft/](examples/artcraft/). New repo (needs `gh`): `pa repo create texturecraft-cli`
(built-in `basic` blueprint), then `pa new first-cut texturecraft-cli --deps --open`.

**Routines.** Weekly: `pa board` → `pa gc` → `pa triage` in a brain session → `pa save`.
Background sync: add the crontab line `setup` prints (`projectash sync --all --quiet`).
Second machine: `projectash setup --from git@github.com:me/projectash-brain.git`, then `pa open <project>`
(pushed branches come back).
Unrelated work: `pa space new personal --root ~/Projects/personal` (global knowledge applies; space knowledge stays put).

## Using it with agent tools

- **Any tool:** open the workspace folder (`pa open NAME`). Hosts that support instruction files read the generated `AGENTS.md`
  (or `CLAUDE.md`, a symlink to it). Set `[agents] open` in the brain's `projectash.toml` (or
  `setup --open-cmd`) to launch your tool directly; without it, `open` prints the path.
- **Claude Code:** reads `CLAUDE.md` and the linked `.claude/skills/`. For global rules in every session,
  `setup` links a missing `~/.claude/CLAUDE.md` to the brain's `global/rules.md`, or prints the
  `@~/projectash/global/rules.md` line to add to an existing one.
- **Codex and others:** read `AGENTS.md`; add their skills folder to `[agents] skills_dirs`.
- **T3 Code:** one T3 Code project per long-lived projectash project, one for `work/main`, one for the brain.
  Short projects (fix, review): `--open`, then remove the T3 Code project after `pa done`.
- **Agents calling projectash:** `resume`, `status`, `learn`, `note`, `recall`, `add`, `run` and `context`
  are safe and never prompt without a TTY. Every prompt has a flag; `--yes` or non-TTY stdin never prompts.
- **Parallel agents:** one worktree per agent; `pa fork` makes sibling attempts.
  Locks keep concurrent projectash processes from corrupting the brain or a workspace.

projectash never edits a repo's tracked files, never pushes or resets a base branch, and refuses to delete
unmerged or dirty work without `--force`. Publishing (`push`, `pr`) is always explicit. Space hooks run only
once trusted: at a prompt, or with `pa doctor --fix --trust-hooks`, which shows each hook's path, sha256
and first lines before trusting it.

## Starting an agent session

If your host opens a repo without reading its parent instructions, save the three lines at the top of
[the agent guide](docs/guide/agents.md) in the host once. The same check ships with new basic repos.
From any source folder, `projectash prompt` prints the space and project when available. In a recognized
workspace, `projectash context --print` reads the current instructions without writing files.

On a cloud machine with only a brain clone and a checkout, no setup is needed:
`projectash instance add main <brain-path> --default`, then
`projectash -s <space> context --project <name> --print`. See the agent guide for Git identity.

Start with `pa resume --no-fetch`. Check `pa board --no-fetch` before parallel work. The generated `AGENTS.md`
contains mandatory rules and a topic index; run `pa recall --path effectcraft/src/encode` before
editing, then read the relevant topic file. Topic bodies are loaded on demand. Use `pa learn --to
repo:effectcraft "observation"` to send a learning to the inbox; a human reviews and files it into
rules, learnings or a topic during `pa triage`. Rules belong in rules files, not only in topics.

For parallel work, run `pa fork worker-name` from the parent workspace. The fork carries a bounded
handoff; the full history remains in the parent notes. Record `Owner`, `Paths`, `Depends on` and
`Acceptance` under `## Assignment` in the worker's notes. Assignments are advisory: they do not
reserve paths or coordinate disconnected machines. See `pa guide agents` for hosts without automatic
AGENTS.md support and for using memory with a host-owned worktree.

## Sharing, upgrades and recovery

A brain is local by default. To share it, configure a private git remote and explicitly set
`[git] push = true` in the brain's `projectash.toml`, then run `pa save`. Only opt in after checking
what the brain contains. On another machine install projectash and run `projectash setup --from
<brain-git-url>`; open the project and run `pa sync` to fetch later brain changes and refresh context.
Project branches must be pushed separately and explicitly if they need to be restored elsewhere.

After upgrading projectash, run `projectash init` to add missing starter files. Existing customized
starters are preserved: compare them with the current shipped versions and adopt changes deliberately.
Use the `wrap-up` workflow in the brain's `global/workflows` before handing off a long session;
keep the full journal and essential rules, and carry forward current status and next steps. `pa resume`
and the fork handoff provide bounded context for the next session.

If a shared brain save reports a conflict, follow its printed recovery command in the brain directory,
resolve the files and continue the rebase, then `pa save` again. Commits are retained when a push
fails. Run `pa doctor` to diagnose stale mirrors, hooks and knowledge metadata. For partial imports,
inspect the reported errors and existing repos and imported memory before retrying. Workspaces can be
rebuilt from the brain and available remote branches, but unpushed work and local-only files are not
backups; preserve them before removing a workspace or machine.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your
option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this
work, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or
conditions.
