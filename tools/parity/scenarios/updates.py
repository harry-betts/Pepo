"""BLOCK-04 neighbor updates, shape updates and scheduled ticks.
Shape-update families: each family block is placed next to (and removed/replaced next to) a set of neighbours; the saved
block states show connection flags, half/shape/type recomputation and survival (drop) results.
Scheduled ticks: same-time ordering, dedup, repeater/torch/observer/comparator/dust/fluid/gravity ticks scheduled in one tick.
EXCLUDED: ticks while a chunk is unloaded (the harness keeps chunks loaded)."""

NEIGH = ["stone", "glass", "air", "oak_fence", "oak_fence_gate[facing=east]", "cobblestone_wall", "iron_bars", "glass_pane", "oak_stairs[facing=east]", "oak_slab[type=top]", "oak_trapdoor[open=false]",
         "oak_door[half=lower,facing=north]", "chest[facing=east]", "barrier", "water", "lava", "snow[layers=2]"]


def register(add, ctx):
    Y = ctx.Y0
    walls = ctx.walls

    # connecting blocks (fence, wall, pane, bars, chain, glow lichen...) with neighbours on the four sides
    fam = ["oak_fence", "nether_brick_fence", "cobblestone_wall", "iron_bars", "glass_pane", "white_stained_glass_pane", "tripwire", "tripwire_hook[facing=east]", "chorus_plant", "redstone_wire",
           "mossy_cobblestone_wall[up=false]", "copper_bars", "copper_chain[axis=y]", "chain[axis=x]", "lightning_rod[facing=east]", "vine[north=true]", "glow_lichen[north=true]", "sculk_vein[north=true]",
           "resin_clump[north=true]", "oak_fence_gate[facing=north]", "oak_fence_gate[facing=north,open=true]", "oak_trapdoor[open=true,facing=north]", "ladder[facing=north]", "scaffolding[waterlogged=false]"]
    for f in fam:
        nm = f.split("[")[0]
        for nb in NEIGH:
            for t in (1, 4):
                def build(ox, f=f, nb=nb):
                    c = walls(ox) + [f"setblock {ox + 6} {Y} 6 {f}", f"setblock {ox + 6} {Y - 1} 6 stone"]
                    for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        c.append(f"setblock {ox + 6 + dx} {Y} {6 + dz} {nb}")
                    if nb.startswith("oak_door"):
                        for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                            c.append(f"setblock {ox + 6 + dx} {Y + 1} {6 + dz} oak_door[half=upper,facing=north]")
                    return c
                add(f"upd_fam_{nm}_{nb.split('[')[0]}", build, t)
    # neighbours placed AFTER the family block (shape update from the neighbour), and then removed
    for f in ("oak_fence", "cobblestone_wall", "glass_pane", "iron_bars", "redstone_wire", "tripwire", "chorus_plant", "oak_stairs[facing=east]", "oak_fence_gate[facing=east]"):
        for t in (1, 3):
            def build(ox, f=f):
                return walls(ox) + [f"setblock {ox + 6} {Y} 6 {f}", f"setblock {ox + 6} {Y - 1} 6 stone", "tick 1", f"setblock {ox + 7} {Y} 6 stone", f"setblock {ox + 5} {Y} 6 oak_fence",
                                    f"setblock {ox + 6} {Y + 1} 6 stone", "tick 1", f"setblock {ox + 7} {Y} 6 air", f"setblock {ox + 6} {Y + 1} 6 air"]
            add(f"upd_neighbour_late_{f.split('[')[0]}", build, t)
    # stairs shape against stairs in every facing combination
    for f1 in ("east", "west", "north", "south"):
        for f2 in ("east", "west", "north", "south"):
            for pos in ("front", "back", "left", "right"):
                for half in ("bottom", "top"):
                    def build(ox, f1=f1, f2=f2, pos=pos, half=half):
                        dx, dz = {"front": (1, 0), "back": (-1, 0), "left": (0, -1), "right": (0, 1)}[pos]
                        return [f"setblock {ox + 6} {Y} 6 oak_stairs[facing={f1},half={half}]", f"setblock {ox + 6 + dx} {Y} {6 + dz} oak_stairs[facing={f2},half={half}]"]
                    add(f"upd_stairs_{f1}_{f2}_{pos}_{half}", build, 1)
    # doors: double doors, hinge, powered neighbours, support loss
    for hinge_nb in ("oak_door[half=lower,facing=north,hinge=left]", "oak_door[half=lower,facing=north,hinge=right]", "stone", "iron_door[half=lower,facing=north]"):
        for fc in ("north", "east", "south", "west"):
            def build(ox, hinge_nb=hinge_nb, fc=fc):
                c = [f"setblock {ox + 6} {Y - 1} 6 stone", f"setblock {ox + 7} {Y - 1} 6 stone"]
                c += [f"setblock {ox + 7} {Y} 6 {hinge_nb}"]
                if hinge_nb.startswith(("oak_door", "iron_door")):
                    c.append(f"setblock {ox + 7} {Y + 1} 6 {hinge_nb.replace('lower', 'upper')}")
                c += [f"setblock {ox + 6} {Y} 6 oak_door[half=lower,facing={fc}]", f"setblock {ox + 6} {Y + 1} 6 oak_door[half=upper,facing={fc}]"]
                return c
            add(f"upd_door_{hinge_nb.split('[')[0]}_{'left' if 'left' in hinge_nb else 'right' if 'right' in hinge_nb else 'x'}_{fc}", build, 2)
    for t in (1, 3):
        for what in ("floor", "upper", "both"):
            def build(ox, what=what):
                c = [f"setblock {ox + 6} {Y - 1} 6 stone", f"setblock {ox + 6} {Y} 6 oak_door[half=lower,facing=north]", f"setblock {ox + 6} {Y + 1} 6 oak_door[half=upper,facing=north]", "tick 1"]
                if what in ("floor", "both"):
                    c.append(f"setblock {ox + 6} {Y - 1} 6 air")
                if what in ("upper", "both"):
                    c.append(f"setblock {ox + 6} {Y + 1} 6 air")
                return c
            add(f"upd_door_support_{what}", build, t)
    # double chests: place next to each other in every facing, with a third adjacent chest and trapped/normal mix
    for fc in ("north", "east", "south", "west"):
        for kind2 in ("chest", "trapped_chest", "copper_chest"):
            for tp in ("single", "left", "right"):
                def build(ox, fc=fc, kind2=kind2, tp=tp):
                    return [f"setblock {ox + 6} {Y} 6 chest[facing={fc},type={tp}]", f"setblock {ox + 7} {Y} 6 {kind2}[facing={fc}]", f"setblock {ox + 6} {Y} 7 chest[facing={fc}]"]
                add(f"upd_chest_{fc}_{kind2}_{tp}", build, 1)
    for t in (1, 3):
        def build(ox):
            return [f"setblock {ox + 6} {Y} 6 chest[facing=north,type=left]", f"setblock {ox + 7} {Y} 6 chest[facing=north,type=right]", "tick 1", f"setblock {ox + 7} {Y} 6 air"]
        add("upd_chest_pair_broken", build, t)
    # beds
    for fc in ("north", "east"):
        for t in (1, 3):
            def build(ox, fc=fc):
                return [f"setblock {ox + 6} {Y} 6 red_bed[part=foot,facing={fc}]", f"setblock {ox + 7 if fc == 'east' else ox + 6} {Y} {6 if fc == 'east' else 5} red_bed[part=head,facing={fc}]", "tick 1",
                        f"setblock {ox + 6} {Y} 6 air"]
            add(f"upd_bed_foot_removed_{fc}", build, t)
    # vines / hanging / attached blocks supports
    for blk, sup in (("vine[north=true]", "north"), ("vine[up=true]", "up"), ("glow_lichen[north=true,south=true]", "north"), ("ladder[facing=south]", "north"),
                     ("wall_torch[facing=south]", "north"), ("redstone_wall_torch[facing=south,lit=true]", "north"), ("oak_wall_sign[facing=south]", "north"), ("oak_hanging_sign[attached=false]", "up"),
                     ("lever[face=wall,facing=south]", "north"), ("stone_button[face=wall,facing=south]", "north"), ("tripwire_hook[facing=south]", "north"), ("oak_trapdoor[open=true,facing=south]", "none"),
                     ("lantern[hanging=true]", "up"), ("bell[facing=north,attachment=ceiling]", "up"), ("small_amethyst_bud[facing=up]", "down"), ("pointed_dripstone[vertical_direction=down,thickness=tip]", "up"),
                     ("hanging_roots", "up"), ("cave_vines[age=3]", "up"), ("weeping_vines[age=3]", "up"), ("big_dripleaf_stem", "down"), ("cocoa[age=0,facing=south]", "north"), ("frogspawn", "down"), ("sculk_vein[down=true]", "down")):
        for t in (1, 2, 5):
            def build(ox, blk=blk, sup=sup):
                x, z = ox + 6, 6
                posn = {"north": (x, Y, z - 1), "up": (x, Y + 1, z), "down": (x, Y - 1, z), "none": (x, Y, z - 1)}[sup]
                c = [f"setblock {posn[0]} {posn[1]} {posn[2]} stone", f"setblock {x} {Y} {z} {blk}", "tick 1", f"setblock {posn[0]} {posn[1]} {posn[2]} air"]
                return c
            add(f"upd_support_{blk.split('[')[0]}", build, t)
    # waterlogged shape updates: fluid ticks on placement
    for blk in ("oak_slab[type=bottom,waterlogged=true]", "oak_fence[waterlogged=true]", "oak_stairs[facing=east,waterlogged=true]", "iron_bars[waterlogged=true]", "chain[axis=y,waterlogged=true]", "oak_trapdoor[open=true,waterlogged=true]", "lantern[waterlogged=true]"):
        for t in (1, 5):
            def build(ox, blk=blk):
                return walls(ox) + [f"setblock {ox + 6} {Y} 6 {blk}", f"setblock {ox + 6} {Y + 1} 6 stone", "tick 2", f"setblock {ox + 6} {Y} 6 air"]
            add(f"upd_wlog_{blk.split('[')[0]}", build, t)
    # redstone dust shapes: up/side/none with every neighbour combination, plus the order propagation through dust+torch+repeater
    for nb in ("stone", "glass", "redstone_wire", "repeater[facing=east]", "observer[facing=east]", "oak_slab[type=bottom]", "oak_slab[type=top]", "hopper", "oak_stairs[facing=east]", "target", "piston[facing=east]", "lever[face=floor,facing=north]", "air", "redstone_lamp"):
        for up in ("air", "stone", "glass", "redstone_wire"):
            def build(ox, nb=nb, up=up):
                c = [f"setblock {ox + 6} {Y} 6 redstone_wire", f"setblock {ox + 6} {Y - 1} 6 stone"]
                for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    c.append(f"setblock {ox + 6 + dx} {Y} {6 + dz} {nb}")
                c.append(f"setblock {ox + 7} {Y + 1} 6 {up}" if up != "redstone_wire" else f"setblock {ox + 7} {Y + 1} 6 redstone_wire")
                c.append(f"setblock {ox + 5} {Y + 1} 6 {up}")
                return c
            add(f"upd_dust_{nb.split('[')[0]}_{up}", build, 1)
    # update ordering: a lever/torch feeding many components, each reacting in the same tick
    for t in (1, 2, 3, 4, 6, 10):
        def build(ox):
            c = [f"setblock {ox + 6} {Y} 6 redstone_wire"]
            for dx, dz, k in ((1, 0, "repeater[facing=east]"), (-1, 0, "repeater[facing=west]"), (0, 1, "repeater[facing=south]"), (0, -1, "comparator[facing=north]")):
                c.append(f"setblock {ox + 6 + dx} {Y} {6 + dz} {k}")
                c.append(f"setblock {ox + 6 + 2 * dx} {Y} {6 + 2 * dz} redstone_wire")
                c.append(f"setblock {ox + 6 + 3 * dx} {Y} {6 + 3 * dz} redstone_lamp")
            c.append(f"setblock {ox + 6} {Y + 1} 6 redstone_block")
            return c
        add("upd_fanout", build, t)
        def build(ox):
            # tick-ordered torches/repeaters/comparators all triggered by one block change; torch burnout feedback
            c = [f"setblock {ox + 3} {Y} 6 redstone_torch[lit=true]", f"setblock {ox + 4} {Y} 6 redstone_wire", f"setblock {ox + 4} {Y - 1} 6 stone", f"setblock {ox + 5} {Y} 6 redstone_torch[lit=true]",
                 f"setblock {ox + 3} {Y - 1} 6 stone", f"setblock {ox + 3} {Y + 1} 6 redstone_wire", f"setblock {ox + 4} {Y + 1} 6 redstone_wire", f"setblock {ox + 5} {Y + 1} 6 redstone_wire",
                 f"setblock {ox + 6} {Y + 1} 6 redstone_wire", f"setblock {ox + 6} {Y} 6 redstone_torch[lit=true]"]
            return c
        add("upd_torch_burnout_clock", build, t * 5)
    # dedup of scheduled ticks: repeated placements of the same tick-scheduling block within one tick, and in successive ticks
    for k in ("sand", "water", "lava", "repeater[facing=east]", "redstone_torch[lit=true]", "observer[facing=east]", "comparator[facing=east]", "stone_button[face=floor,facing=north]", "oak_pressure_plate", "target", "lightning_rod[facing=up]",
              "sculk_sensor", "tripwire", "dispenser[facing=up]", "dropper[facing=up]", "oak_leaves", "kelp", "pointed_dripstone", "bamboo", "big_dripleaf", "cactus", "sugar_cane", "frosted_ice", "fire", "wheat", "redstone_lamp[lit=true]", "copper_bulb"):
        for t in (1, 2, 3, 5, 10):
            def build(ox, k=k):
                return [f"setblock {ox + 6} {Y} 6 {k}", f"setblock {ox + 6} {Y} 6 {k}", f"setblock {ox + 7} {Y + 1} 6 redstone_block", f"setblock {ox + 7} {Y + 1} 6 air", f"setblock {ox + 7} {Y + 1} 6 redstone_block", "tick 1",
                        f"setblock {ox + 6} {Y} 6 {k}"]
            add(f"upd_dedup_{k.split('[')[0]}", build, t)
    # same trigger time, different priorities: repeater/comparator/torch/observer all due at once (priority ordering)
    for t in (1, 2, 3, 4, 6, 8):
        def build(ox):
            c = [f"setblock {ox + 1} {Y} 6 repeater[facing=east,delay=1]", f"setblock {ox + 2} {Y} 6 redstone_wire", f"setblock {ox + 3} {Y} 6 redstone_torch[lit=true]", f"setblock {ox + 3} {Y - 1} 6 stone",
                 f"setblock {ox + 4} {Y} 6 comparator[facing=east]", f"setblock {ox + 5} {Y} 6 redstone_wire", f"setblock {ox + 6} {Y} 6 observer[facing=east]", f"setblock {ox + 7} {Y} 6 redstone_lamp",
                 f"setblock {ox} {Y} 6 redstone_block"]
            return c
        add("upd_priority_mix", build, t)
        def build(ox):
            # diode facing diode: repeater into repeater / comparator, with different input-side priorities (negative priority when facing diode)
            return [f"setblock {ox} {Y} 6 redstone_block", f"setblock {ox + 1} {Y} 6 repeater[facing=east,delay=2]", f"setblock {ox + 2} {Y} 6 repeater[facing=east,delay=1]",
                    f"setblock {ox + 3} {Y} 6 comparator[facing=east]", f"setblock {ox + 4} {Y} 6 repeater[facing=east,delay=3]", f"setblock {ox + 5} {Y} 6 redstone_lamp"]
        add("upd_diode_priority", build, t)
    # neighbour update propagation: strong power, update with exception from facing (observers/comparators, bud switches, dispensers)
    for t in (1, 2, 3, 5):
        def build(ox):
            return [f"setblock {ox + 6} {Y} 6 stone", f"setblock {ox + 7} {Y} 6 redstone_torch[lit=true]", f"setblock {ox + 5} {Y} 6 repeater[facing=east]", f"setblock {ox + 6} {Y + 1} 6 redstone_wire",
                    f"setblock {ox + 5} {Y + 1} 6 redstone_lamp", f"setblock {ox + 7} {Y + 1} 6 redstone_lamp", f"setblock {ox + 6} {Y} 7 lever[face=wall,facing=south,powered=true]"]
        add("upd_strong_power", build, t)
        def build(ox):
            return [f"setblock {ox + 6} {Y} 6 sticky_piston[facing=up]", f"setblock {ox + 6} {Y + 1} 6 stone", f"setblock {ox + 7} {Y + 1} 6 observer[facing=west]",
                    f"setblock {ox + 5} {Y} 6 redstone_block", "tick 4", f"setblock {ox + 5} {Y} 6 air"]
        add("upd_observer_on_piston", build, t)
        def build(ox):
            return [f"setblock {ox + 6} {Y} 6 comparator[facing=east]", f"setblock {ox + 5} {Y} 6 chest", f"setblock {ox + 7} {Y} 6 redstone_wire", f"setblock {ox + 6} {Y} 7 repeater[facing=north]",
                    f"setblock {ox + 6} {Y} 8 redstone_block", f"item replace block {ox + 5} {Y} 6 container.0 with stone 64"]
        add("upd_comparator_side", build, t)
        def build(ox):
            # blocks updated by every neighbour: a long fall of observers
            c = [f"setblock {ox + 1 + i} {Y} 6 observer[facing=east]" for i in range(8)] + [f"setblock {ox} {Y} 6 redstone_block", f"setblock {ox + 9} {Y} 6 redstone_lamp"]
            return c
        add("upd_observer_chain", build, t * 2)
        def build(ox):
            return [f"setblock {ox + 5} {Y} 6 observer[facing=east]", f"setblock {ox + 6} {Y} 6 stone", "tick 1", f"setblock {ox + 6} {Y} 6 air", "tick 1", f"setblock {ox + 6} {Y} 6 glass",
                    "tick 1", f"setblock {ox + 6} {Y} 6 oak_fence"]
        add("upd_observer_shape_updates", build, t * 2)
