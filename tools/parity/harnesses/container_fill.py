"""Container loot filling (MENU-06): vanilla LootTable.fill(container, params, seed) against Pumpkin's
fill_chest_inventory_handle for every chests/* table and several container sizes (27 chest/barrel/shulker, 54 double
chest, 9 dispenser/dropper, 5 hopper), seeds, and pre-occupied slots. The slot shuffle and stack splitting draw from the same
random stream as the loot roll (vanilla LootContext.getRandom). Stacks are compared with the loot_gen tolerance rules."""
import glob
import json
import sys

NAME = "container_fill"
AREA = "container loot fill (pumpkin-core world/loot fill_chest_inventory_handle)"

SIZES = [27, 54, 9, 5]


def corpus():
    base = "assets/datapack/data/minecraft/loot_table/"
    out = []
    for f in sorted(glob.glob(base + "chests/**/*.json", recursive=True)):
        t = f[len(base):-5]
        for s in (1, 2, 3, -7, 123456789012):
            for size in SIZES:
                out.append(f"{t} {s} fill:{size}")
        for s in (4, 5):
            out.append(f"{t} {s} fill:27:0:stone:5:dirt:26:apple")
            out.append(f"{t} {s} fill:9:1:stone:2:dirt:3:apple:4:cobblestone")
            out.append(f"{t} {s} fill:5:0:stone:1:dirt:2:apple:3:cobblestone:4:stick")  # full: over-fill
    return out


def norm_comps(c):
    """Codec default encoding: vanilla omits suspicious_stew effect `duration` when it is the default 160."""
    c = dict(c or {})
    eff = c.get("minecraft:suspicious_stew_effects")
    if isinstance(eff, list):
        c["minecraft:suspicious_stew_effects"] = [dict(e, duration=e.get("duration", 160)) for e in eff]
    return c


def run(lab, fresh, show):
    sys.path.insert(0, str(lab.PARITY / "harnesses"))
    from registry_items import cmp
    lines = corpus()
    path = lab.LOCAL / "corpus" / "container_fill.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n")
    v = lab.run_oracle("LootOracle", path, cache=not fresh).splitlines()
    p = lab.run_probe("loot", path).splitlines()
    known = set(lines)
    v = [x for x in v if x.split("|", 1)[0] in known]  # vanilla logs "Tried to over-fill a container" to stdout
    p = [x for x in p if x.split("|", 1)[0] in known]
    if len(v) != len(lines) or len(p) != len(lines):
        raise SystemExit(f"result count mismatch: corpus={len(lines)}, vanilla={len(v)}, pumpkin={len(p)}")
    bad = skipped = 0
    shown = 0
    for a, b in zip(v, p):
        ka, ja = a.split("|", 1)
        kb, jb = b.split("|", 1)
        if ka != kb:
            raise SystemExit(f"case mismatch {ka!r} {kb!r}")
        if ja.startswith("ERR"):
            skipped += 1  # vanilla fixture limitation (no real level: exploration_map / structure checks), as in loot_gen
            continue
        out = []
        try:
            x = json.loads(ja.replace(",]", "]"))
            y = json.loads(jb.replace(",]", "]"))
        except Exception:
            x = y = None
            out.append(f"unparsable/ERR: {ja[:120]} | {jb[:120]}")
        if x is not None:
            xs = {s: st for s, st in x}
            ys = {s: st for s, st in y}
            if sorted(xs) != sorted(ys):
                out.append(f"slots {sorted(xs)} vs {sorted(ys)}")
            else:
                for s in sorted(xs):
                    sa, sb = xs[s], ys[s]
                    if sa["id"] != sb["id"] or sa["count"] != sb["count"]:
                        out.append(f"slot {s}: {sa['id']}x{sa['count']} vs {sb['id']}x{sb['count']}")
                    else:
                        cmp(norm_comps(sa.get("components")), norm_comps(sb.get("components")), f"slot {s}:{sa['id']}", out)
        if out:
            bad += 1
            shown += 1
            if shown <= show * 5:
                print(f"  {ka}: {out[:2]}")
    print(f"  {skipped} cases skipped (vanilla fixture error)")
    return {"cases": len(lines), "mismatches": bad}
