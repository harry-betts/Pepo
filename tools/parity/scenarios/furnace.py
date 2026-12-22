"""ITEM-09: furnace / blast furnace / smoker / campfire ticking, fuel, recipes, cooldown, sided hopper rules.

Every instance holds up to 7 cooking block entities in a row (x = ox + 1 + 2*i). The harness compares the COMPLETE saved
block-entity tag of furnaces/smokers/blast furnaces/campfires (timers, items with components, RecipesUsed, campfire cooking
arrays) plus all block states (the `lit` property), so this corpus covers `cooking_time_spent`, `cooking_total_time`,
`lit_time_remaining`, `lit_total_time`, recipe selection, fuels (every item that carries the vanilla `cooking_fuel` component,
enumerated from the real jar by `oracle/CookingFuelOracle.java`), output stacking, cool-down and hopper rules.

Item entities (campfire pop-out, furnace-break XP orbs) are random in position/velocity: instead of comparing entities the
scenarios turn their existence/value into gold blocks with `execute if entity ... run setblock` (see `entity_marks`).
"""
import json
import math
import os
import subprocess
import zipfile
from pathlib import Path

KINDS = ("furnace", "blast_furnace", "smoker")
FAST = {"furnace": 1, "blast_furnace": 2, "smoker": 2}   # data/minecraft/predicate/block/fast_cooking
RECIPE_TYPE = {"furnace": "minecraft:smelting", "blast_furnace": "minecraft:blasting", "smoker": "minecraft:smoking",
               "campfire": "minecraft:campfire_cooking"}


def _jar():
    return Path(os.environ.get("PUMPKIN_MC_JAR", os.path.expanduser("~/.cache/pumpkin-mc/versions/26.4.1/26.4.1.jar")))


_DATA = {}


def jar_data():
    """-> (recipes {type: [(id, ingredient items, result id, time, xp)]}, fuels [item names])"""
    if _DATA:
        return _DATA["r"], _DATA["f"]
    z = zipfile.ZipFile(_jar())
    tags = {}

    def tag(name):
        if name not in tags:
            j = json.loads(z.read(f"data/minecraft/tags/item/{name}.json"))
            out = []
            for v in j["values"]:
                v = v["id"] if isinstance(v, dict) else v
                if v.startswith("#"):
                    out += tag(v[1:].split(":")[-1])
                else:
                    out.append(v.split(":")[-1])
            tags[name] = out
        return tags[name]

    def ing(v):
        if isinstance(v, list):
            return [i for x in v for i in ing(x)]
        if isinstance(v, dict):
            v = v.get("item") or v.get("tag")
        if v.startswith("#"):
            return tag(v[1:].split(":")[-1])
        return [v.split(":")[-1]]

    rec = {k: [] for k in RECIPE_TYPE.values()}
    for n in sorted(z.namelist()):
        if n.startswith("data/minecraft/recipe/") and n.endswith(".json"):
            j = json.loads(z.read(n))
            if j["type"] in rec:
                res = j["result"]
                rec[j["type"]].append((Path(n).stem, ing(j["ingredient"]), res["id"].split(":")[-1], int(j["cookingtime"]),
                                       float(j["experience"])))
    fuels = []
    try:
        import lab
        empty = lab.LOCAL / "empty.txt"
        empty.parent.mkdir(parents=True, exist_ok=True)
        empty.write_text("\n")
        fuels = lab.run_oracle("CookingFuelOracle", empty).split()
    except Exception as e:  # pragma: no cover
        raise RuntimeError(f"fuel oracle failed: {e}")
    _DATA["r"], _DATA["f"] = rec, fuels
    return rec, fuels


import re
UNSTACKABLE = re.compile(r"(pickaxe|_axe|sword|shovel|hoe|helmet|chestplate|leggings|boots|horse_armor|spear|mace|trident|shield|bow$|crossbow)")


def nstack(item, n=2):
    return 1 if UNSTACKABLE.search(item) else n


