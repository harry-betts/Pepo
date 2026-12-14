#!/usr/bin/env python3
"""python3 tools/parity/raise_l3.py [--apply] harness:results.txt [harness:results.txt ...]

Promote L2 rows to L3 (Complete) when ALL of the following hold (STRATEGY.md "L3"):
  (a) every scenario whose docstring head names the row is `ok` in the supplied result files (a harness whose result
      file is not supplied makes the row "no evidence", never a promotion; `ok, N known open` counts as ok because of (b));
  (b) every `known=` / `event_known=` marker on those scenarios cites a recorded deviation: the marker text starts with
      `D<n>:` and `[D<n>]` exists in docs/parity/DEVIATIONS.md.  A marker that starts with `B<n>:` (a real bug listed in
      docs/parity/L3_BLOCKERS.md), an uncited marker or an unresolvable marker expression blocks the row;
  (c) the row is listed in docs/parity/l3_rows.json, i.e. someone verified by reading the AREA_CATALOG description
      against what the naming scenarios compare that the scenarios cover the row's WHOLE scope.
Rows listed in l3_rows.json that are not L2 (already L3, or lower) are reported and left alone.  Without --apply nothing is
written (dry run).  With --apply the catalog row becomes `Complete | L3` with an evidence note, and a group row's level is
recomputed from its sub-rows.  The summary sentence at the end of AREA_CATALOG.md is NOT touched (run area_count.py).

Marker extraction is static (ast): constants, module-level names (also `from harness import *`), local names and tuples or
conditional expressions are resolved to their string leaves.  Every leaf of 30+ characters must cite a D/B id; of an
`event_known=(substring, reason)` pair (or list of pairs) only the reason is a marker.
Options: --list prints every L2 row with its class (eligible / listed-but-blocked / not listed) without needing results.
"""
import ast
import datetime
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from area_count import CATALOG, load_rows  # noqa: E402

HARN = ROOT / "tools" / "parity" / "harnesses"
DEVS = ROOT / "docs" / "parity" / "DEVIATIONS.md"
LISTED = ROOT / "docs" / "parity" / "l3_rows.json"
CITE = re.compile(r"^\s*([DB])(\d+):")
CHECK = re.compile(r"^  CHECK FAILED: (\w+)")
ROWRE = re.compile(r"([A-Z]{3,6})-(\d+[a-z]?(?:[/,]\s*\d*[a-z]*)*)")
_mod_cache = {}


def _module(h):
    """-> (tree, {name: [str leaves of every assignment to that name]}) for harness h (follows `from x import ...`)."""
    if h in _mod_cache:
        return _mod_cache[h]
    path = HARN / f"{h}.py"
    tree = ast.parse(path.read_text())
    names = {}
    _mod_cache[h] = (tree, names)
    for n in ast.walk(tree):
        if isinstance(n, ast.Assign):
            for t in n.targets:
                if isinstance(t, ast.Name):
                    names.setdefault(t.id, []).extend(_leaves(n.value, names, h, set()))
    for n in tree.body:
        if isinstance(n, ast.ImportFrom) and n.module and (HARN / f"{n.module}.py").exists() and n.module != h:
            other = _module(n.module)[1]
            for a in n.names:
                if a.name == "*":
                    for k, v in other.items():
                        names.setdefault(k, v)
                elif a.name in other:
                    names.setdefault(a.asname or a.name, other[a.name])
    return _mod_cache[h]


def _leaves(node, names, h, seen):
    """String leaves of an expression (constants, names, tuples, conditionals, concatenations, %-format)."""
    if isinstance(node, ast.Constant):
        return [node.value] if isinstance(node.value, str) else []
    if isinstance(node, ast.Name):
        if node.id in seen:
            return []
        return list(names.get(node.id, [])) if node.id in names else [f"<unresolved {node.id}>"]
    if isinstance(node, (ast.Tuple, ast.List)):
        return [x for e in node.elts for x in _leaves(e, names, h, seen)]
    if isinstance(node, ast.IfExp):
        return _leaves(node.body, names, h, seen) + _leaves(node.orelse, names, h, seen)
    if isinstance(node, ast.BoolOp):
        return [x for v in node.values for x in _leaves(v, names, h, seen)]
    if isinstance(node, ast.BinOp):
        return _leaves(node.left, names, h, seen) + (_leaves(node.right, names, h, seen) if isinstance(node.op, ast.Add) else [])
    if isinstance(node, ast.JoinedStr):
        return ["".join(v.value for v in node.values if isinstance(v, ast.Constant))]
    if isinstance(node, ast.Call) or isinstance(node, ast.Attribute):
        return [f"<unresolved {ast.unparse(node)[:40]}>"]
    return []


