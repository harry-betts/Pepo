#!/usr/bin/env python3
"""Read-only inventory of open-difference markers in tools/parity/harnesses (L3 planning aid).

Counts, per harness file, the lines with `known=`, `event_known=`, `KI_RANDOM`, `KI_LOOT`, `DOCUMENTED`, `KNOWN`, and
prints the distinct reason strings (first 110 chars) per file.  Usage: python3 tools/parity/l3/known_inventory.py [--reasons]
Creates nothing; touches no existing file.
"""
import pathlib
import re
import sys

H = pathlib.Path(__file__).resolve().parent.parent / "harnesses"
PAT = re.compile(r"known=|event_known|KI_RANDOM|KI_LOOT|DOCUMENTED|\bKNOWN\b")
STR = re.compile(r'"((?:KNOWN_ISSUES|KI |DEVIATIONS)[^"]{0,110})')


def main():
    reasons = "--reasons" in sys.argv
    total = 0
    for f in sorted(H.glob("*.py")):
        txt = f.read_text(errors="replace").splitlines()
        n = sum(1 for l in txt if PAT.search(l))
        if not n:
            continue
        total += n
        print(f"{f.name:28} {n:4}")
        if reasons:
            seen = sorted({m.group(1) for l in txt for m in STR.finditer(l)})
            for s in seen:
                print("      -", s)
    print(f"total marker lines: {total}")


if __name__ == "__main__":
    main()
