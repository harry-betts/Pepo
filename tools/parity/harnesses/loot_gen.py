"""Loot generation vs vanilla: every chest/* table (chest context) and every blocks/* table (block context, with no
tool, a diamond pickaxe and shears, and with an explosion radius: `survives_explosion` / `explosion_decay`) through
vanilla LootTable.getRandomItems and Pumpkin's generator; every other built-in table (archaeology, entities, gameplay,
shearing, ...) in a chest context (no entity, so entity/killer conditions take their absent-parameter branch).
Two random sources: an explicit seed (`getRandomItems(params, seed)`, LegacyRandomSource) and the server's
RandomSequences (`seq<worldSeed>x3`: no seed, so the table's `random_sequence` stream; three consecutive draws from
a fresh RandomSequences, the stream advancing between them; also through `LootTable.fill`).
Stacks (id, count, component patch) are compared in order, numbers with float tolerance. Not covered here: tables that
need a live level in the vanilla fixture (`exploration_map`, `location_check`: skipped, counted), real entity/killer
contexts (explosion_world compares mob loot in a live world)."""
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
    blocks = sorted(glob.glob(base + "blocks/*.json"))
    for f in blocks:                                     # explosion radius (BLOCK/MOB/TNT decay)
        t = f[len(base):-5]
        for s, radius in ((1, "2.0"), (2, "4.0"), (3, "8.0"), (4, "1.0"), (5, "0.5")):
            out.append(f"{t} {s} block:{t[7:]}:-:{radius}")
    other = sorted(f for f in glob.glob(base + "**/*.json", recursive=True) if not f[len(base):].startswith(("blocks/", "chests/")))
    for f in other:
        t = f[len(base):-5]
        for s in (1, 2, 3):
            out.append(f"{t} {s} chest")
    # random sequences (vanilla default: no seed), world seeds as in the harness worlds
    for ws in (4242, -4172144997902289642):
        for f in sorted(glob.glob(base + "chests/**/*.json", recursive=True)) + other:
            t = f[len(base):-5]
            out.append(f"{t} seq{ws}x3 chest")
        for f in blocks:
            t = f[len(base):-5]
            for tool in TOOLS:
                out.append(f"{t} seq{ws}x3 block:{t[7:]}{tool}")
            out.append(f"{t} seq{ws}x3 block:{t[7:]}:-:4.0")
    for f in sorted(glob.glob(base + "chests/**/*.json", recursive=True)):
        t = f[len(base):-5]
        out.append(f"{t} 7 fill:27")
        out.append(f"{t} seq4242x3 fill:27")
        out.append(f"{t} seq4242x2 fill:27:0:stone:5:dirt:26:stone")
    return out


def norm(stacks):
    out = []
    for s in stacks:
        if isinstance(s, list) and len(s) == 2 and isinstance(s[1], dict):      # fill: [slot, stack]
            s = dict(s[1], id=f"slot{s[0]}:{s[1].get('id')}")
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
