#!/usr/bin/env python3
"""Parity progress report from docs/parity/AREA_CATALOG.md.

Prints the current pass target (STRATEGY.md), the share of counted rows at >=L1, >=L2 and L3 overall
and per family, the status totals per family, and the sum of exact passing case counts recorded in
the catalog notes ("55,572 cases, 0 mismatches", "59,008 cases / 0", ...). Each distinct count is
summed once, so a harness cited by several rows is not double counted. `--cases` lists the matches,
`--groups` prints a rollup per split parent.
"""
import argparse
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from area_count import CATALOG, LEVELS, load_rows  # noqa: E402

PASSES = {"L1": "A (every row to >=L1)", "L2": "B (every row to >=L2)", "L3": "C (rows to L3)"}
NUM = r"(\d{1,3}(?:,\d{3})+|\d+)"
CASES = re.compile(
    NUM + r"(?: [\w/`-]+){0,3} (?:cases|instances|lines|chunks|comparisons|sequences)\b"
    r"(?:[^.;|()0-9]{0,60})?[,/:] *(?:all )?0 (?:real |projected |ID |block/entity )?(?:mismatches|differences|mismatch)\b"
    r"|" + NUM + r" ?/ ?0 mismatches"
    r"|" + NUM + r" cases / 0\b"
)


def at_least(rows, level):
    return sum(1 for r in rows if LEVELS.index(r["level"]) >= LEVELS.index(level))


def pct(n, d):
    return f"{100 * n / d:5.1f}%" if d else "    -"


def exact_cases(rows, groups):
    seen = {}
    for row in list(rows) + list(groups.values()):
        for m in CASES.finditer(row["notes"]):
            raw = next(g for g in m.groups() if g)
            n = int(raw.replace(",", ""))
            if n >= 10:
                seen.setdefault(n, (row["id"], m.group(0)))
    return seen


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--cases", action="store_true", help="list the parsed exact case counts")
    ap.add_argument("--groups", action="store_true", help="print a rollup per split parent")
    args = ap.parse_args()

    rows, groups = load_rows(CATALOG.read_text())
    total = len(rows)
    lowest = min((r["level"] for r in rows), key=LEVELS.index)
    target = LEVELS[min(LEVELS.index(lowest) + 1, 3)]
    below = sum(1 for r in rows if LEVELS.index(r["level"]) < LEVELS.index(target))
    print(f"Current pass target: {target}, pass {PASSES[target]}: {below}/{total} rows still below it")

    n1, n2, n3 = at_least(rows, "L1"), at_least(rows, "L2"), at_least(rows, "L3")
    print(f"Overall: >=L1 {n1}/{total} ({pct(n1, total).strip()}), >=L2 {n2}/{total} ({pct(n2, total).strip()}), "
          f"L3 {n3}/{total} ({pct(n3, total).strip()})")
    status = Counter(r["status"] for r in rows)
    print(f"Status:  Complete {status['Complete']}, Partial {status['Partial']}, Untested {status['Untested']}, "
          f"{len(groups)} split groups not counted")
    print()

    fams = defaultdict(list)
    for r in rows:
        fams[r["family"]].append(r)
    head = f"{'Family':<7}{'Rows':>5}{'Cmpl':>5}{'Part':>5}{'Untd':>5}  {'>=L1':>6}  {'>=L2':>6}  {'L3':>6}"
    print(head)
    print("-" * len(head))
    for fam, fr in fams.items():
        c = Counter(r["status"] for r in fr)
        n = len(fr)
        print(f"{fam:<7}{n:>5}{c['Complete']:>5}{c['Partial']:>5}{c['Untested']:>5}  "
              f"{pct(at_least(fr, 'L1'), n)}  {pct(at_least(fr, 'L2'), n)}  {pct(at_least(fr, 'L3'), n)}")
    print("-" * len(head))
    print(f"{'Total':<7}{total:>5}{status['Complete']:>5}{status['Partial']:>5}{status['Untested']:>5}  "
          f"{pct(n1, total)}  {pct(n2, total)}  {pct(n3, total)}")

    if args.groups:
        print()
        for gid in groups:
            kids = [r for r in rows if r["sub"] and r["parent"] == gid]
            c = Counter(r["status"] for r in kids)
            print(f"{gid:<10} {len(kids):>3} sub-rows: {c['Complete']} complete, {c['Partial']} partial, "
                  f"{c['Untested']} untested")

    cases = exact_cases(rows, groups)
    print()
    print(f"Exact passing cases recorded in catalog notes: {sum(cases):,} "
          f"({len(cases)} distinct counts with 0 mismatches)")
    if args.cases:
        for n, (rid, text) in sorted(cases.items(), reverse=True):
            print(f"  {n:>9,}  {rid:<10} {text}")


if __name__ == "__main__":
    main()
