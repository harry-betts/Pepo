#!/usr/bin/env python3
"""Count required parity areas and validate the summary in docs/parity/AREA_CATALOG.md.

Counted rows are rows with status Complete, Partial or Untested (sub-rows such as MOB-01a included).
Group rows (status `Group`, a split parent) are not counted but must have sub-rows, and every sub-row
must have its group row. `progress.py` imports `load_rows` for the per-family and level report.
"""
import re
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATALOG = ROOT / "docs" / "parity" / "AREA_CATALOG.md"
STATUSES = ("Complete", "Partial", "Untested")
LEVELS = ("L0", "L1", "L2", "L3")
ROW = re.compile(
    r"^\| ([A-Z][A-Z0-9]*-\d+)([a-z]?) \| (.*?) \| (Complete|Partial|Untested|Group) \| (L[0-3]) \| (.*) \|$",
    re.M,
)
SUMMARY = re.compile(
    r"The inventory contains \*\*(\d+) required test areas\*\*: "
    r"\*\*(\d+) complete\*\*, \*\*(\d+) partial\*\*, and "
    r"\*\*(\d+) untested\*\*\. This yields "
    r"\*\*(\d+)/(\d+) = ([\d.]+)% of areas complete\*\*\."
)


def load_rows(text):
    """Return (counted rows, group rows) as dicts; raise SystemExit on structural errors."""
    rows, groups, ids = [], {}, set()
    for parent, suffix, desc, status, level, notes in ROW.findall(text):
        rid = parent + suffix
        if rid in ids:
            raise SystemExit(f"duplicate area ID {rid} in AREA_CATALOG.md")
        ids.add(rid)
        row = {"id": rid, "parent": parent, "sub": bool(suffix), "desc": desc,
               "status": status, "level": level, "notes": notes,
               "family": parent.split("-")[0]}
        if status == "Group":
            if suffix:
                raise SystemExit(f"{rid}: a sub-row cannot be a group")
            groups[rid] = row
        else:
            rows.append(row)
    for row in rows:
        expected = {"Complete": {"L3"}, "Untested": {"L0", "L1"}, "Partial": {"L0", "L1", "L2"}}[row["status"]]
        if row["level"] not in expected:
            raise SystemExit(f"{row['id']}: level {row['level']} does not fit status {row['status']}")
        if row["sub"] and row["parent"] not in groups:
            raise SystemExit(f"{row['id']}: sub-row without a Group row {row['parent']}")
        if not row["sub"] and row["id"] in groups:
            raise SystemExit(f"{row['id']}: both counted and Group")
    for gid, group in groups.items():
        kids = [r for r in rows if r["sub"] and r["parent"] == gid]
        if not kids:
            raise SystemExit(f"Group row {gid} has no sub-rows")
        lowest = min((r["level"] for r in kids), key=LEVELS.index)
        if group["level"] != lowest:
            raise SystemExit(f"Group row {gid} shows {group['level']}, lowest sub-row level is {lowest}")
    if not rows:
        raise SystemExit("no catalog rows found")
    return rows, groups


def main():
    text = CATALOG.read_text()
    rows, groups = load_rows(text)
    counts = Counter(r["status"] for r in rows)
    total = len(rows)
    pct = round(counts["Complete"] / total * 100, 1)
    expected = (total, counts["Complete"], counts["Partial"], counts["Untested"], counts["Complete"], total, pct)

    summary = SUMMARY.search(text)
    if not summary:
        raise SystemExit("catalog summary line not found")
    actual = tuple(int(g) for g in summary.groups()[:6]) + (float(summary.group(7)),)
    if actual != expected:
        raise SystemExit(
            f"catalog summary is stale: expected {total} areas, {counts['Complete']} complete, "
            f"{counts['Partial']} partial, {counts['Untested']} untested, {counts['Complete']}/{total} = {pct}%"
        )

    print(f"Complete: {counts['Complete']}/{total} ({pct}%)")
    print(f"Partial:  {counts['Partial']}/{total}")
    print(f"Untested: {counts['Untested']}/{total}")
    print(f"Groups:   {len(groups)} split parents (not counted)")


if __name__ == "__main__":
    main()