def _reasons(node, arg):
    """The expressions of a marker argument that must cite a deviation.  `event_known` is `(substring, reason)` or a
    list of such pairs (live_lib.Scenario.watch): the substring only selects event mismatches, the reason is the marker.
    Anything else (a name, a call, `known=`) is checked whole."""
    if arg != "event_known" or not isinstance(node, (ast.Tuple, ast.List)):
        return [node]
    pair = lambda n: isinstance(n, ast.Tuple) and len(n.elts) == 2 and not isinstance(n.elts[0], (ast.Tuple, ast.List))  # noqa: E731
    if pair(node):
        return [node.elts[1]]
    if node.elts and all(pair(e) for e in node.elts):
        return [e.elts[1] for e in node.elts]
    return [node]


def scenarios(h):
    """-> {scenario: (docstring, [(kwarg, [leaves])])} for one harness (markers = non-empty known/event_known arguments)."""
    tree, names = _module(h)
    out = {}
    for fn in ast.walk(tree):
        if not isinstance(fn, ast.FunctionDef):
            continue
        marks = []
        for c in ast.walk(fn):
            if isinstance(c, ast.Call):
                for kw in c.keywords:
                    if kw.arg in ("known", "event_known"):
                        lv = [x for v in _reasons(kw.value, kw.arg) for x in _leaves(v, names, h, set()) if x.strip()]
                        if lv:
                            marks.append((kw.arg, lv))
        out[fn.name] = (ast.get_docstring(fn) or "", marks)
    return out


def rows_named(doc):
    head = doc.split(":")[0].split(". ")[0]
    ids = []
    for pre, rest in ROWRE.findall(head):
        for part in re.split(r"[/,\s]+", rest):
            if part:
                ids.append(f"{pre}-{part}")
    return ids


def marker_problems(marks, dev_ids):
    """-> list of problem strings for one scenario's markers (empty = every marker cites a recorded deviation)."""
    bad = []
    for kw, leaves in marks:
        for leaf in leaves:
            if leaf.startswith("<unresolved"):
                bad.append(f"{kw} unresolvable ({leaf})")
                continue
            m = CITE.match(leaf)
            if m and m.group(1) == "B":
                bad.append(f"blocker B{m.group(2)}")
            elif m and f"D{m.group(2)}" not in dev_ids:
                bad.append(f"D{m.group(2)} is not in DEVIATIONS.md")
            elif not m and len(leaf) >= 30:
                bad.append(f"uncited marker: {leaf[:50]}")
    return sorted(set(bad))


_texts = {}
OWN = ROOT / "docs" / "parity" / "own_harness_rows.json"


def own_spec():
    """row -> [(harness, regex|None)] from own_harness_rows.json (whole-corpus harnesses)."""
    out = {}
    if OWN.exists():
        for row, spec in json.loads(OWN.read_text()).items():
            if row.startswith("_"):
                continue
            pairs = spec if spec and isinstance(spec[0], list) else [spec]
            out[row] = [(p[0], p[1] if len(p) > 1 else None) for p in pairs]
    return out


def own_pass(h, rx):
    """-> (ok, description): same evidence rules as raise_l2.own_pass (0 mismatches, or the matching cases/segments clean)."""
    t = _texts[h]
    if not rx:
        m = re.findall(r"^\[" + re.escape(h) + r"\] (\d+) cases, (\d+) mismatches", t, re.M)
        return (bool(m) and int(m[-1][1]) == 0), f"`{h}` 0 mismatches"
    cases = [(m.group(1), m.group(2)) for m in re.finditer(r"^  (\w+): (.*)$", t, re.M)
             if re.search(rx, m.group(1)) and ("mismatch" in m.group(2) or m.group(2).startswith(("ok", "no ")))]
    if cases:
        return all(c[1].startswith("ok") for c in cases), f"`{h}` {', '.join(c[0] for c in cases)}"
    segs = [m.group(0) for m in re.finditer(rx + r":?[ \t]([^;\n]*)", t)]
    if segs:
        bad = any(re.search(r"[1-9]\d* DIFF|FAIL|MISMATCH", x) for x in segs)
        return not bad, f"`{h}` `{rx}`"
    return False, f"`{h}` `{rx}` (no evidence)"


