"""BLOCK-08 gravity blocks: extra landing surfaces, falling into fluids, stacks, support removal, timing, dropping as item.

EXCLUDED (explicit, not comparable): a `damaged_anvil` faller (a second damage destroys it at random, no equivalent state) and anvil damage state on landing (`FallingBlockEntity.causeFallDamage` draws from the
entity random: chipped/damaged is a random 0.05+0.05*fall chance) and dragon egg teleport destination (random position).
Both are covered only for the deterministic parts (anvil lands, dragon egg stays when supported)."""


def register(add, ctx):
    Y = ctx.Y0
    walls = ctx.walls

    fallers = ["sand", "red_sand", "gravel", "white_concrete_powder", "red_concrete_powder", "scaffolding[bottom=false]",
               "anvil[facing=north]", "chipped_anvil[facing=east]", "dragon_egg", "pointed_dripstone[vertical_direction=down,thickness=tip]"]
    surfaces = ["oak_fence_gate[facing=east,open=false]", "oak_fence_gate[facing=east,open=true]", "oak_door[half=lower,facing=east,open=true]",
                "cactus", "iron_bars", "cobblestone_wall", "chain[axis=y]", "glass_pane", "hopper", "cauldron", "chest", "composter", "bell[facing=north,attachment=floor]",
                "rail", "powered_rail", "detector_rail", "activator_rail", "stone_button[face=floor,facing=north]", "lever[face=floor,facing=north]", "tripwire", "tripwire_hook[facing=north]",
                "sea_pickle", "candle", "turtle_egg", "end_rod[facing=up]", "lantern", "lightning_rod[facing=up]", "snow[layers=1]", "snow[layers=8]", "powder_snow",
                "honey_block", "slime_block", "soul_sand", "mud", "farmland", "dirt_path", "bed", "stone_pressure_plate", "daylight_detector", "repeater[facing=north]",
                "comparator[facing=north]", "sugar_cane", "kelp[age=0]", "seagrass", "tall_grass[half=lower]", "oak_sapling", "flowering_azalea", "big_dripleaf", "small_dripleaf[half=lower,facing=north]",
                "fire", "soul_fire", "water[level=0]", "lava[level=0]", "bubble_column", "ice", "barrier", "light[level=5]", "structure_void", "oak_sign", "white_banner", "skeleton_skull",
                "scaffolding[bottom=false]", "cobweb", "vine[east=true]", "glow_lichen[down=true]", "moss_carpet", "pale_moss_carpet", "pink_petals[flower_amount=2]", "leaf_litter[segment_amount=1]",
                "dragon_egg", "white_concrete_powder", "tall_seagrass[half=lower]", "frogspawn", "twisting_vines", "weeping_vines", "hanging_roots", "nether_portal[axis=x]", "end_gateway", "end_portal"]
    for faller in fallers:
        for surf in surfaces:
            def build(ox, faller=faller, surf=surf):
                y = Y
                c = []
                if surf == "bed":
                    c += [f"setblock {ox + 3} {y} 3 red_bed[part=foot,facing=east]", f"setblock {ox + 4} {y} 3 red_bed[part=head,facing=east]"]
                elif surf == "bubble_column":
                    c += [f"setblock {ox + 3} {y} 3 water", f"setblock {ox + 3} {y - 1} 3 soul_sand"]
                elif surf == "tall_grass[half=lower]":
                    c += [f"setblock {ox + 3} {y} 3 tall_grass[half=lower]", f"setblock {ox + 3} {y + 1} 3 tall_grass[half=upper]"]
                elif surf == "tall_seagrass[half=lower]":
                    c += [f"setblock {ox + 3} {y} 3 tall_seagrass[half=lower]", f"setblock {ox + 3} {y + 1} 3 tall_seagrass[half=upper]"]
                elif surf == "oak_door[half=lower,facing=east,open=true]":
                    c += [f"setblock {ox + 3} {y} 3 oak_door[half=lower,facing=east,open=true]", f"setblock {ox + 3} {y + 1} 3 oak_door[half=upper,facing=east,open=true]"]
                elif surf == "small_dripleaf[half=lower,facing=north]":
                    c += [f"setblock {ox + 3} {y} 3 small_dripleaf[half=lower,facing=north]", f"setblock {ox + 3} {y + 1} 3 small_dripleaf[half=upper,facing=north]"]
                else:
                    c += [f"setblock {ox + 3} {y} 3 {surf}"]
                c.append(f"setblock {ox + 3} {y + 4} 3 {faller}")
                return c
            nm = f"grav_{faller.split('[')[0]}_onto_{surf.split('[')[0]}" + ("_" + surf.split('[')[1].rstrip(']').replace('=', '').replace(',', '_') if '[' in surf else "")
            for t_ in ((1, 3, 10, 20, 30) if surf.startswith('small_dripleaf') and faller.startswith('pointed') else (30,)):
                add(nm, build, t_)

    # a falling pointed dripstone onto a small dripleaf that stands on valid support (clay): the plain `small_dripleaf` instance above sits on the
    # test floor (stone), which a dripleaf cannot survive on, so its setup state already differs between the servers before anything falls
    for sup in ("clay", "moss_block"):
        def build_sd(ox, sup=sup):
            y = Y
            return [f"setblock {ox + 3} {y - 1} 3 {sup}", f"setblock {ox + 3} {y} 3 small_dripleaf[half=lower,facing=north]",
                    f"setblock {ox + 3} {y + 1} 3 small_dripleaf[half=upper,facing=north]",
                    f"setblock {ox + 3} {y + 4} 3 pointed_dripstone[vertical_direction=down,thickness=tip]"]
        for t_ in (1, 3, 10, 30):
            add(f"grav_pointed_dripstone_onto_small_dripleaf_on_{sup}", build_sd, t_)

    # falling into / through fluids with waterlogging and levels (fluid cell stays/replaced?)
    for faller in ("sand", "gravel", "white_concrete_powder", "anvil[facing=north]", "scaffolding[bottom=false]"):
        for fl in ("water[level=0]", "water[level=3]", "water[level=7]", "lava[level=0]", "lava[level=2]"):
            for t in (8, 40):
                def build(ox, faller=faller, fl=fl):
                    y = Y
                    return walls(ox) + [f"setblock {ox + 6} {y + 1} 6 {fl}", f"setblock {ox + 6} {y + 4} 6 {faller}"]
                add(f"grav_fluid_{faller.split('[')[0]}_{fl.replace('[', '_').replace(']', '').replace('=', '')}", build, t)
    # concrete powder in contact with water from a neighbour (placement by /setblock, landing next to water, flowing water above)
    for side in ("east", "west", "north", "south", "up"):
        for t in (1, 3, 25):
            def build(ox, side=side):
                y = Y
                dx, dy, dz = {"east": (1, 0, 0), "west": (-1, 0, 0), "north": (0, 0, -1), "south": (0, 0, 1), "up": (0, 1, 0)}[side]
                return walls(ox) + [f"setblock {ox + 6 + dx} {y + 1 + dy} {6 + dz} water", f"setblock {ox + 6} {y + 1} 6 white_concrete_powder"]
            add(f"grav_concrete_neighbour_{side}", build, t)
    for t in (1, 3, 10, 40):
        def build(ox):
            y = Y
            # powder falls beside flowing water of a spread source
            return walls(ox) + [f"setblock {ox + 5} {y + 3} 6 water", f"setblock {ox + 7} {y + 6} 6 white_concrete_powder", f"fill {ox + 7} {y + 1} 6 {ox + 7} {y + 1} 6 stone"]
        add("grav_concrete_flowing_water", build, t)
    # stacks 1..N, with support removal and partial support
    for n in (1, 2, 3, 5, 8, 12):
        for t in (2, 6, 14, 40):
            def build(ox, n=n):
                y = Y
                return [f"fill {ox + 3} {y + 3} 3 {ox + 3} {y + 2 + n} 3 sand"]
            add(f"grav_stack_{n}", build, t)
    for kind in ("sand", "gravel", "red_concrete_powder", "anvil[facing=north]", "dragon_egg"):
        for t in (1, 2, 3, 4, 8, 30):
            def build(ox, kind=kind):
                y = Y
                return [f"setblock {ox + 3} {y} 3 stone", f"setblock {ox + 3} {y + 1} 3 {kind}", "tick 2", f"setblock {ox + 3} {y} 3 air"]
            add(f"grav_support_pull_{kind.split('[')[0]}", build, t)
    # mixed stack (sand, gravel, stone in the middle)
    for t in (3, 10, 30):
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 1} 3 sand", f"setblock {ox + 3} {y + 2} 3 stone", f"setblock {ox + 3} {y + 3} 3 gravel", f"setblock {ox + 3} {y + 4} 3 sand",
                    "tick 1", f"setblock {ox + 3} {y} 3 air"]
        add("grav_mixed_stack", build, t)
    # placement timing: block placed on air starts falling after the scheduled tick of 2
    for t in (0, 1, 2, 3, 4, 5, 6, 10):
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 5} 3 sand", f"setblock {ox + 5} {y + 5} 3 white_concrete_powder", f"setblock {ox + 7} {y + 5} 3 anvil[facing=east]"]
        add("grav_fall_timing", build, t)
    # neighbour triggers: block below removed by piston / water flow / fire / setblock destroy / replaced by non-solid
    for below in ("air", "water", "lava", "short_grass", "torch", "snow[layers=1]", "fire", "vine[north=true]", "oak_slab[type=bottom]", "stone"):
        for t in (1, 3, 12):
            def build(ox, below=below):
                y = Y
                return [f"setblock {ox + 3} {y + 1} 3 stone", f"setblock {ox + 3} {y + 2} 3 sand", "tick 3", f"setblock {ox + 3} {y + 1} 3 {below}"]
            add(f"grav_replace_support_{below.split('[')[0]}", build, t)
    for t in (1, 3, 8, 30):
        def build(ox):
            y = Y
            # sticky piston pulls the support away, then sand drops
            return [f"setblock {ox + 3} {y + 1} 3 sticky_piston[facing=up]", f"setblock {ox + 3} {y + 2} 3 stone", f"setblock {ox + 3} {y + 3} 3 sand",
                    f"setblock {ox + 2} {y + 1} 3 redstone_block", "tick 8", f"setblock {ox + 2} {y + 1} 3 air"]
        add("grav_piston_pull_support", build, t)
        def build(ox):
            y = Y
            return [f"setblock {ox + 2} {y + 1} 3 piston[facing=east]", f"setblock {ox + 3} {y + 1} 3 sand", f"setblock {ox + 5} {y + 1} 3 air",
                    f"setblock {ox + 2} {y + 2} 3 redstone_block"]
        add("grav_piston_push_off_edge", build, t)
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 1} 3 piston[facing=up]", f"setblock {ox + 3} {y + 3} 3 stone", f"setblock {ox + 3} {y + 2} 3 sand", f"setblock {ox + 2} {y + 1} 3 redstone_block"]
        add("grav_piston_sand_blocked_above", build, t)
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 1} 3 piston[facing=down]", f"setblock {ox + 3} {y + 2} 3 gold_block", f"setblock {ox + 3} {y + 3} 3 sand", f"setblock {ox + 2} {y + 2} 3 redstone_block"]
        add("grav_piston_extends_under_sand", build, t)
    # landing blocked: block lands on a position where a block was placed meanwhile (drops as item; items are compared via entities? no: only blocks)
    for t in (4, 10, 30):
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 5} 3 sand", "tick 3", f"setblock {ox + 3} {y + 1} 3 stone"]
        add("grav_land_blocked_late", build, t)
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 5} 3 sand", "tick 3", f"setblock {ox + 3} {y + 1} 3 oak_slab[type=bottom]"]
        add("grav_land_on_slab_late", build, t)
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 5} 3 sand", "tick 3", f"setblock {ox + 3} {y + 1} 3 water"]
        add("grav_land_in_water_late", build, t)
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 5} 3 sand", "tick 3", f"setblock {ox + 3} {y + 1} 3 torch"]
        add("grav_land_on_torch_late", build, t)
    # pointed dripstone: a hanging tip with nothing above falls (Speleothem tick); a stalagmite without support breaks
    for t in (0, 1, 2, 3, 4, 6, 10, 20):
        def build(ox):
            y = Y
            return [f"setblock {ox + 3} {y + 4} 3 pointed_dripstone[vertical_direction=down,thickness=tip]",
                    f"setblock {ox + 6} {y + 4} 3 pointed_dripstone[vertical_direction=up,thickness=tip]"]
        add("grav_dripstone_unsupported", build, t)
