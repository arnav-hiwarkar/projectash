#!/usr/bin/env python3
"""Mirror docs/plan/queue.md's packet table onto GitHub issues, labels and milestones.

Idempotent: a second run with an unchanged queue and unchanged GitHub state makes no changes.
Stdlib only; every `gh` call is an argument list (never a shell string).

    python3 scripts/queue_issues.py [--dry-run] [--repo owner/name]

What it does, per packet row of the table:
- one issue `packet <id>: <title>` (skipped for rows already merged before any issue existed;
  their PR is the record), labelled `packet`, `tier:<S|M|L>`, `wave:<n>`, in milestone M<n>;
- body: tier, depends-on (as #refs once those issues exist), owned files, brief link, done predicate;
- `status:running` while the row says running, `p-<id>` is pushed or has an open PR; removed otherwise;
- `blocked` while some dependency is not merged, removed once all are;
- closes the issue when the row says merged (or a merged PR exists on `p-<id>`).
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
QUEUE = ROOT / "docs/plan/queue.md"
PACKETS = ROOT / "docs/plan/packets"
README = ROOT / "docs/plan/README.md"

TITLE_PREFIX = "packet "
LABELS = {
    "packet": ("1d76db", "One packet from docs/plan/queue.md"),
    "tier:S": ("c2e0c6", "Opus, medium effort"),
    "tier:M": ("fbca04", "Opus, high effort"),
    "tier:L": ("d93f0b", "Opus, high effort, bigger end-to-end packet"),
    "status:running": ("0e8a16", "An implementer is working on it"),
    "blocked": ("b60205", "A dependency is not merged yet"),
}
WAVE_COLOR = "5319e7"
# Rows whose milestone can't be read from the title or brief.
MILESTONE_OVERRIDES = {"p-content": 9, "p-ship": 9}

DRY = False
REPO = ""


def gh(*args, mutate=False):
    """Run gh with an argument list. Mutating calls are printed and skipped under --dry-run."""
    cmd = ["gh", *args]
    if mutate:
        shown = ["<body>" if i and cmd[i - 1] == "--body" else c for i, c in enumerate(cmd)]
        print("  $", " ".join(shown))
        if DRY:
            return ""
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"gh failed: {' '.join(cmd[:5])}\n{r.stderr.strip()}")
    return r.stdout


def cells(line):
    return [c.strip() for c in line.strip().strip("|").split("|")]


def parse_queue():
    """Return packet rows in table order: dict(id, title, tier, deps, owns, status, wave, brief)."""
    rows, wave, in_table = [], None, False
    for line in QUEUE.read_text().splitlines():
        if line.startswith("| id |"):
            in_table = True
            continue
        if not in_table:
            continue
        if not line.startswith("|"):
            if rows:
                break
            continue
        c = cells(line)
        if len(c) != 8 or set(c[0]) <= {"-"}:
            continue
        m = re.match(r"\*\*Wave (\d+)", c[0])
        if m:
            wave = int(m.group(1))
            continue
        link = re.match(r"\[([^\]]+)\]\(([^)]+)\)", c[0])
        pid = link.group(1) if link else c[0]
        rows.append(
            {
                "id": pid,
                "title": re.sub(r"\s*\(\[[^\]]*\]\([^)]*\)\)", "", c[1]).replace("*stub* ", "").strip(),
                "raw_title": c[1],
                "tier": c[2] if c[2] in ("S", "M", "L") else None,
                "deps": [] if c[3] in ("—", "-", "") else [d.strip() for d in c[3].split(",")],
                "owns": c[4],
                "shared": c[5],
                "status": c[7].lower(),
                "wave": wave,
                "brief": (PACKETS / f"{pid}.md") if (PACKETS / f"{pid}.md").exists() else None,
            }
        )
    return rows


def milestone_of(row):
    if row["id"] in MILESTONE_OVERRIDES:
        return MILESTONE_OVERRIDES[row["id"]]
    # Title first ("M3 §1", "M0–M2" -> the highest), then the id (m1), then the brief's first M<n>.md.
    in_title = [int(d) for d in re.findall(r"\bM(\d+)", row["raw_title"])]
    if in_title:
        return max(in_title)
    m = re.match(r"m(\d+)$", row["id"])
    if not m and row["brief"]:
        m = re.search(r"\bM(\d+)[ab]?\.md", row["brief"].read_text())
    return int(m.group(1)) if m else None


def milestone_descriptions():
    out = {}
    for line in README.read_text().splitlines():
        m = re.match(r"\|\s*M(\d+)[ab]?\s*\|([^|]+)\|", line)
        if m:
            n = int(m.group(1))
            out[n] = (out[n] + "; " if n in out else "") + m.group(2).strip()
    return out


def body_for(row, issue_of, merged_ids):
    blob = f"https://github.com/{REPO}/blob/main"
    deps = []
    for d in row["deps"]:
        if d in issue_of:
            deps.append(f"#{issue_of[d]}")
        elif d in merged_ids:
            deps.append(f"{d} (merged)")
        else:
            deps.append(d)
    brief = (
        f"[docs/plan/packets/{row['id']}.md]({blob}/docs/plan/packets/{row['id']}.md)"
        if row["brief"]
        else "not written yet (stub row; the allocator writes it when its dependencies are close to landing)"
    )
    return "\n".join(
        [
            f"Packet `{row['id']}` from [docs/plan/queue.md]({blob}/docs/plan/queue.md). Generated by"
            " `scripts/queue_issues.py`; edit the queue row, not this body.",
            "",
            f"- **Tier:** {row['tier'] or '—'}",
            f"- **Depends on:** {', '.join(deps) or '—'}",
            f"- **Owns:** {row['owns']}",
            f"- **May edit (shared):** {row['shared']}",
            f"- **Branch:** `p-{row['id']}`; the PR body says `Closes #<this issue>`",
            f"- **Brief:** {brief}",
            f"- **Done when:** the brief's \"Done when\" section plus queue.md \"How to run\" → Done (every packet)",
            "",
            f"Process: [docs/plan/process.md]({blob}/docs/plan/process.md)",
        ]
    )


def main():
    global DRY, REPO
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--dry-run", action="store_true", help="print the changes, make none")
    ap.add_argument("--repo", help="owner/name (default: the current directory's repo)")
    a = ap.parse_args()
    DRY = a.dry_run
    REPO = a.repo or gh("repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner").strip()
    R = ["-R", REPO]

    rows = parse_queue()
    ids = {r["id"] for r in rows}
    waves = sorted({r["wave"] for r in rows if r["wave"]})

    # PRs by head branch: a merged PR on p-<id> counts as merged, an open one as running.
    prs = json.loads(gh("pr", "list", *R, "--state", "all", "-L", "500", "--json", "number,headRefName,state"))
    pr_state = {}
    for p in prs:
        pr_state.setdefault(p["headRefName"], set()).add(p["state"])
    # A pushed branch is a claim: it marks the packet running before its PR exists.
    pages = json.loads(gh("api", "--paginate", "--slurp", f"repos/{REPO}/branches?per_page=100"))
    for b in (b for page in pages for b in page):
        pr_state.setdefault(b["name"], set()).add("PUSHED")

    def pr_states(r):
        # p-<id>, plus a branch the row names in backticks (e.g. m1's `m1-spaces`).
        branches = {f"p-{r['id']}", *re.findall(r"branch `([^`]+)`", r["raw_title"])}
        return set().union(*(pr_state.get(b, set()) for b in branches))

    def merged(r):
        return r["status"].startswith("merged") or "MERGED" in pr_states(r)

    def running(r):
        return not merged(r) and (
            r["status"].startswith(("running", "pr")) or bool({"OPEN", "PUSHED"} & pr_states(r))
        )

    merged_ids = {r["id"] for r in rows if merged(r)}

    # Labels.
    have = {l["name"] for l in json.loads(gh("label", "list", *R, "-L", "200", "--json", "name"))}
    want = dict(LABELS)
    for w in waves:
        want[f"wave:{w}"] = (WAVE_COLOR, f"Wave {w} of docs/plan/queue.md")
    for name, (color, desc) in want.items():
        if name not in have:
            gh("label", "create", name, *R, "--color", color, "--description", desc, mutate=True)

    # Milestones M0..M10.
    ms = json.loads(gh("api", f"repos/{REPO}/milestones?state=all&per_page=100"))
    have_ms = {m["title"] for m in ms}
    descs = milestone_descriptions()
    for n in range(11):
        if f"M{n}" not in have_ms:
            gh("api", f"repos/{REPO}/milestones", "-f", f"title=M{n}", "-f", f"description={descs.get(n, '')}",
               mutate=True)

    # Existing packet issues.
    # Matched by title over every issue (REST, not the label/search index, which can lag right
    # after a create and would make a rerun create duplicates). The oldest wins.
    pages = gh("api", "--paginate", "--slurp", f"repos/{REPO}/issues?state=all&per_page=100")
    issues = [i for page in json.loads(pages) for i in page if "pull_request" not in i]
    by_id = {}
    for i in sorted(issues, key=lambda i: -i["number"]):
        m = re.match(rf"{TITLE_PREFIX}(\S+):", i["title"])
        if m:
            i["state"] = i["state"].upper()
            by_id[m.group(1)] = i
    issue_of = {k: v["number"] for k, v in by_id.items()}

    def labels_for(r):
        ls = ["packet"]
        if r["tier"]:
            ls.append(f"tier:{r['tier']}")
        if r["wave"]:
            ls.append(f"wave:{r['wave']}")
        if running(r):
            ls.append("status:running")
        unknown = [d for d in r["deps"] if d not in ids]
        if not merged(r) and (unknown or any(d not in merged_ids for d in r["deps"])):
            ls.append("blocked")
        return ls

    notes = []
    # Pass 1: create missing issues (in table order, so earlier deps already have numbers).
    created = []
    for r in rows:
        if r["id"] in by_id:
            continue
        if merged(r):
            notes.append(f"{r['id']}: merged before it had an issue; no issue created")
            continue
        ms_n = milestone_of(r)
        args = ["issue", "create", *R, "--title", f"{TITLE_PREFIX}{r['id']}: {r['title']}",
                "--body", body_for(r, issue_of, merged_ids)]
        for l in labels_for(r):
            args += ["--label", l]
        if ms_n is not None:
            args += ["--milestone", f"M{ms_n}"]
        else:
            notes.append(f"{r['id']}: no milestone found")
        out = gh(*args, mutate=True)
        num = int(out.strip().rsplit("/", 1)[-1]) if out.strip() else 0
        issue_of[r["id"]] = num
        created.append((r["id"], num))
        by_id[r["id"]] = {"number": num, "state": "OPEN", "body": body_for(r, issue_of, merged_ids),
                          "labels": [{"name": l} for l in labels_for(r)],
                          "milestone": {"title": f"M{ms_n}"} if ms_n is not None else None}

    # Pass 2: sync body, labels, milestone, state.
    def managed(l):
        return l in ("status:running", "blocked") or l.startswith(("tier:", "wave:"))

    for r in rows:
        i = by_id.get(r["id"])
        if not i or not i["number"]:
            continue
        n = str(i["number"])
        edit = []
        title = f"{TITLE_PREFIX}{r['id']}: {r['title']}"
        if i.get("title") and i["title"] != title:
            edit += ["--title", title]
        body = body_for(r, issue_of, merged_ids)
        if (i.get("body") or "").strip() != body.strip():
            edit += ["--body", body]
        cur = {l["name"] for l in i["labels"]}
        want_l = set(labels_for(r))
        for l in sorted(want_l - cur):
            edit += ["--add-label", l]
        for l in sorted({l for l in cur if managed(l)} - want_l):
            edit += ["--remove-label", l]
        ms_n = milestone_of(r)
        cur_ms = (i.get("milestone") or {}).get("title")
        if ms_n is not None and cur_ms != f"M{ms_n}":
            edit += ["--milestone", f"M{ms_n}"]
        if edit:
            gh("issue", "edit", n, *R, *edit, mutate=True)
        if merged(r) and i["state"] == "OPEN":
            gh("issue", "close", n, *R, "--reason", "completed", mutate=True)

    for r in rows:
        if any(d not in ids for d in r["deps"]):
            notes.append(f"{r['id']}: depends on {r['deps']} (not all packet ids; kept as text, marked blocked)")
    for pid, num in created:
        print(f"created {pid} -> #{num}")
    for n in notes:
        print("note:", n)
    if DRY:
        print("(dry run: nothing changed)")


if __name__ == "__main__":
    main()