def own_marker_problems(h, dev_ids):
    """Documented-difference tables of an own harness (DOCUMENTED / L2_DOCUMENTED / KNOWN dicts, also those of the
    harnesses it imports) must cite `Dn:` / `Dn` of DEVIATIONS.md in every reason; a `Bn` or uncited reason blocks."""
    import importlib
    sys.path[:0] = [str(HARN), str(HARN.parent)]
    bad = []
    try:
        seen, todo = set(), [h]
        while todo:
            hh = todo.pop()
            if hh in seen:
                continue
            seen.add(hh)
            m = importlib.import_module(hh)
            for nm in ("DOCUMENTED", "L2_DOCUMENTED", "KNOWN"):
                d = getattr(m, nm, None)
                if isinstance(d, dict):
                    for k, v in d.items():
                        v = v if isinstance(v, str) else str(v)
                        ids = re.findall(r"\b([DB])(\d+)\b", v)
                        if not ids:
                            bad.append(f"{hh}.{nm}[{k}] uncited")
                        for kind, n in ids:
                            if kind == "B":
                                bad.append(f"{hh}.{nm}[{k}] blocker B{n}")
                            elif f"D{n}" not in dev_ids:
                                bad.append(f"{hh}.{nm}[{k}] D{n} not in DEVIATIONS.md")
            for dep in ("server_ops",):
                if hasattr(m, "so") or "server_ops" in getattr(m, "__dict__", {}):
                    todo.append(dep)
    except Exception as e:  # noqa: BLE001
        bad.append(f"{h}: cannot inspect ({e})")
    return sorted(set(bad))


def parse_results(args):
    res, harnesses = {}, set()
    for a in args:
        h, f = a.split(":", 1)
        harnesses.add(h)
        _texts[h] = Path(f).read_text()
        for line in Path(f).read_text().split("\n"):
            m = re.match(r"  (\w+): (.*)$", line.rstrip())
            if m and ("mismatch" in m.group(2) or m.group(2).startswith("ok")):
                res[(h, m.group(1))] = m.group(2).startswith("ok")
            m = CHECK.match(line)
            if m:                                     # a failed `check_traces` envelope of that scenario (printed after its `ok` line)
                res[(h, m.group(1))] = False
    return res, harnesses


