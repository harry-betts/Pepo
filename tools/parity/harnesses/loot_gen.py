"""Loot generation vs vanilla for fixed seeds: every chest/* table (chest context) and every blocks/* table
(block context, with no tool, a diamond pickaxe and shears) through vanilla LootTable.getRandomItems and
Pumpkin's generate_loot_from_handle. Stacks (id, count, component patch) are compared in order, numbers with
float tolerance. Entity/fishing/gift/... contexts are not covered yet."""
import glob
import json
import struct
import subprocess
import sys

NAME = "loot_gen"
AREA = "loot table evaluation (pumpkin-core world/loot)"

TOOLS = ["", ":diamond_pickaxe", ":shears"]


def corpus():
    base = "assets/datapack/data/minecraft/loot_table/"
    out = []
    for f in sorted(glob.glob(base + "chests/**/*.json", recursive=True)):
        t = f[len(base):-5]
        for s in (1, 2, 3):
            out.append(f"{t} {s} chest")
    for f in sorted(glob.glob(base + "blocks/*.json")):
        t = f[len(base):-5]
        for s in (1, 2):
            for tool in TOOLS:
                out.append(f"{t} {s} block:{t[7:]}{tool}")
    for mode in ("all", "empty", "name", "exclude_name", "both"):
        out.append(f"blocks/chest 1 block:chest {mode}")
    return out


def norm(stacks):
    out = []
    for s in stacks:
        if not isinstance(s, dict):
            s = {"id": "ERR", "count": 0}
        comps = s.get("components") or {}
        out.append((s["id"], s["count"], comps))
    return out


def run(lab, fresh, show):
    sys.path.insert(0, str(lab.PARITY / "harnesses"))
    from registry_items import cmp
    lines = corpus()
    path = lab.LOCAL / "corpus" / "loot_gen.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n")
    v = lab.run_oracle("LootOracle", path, cache=not fresh).splitlines()
    p = lab.run_probe("loot", path).splitlines()
    if len(v) != len(lines) or len(p) != len(lines):
        raise SystemExit(f"loot result count mismatch: corpus={len(lines)}, vanilla={len(v)}, pumpkin={len(p)}")
    bad = skipped = 0
    bytable = {}
    for a, b in zip(v, p):
        ka, ja = a.split("|", 1)
        kb, jb = b.split("|", 1)
        try:
            ja_ = json.loads(ja.replace(",]", "]")) if not ja.startswith("ERR") else None
            jb_ = json.loads(jb.replace(",]", "]")) if not jb.startswith("ERR") else None
        except Exception as e:  # noqa
            ja_ = jb_ = None
        if ka != kb:
            raise SystemExit(f"loot result case mismatch: {ka!r} vs {kb!r}")
        if ja.startswith("ERR") and len(ka.split()) <= 3:
            skipped += 1               # vanilla fixture limitation (no real level), not comparable
            continue
        if ja_ is None or jb_ is None:
            bad += 1
            bytable.setdefault(ka.split(" ")[0], []).append((ka, ja[:150], jb[:150]))
            continue
        x, y = norm(ja_), norm(jb_)
        out = []
        if len(x) != len(y):
            out.append(f"stack count {len(x)} vs {len(y)}")
        else:
            for i, (s, t) in enumerate(zip(x, y)):
                if s[0] != t[0] or s[1] != t[1]:
                    out.append(f"#{i} {s[0]}x{s[1]} vs {t[0]}x{t[1]}")
                else:
                    cmp(s[2], t[2], f"#{i}:{s[0]}", out)
        if out:
            bad += 1
            bytable.setdefault(ka.split(" ")[0], []).append((ka, out[:2], None))
    shown = 0
    for t, l in sorted(bytable.items()):
        shown += 1
        if shown <= show * 5:
            print(f"  {t}: {len(l)} cases bad, e.g. {l[0]}")
    print(f"  {len(bytable)} tables with mismatches; {skipped} cases skipped (vanilla fixture error)")
    return {"cases": len(lines), "mismatches": bad}
