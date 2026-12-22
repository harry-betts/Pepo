"""ITEM-10 / EFFX-08: brewing stand recipes, fuel, ticking, sided hopper rules, comparator, bottle bits (`bw_*`).

Every instance holds up to 14 brewing stands (two rows, z = 3 and z = 9, x = ox + 1 + 2*i). The harness compares the COMPLETE
saved block-entity tag of every brewing stand (`BrewTime`, `total_brew_time`, `Fuel`, `total_fuel`, `speed_multiplier`, items with
components) plus every block state (`has_bottle_0..2`) against the real vanilla 26.3 server.

Data is enumerated from the real jar: the 279 data-driven `recipe/brewing/*.json` files (input item + potion, reagent, output),
the 46 registered potions, every registered item with its maximum stack size and the `brewing_fuel` carriers
(`oracle/BrewingDataOracle.java`).

Families (see `register`):
* `bw_recipe_*`  every recipe in the jar, three slot layouts, around the brew completion (fuel from the blaze powder slot / preset).
* `bw_pair_*`    every (container item x potion) input crossed with every reagent used by any recipe (positives AND negatives).
* `bw_nonreagent_*`, `bw_slot0_*`, `bw_fuelslot_*`  every registry item as ingredient / as slot-0 input / as slot-4 fuel (all must be rejected
                 or ignored unless a recipe says otherwise).
* `bw_sm_*`      state machine: preset BrewTime/Fuel/speed_multiplier/total_*, fuel refill, cancellation by edits, second cycle,
                 has_bottle bits, multi-slot mixes, stack sizes.
* `bw_hop_*`     hopper (top/side/from-below) and dropper insertion for every registry item, sided extraction.
* `bw_cmp_*`     comparator output of many fill levels, before and after a brew.
Run: `REDSTONE_ONLY=bw_recipe REDSTONE_SHARDS=2 python3 tools/parity/parity.py redstone_world` (keep one run under ~400 instances).
"""
import glob
import json
import os
import zipfile
from pathlib import Path

_CACHE = {}


def _data():
    """-> (recipes, potions, items{name: max_stack}, fuels)"""
    if _CACHE:
        return _CACHE["r"], _CACHE["p"], _CACHE["i"], _CACHE["f"]
    import lab
    jar = Path(os.environ.get("PUMPKIN_MC_JAR", os.path.expanduser("~/.cache/pumpkin-mc/versions/26.4.1/26.4.1.jar")))
    z = zipfile.ZipFile(jar)
    recipes = []
    for n in sorted(z.namelist()):
        if n.startswith("data/minecraft/recipe/brewing/") and n.endswith(".json"):
            j = json.loads(z.read(n))
            i, o = j["input"], j["output"]
            recipes.append({
                "id": Path(n).stem,
                "in_item": i["item"].split(":")[-1],
                "in_potion": i["potion_contents"]["potions"].split(":")[-1],
                "reagent": j["reagent"]["item"].split(":")[-1],
                "out_item": o["id"].split(":")[-1],
                "out_potion": o["components"]["minecraft:potion_contents"]["potion"].split(":")[-1],
            })
    empty = lab.LOCAL / "empty.txt"
    empty.parent.mkdir(parents=True, exist_ok=True)
    empty.write_text("\n")
    items, potions, fuels = {}, [], []
    for line in lab.run_oracle("BrewingDataOracle", empty).splitlines():
        p = line.split()
        if not p:
            continue
        if p[0] == "ITEM":
            items[p[1]] = int(p[2])
        elif p[0] == "POTION":
            potions.append(p[1])
        elif p[0] == "FUEL":
            fuels.append(p[1])
    items.pop("air", None)
    _CACHE.update(r=recipes, p=potions, i=items, f=fuels)
    return recipes, potions, items, fuels


def pot(item, potion):
    return f'{item}[potion_contents={{potion:"minecraft:{potion}"}}]'