def register(add, ctx):
    Y = ctx.Y0
    rec, fuels = jar_data()

    def fx(ox, i):
        return ox + 1 + 2 * i

    def put(kind, x, slots, state="", nbt="", z=3):
        """setblock + item replace for slots {0: 'raw_iron 3', ...}"""
        c = [f"setblock {x} {Y} {z} {kind}{state}{nbt}"]
        for s, it in slots.items():
            c.append(f"item replace block {x} {Y} {z} container.{s} with {it}")
        return c

    # ------------------------------------------------------------------ fuels: every item with the cooking_fuel component
    for kind in KINDS:
        inp = "beef" if kind == "smoker" else "raw_iron"
        for n in range(0, len(fuels), 7):
            grp = fuels[n:n + 7]

            def build(ox, grp=grp, kind=kind, inp=inp):
                c = []
                for i, f in enumerate(grp):
                    c += put(kind, fx(ox, i), {0: f"{inp} 3", 1: f"{f} 1"})
                return c
            for t in (1, 60, 130):
                add(f"fz_fuel_{kind}_{n // 7:02d}", build, t)

    # fuel stacks, remainders and refuelling
    for kind in KINDS:
        inp = "beef" if kind == "smoker" else "raw_iron"
        for f, cnt in (("coal", 3), ("charcoal", 2), ("stick", 64), ("dried_kelp_block", 2), ("blaze_rod", 2), ("bamboo", 5),
                       ("oak_planks", 64), ("coal_block", 2)):
            def build(ox, f=f, cnt=cnt, kind=kind, inp=inp):
                return put(kind, fx(ox, 0), {0: f"{inp} 64", 1: f"{f} {cnt}"})
            for t in (1, 99, 100, 101, 199, 200, 201, 1650):
                add(f"fz_stack_{kind}_{f}_{cnt}", build, t)
        def build(ox, kind=kind, inp=inp):
            return put(kind, fx(ox, 0), {0: f"{inp} 3", 1: "lava_bucket 1"}) + put(kind, fx(ox, 1), {0: "wet_sponge 2", 1: "lava_bucket 1"}) \
                + put(kind, fx(ox, 2), {0: "wet_sponge 3", 1: "bucket 1"}) + put(kind, fx(ox, 3), {0: f"{inp} 3", 1: "bucket 1"}) \
                + put(kind, fx(ox, 4), {0: "wet_sponge 1", 1: "coal 1"})
        for t in (1, 2, 199, 200, 201, 401):
            add(f"fz_remainder_{kind}", build, t)

    # ------------------------------------------------------------------ recipes: every cooking recipe in the jar
    for kind in KINDS + ("campfire",):
        rs = rec[RECIPE_TYPE[kind]]
        cts = sorted({r[3] for r in rs})
        for ct in cts:
            sel = [r for r in rs if r[3] == ct]
            # one ingredient per recipe (first); the other ingredients of a tag are checked in fz_tagvar below
            for n in range(0, len(sel), 7):
                grp = sel[n:n + 7]
                if kind == "campfire":
                    def build(ox, grp=grp, ct=ct):
                        return [f"setblock {fx(ox, i)} {Y} 3 campfire[lit=true]{{Items:[{{Slot:0b,id:\"minecraft:{r[1][0]}\",count:1}}],CookingTimes:[I;0,0,0,0],CookingTotalTimes:[I;{ct},0,0,0]}}"
                                for i, r in enumerate(grp)]
                    ticks = (ct - 1, ct, ct + 1)
                else:
                    def build(ox, grp=grp, kind=kind):
                        c = []
                        for i, r in enumerate(grp):
                            c += put(kind, fx(ox, i), {0: f"{r[1][0]} {nstack(r[1][0])}", 1: "coal 1"})
                        return c
                    ticks = tuple(-(-ct // FAST[kind]) + d for d in (-1, 0, 1))
                for t in ticks:
                    add(f"fz_recipe_{kind}_{ct}_{n // 7:02d}", build, t)
    # ingredient variants of tags (planks, logs, ...): every item of every ingredient list once, on the recipe's completion tick
    for kind in KINDS:
        items = []
        seen = set()
        for r in rec[RECIPE_TYPE[kind]]:
            for it in r[1]:
                if it not in seen:
                    seen.add(it)
                    items.append(it)
        for n in range(0, len(items), 7):
            grp = items[n:n + 7]

            def build(ox, grp=grp, kind=kind):
                c = []
                for i, it in enumerate(grp):
                    c += put(kind, fx(ox, i), {0: f"{it} 1", 1: "coal 1"})
                return c
            ct = 200 // FAST[kind]
            for t in (ct - 1, ct):
                add(f"fz_ingredient_{kind}_{n // 7:02d}", build, t)
    # smelting-type ingredient in the wrong cooker, plus non-smeltable input
    for kind in KINDS:
        other = [k for k in KINDS if k != kind]
        def build(ox, kind=kind, other=other):
            c = []
            wrong = [rec[RECIPE_TYPE[o]][0][1][0] for o in other] + [rec[RECIPE_TYPE[o]][-1][1][0] for o in other]
            for i, it in enumerate(wrong + ["stone_sword", "dirt"]):
                c += put(kind, fx(ox, i), {0: f"{it} {nstack(it)}", 1: "coal 1"})
            return c
        for t in (1, 60, 201):
            add(f"fz_wrong_{kind}", build, t)

    # ------------------------------------------------------------------ mechanics around the 199/200 boundaries
    def preset(kind, x, spent=0, total=None, lit=0, lit_total=None, inp=None, fuel=None, out=None, state="", extra=""):
        t = 200 // FAST[kind]
        total = t if total is None else total
        items = []
        for slot, it in ((0, inp), (1, fuel), (2, out)):
            if it:
                name, n = it
                items.append(f'{{Slot:{slot}b,id:"minecraft:{name}",count:{n}}}')
        nbt = (f"{{Items:[{','.join(items)}],cooking_time_spent:{spent},cooking_total_time:{total},lit_time_remaining:{lit},"
               f"lit_total_time:{lit if lit_total is None else lit_total}{extra}}}")
        return [f"setblock {x} {Y} 3 {kind}{state}{nbt}"]

    for kind in KINDS:
        inp = "beef" if kind == "smoker" else "raw_iron"
        T = 200 // FAST[kind]
        # progress close to completion with various remaining fuel (burn-out in the middle of the cycle, relight)
        for lit in (0, 1, 2, 3, 50):
            for fuel in (None, ("coal", 1)):
                def build(ox, lit=lit, fuel=fuel, kind=kind, inp=inp, T=T):
                    c = []
                    for i, sp in enumerate((0, 1, T - 5, T - 2, T - 1, T)):
                        c += preset(kind, fx(ox, i), spent=sp, lit=lit, lit_total=1600, inp=(inp, 2), fuel=fuel,
                                    state="[lit=true]" if lit else "")
                    return c
                for t in (1, 2, 3, 4, 6):
                    add(f"fz_pre_{kind}_{lit}_{'coal' if fuel else 'nofuel'}", build, t)
        # cool-down (no fuel, not lit): progress falls by 2 per tick, clamped to [0, total]
        def build(ox, kind=kind, inp=inp, T=T):
            c = []
            for i, sp in enumerate((1, 2, 3, 50, T - 1, T, T + 10)):
                c += preset(kind, fx(ox, i), spent=sp, inp=(inp, 1))
            return c
        for t in (1, 2, 3, 10, 30, 120):
            add(f"fz_cooldown_{kind}", build, t)
        def build(ox, kind=kind, T=T):
            c = []
            for i, sp in enumerate((1, 5, 50)):
                c += preset(kind, fx(ox, i), spent=sp)
            c += preset(kind, fx(ox, 3), spent=5, total=0)
            c += preset(kind, fx(ox, 4), spent=3, total=10, inp=("dirt", 1), fuel=("coal", 1))
            return c
        for t in (1, 3, 40):
            add(f"fz_cooldown_noinput_{kind}", build, t)

        # output slot states (full / mismatched / components / stacking), two inputs so a second cycle is attempted
        res = {"furnace": ("raw_iron", "iron_ingot"), "blast_furnace": ("raw_iron", "iron_ingot"), "smoker": ("beef", "cooked_beef")}[kind]
        mx = 64
        outs = [None, (res[1], 1), (res[1], 62), (res[1], 63), (res[1], 64), ("gold_ingot", 1), ("dirt", 3)]
        def build(ox, kind=kind, res=res, outs=outs, T=T):
            c = []
            for i, o in enumerate(outs):
                c += preset(kind, fx(ox, i), spent=T - 2, lit=100, lit_total=100, inp=(res[0], 2), fuel=("coal", 1), out=o,
                            state="[lit=true]")
            return c
        for t in (1, 2, 3, 4, 8, 3 + T):
            add(f"fz_output_{kind}", build, t)
        def build(ox, kind=kind, res=res, T=T):
            c = put(kind, fx(ox, 0), {0: f"{res[0]} 3", 1: "coal 1", 2: f"{res[1]}[custom_name='\"x\"'] 3"})
            c += put(kind, fx(ox, 1), {0: f"{res[0]} 3", 1: "coal 1", 2: f"{res[1]}[enchantment_glint_override=true] 5"})
            c += put(kind, fx(ox, 2), {0: f"{res[0]}[custom_name='\"y\"'] 3", 1: "coal 1"})
            c += put(kind, fx(ox, 3), {0: f"{res[0]} 3", 1: "coal[custom_name='\"z\"'] 2"})
            return c
        for t in (1, T - 1, T, T + 1, 2 * T + 3):
            add(f"fz_components_{kind}", build, t)

        # edits while cooking (commands between ticks)
        edits = {
            "remove_input": [f"item replace block {{x}} {Y} 3 container.0 with air"],
            "remove_fuel": [f"item replace block {{x}} {Y} 3 container.1 with air"],
            "swap_input": [f"item replace block {{x}} {Y} 3 container.0 with {'chicken' if kind == 'smoker' else 'raw_gold'} 2"],
            "same_input_more": [f"item replace block {{x}} {Y} 3 container.0 with {inp} 7"],
            "dirt_input": [f"item replace block {{x}} {Y} 3 container.0 with dirt 2"],
            "add_output": [f"item replace block {{x}} {Y} 3 container.2 with {'iron_ingot' if kind != 'smoker' else 'cooked_beef'} 64"],
            "clear_output": [f"item replace block {{x}} {Y} 3 container.2 with air"],
            "swap_fuel": [f"item replace block {{x}} {Y} 3 container.1 with stick 4"],
        }
        for name, cmds in edits.items():
            def build(ox, cmds=cmds, kind=kind, inp=inp, T=T):
                c = put(kind, fx(ox, 0), {0: f"{inp} 4", 1: "coal 2", 2: ""} if False else {0: f"{inp} 4", 1: "coal 2"})
                c += ["tick 30"]
                c += [x.format(x=fx(ox, 0)) for x in cmds]
                return c
            for t in (1, 2, 5, 30, T, T + 50):
                add(f"fz_edit_{kind}_{name}", build, t)
        # a different recipe after the first one finished: RecipesUsed keeps one entry per recipe
        def build(ox, kind=kind, inp=inp, T=T):
            other = "chicken" if kind == "smoker" else "raw_gold"
            c = put(kind, fx(ox, 0), {0: f"{inp} 2", 1: "coal 2"})
            c += [f"tick {2 * T}", f"item replace block {fx(ox, 0)} {Y} 3 container.0 with {other} 2"]
            return c
        for t in (1, T - 1, T, T + 1, 2 * T):
            add(f"fz_recipes_used_{kind}", build, t)

    # a custom name / lock survive in the saved block entity
    def build(ox):
        return [f"setblock {fx(ox, 0)} {Y} 3 furnace{{CustomName:'\"Hot\"',Items:[{{Slot:0b,id:\"minecraft:raw_iron\",count:1}}]}}",
                f"setblock {fx(ox, 1)} {Y} 3 smoker{{Lock:\"k\"}}"]
    add("fz_nbt_misc", build, 2)

    # ------------------------------------------------------------------ campfires
    FOODS = [r[1][0] for r in rec[RECIPE_TYPE["campfire"]]]

    def marks(ox, ent, y0=Y + 1, n=None):
        """Turn the presence of item entities into blocks: gold_block at (ox+1+k, Y+3, 8) for the k-th kind in `ent`."""
        out = []
        for k, it in enumerate(ent):
            out.append(f"execute if entity @e[type=item,x={ox},y={y0 - 1},z=1,dx=13,dy=6,dz=11,nbt={{Item:{{id:\"minecraft:{it}\"}}}}] "
                       f"run setblock {ox + 1 + k} {Y + 3} 8 gold_block")
        return out

    def add_marked(name, setup, mark, t):
        """setup(ox) then `t` ticks, then the entity marks, then one more tick (marks are evaluated at tick t)."""
        def build(ox):
            return setup(ox) + [f"tick {t}"] + mark(ox)
        add(f"{name}_t{t}", build, 1)

    def camp(kind, x, items, times, totals, state="[lit=true]", z=3):
        its = ",".join(f'{{Slot:{i}b,id:"minecraft:{n}",count:{c}}}' for i, (n, c) in enumerate(items) if n)
        return [f"setblock {x} {Y} {z} {kind}{state}{{Items:[{its}],CookingTimes:[I;{','.join(map(str, times))}],"
                f"CookingTotalTimes:[I;{','.join(map(str, totals))}]}}"]

    CAMP_MARK = ["cooked_beef", "cooked_porkchop", "cooked_chicken", "baked_potato", "cooked_cod",
                 "dried_kelp", "cooked_mutton", "cooked_rabbit", "cooked_salmon", "stone", "beef"]
    for kind in ("campfire", "soul_campfire"):
        for lit in ("true", "false"):
            for wl in ("false", "true"):
                if lit == "true" and wl == "true":
                    continue
                st = f"[lit={lit},waterlogged={wl}]"
                # four different foods, staggered progress so each slot finishes on a different tick
                def build(ox, kind=kind, st=st, wl=wl):
                    # a waterlogged campfire would flow into the gaps (fluid parity is a separate row): wall it in
                    c = [f"fill {ox} {Y} 3 {ox + 13} {Y} 3 stone", f"fill {ox} {Y} 2 {ox + 13} {Y + 1} 2 stone",
                         f"fill {ox} {Y} 4 {ox + 13} {Y + 1} 4 stone", f"fill {ox} {Y + 1} 3 {ox + 13} {Y + 1} 3 stone"] if wl == "true" else []
                    c += camp(kind, fx(ox, 0), [("beef", 1), ("porkchop", 1), ("chicken", 1), ("potato", 1)],
                             [0, 100, 300, 590], [600, 600, 600, 600], st)
                    c += camp(kind, fx(ox, 1), [("beef", 1), ("cod", 1), ("kelp", 1), ("mutton", 1)],
                              [596, 597, 598, 599], [600, 600, 600, 600], st)
                    c += camp(kind, fx(ox, 2), [("rabbit", 1), (None, 0), ("salmon", 1), (None, 0)],
                              [1, 0, 2, 0], [600, 0, 600, 0], st)
                    c += camp(kind, fx(ox, 3), [("beef", 1), ("beef", 1), ("beef", 1), ("beef", 1)],
                              [500, 3, 1, 0], [600, 600, 600, 600], st)
                    # stack of 2 in a slot, an item without recipe, zero total time
                    c += camp(kind, fx(ox, 4), [("beef", 2), ("stone", 1), ("beef", 1), (None, 0)], [598, 0, 0, 0], [600, 600, 0, 0], st)
                    # more progress than total (cool-down clamps)
                    c += camp(kind, fx(ox, 5), [("beef", 1), ("beef", 1), (None, 0), (None, 0)], [700, 650, 0, 0], [600, 600, 0, 0], st)
                    return c
                for t in (1, 2, 3, 4, 5, 8, 10, 11, 12, 100, 110, 298, 300, 301, 590, 595, 598, 599, 600, 601, 602, 610):
                    add_marked(f"fz_camp_{kind}_{lit}_{wl}", build, lambda ox: [], t)  # item entities: see fz_camp_results_* (pop-out exactly at the tick); here only the saved tag is compared
    # state combinations: signal fire (hay bale below), facing, plain placement
    for kind in ("campfire", "soul_campfire"):
        for sf in ("false", "true"):
            def build(ox, kind=kind, sf=sf):
                c = [f"setblock {fx(ox, 0)} {Y - 1} 3 hay_block"] if sf == "true" else []
                c += camp(kind, fx(ox, 0), [("beef", 1), (None, 0), (None, 0), (None, 0)], [0, 0, 0, 0], [600, 0, 0, 0],
                          f"[lit=true,signal_fire={sf},facing=south]")
                c += [f"setblock {fx(ox, 1)} {Y} 3 {kind}[lit=true]", f"setblock {fx(ox, 2)} {Y} 3 {kind}[lit=false]"]
                return c
            for t in (1, 20, 601):
                add(f"fz_camp_state_{kind}_{sf}", build, t)
    # every campfire recipe at its completion tick with the item entity turned into a block
    def build(ox):
        c = []
        for i, f in enumerate(FOODS[:7]):
            c += camp("campfire", fx(ox, i), [(f, 1), (None, 0), (None, 0), (None, 0)], [0, 0, 0, 0], [600, 0, 0, 0])
        return c
    for t in (599, 600, 601):
        add_marked("fz_camp_results_a", build, lambda ox: marks(ox, [r[2] for r in rec[RECIPE_TYPE["campfire"]][:7]]), t)
    def build(ox):
        c = []
        for i, f in enumerate(FOODS[7:]):
            c += camp("campfire", fx(ox, i), [(f, 1), (None, 0), (None, 0), (None, 0)], [0, 0, 0, 0], [600, 0, 0, 0])
        return c
    for t in (599, 600, 601):
        add_marked("fz_camp_results_b", build, lambda ox: marks(ox, [r[2] for r in rec[RECIPE_TYPE["campfire"]][7:]]), t)
    # starting from scratch: a lit campfire fed through the NBT without any timers (vanilla then finishes on the first tick)
    def build(ox):
        return [f"setblock {fx(ox, 0)} {Y} 3 campfire[lit=true]{{Items:[{{Slot:0b,id:\"minecraft:beef\",count:1}}]}}",
                f"setblock {fx(ox, 1)} {Y} 3 campfire[lit=false]{{Items:[{{Slot:2b,id:\"minecraft:beef\",count:1}}]}}"]
    for t in (1, 2, 3, 600):
        add_marked("fz_camp_bare", build, lambda ox: marks(ox, ["cooked_beef", "beef"]), t)
    # lit -> unlit -> lit while cooking (block commands between ticks)
    def build(ox):
        c = camp("campfire", fx(ox, 0), [("beef", 1), ("porkchop", 1), (None, 0), (None, 0)], [0, 10, 0, 0], [600, 600, 0, 0])
        c += ["tick 40", f"setblock {fx(ox, 0)} {Y} 3 campfire[lit=false]{{Items:[{{Slot:0b,id:\"minecraft:beef\",count:1}}]}}" if False else
              f"data merge block {fx(ox, 0)} {Y} 3 {{}}",
              f"setblock {fx(ox, 0)} {Y} 3 campfire[lit=false]"]
        return c
    for t in (1, 2, 5, 20, 60, 300):
        add("fz_camp_toggle", build, t)

    # ------------------------------------------------------------------ hoppers / droppers / comparators
    for kind in KINDS:
        inp = "beef" if kind == "smoker" else "raw_iron"
        T = 200 // FAST[kind]
        for item, cnt_ in (("raw_iron", 8), ("beef", 8), ("coal", 8), ("lava_bucket", 1), ("bucket", 1), ("water_bucket", 1), ("stick", 8),
                           ("dirt", 8), ("oak_planks", 8), ("charcoal", 3), ("blaze_rod", 2)):
            # a hopper feeding the furnace from above, from the side (two sides) and a dropper from the left
            def build(ox, kind=kind, item=item, cnt_=cnt_):
                x = fx(ox, 2)
                c = [f"setblock {x} {Y} 3 {kind}",
                     f"setblock {x} {Y + 1} 3 hopper[facing=down]", f"item replace block {x} {Y + 1} 3 container.0 with {item} {cnt_}",
                     f"setblock {x - 1} {Y} 3 hopper[facing=east]", f"item replace block {x - 1} {Y} 3 container.0 with {item} {cnt_}",
                     f"setblock {x + 1} {Y} 3 hopper[facing=west]", f"item replace block {x + 1} {Y} 3 container.0 with {item} {cnt_}"]
                return c
            for t in (1, 8, 9, 17, 40, 2 * T + 20):
                add(f"fz_hop_in_{kind}_{item}", build, t)
        # hopper below pulls out of fuel/output slots
        def build(ox, kind=kind, inp=inp):
            c = []
            for i, (fuel, out) in enumerate((("bucket", None), ("water_bucket", None), ("lava_bucket", "iron_ingot"), ("coal", "iron_ingot"),
                                               (None, "iron_ingot"), ("stick", "gold_ingot"))):
                x = fx(ox, i)
                its = {1: f"{fuel} 1" if fuel else "", 2: f"{out} 3" if out else ""}
                c += put(kind, x, {k: v for k, v in its.items() if v})
                c += [f"setblock {x} {Y - 1} 3 hopper[facing=down]", f"setblock {x} {Y - 2} 3 chest"]
            return c
        for t in (1, 8, 9, 17, 40):
            add(f"fz_hop_out_{kind}", build, t)
        # dropper above/beside/below the furnace (powered by a redstone block)
        for item in ("raw_iron", "coal", "lava_bucket", "bucket", "beef", "dirt"):
            def build(ox, kind=kind, item=item):
                c = []
                for i, (dx, dy, face) in enumerate(((0, 1, "down"), (-1, 0, "east"), (0, -1, "up"))):
                    x = fx(ox, i * 2)
                    c += [f"setblock {x} {Y} 3 {kind}", f"setblock {x + dx} {Y + dy} 3 dropper[facing={face}]",
                          f"item replace block {x + dx} {Y + dy} 3 container.0 with {item} 3",
                          f"setblock {x + dx} {Y + dy} 4 redstone_block"]
                return c
            for t in (1, 5, 10, 40):
                add(f"fz_dropper_{kind}_{item}", build, t)
        # comparator output over a furnace: fill ratio of the three slots
        def build(ox, kind=kind):
            c = []
            fills = [(inp, 64, "coal", 64, "iron_ingot", 64), (inp, 1, None, 0, None, 0), (inp, 32, "coal", 16, "iron_ingot", 8),
                     (None, 0, "lava_bucket", 1, None, 0), (None, 0, None, 0, "iron_ingot", 63)]
            for i, (a, na, b, nb, cc, nc) in enumerate(fills):
                x = fx(ox, i * 3)
                sl = {}
                if a: sl[0] = f"{a} {na}"
                if b: sl[1] = f"{b} {nb}"
                if cc: sl[2] = f"{cc} {nc}"
                if x + 3 > ox + 13:
                    break
                c += put(kind, x, sl)
                c += [f"setblock {x + 1} {Y} 3 comparator[facing=east,mode=compare]", f"setblock {x + 2} {Y} 3 redstone_wire"]
            return c
        for t in (1, 2, 3, 8, T + 2):
            add(f"fz_comparator_{kind}", build, t)

    # ------------------------------------------------------------------ XP: breaking a furnace pays out RecipesUsed (integral amounts only)
    def f32(x):
        import struct
        return struct.unpack("f", struct.pack("f", x))[0]

    def integral_count(xp):
        for n in range(1, 400):
            v = f32(n * f32(xp))
            if v == int(v) and v > 0:
                return n
        return None
    used = []
    for kind, rs in ((k, rec[RECIPE_TYPE[k]]) for k in KINDS):
        for r in rs:
            n = integral_count(r[4])
            used.append((kind, r, n))
    ORB = (1, 3, 7, 17, 37, 73, 149, 307, 617, 1237, 2477)

    def orb_marks(ox):
        out = []
        for k, v in enumerate(ORB):
            out.append(f"execute if entity @e[type=experience_orb,x={ox},y={Y - 1},z=1,dx=13,dy=4,dz=6,nbt={{Value:{v}s}}] "
                       f"run setblock {ox + 1 + k} {Y + 3} 8 gold_block")
        return out
    good = [u for u in used if u[2] is not None]
    for kind in KINDS:
        sel = [u for u in good if u[0] == kind]
        for n in range(0, len(sel), 1):
            kind_, r, cnt2 = sel[n]
            def build(ox, kind=kind_, r=r, cnt2=cnt2):
                return [f"setblock {fx(ox, 0)} {Y} 3 {kind}{{RecipesUsed:{{\"minecraft:{r[0]}\":{cnt2}}}}}",
                        f"setblock {fx(ox, 0)} {Y} 3 air destroy"] + ["tick 1"] + orb_marks(ox)
            add(f"fz_xp_{kind}_{r[0]}", build, 2)
    # several recipes in one furnace, and unknown / zero-xp recipe ids
    def build(ox):
        return [f"setblock {fx(ox, 0)} {Y} 3 furnace{{RecipesUsed:{{\"minecraft:gold_ingot_from_smelting_raw_gold\":3,\"minecraft:iron_ingot_from_smelting_raw_iron\":10}}}}",
                f"setblock {fx(ox, 0)} {Y} 3 air destroy",
                f"setblock {fx(ox, 1)} {Y} 3 furnace{{RecipesUsed:{{\"minecraft:does_not_exist\":5}}}}", f"setblock {fx(ox, 1)} {Y} 3 air destroy",
                "tick 1"] + orb_marks(ox)
    add("fz_xp_multi", build, 2)
