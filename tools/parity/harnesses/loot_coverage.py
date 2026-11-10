"""Loot table coverage: which loot function / condition / entry / number provider types used by the 26.3 loot
tables and predicates are understood by pumpkin-util's loot parser (unknown ones are silently dropped there).
Static check: mismatches = number of distinct unsupported types; each is printed with its usage count."""
import collections
import glob
import json
import re

NAME = "loot_coverage"
AREA = "loot tables (pumpkin-util loot_table/parser.rs)"


def run(lab, fresh, show):
    base = lab.ROOT / "assets/datapack/data/minecraft"
    fn, cond, ent = collections.Counter(), collections.Counter(), collections.Counter()

    def walk(o):
        if isinstance(o, dict):
            for k, v in o.items():
                if k in ("modifier", "modifiers", "functions"):
                    for x in (v if isinstance(v, list) else [v]):
                        if isinstance(x, dict) and "type" in x:
                            fn[x["type"].removeprefix("minecraft:")] += 1
                elif k in ("conditions", "terms", "condition", "term"):
                    for x in (v if isinstance(v, list) else [v]):
                        if isinstance(x, dict) and "type" in x:
                            cond[x["type"].removeprefix("minecraft:")] += 1
                        elif isinstance(x, str):
                            cond["<predicate ref>"] += 1
                elif k in ("entries", "children"):
                    for x in v:
                        if isinstance(x, dict) and "type" in x:
                            ent[x["type"].removeprefix("minecraft:")] += 1
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)

    for f in glob.glob(str(base / "loot_table/**/*.json"), recursive=True) + glob.glob(str(base / "predicate/**/*.json"), recursive=True):
        walk(json.load(open(f)))
    src = (lab.ROOT / "crates/pumpkin-util/src/loot_table/parser.rs").read_text()
    src += (lab.ROOT / "crates/pumpkin-core/src/world/loot/raw.rs").read_text()
    known = set(re.findall(r'"([a-z_/]+)"', src))
    bad = 0
    for name, c in (("function", fn), ("condition", cond), ("entry", ent)):
        for k, n in sorted(c.items(), key=lambda x: -x[1]):
            if k.startswith("<"):
                continue
            if k not in known:
                bad += 1
                print(f"  unsupported loot {name} '{k}' used {n}x (silently dropped)")
    return {"cases": sum(fn.values()) + sum(cond.values()) + sum(ent.values()), "mismatches": bad}