def register(add, ctx):
    Y = ctx.Y0
    recipes, potions, items, fuels = _data()
    reagents = sorted({r["reagent"] for r in recipes})
    ROWS = (3, 9)
    PER = 14

    def spot(i):
        """position (x offset from ox, z) of the i-th stand of an instance"""
        return 1 + 2 * (i % 7), ROWS[(i // 7) % 2]

    def stand(ox, i, slots=None, nbt=None, state=""):
        x, z = spot(i)
        x += ox
        tag = ""
        if nbt:
            tag = "{" + ",".join(f"{k}:{v}" for k, v in nbt.items()) + "}"
        c = [f"setblock {x} {Y} {z} brewing_stand{state}{tag}"]
        for s, it in (slots or {}).items():
            c.append(f"item replace block {x} {Y} {z} container.{s} with {it}")
        return c

    def groups(seq, n=PER):
        for k in range(0, len(seq), n):
            yield k // n, seq[k:k + n]

    FUEL4 = {"Fuel": 20, "total_fuel": 20}

    # ------------------------------------------------------------------ every recipe in the jar
    layouts = {
        "all": lambda r: {0: pot(r["in_item"], r["in_potion"]), 1: pot(r["in_item"], r["in_potion"]), 2: pot(r["in_item"], r["in_potion"]),
                          3: f'{r["reagent"]} 3', 4: "blaze_powder 2"},
        "s0": lambda r: {0: pot(r["in_item"], r["in_potion"]), 3: f'{r["reagent"]} 1'},
        "s12": lambda r: {1: pot(r["in_item"], r["in_potion"]), 2: pot(r["in_item"], r["in_potion"]), 3: f'{r["reagent"]} 64'},
    }
    for lay, fn in layouts.items():
        for n, grp in groups(recipes):
            def build(ox, grp=grp, fn=fn, lay=lay):
                c = []
                for i, r in enumerate(grp):
                    c += stand(ox, i, fn(r), None if lay == "all" else FUEL4)
                return c
            for t in ((2, 200, 401, 402) if lay == "all" else (401,)):
                add(f"bw_recipe_{lay}_{n:02d}", build, t)

    # ------------------------------------------------------------------ every container x potion input crossed with every reagent
    def container_inputs():
        out = []
        for c in ("potion", "splash_potion", "lingering_potion"):
            out.append((c, [(f"{c}_{p}", pot(c, p)) for p in potions]))
        other = [("potion_bare", "potion"), ("splash_bare", "splash_potion"), ("lingering_bare", "lingering_potion"),
                 ("glass_bottle", "glass_bottle"), ("ominous_bottle", "ominous_bottle[ominous_bottle_amplifier=1]"),
                 ("honey_bottle", "honey_bottle"), ("experience_bottle", "experience_bottle"), ("tipped_arrow_water", pot("tipped_arrow", "water")),
                 ("tipped_arrow_awkward", pot("tipped_arrow", "awkward")),
                 ("potion_custom_effects", 'potion[potion_contents={custom_effects:[{id:"minecraft:speed",duration:100}]}]'),
                 ("potion_water_color", 'potion[potion_contents={potion:"minecraft:water",custom_color:255}]'),
                 ("potion_water_name", 'potion[potion_contents={potion:"minecraft:water",custom_name:"x"},custom_name=\'"Named"\']'),
                 ("potion_awkward_effects", 'potion[potion_contents={potion:"minecraft:awkward",custom_effects:[{id:"minecraft:speed",duration:100}]}]'),
                 ("splash_water_scale", 'splash_potion[potion_contents={potion:"minecraft:water"},potion_duration_scale=2.0]'),
                 ("dirt", "dirt"), ("water_bucket", "water_bucket"), ("nether_wart", "nether_wart")]
        out.append(("other", other))
        return out

    for cname, inputs in container_inputs():
        pairs = [(a, b) for a in inputs for b in reagents]
        for n, grp in groups(pairs):
            def build(ox, grp=grp):
                c = []
                for i, ((_, inp), rg) in enumerate(grp):
                    c += stand(ox, i, {0: inp, 3: f"{rg} 2"}, FUEL4)
                return c
            add(f"bw_pair_{cname}_{n:03d}", build, 402)

    # ------------------------------------------------------------------ every registry item as ingredient / input / fuel
    names = sorted(items)
    nonreag = [n for n in names if n not in reagents]
    for n, grp in groups(nonreag):
        def build(ox, grp=grp):
            c = []
            for i, it in enumerate(grp):
                c += stand(ox, i, {0: pot("potion", "water"), 1: pot("potion", "awkward"), 3: f"{it} 1"}, FUEL4)
            return c
        add(f"bw_nonreagent_{n:03d}", build, 3)
    for n, grp in groups(names):
        def build(ox, grp=grp):
            c = []
            for i, it in enumerate(grp):
                c += stand(ox, i, {0: f"{it} 1", 3: "nether_wart 1"}, FUEL4)
            return c
        add(f"bw_slot0_{n:03d}", build, 3)
    for n, grp in groups(names):
        def build(ox, grp=grp):
            c = []
            for i, it in enumerate(grp):
                c += stand(ox, i, {0: pot("potion", "water"), 3: "nether_wart 2", 4: f"{it} {min(items[it], 2)}"})
            return c
        add(f"bw_fuelslot_{n:03d}", build, 3)

    # ------------------------------------------------------------------ state machine
    W = pot("potion", "water")
    AW = pot("potion", "awkward")
    base = {0: W, 1: W, 2: W, 3: "nether_wart 2"}

    def mk(name, ticks, specs):
        """specs: list of (slots, nbt, state) per stand"""
        for n, grp in groups(specs):
            def build(ox, grp=grp):
                c = []
                for i, (slots, nbt, state) in enumerate(grp):
                    c += stand(ox, i, slots, nbt, state)
                return c
            for t in ticks:
                add(f"bw_sm_{name}_{n}", build, t)

    TICKS = (1, 2, 3, 10, 199, 200, 201, 398, 399, 400, 401, 402, 403, 420, 803)
    # fuel presets (no fuel item) and fuel items, ingredient counts
    specs = []
    for fuel in (0, 1, 2, 19, 20, 21, 127, 200, -1):
        for tf in (20, 5):
            specs.append((base, {"Fuel": fuel, "total_fuel": tf}, ""))
    mk("fuel_preset", TICKS, specs)
    specs = []
    for fcount in (1, 2, 64):
        for fuel in (0, 1):
            for slot3 in ("nether_wart 1", "nether_wart 64"):
                specs.append(({**base, 3: slot3, 4: f"blaze_powder {fcount}"}, {"Fuel": fuel, "total_fuel": 20}, ""))
    specs.append(({**base, 4: "blaze_powder[custom_name='\"x\"'] 2"}, None, ""))
    specs.append(({**base, 4: "blaze_powder 2"}, {"Fuel": 0, "total_fuel": 0, "speed_multiplier": 2.0}, ""))
    specs.append(({**base, 4: "blaze_powder 2"}, {"Fuel": 0, "speed_multiplier": 0.5}, ""))
    mk("fuel_item", TICKS, specs)
    # speed multipliers (ceil(400 / speed), non-positive speed falls back to 1)
    specs = []
    for sp in ("1.0", "2.0", "0.5", "0.25", "3.3", "7.0", "100.0", "0.0", "-1.0", "-0.5", "1.5", "399.0", "401.0"):
        specs.append((base, {"Fuel": 5, "speed_multiplier": sp}, ""))
    mk("speed", (1, 2, 3, 50, 100, 101, 133, 134, 135, 200, 201, 202, 399, 400, 401, 402), specs)
    # preset BrewTime (loaded mid-brew), with and without a matching ingredient, with / without potions
    specs = []
    for bt in (1, 2, 5, 399, 400, 401, 0, -1, 10000):
        specs.append((base, {"BrewTime": bt, "total_brew_time": 400, "Fuel": 3}, ""))
        specs.append(({**base, 0: "dirt", 1: "dirt", 2: "dirt"}, {"BrewTime": bt, "Fuel": 3}, ""))
        specs.append(({0: W, 3: "dirt 3"}, {"BrewTime": bt, "Fuel": 3}, ""))
    mk("preset_time", (1, 2, 3, 6, 400, 402), specs)
    # total_brew_time only (never read by the tick)
    mk("total_time", (1, 2, 400, 402), [(base, {"BrewTime": 3, "total_brew_time": 7, "Fuel": 2}, ""),
                                         (base, {"total_brew_time": 100, "Fuel": 2}, ""),
                                         (base, {"BrewTime": 0, "total_brew_time": 0, "Fuel": 2, "total_fuel": 0}, "")])
    # name / lock / unknown keys survive load and save
    specs = [(base, {"CustomName": "'\"Brew\"'"}, ""), (base, {"CustomName": "'{\"text\":\"B\",\"color\":\"red\"}'", "Fuel": 3}, ""),
             (base, {"lock": '{items:"minecraft:stick"}'}, ""), (base, {"Lock": '"k"'}, ""), (base, {"lock": "{}"}, ""),
             (base, {"Items": "[]"}, ""), (base, {"Fuel": "5b", "BrewTime": "7s"}, ""), (base, {"Fuel": "5L", "BrewTime": "7.0f", "total_fuel": "9.0d"}, ""),
             (base, {"Fuel": '"5"'}, ""), (base, {"foo": "1", "components": "{}"}, ""),
             (base, {"components": '{"minecraft:custom_name":\'"N"\'}'}, ""), (base, {"components": '{"minecraft:item_name":\'"N"\'}'}, "")]
    mk("nbt", (1, 2), specs)
    # bottle bits: every non-empty subset pattern with potions / other items
    specs = []
    things = [None, W, "dirt", "glass_bottle", pot("splash_potion", "healing")]
    for a in things:
        for b in things:
            for c in things:
                sl = {k: v for k, v in zip((0, 1, 2), (a, b, c)) if v}
                specs.append(({**sl, 3: "dirt 1"}, None, ""))
    mk("bits", (1, 2), specs)
    mk("bits_state", (1, 2), [({0: W}, None, "[has_bottle_1=true,has_bottle_2=true]"), ({}, None, "[has_bottle_0=true,has_bottle_1=true,has_bottle_2=true]"),
                              ({0: W, 1: W, 2: W}, None, "[has_bottle_0=false,has_bottle_1=false,has_bottle_2=false]")])
    # multi-slot mixes: only some slots match, different potions, stacked inputs
    specs = []
    pots = [W, AW, pot("potion", "healing"), pot("splash_potion", "water"), pot("lingering_potion", "awkward"), pot("potion", "mundane"), "glass_bottle", "dirt"]
    for a in pots:
        for b in pots:
            specs.append(({0: a, 1: b, 2: W, 3: "gunpowder 2"}, FUEL4, ""))
    mk("mix_gunpowder", (2, 401, 402), specs)
    specs = []
    for a in pots:
        for b in pots:
            specs.append(({0: a, 1: b, 2: AW, 3: "glowstone_dust 2"}, FUEL4, ""))
    mk("mix_glowstone", (2, 401, 402), specs)
    # input stacks > 1 (potions stack to 1: the command clamps) and an ingredient stack that runs out
    mk("stacks", (2, 401, 402, 803), [({0: f"{W} 5", 3: "nether_wart 1"}, FUEL4, ""), ({0: f"{W} 5", 3: "nether_wart 1", 4: "blaze_powder 1"}, {"Fuel": 0}, ""),
                                      ({0: W, 3: "nether_wart 64"}, FUEL4, ""), ({0: W, 3: "nether_wart[custom_name='\"w\"'] 5"}, FUEL4, ""),
                                      ({0: W, 3: "glass_bottle 5"}, FUEL4, "")])

    def edit_specs(name, cmds, ticks=(1, 2, 20, 21, 402, 403, 450)):
        def build(ox, cmds=cmds):
            c = []
            c += stand(ox, 0, {0: W, 1: W, 2: W, 3: "nether_wart 3", 4: "blaze_powder 3"}, {"Fuel": 0})
            c += stand(ox, 7, {0: W, 3: "nether_wart 1"}, FUEL4)
            c += ["tick 10"]
            for k, cm in enumerate(cmds):
                if cm == "tick":
                    c.append("tick 395")
                else:
                    c.append(cm.replace("@A", str(ox + 1)).replace("@B", str(ox + 1)).replace("@YY", str(Y)))
            return c
        for t in ticks:
            add(f"bw_edit_{name}", build, t)

    P = "item replace block @A @YY 3 container.%d with %s"
    Q = "item replace block @B @YY 9 container.%d with %s"
    edit_specs("remove_reagent", [P % (3, "air"), Q % (3, "air")])
    edit_specs("swap_reagent", [P % (3, "gunpowder 3"), Q % (3, "redstone 1")])
    edit_specs("more_reagent", [P % (3, "nether_wart 64"), Q % (3, "nether_wart 5")])
    edit_specs("remove_bottle", [P % (0, "air"), Q % (0, "air")])
    edit_specs("replace_bottle", [P % (1, "air"), P % (0, "dirt"), Q % (0, "dirt")])
    edit_specs("remove_fuel", [P % (4, "air"), Q % (4, "air")])
    edit_specs("bottle_after_brew", ["tick", P % (0, AW), P % (1, W), Q % (0, W), Q % (3, "nether_wart 2")], ticks=(400, 402, 410, 420, 805, 806, 810))
    edit_specs("second_cycle", ["tick", P % (0, W), P % (1, W), P % (2, W), Q % (0, W)], ticks=(401, 402, 406, 805, 806, 810, 1210))
    edit_specs("fuel_after", ["tick", P % (4, "blaze_powder 2")], ticks=(401, 402, 410, 805, 810))
    # fuel runs out with a long potion queue: all three potions are brewed with 1 fuel, then the next cycle needs a refill
    mk("fuel_out", (1, 401, 402, 403, 803, 804), [({0: W, 3: "nether_wart 5", 4: "blaze_powder 1"}, {"Fuel": 1}, ""),
                                                   ({0: W, 3: "nether_wart 5"}, {"Fuel": 1}, "")])

    # ------------------------------------------------------------------ hoppers, droppers
    for n, grp in groups(names):
        def build(ox, grp=grp):
            c = []
            for i, it in enumerate(grp):
                x, z = spot(i)
                c += stand(ox, i)
                c += [f"setblock {ox + x} {Y + 1} {z} hopper[facing=down]", f"item replace block {ox + x} {Y + 1} {z} container.0 with {it} 1"]
            return c
        for t in (3, 10):
            add(f"bw_hop_top_{n:03d}", build, t)
    for n, grp in groups(names):
        def build(ox, grp=grp):
            c = []
            for i, it in enumerate(grp):
                x, z = spot(i)
                c += stand(ox, i)
                c += [f"setblock {ox + x - 1} {Y} {z} hopper[facing=east]", f"item replace block {ox + x - 1} {Y} {z} container.0 with {it} 1"]
            return c
        for t in (3, 10):
            add(f"bw_hop_side_{n:03d}", build, t)
    # remaining horizontal directions, only for the items that matter for the brewing stand
    relevant = sorted(set(reagents) | {"blaze_powder", "glass_bottle", "potion", "splash_potion", "lingering_potion", "dirt", "tipped_arrow", "ominous_bottle"})
    for dname, (dx, dz), hfacing in (("north", (0, -1), "south"), ("south", (0, 1), "north"), ("west", (1, 0), "west")):
        for n, grp in groups(relevant):
            def build(ox, grp=grp, dx=dx, dz=dz, hfacing=hfacing):
                c = []
                for i, it in enumerate(grp):
                    x, z = spot(i)
                    c += stand(ox, i)
                    c += [f"setblock {ox + x + dx} {Y} {z + dz} hopper[facing={hfacing}]",
                          f"item replace block {ox + x + dx} {Y} {z + dz} container.0 with {it} 1"]
                return c
            add(f"bw_hop_{dname}_{n}", build, 10)
    # top hopper with prefilled ingredient slot (merging, limits) and several candidate items in the hopper
    ing_states = [("nether_wart 1", "nether_wart 1"), ("nether_wart 63", "nether_wart 3"), ("nether_wart 64", "nether_wart 1"), ("gunpowder 1", "nether_wart 1"),
                  ("nether_wart[custom_name='\"a\"'] 1", "nether_wart 1"), ("glass_bottle 1", "glass_bottle 1"), ("nether_wart 1", "dirt 2"), ("", "nether_wart 4"),
                  ("", "gunpowder 4")]
    for name, combos in (("prefill", ing_states),):
        def build(ox, combos=combos):
            c = []
            for i, (cur, inc) in enumerate(combos):
                x, z = spot(i)
                c += stand(ox, i, {3: cur} if cur else {})
                c += [f"setblock {ox + x} {Y + 1} {z} hopper[facing=down]", f"item replace block {ox + x} {Y + 1} {z} container.0 with {inc}"]
            return c
        for t in (2, 10, 18, 26, 42):
            add("bw_hop_prefill", build, t)
    # side hopper into potion slots: occupied/empty slots, several potions, stack of bottles
    def build(ox):
        c = []
        combos = [({}, W), ({0: W}, W), ({0: W, 1: W}, W), ({0: W, 1: W, 2: W}, W), ({}, "glass_bottle 5"), ({0: "glass_bottle"}, "glass_bottle"), ({}, "blaze_powder 5"),
                  ({4: "blaze_powder 3"}, "blaze_powder 5"), ({4: "blaze_powder 64"}, "blaze_powder 5"), ({4: "dirt"}, "blaze_powder 5"), ({}, pot("splash_potion", "water")),
                  ({}, "dirt 5"), ({}, "tipped_arrow"), ({}, "experience_bottle")]
        for i, (cur, inc) in enumerate(combos):
            x, z = spot(i)
            c += stand(ox, i, cur)
            c += [f"setblock {ox + x - 1} {Y} {z} hopper[facing=east]", f"item replace block {ox + x - 1} {Y} {z} container.0 with {inc}"]
        return c
    for t in (2, 10, 18, 26, 42):
        add("bw_hop_sidefill", build, t)
    # hopper pulling out of the stand from below: sided extraction rules
    pulls = [({0: W, 1: AW, 2: pot("splash_potion", "water"), 3: "nether_wart 3", 4: "blaze_powder 3"}),
             ({3: "glass_bottle 3"}), ({3: "nether_wart 3"}), ({0: "glass_bottle", 3: "glass_bottle"}), ({4: "blaze_powder 3"}), ({2: W}), ({1: AW, 3: "dirt"}),
             ({0: W, 3: "glass_bottle 2", 4: "blaze_powder 1"})]
    def build(ox):
        c = []
        for i, cur in enumerate(pulls):
            x, z = spot(i)
            # the stand sits one block above the hopper: hopper at floor level, stand on top (Y + 1)
            c += [f"setblock {ox + x} {Y} {z} hopper[facing=down]", f"setblock {ox + x} {Y + 1} {z} brewing_stand{{Fuel:3}}"]
            c += [f"item replace block {ox + x} {Y + 1} {z} container.{s} with {it}" for s, it in cur.items()]
        return c
    for t in (2, 9, 17, 25, 41, 100):
        add("bw_hop_pull", build, t)
    # dropper / dispenser pushing into the stand from above (one stack, so no random slot choice)
    for kind in ("dropper", "dispenser"):
        ins = ["nether_wart 3", "blaze_powder 3", "glass_bottle 3", W, "dirt 3", "gunpowder 1", pot("splash_potion", "water")]
        def build(ox, kind=kind, ins=ins):
            c = []
            for i, it in enumerate(ins):
                x, z = spot(i)
                c += stand(ox, i)
                c += [f"setblock {ox + x} {Y + 1} {z} {kind}[facing=down]", f"item replace block {ox + x} {Y + 1} {z} container.4 with {it}",
                      f"setblock {ox + x} {Y + 2} {z} redstone_block"]
            return c
        for t in (2, 5):
            add(f"bw_drop_{kind}", build, t)
        def build(ox, kind=kind, ins=ins):
            c = []
            for i, it in enumerate(ins):
                x, z = spot(i)
                c += stand(ox, i)
                c += [f"setblock {ox + x - 1} {Y} {z} {kind}[facing=east]", f"item replace block {ox + x - 1} {Y} {z} container.4 with {it}",
                      f"setblock {ox + x - 1} {Y + 1} {z} redstone_block"]
            return c
        for t in (2, 5):
            add(f"bw_drop_side_{kind}", build, t)

    # ------------------------------------------------------------------ comparator
    fills = []
    for nb in (0, 1, 2, 3):
        for reag in (None, "nether_wart 1", "nether_wart 32", "nether_wart 64"):
            for fuel in (None, "blaze_powder 1", "blaze_powder 33", "blaze_powder 64"):
                sl = {k: W for k in range(nb)}
                if reag:
                    sl[3] = reag
                if fuel:
                    sl[4] = fuel
                fills.append(sl)
    fills.append({0: "glass_bottle", 3: "dirt 16", 4: "dirt 16"})
    fills.append({3: "snowball 16", 4: "dirt 1"})
    fills.append({3: "ender_pearl 16"})
    for n, grp in groups(fills, 3):
        def build(ox, grp=grp):
            c = []
            for i, sl in enumerate(grp):
                x = ox + 1 + 4 * i
                c += [f"setblock {x} {Y} 3 brewing_stand"]
                c += [f"item replace block {x} {Y} 3 container.{s} with {it}" for s, it in sl.items()]
                c += [f"setblock {x + 1} {Y} 3 comparator[facing=east,mode=compare]", f"setblock {x + 2} {Y} 3 redstone_wire"]
            return c
        add(f"bw_cmp_{n:02d}", build, 3)
    # comparator while brewing: signal changes when the potions / ingredient change
    for t in (2, 200, 401, 402, 403):
        def build(ox):
            c = []
            for i, sl in enumerate(({0: W, 3: "nether_wart 1"}, {0: W, 1: W, 2: W, 3: "nether_wart 2"}, {0: W, 3: "nether_wart 64"})):
                x = ox + 1 + 4 * i
                c += [f"setblock {x} {Y} 3 brewing_stand{{Fuel:5}}"]
                c += [f"item replace block {x} {Y} 3 container.{s} with {it}" for s, it in sl.items()]
                c += [f"setblock {x + 1} {Y} 3 comparator[facing=east,mode=compare]", f"setblock {x + 2} {Y} 3 redstone_wire"]
            return c
        add("bw_cmp_brew", build, t)
