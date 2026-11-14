#!/usr/bin/env python3
"""Count required parity areas and validate the summary in docs/parity/AREA_CATALOG.md."""
import re
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATALOG = ROOT / "docs" / "parity" / "AREA_CATALOG.md"
ROW = re.compile(r"^\| ([A-Z][A-Z0-9]*-\d+) \|.*?\| (Complete|Partial|Untested) \|", re.M)


def main():
    text = CATALOG.read_text()
    rows = ROW.findall(text)
    ids = [area_id for area_id, _ in rows]
    if len(ids) != len(set(ids)):
        raise SystemExit("duplicate area IDs in AREA_CATALOG.md")
    counts = Counter(status for _, status in rows)
    total = len(rows)
    if not total:
        raise SystemExit("no catalog rows found")

    summary = re.search(
        r"The inventory contains \*\*(\d+) required test areas\*\*: "
        r"\*\*(\d+) complete\*\*, \*\*(\d+) partial\*\*, and "
        r"\*\*(\d+) untested\*\*\. This yields "
        r"\*\*(\d+)/\d+ = ([\d.]+)% of areas complete\*\*\.",
        text,
    )
    expected = (total, counts["Complete"], counts["Partial"], counts["Untested"], counts["Complete"])
    actual = tuple(map(int, summary.groups()[:5])) if summary else None
    pct = round(counts["Complete"] / total * 100, 1)
    if actual != expected or float(summary.group(6)) != pct if summary else True:
        raise SystemExit(f"catalog summary is stale: actual counts={expected}, completion={pct}%")

    print(f"Complete: {counts['Complete']}/{total} ({pct}%)")
    print(f"Partial:  {counts['Partial']}/{total}")
    print(f"Untested: {counts['Untested']}/{total}")


if __name__ == "__main__":
    main()
