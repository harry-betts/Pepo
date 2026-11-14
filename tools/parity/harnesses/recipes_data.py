"""Recipes: the 26.3 datapack recipes (byte-identical to the jar's data/, checked by registry harnesses) parsed in
Python with vanilla defaults vs the generated pumpkin-data recipe tables (canonical lines, multiset compare).
Covers shaped, shapeless, transmute, cooking (4 kinds), stonecutting, smithing; result components are ignored."""
import collections
import glob
import json
import struct
import subprocess
import sys

NAME = "recipes_data"
AREA = "recipes (pumpkin-data generated/recipes.rs)"

COOK_DEFAULT = {"smelting": 200, "blasting": 100, "smoking": 100, "campfire_cooking": 100}


def ing(x):
    if isinstance(x, list):
        v = sorted(ing(i) for i in x)
        return v[0] if len(v) == 1 else ",".join(v)
    return x


def res(r):
    if isinstance(r, str):
        return f"{r}x1"
    return f"{r.get('id', '?')}x{r.get('count', 1)}"


def shrink(rows):
    """Vanilla `ShapedRecipePattern.shrink`: drop blank outer rows/columns (matching never depends on that padding)."""
    rows = list(rows)
    used = [i for i, r in enumerate(rows) if r.strip(" ")]
    rows = rows[used[0]:used[-1] + 1]
    cols = [c for r in rows for c, ch in enumerate(r) if ch != " "]
    lo, hi = min(cols), max(cols)
    return [r[lo:hi + 1] for r in rows]


def f32bits(x):
    return f"{struct.unpack('>I', struct.pack('>f', x))[0]:08x}"


def run(lab, fresh, show):
    base = lab.ROOT / "assets/datapack/data/minecraft/recipe"
    want = collections.Counter()
    for f in sorted(glob.glob(str(base / "**/*.json"), recursive=True)):
        d = json.load(open(f))
        t = d["type"].removeprefix("minecraft:")
        rid = "minecraft:" + f[len(str(base)) + 1:-5]
        if t == "crafting_shaped":
            k = sorted(f"{c}={ing(v)}" for c, v in d["key"].items())
            want[f"shaped|{d.get('group', '')}|{d.get('category', 'misc')}|{str(d.get('show_notification', True)).lower()}|{'/'.join(shrink(d['pattern']))}|{';'.join(k)}|{res(d['result'])}"] += 1
        elif t == "crafting_shapeless":
            want[f"shapeless|{d.get('group', '')}|{d.get('category', 'misc')}|{';'.join(sorted(ing(i) for i in d['ingredients']))}|{res(d['result'])}"] += 1
        elif t == "crafting_transmute" and not f.endswith("/map_cloning.json"):
            want[f"transmute|{d.get('group', '')}|{d.get('category', 'misc')}|{ing(d['input'])}|{ing(d['material'])}|{res(d['result'])}"] += 1
        elif t == "crafting_decorated_pot":
            want[f"decorated_pot|{d.get('category', 'misc')}"] += 1
        elif t in COOK_DEFAULT:
            want[f"{t}|{rid}|{d.get('group', '')}|{d.get('category', 'misc')}|{ing(d['ingredient'])}|{d.get('cookingtime', COOK_DEFAULT[t])}|{f32bits(d.get('experience', 0.0))}|{res(d['result'])}"] += 1
        elif t == "stonecutting":
            want[f"stonecutting|{d.get('group', '')}|{ing(d['ingredient'])}|{res(d['result'])}"] += 1
        elif t == "smithing_trim":
            want[f"smithing_trim|{ing(d['template'])}|{ing(d['base'])}|{ing(d['addition'])}|{d['pattern']}"] += 1
        elif t == "smithing_transform":
            want[f"smithing_transform|{ing(d['template'])}|{ing(d['base'])}|{ing(d['addition'])}|{res(d['result'])}"] += 1
        elif t.startswith("crafting_special") or t in ("crafting_dye", "crafting_imbue") or f.endswith("/map_cloning.json"):
            kind = {"crafting_special_bannerduplicate": "BannerDuplicate", "crafting_special_bookcloning": "BookCloning",
                    "crafting_special_firework_rocket": "FireworkRocket", "crafting_special_firework_star": "FireworkStar",
                    "crafting_special_firework_star_fade": "FireworkStarFade", "crafting_special_mapextending": "MapExtending",
                    "crafting_special_repairitem": "RepairItem", "crafting_special_shielddecoration": "ShieldDecoration",
                    "crafting_dye": "Dye", "crafting_imbue": "Imbue", "crafting_transmute": "MapCloning"}[t]
            ings = []
            for k, v in d.items():
                if k in ("type", "category", "group", "result", "material_count", "add_material_count_to_result"):
                    continue
                if k == "shapes":
                    ings += [f"shapes/{a}={ing(b)}" for a, b in v.items()]
                else:
                    ings.append(f"{k}={ing(v)}")
            mc = d.get("material_count")
            mcs = f"Some(({mc['min']}, {mc['max']}))" if mc else "None"
            r = d.get("result", {})
            want[f"special|{kind}|{d.get('group', '')}|{';'.join(sorted(ings))}|{res(r) if 'id' in r else '-'}|{mcs}|{str(d.get('add_material_count_to_result', False)).lower()}"] += 1
        # brewing recipes are handled by potion_brewing (not compared here)
    r = subprocess.run([str(lab.probe_binary()), "recipes"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(r.stderr[-2000:])
    have = collections.Counter(r.stdout.splitlines())
    bad = 0
    for k in sorted(set(want) | set(have)):
        if want[k] != have[k]:
            bad += 1
            if bad <= show * 3:
                print(f"  vanilla x{want[k]} pumpkin x{have[k]}: {k[:230]}")
    return {"cases": sum(want.values()), "mismatches": bad}
