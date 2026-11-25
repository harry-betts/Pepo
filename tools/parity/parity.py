#!/usr/bin/env python3
"""Run parity harnesses: python3 tools/parity/parity.py [--list] [--status] [name ...]

A harness is a module in tools/parity/harnesses/ defining:
  NAME      short id
  AREA      free text (crate/module covered)
  ORACLE    Java class in tools/parity/oracle/ (reads corpus path argv[0], prints one line per case)
  PROBE     subcommand of the pumpkin-parity binary (same contract)
  corpus()  -> iterable of corpus lines (deterministic)
Vanilla output is cached by (oracle source, corpus, jar); Pumpkin is always rerun.
Results are recorded in .local/parity/status.json; docs/parity/STATUS.md is regenerated with --write-status.
"""
import argparse
import importlib
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parent / "harnesses"))
import lab  # noqa: E402
import nbt  # noqa: E402,F401

HARNESSES = sorted(p.stem for p in (lab.PARITY / "harnesses").glob("*.py") if not p.stem.startswith("_"))
STATUS = lab.LOCAL / "status.json"


def load(name):
    return importlib.import_module(name)


def run(name, fresh=False, show=8):
    h = load(name)
    if hasattr(h, "run"):          # custom harness (e.g. world generation): h.run(lab, fresh, show) -> dict
        r = h.run(lab, fresh, show)
        r.setdefault("time", int(time.time()))
        r.setdefault("area", getattr(h, "AREA", ""))
        print(f"[{name}] {r['cases']} cases, {r['mismatches']} mismatches")
        return r
    lines = list(h.corpus())
    path = lab.LOCAL / "corpus" / f"{name}.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n")
    t = time.time()
    v = lab.run_oracle(h.ORACLE, path, cache=not fresh)
    tv = time.time() - t
    t = time.time()
    p = lab.run_probe(h.PROBE, path)
    tp = time.time() - t
    n, bad = lab.diff(v, p, lines)
    excluded = []
    if hasattr(h, "excluded"):     # explicit, documented exclusion set (DEVIATIONS.md): counted and listed, never silent
        excluded = [b for b in bad if h.excluded(b[1])]
        bad = [b for b in bad if not h.excluded(b[1])]
    unavailable = []
    if hasattr(h, "oracle_unavailable"):   # oracle could not answer (needs a live vanilla server): counted and reported
        unavailable = [b for b in bad if h.oracle_unavailable(b[2])]
        bad = [b for b in bad if not h.oracle_unavailable(b[2])]
    print(f"[{name}] {n} cases, {len(bad)} mismatches (vanilla {tv:.1f}s, pumpkin {tp:.1f}s)")
    if excluded:
        print(f"[{name}] {len(excluded)} further mismatching cases are in the documented exclusion set: {h.EXCLUSION_NOTE}")
    if unavailable:
        print(f"[{name}] {len(unavailable)} cases NOT comparable: the vanilla oracle throws without a live server ({h.UNAVAILABLE_NOTE})")
    for i, case, a, b in bad[:show]:
        print(f"  case {i}: {case[:200]}\n    vanilla: {a[:300]}\n    pumpkin: {b[:300]}")
    if len(bad) > show:
        print(f"  ... {len(bad) - show} more")
    return {"cases": n, "mismatches": len(bad), "time": int(time.time()), "area": getattr(h, "AREA", "")}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("names", nargs="*")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--status", action="store_true")
    ap.add_argument("--fresh", action="store_true", help="ignore cached vanilla results")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("--show", type=int, default=8, help="mismatches to print per harness")
    a = ap.parse_args()
    status = json.loads(STATUS.read_text()) if STATUS.exists() else {}
    if a.list:
        print("\n".join(HARNESSES))
        return 0
    if a.status:
        for n in HARNESSES:
            s = status.get(n)
            print(f"{n:24} {'never run' if not s else ('PASS' if not s['mismatches'] else 'FAIL ' + str(s['mismatches']))}")
        return 0
    names = a.names or (HARNESSES if a.all else [])
    if not names:
        ap.error("name a harness, or use --all / --list / --status")
    failed = 0
    for n in names:
        if n not in HARNESSES:
            sys.exit(f"unknown harness {n}; have: {', '.join(HARNESSES)}")
        r = run(n, a.fresh, a.show)
        status[n] = r
        failed += bool(r["mismatches"])
    STATUS.parent.mkdir(parents=True, exist_ok=True)
    STATUS.write_text(json.dumps(status, indent=1))
    return 1 if failed else 0


def _enter_budget():
    """Re-exec inside the shared pumpkin.slice (MemoryMax=20G for all builds + live runs together), so overlapping
    agents cannot OOM the desktop. Keeps any per-run MemoryMax by adding a 12G scope cap of its own."""
    import os
    import shutil
    import subprocess
    if os.environ.get("PARITY_NO_SLICE") == "1" or not shutil.which("systemd-run"):
        return
    try:
        if "pumpkin.slice" in Path("/proc/self/cgroup").read_text():
            return
        if subprocess.run(["systemctl", "--user", "cat", "pumpkin.slice"], capture_output=True).returncode:
            return
    except OSError:
        return
    os.execvp("systemd-run", ["systemd-run", "--user", "--scope", "-q", "--collect", "--slice=pumpkin.slice",
                              "-p", "MemoryMax=12G", sys.executable, *sys.argv])


if __name__ == "__main__":
    _enter_budget()
    sys.exit(main())