def main():
    argv = sys.argv[1:]
    apply = "--apply" in argv
    show = "--list" in argv
    argv = [a for a in argv if not a.startswith("--")]
    dev_ids = set(re.findall(r"\[(D\d+)\]", DEVS.read_text()))
    listed = json.loads(LISTED.read_text())["rows"] if LISTED.exists() else {}
    res, harnesses = parse_results(argv)
    named = {}
    scen = {}
    for f in sorted(HARN.glob("*.py")):
        h = f.stem
        try:
            sc = scenarios(h)
        except SyntaxError:
            continue
        for name, (doc, marks) in sc.items():
            scen[(h, name)] = marks
            for rid in rows_named(doc):
                named.setdefault(rid, []).append((h, name))
    text = CATALOG.read_text()
    rows, groups = load_rows(text)
    byid = {r["id"]: r for r in rows}
    cat = text.split("\n")
    n_up, report = 0, []
    for rid, why in listed.items():
        r = byid.get(rid)
        if r is None:
            report.append((rid, "unknown row"))
            continue
        if r["level"] != "L2":
            report.append((rid, f"is {r['level']}, not L2"))
            continue
        scs = named.get(rid, [])
        own = own_spec().get(rid)
        if not scs and own:
            miss = [h for h, _ in own if h not in harnesses]
            if miss:
                report.append((rid, "markers ok, results not supplied" if show else "no result file for " + ", ".join(miss)))
                continue
            results = [own_pass(h, rx) for h, rx in own]
            if not all(o for o, _ in results):
                report.append((rid, "own evidence not ok: " + "; ".join(d for o, d in results if not o)))
                continue
            problems = sorted({p for h, _ in own for p in own_marker_problems(h, dev_ids)})
            if problems:
                report.append((rid, "BLOCKED " + "; ".join(problems[:4])))
                continue
            ev = ", ".join(d for _, d in results)
            note = (f"L3 {ev}: whole-corpus evidence at 0 mismatches, full row scope covered (docs/parity/l3_rows.json), every documented "
                    f"difference cites a DEVIATIONS.md id ({datetime.date.today().isoformat()}). Previous: ")
            report.append((rid, "PROMOTE " + ev))
            if apply:
                for i, line in enumerate(cat):
                    c = [x.strip() for x in line.split("|")]
                    if len(c) > 5 and c[1] == rid and c[4] == "L2":
                        cat[i] = f"| {rid} | {c[2]} | Complete | L3 | {note}{c[5]} |"
                        n_up += 1
            continue
        if not scs:
            report.append((rid, "no naming scenario"))
            continue
        missing = [f"{h}.{n}" for h, n in scs if h not in harnesses]
        if missing and not show:
            report.append((rid, "no result file for " + ", ".join(missing)))
            continue
        if show and missing:
            problems = [p for hn in scs for p in marker_problems(scen[hn], dev_ids)]
            report.append((rid, "markers ok, results not supplied" if not problems else "BLOCKED " + "; ".join(sorted(set(problems)))))
            continue
        notok = [f"{h}.{n}" for h, n in scs if res.get((h, n)) is not True]
        if notok:
            report.append((rid, "scenario not ok: " + ", ".join(notok)))
            continue
        problems = sorted({p for hn in scs for p in marker_problems(scen[hn], dev_ids)})
        if problems:
            report.append((rid, "BLOCKED " + "; ".join(problems)))
            continue
        cited = sorted({m.group(1) + m.group(2) for hn in scs for _, lv in scen[hn] for x in lv for m in [CITE.match(x)] if m},
                       key=lambda s: int(s[1:]))
        ev = ", ".join(f"`{h}` `{n}`" for h, n in scs)
        note = (f"L3 {ev}: every scenario passes, full row scope covered (docs/parity/l3_rows.json), "
                f"{'tolerated differences cite ' + ', '.join(cited) + ' in DEVIATIONS.md' if cited else 'no tolerated marker'} "
                f"({datetime.date.today().isoformat()}). Previous: ")
        report.append((rid, "PROMOTE " + ev))
        if apply:
            for i, line in enumerate(cat):
                c = [x.strip() for x in line.split("|")]
                if len(c) > 5 and c[1] == rid and c[4] == "L2":
                    cat[i] = f"| {rid} | {c[2]} | Complete | L3 | {note}{c[5]} |"
                    n_up += 1
    if apply and n_up:
        from area_count import LEVELS
        subs = []
        for line in cat:
            c = [x.strip() for x in line.split("|")]
            if len(c) > 5 and c[3] != "Group" and re.match(r"^[A-Z]+-\d+[a-z]$", c[1]):
                subs.append((c[1], c[4]))
        for i, line in enumerate(cat):
            c = [x.strip() for x in line.split("|")]
            if len(c) > 5 and c[3] == "Group":
                kids = [lv for rid, lv in subs if re.fullmatch(re.escape(c[1]) + r"[a-z]", rid) and lv in LEVELS]
                if kids:
                    lowest = min(kids, key=LEVELS.index)
                    if lowest != c[4]:
                        cat[i] = f"| {c[1]} | {c[2]} | Group | {lowest} | {c[5]} |"
        CATALOG.write_text("\n".join(cat))
    for rid, msg in report:
        print(f"{rid:<10} {msg}")
    prom = sum(1 for _, m in report if m.startswith("PROMOTE"))
    print(f"\n{prom} promotable of {len(listed)} listed rows" + (f"; {n_up} catalog rows rewritten" if apply else " (dry run, use --apply)"))
    if show:
        l2 = [r for r in rows if r["level"] == "L2"]
        print(f"{len(l2)} L2 rows, {sum(1 for r in l2 if r['id'] in listed)} listed in l3_rows.json")


if __name__ == "__main__":
    main()
