#!/usr/bin/env python3
"""python3 tools/parity/l3_pipeline.py [--hours N] [--glob 'integ_*.out'] [--apply] [--json FILE]

One command that says, for EVERY row below L3, exactly what stands between it and L3, and (with --apply) promotes the
rows that are ready.  It replaces hand-assembled `raise_l3.py harness:file ...` command lines and ad hoc rerun lists.

Evidence = the queue outputs `.local/parity/queue/*.out` of the last N hours (default 12).  Per (harness, scenario) the
NEWEST result wins, so a narrowed rerun (`LIVE_ONLY=...`) overrides an older full run for just those scenarios.  A
harness counts as "run" when any of its outputs in the window has its `[harness] N cases` summary line.

Row classes (first that applies):
  PROMOTE        listed in l3_rows.json, every naming scenario ok, markers cite DEVIATIONS ids   (--apply promotes)
  REVIEW         every naming scenario ok and markers fine, but the row is NOT listed: needs a scope review entry
  RUN            some naming scenario / own-harness has no result in the window          -> harness names
  FAIL           some naming scenario is not ok                                          -> scenario names
  MARKER         a known=/event_known= marker does not cite a recorded deviation          -> marker text
  NOSCN          no scenario names the row and there is no own_harness_rows.json entry
Output: a table, a per-class count, `.local/parity/queue/needed_harnesses.txt` (harnesses to run for RUN rows) and
`cycle_harnesses.txt` (those plus the harnesses of FAIL rows: what tools/parity/integ_cycle.sh runs on a fresh build).
--glob restricts the evidence to some outputs, e.g. only clean-tree cycle outputs (`integ_*.out`).
"""
import json
import re
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import raise_l3 as R  # noqa: E402
from area_count import CATALOG, load_rows  # noqa: E402

Q = R.ROOT / ".local" / "parity" / "queue"
SUMMARY = re.compile(r"^\[(\w+)\] \d+ cases, (\d+) mismatches", re.M)
SCN = re.compile(r"^  (\w+): (.*)$")


GLOB = "*.out"


def collect(hours):
    """-> (res {(h, scn): ok}, texts {h: newest full text}, ran {h})."""
    cutoff = time.time() - hours * 3600
    files = sorted((f for f in Q.glob(GLOB) if f.stat().st_mtime >= cutoff), key=lambda f: f.stat().st_mtime)
    res, texts, ran = {}, {}, set()
    for f in files:                                   # oldest first: newer files overwrite
        try:
            t = f.read_text(errors="replace")
        except OSError:
            continue
        ms = SUMMARY.findall(t)
        if not ms:
            continue                                  # crashed / killed / build failure: not evidence
        h = ms[-1][0]
        ran.add(h)
        texts[h] = t
        for line in t.split("\n"):
            m = SCN.match(line.rstrip())
            if m and ("mismatch" in m.group(2) or m.group(2).startswith("ok")):
                res[(h, m.group(1))] = m.group(2).startswith("ok")
            m = R.CHECK.match(line)
            if m:                                     # a failed `check_traces` envelope of that scenario (printed after its `ok` line)
                res[(h, m.group(1))] = False
    return res, texts, ran


