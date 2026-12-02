#!/bin/sh
# after_workspace hook: build the workspace's apps against its own craft-libs worktree.
#
# When craft-libs is in the workspace, write <workspace>/.cargo/config.toml with one
# [patch."https://github.com/storytold/craft-libs"] entry per craft-libs/crates/* crate. Cargo reads
# that file from every repo below the workspace root. The file lives outside every repo, so nothing
# that gets pushed changes and each app keeps its one pinned craft-libs rev.
# When craft-libs is not in the workspace, remove the file if this hook wrote it.
set -eu

ws=${PROJECTASH_WORKSPACE:-$PWD}
libs=$ws/craft-libs
out=$ws/.cargo/config.toml
marker='# Written by link-local-libs.sh (projectash hook).'

if [ ! -d "$libs/crates" ]; then
    if [ -f "$out" ] && [ "$(sed -n 1p "$out")" = "$marker" ]; then
        rm -f "$out"
        echo "link-local-libs: craft-libs not in workspace; removed $out"
    fi
    exit 0
fi

if [ -f "$out" ] && [ "$(sed -n 1p "$out")" != "$marker" ]; then
    echo "link-local-libs: $out exists and was not written by this hook; leaving it alone" >&2
    exit 0
fi

mkdir -p "$ws/.cargo"
tmp=$out.tmp.$$
trap 'rm -f "$tmp"' EXIT
{
    echo "$marker"
    echo '# Regenerated on every new/add/open/fork. Never commit it.'
    echo '[patch."https://github.com/storytold/craft-libs"]'
} >"$tmp"

count=0
for manifest in "$libs"/crates/*/Cargo.toml; do
    [ -f "$manifest" ] || continue
    # The package name: the first `name = "..."` inside [package].
    name=$(awk '
        /^\[/ { in_pkg = ($0 ~ /^\[package\][[:space:]]*$/) }
        in_pkg && /^[[:space:]]*name[[:space:]]*=/ {
            sub(/^[^=]*=[[:space:]]*"/, ""); sub(/".*$/, ""); print; exit
        }' "$manifest")
    [ -n "$name" ] || continue
    printf '%s = { path = "%s" }\n' "$name" "${manifest%/Cargo.toml}" >>"$tmp"
    count=$((count + 1))
done

mv "$tmp" "$out"
trap - EXIT
echo "link-local-libs: patched $count craft-libs crates in $out"
