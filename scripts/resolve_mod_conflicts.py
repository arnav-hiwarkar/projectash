#!/usr/bin/env python3
"""Resolve git conflict hunks where both sides only add module wiring or builtin table lines.

Parallel packets each add `mod x;` / `pub use x::{..};` / `#[allow(..)]` lines at the same
spot, which git reports as a conflict. Such hunks are resolved by keeping both sides
(ours, then theirs). Any other hunk is left untouched. Exit 1 if conflicts remain.

usage: scripts/resolve_mod_conflicts.py [FILE...]   (default: all conflicted files)
"""
import re, subprocess, sys

WIRING = re.compile(r"^\s*($|//|#\[allow\(|(pub(\(crate\))? )?(mod|use) |\(\"[^\"]+\", include_str!\()")

def files():
    out = subprocess.run(["git", "diff", "--name-only", "--diff-filter=U"],
                         capture_output=True, text=True, check=True).stdout
    return [f for f in out.split("\n") if f]

def resolve(text):
    out, left = [], 0
    lines = text.split("\n")
    i = 0
    while i < len(lines):
        if not lines[i].startswith("<<<<<<< "):
            out.append(lines[i]); i += 1; continue
        mid = next(j for j in range(i, len(lines)) if lines[j] == "=======")
        end = next(j for j in range(mid, len(lines)) if lines[j].startswith(">>>>>>> "))
        ours, theirs = lines[i + 1:mid], lines[mid + 1:end]
        if all(WIRING.match(l) for l in ours + theirs):
            out += ours + [l for l in theirs if l not in ours or not l.strip()]
        else:
            out += lines[i:end + 1]; left += 1
        i = end + 1
    return "\n".join(out), left

remaining = 0
for f in sys.argv[1:] or files():
    text, left = resolve(open(f).read())
    open(f, "w").write(text)
    remaining += left
    if left == 0:
        subprocess.run(["git", "add", f], check=True)
    print(f"{f}: {'resolved' if left == 0 else f'{left} hunk(s) need a human'}")
if not remaining:
    # keep-both can leave `mod` lines out of rustfmt's order; let rustfmt settle it
    subprocess.run(["cargo", "fmt"], check=False)
    subprocess.run(["git", "add", "-u"], check=False)
sys.exit(1 if remaining else 0)