def main():
    argv = sys.argv[1:]
    hours = float(argv[argv.index("--hours") + 1]) if "--hours" in argv else 12.0
    global GLOB
    if "--glob" in argv:
        GLOB = argv[argv.index("--glob") + 1]
    out_json = argv[argv.index("--json") + 1] if "--json" in argv else None
    res, texts, ran = collect(hours)
    R._texts.update(texts)
    dev_ids = set(re.findall(r"\[(D\d+)\]", R.DEVS.read_text()))
    listed = json.loads(R.LISTED.read_text())["rows"]
    own = R.own_spec()
    named, scen = {}, {}
    for f in sorted(R.HARN.glob("*.py")):
        try:
            sc = R.scenarios(f.stem)
        except SyntaxError:
            continue
        for name, (doc, marks) in sc.items():
            scen[(f.stem, name)] = marks
            for rid in R.rows_named(doc):
                named.setdefault(rid, []).append((f.stem, name))
    rows, _ = load_rows(CATALOG.read_text())
    table, need, rerun, helper = [], {}, {}, set()
    for r in rows:
        rid = r["id"]
        if r["level"] == "L3":
            continue
        scs, o = named.get(rid, []), own.get(rid)
        if r["level"] != "L2":
            table.append((rid, "BELOW_L2", r["level"]))
            continue
        if not scs and not o:
            table.append((rid, "NOSCN", "no naming scenario and no own_harness_rows.json entry"))
            continue
        if not scs:
            miss = [h for h, _ in o if h not in ran]
            if miss:
                table.append((rid, "RUN", " ".join(sorted(set(miss)))))
                for h in miss:
                    need.setdefault(h, []).append(rid)
                continue
            bad = [d for ok, d in (R.own_pass(h, rx) for h, rx in o) if not ok]
            if bad:
                table.append((rid, "FAIL", "; ".join(bad)[:300]))
                for h, _ in o:
                    rerun.setdefault(h, []).append(rid)
                continue
            problems = sorted({p for h, _ in o for p in R.own_marker_problems(h, dev_ids)})
        else:
            miss = sorted({h for h, n in scs if (h, n) not in res})
            # A docstring can name the row on a helper that prints no `name: ok` line of its own (its checks report under
            # another case). An own_harness_rows.json entry says where that evidence is: when every own entry ran and
            # passes, a named function with no line in a harness that did run is not counted as unrun.
            if miss and o and all(h in ran for h, _ in o) and all(R.own_pass(h, rx)[0] for h, rx in o):
                helper |= {(h, n) for h, n in scs if (h, n) not in res and h in ran}
                miss = [h for h in miss if h not in ran]
            notok = [f"{h}.{n}" for h, n in scs if res.get((h, n)) is False]
            if notok:
                table.append((rid, "FAIL", ", ".join(notok)[:300] + (f"   (+ unrun: {' '.join(miss)})" if miss else "")))
                for h in sorted({x.split(".")[0] for x in notok} | set(miss)):
                    rerun.setdefault(h, []).append(rid)
                continue
            if miss:
                table.append((rid, "RUN", " ".join(miss)))
                for h in miss:
                    need.setdefault(h, []).append(rid)
                continue
            problems = sorted({p for hn in scs for p in R.marker_problems(scen[hn], dev_ids)})
        if problems:
            table.append((rid, "MARKER", "; ".join(problems)[:300]))
        elif rid in listed:
            table.append((rid, "PROMOTE", ""))
        else:
            table.append((rid, "REVIEW", ", ".join(f"{h}.{n}" for h, n in scs)[:300]))
    order = ["PROMOTE", "REVIEW", "RUN", "FAIL", "MARKER", "NOSCN", "BELOW_L2"]
    for cls in order:
        for rid, c, msg in table:
            if c == cls:
                print(f"{rid:<10} {c:<8} {msg}")
    print()
    print("  ".join(f"{cls} {sum(1 for _, c, _ in table if c == cls)}" for cls in order), f"  (window {hours:g}h, {len(ran)} harnesses run)")
    by_cost = sorted(need.items(), key=lambda kv: -len(kv[1]))
    (Q / "needed_harnesses.txt").write_text("".join(f"{h}\n" for h, _ in by_cost))
    # everything a fresh build must (re)run: unrun harnesses plus the harnesses of failing rows; PERF runs need a quiet machine
    both = {}
    for d in (need, rerun):
        for h, v in d.items():
            both.setdefault(h, set()).update(v)
    cyc = [h for h, v in sorted(both.items(), key=lambda kv: -len(kv[1])) if h not in ("l2_perf", "perf_smoke")]
    (Q / "cycle_harnesses.txt").write_text("".join(f"{h}\n" for h in cyc))
    if by_cost:
        print("needed harnesses (rows unblocked): " + ", ".join(f"{h} ({len(v)})" for h, v in by_cost))
    if out_json:
        Path(out_json).write_text(json.dumps([{"row": a, "class": b, "detail": c} for a, b, c in table], indent=1))
    if "--apply" in argv and any(c == "PROMOTE" for _, c, _ in table):
        tmp = Q / "pipeline_merged"
        tmp.mkdir(exist_ok=True)
        args = []
        for h, t in texts.items():                    # merged view: newest full text + one line per newest scenario result
            lines = [f"  {n}: {'ok' if ok else '1 mismatch(es)'}" for (hh, n), ok in res.items() if hh == h]
            lines += [f"  {n}: ok" for hh, n in sorted(helper) if hh == h]   # helper functions credited through an own entry
            (tmp / f"{h}.out").write_text(t + "\n" + "\n".join(lines) + "\n")
            args.append(f"{h}:{tmp / (h + '.out')}")
        p = subprocess.run([sys.executable, str(Path(__file__).with_name("raise_l3.py")), "--apply", *args], capture_output=True, text=True)
        print("\n".join(line for line in p.stdout.split("\n") if "PROMOTE" in line or "promotable" in line))


if __name__ == "__main__":
    main()
