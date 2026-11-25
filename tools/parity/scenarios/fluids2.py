"""Fluid behaviour corpus for BLOCK-06 (commands only, no players): everything in `FlowingFluid` / `LiquidBlock` /
`LavaFluid` / `WaterFluid` / `SpongeBlock` / `BubbleColumnBlock` / `SoulSandBlock` / `MagmaBlock` / kelp / seagrass /
coral / concrete powder that is deterministic.

Interior of an instance: x ox..ox+11, z 2..10 (glass ring from `ctx.walls`), floor row Y0-1 is stone, build row Y0.
Scenario names start with `fluidx_` (`REDSTONE_ONLY=fluidx_`). Families:
  slope        getSpread / getSlopeDistance: a hole in the floor at every distance 0-7 (1-D corridor, both sides, ties, 2-D open field)
  levels       fluid heights: flowing levels of both fluids (falling / not) meeting the other fluid, `canBeReplacedWith`
  convert      source conversion over every kind of floor block (water converts, lava never)
  onto         flowing onto / falling onto every block family (replaceable plants, redstone parts, doors, slabs, ...)
  wlog         waterlogged blocks leaking, waterlogging by contact, un-waterloggable blocks
  contact      lava + water -> cobblestone / obsidian / stone / basalt in every geometry and at the tick boundaries
  sponge       absorption (BFS radius 6, 65 blocks, plants, waterlogged blocks, wet sponge, flowing water)
  bubble       soul sand / magma columns (`updateColumn`), cut columns, flowing water, ice/slab above
  plants       kelp / seagrass / tall seagrass / sea pickle / coral survival, support removal, dying coral (scheduled tick)
  concrete     concrete powder hardening next to / inside / falling into water
  border       fluid crossing chunk borders (x, z and the y section border)
Random draws that are NOT compared (explicit exclusions, see docs/parity/AREA_CATALOG.md BLOCK-06): random-tick kelp growth
(`age` and the 14 % draw), coral death delay (compared only as the range 60..99 ticks: before and after), dripstone and rain
cauldron filling (random ticks / weather), kelp `age` of player placement (`getStateForPlacement` draws).
"""


def register(add, ctx):
    Y = ctx.Y0
    walls = ctx.walls

    def put(ox, dx, y, z, st):
        return f"setblock {ox + dx} {y} {z} {st}"

    def hole(ox, dx, z):
        return [f"setblock {ox + dx} {Y - 1} {z} air", f"setblock {ox + dx} {Y - 2} {z} stone"]

    def fl(name, ts, build):
        for t in ts:
            add(name, lambda ox, b=build: walls(ox) + b(ox), t)

    # ------------------------------------------------------------------ slope finding
    def corridor(ox, src, dl, dr, sx=5):
        c = [f"fill {ox} {Y} 5 {ox + 11} {Y} 5 stone", f"fill {ox} {Y} 7 {ox + 11} {Y} 7 stone", put(ox, sx, Y, 6, src)]
        if dl is not None:
            c += hole(ox, sx - dl, 6)
        if dr is not None:
            c += hole(ox, sx + dr, 6)
        return c

    pairs = [(None, d) for d in range(0, 7)] + [(d, None) for d in range(1, 6)] + [(1, 2), (2, 2), (3, 5), (4, 4), (5, 3), (5, 6), (3, 3), (1, 6), (4, 1)]
    for src, ts in (("water", (8, 60)), ("lava", (45, 260))):
        for dl, dr in pairs:
            fl(f"fluidx_slope_{src}_{dl}_{dr}", ts, lambda ox, src=src, dl=dl, dr=dr: corridor(ox, src, dl, dr))
    # sloped source (flowing, level 3 start) and falling start
    for src, ts in (("water", (60,)), ("lava", (260,))):
        for dr in (1, 2, 3, 4, 5):
            fl(f"fluidx_slope_flowing_{src}_{dr}", ts, lambda ox, src=src, dr=dr: corridor(ox, f"{src}[level=1]", None, dr))
    # 2-D open field: a single hole at an offset, and several holes (BFS tie-breaking, direction order)
    fields = [[(2, 1)], [(3, 2)], [(1, 3)], [(4, 0)], [(0, -4)], [(-3, -3)], [(3, 3)], [(-2, 4)], [(0, 1)], [(1, 1)], [(2, 2), (-2, -2)],
              [(2, 0), (0, 2), (-2, 0), (0, -2)], [(3, 0), (-3, 0)], [(1, 2), (2, 1)], [(4, 4), (-4, -4), (4, -4)], [(0, 3), (3, 0)]]
    for src, ts in (("water", (60,)), ("lava", (260,))):
        for i, hs in enumerate(fields):
            def b(ox, src=src, hs=hs):
                c = [put(ox, 5, Y, 6, src)]
                for dx, dz in hs:
                    c += hole(ox, 5 + dx, 6 + dz)
                return c
            fl(f"fluidx_slope2d_{src}_{i}", ts, b)
    # obstacles in the way (walls with gaps), holes behind walls
    for src, ts in (("water", (60,)), ("lava", (260,))):
        def b(ox, src=src):
            c = [put(ox, 5, Y, 6, src), f"fill {ox + 3} {Y} 3 {ox + 3} {Y} 9 stone", put(ox, 3, Y, 6, "air")] + hole(ox, 1, 6)
            return c
        fl(f"fluidx_slope_gap_{src}", ts, b)
        def b2(ox, src=src):
            return [put(ox, 5, Y, 6, src), f"fill {ox + 3} {Y} 3 {ox + 3} {Y} 9 oak_fence", f"fill {ox + 7} {Y} 3 {ox + 7} {Y} 9 oak_slab[type=bottom]"] + hole(ox, 1, 6) + hole(ox, 9, 6)
        fl(f"fluidx_slope_shapes_{src}", ts, b2)

    # falling columns and terraces
    for src, ts in (("water", (3, 8, 30, 80)), ("lava", (12, 45, 130, 300))):
        def b(ox, src=src):
            return [f"fill {ox + 4} {Y} 4 {ox + 8} {Y + 1} 8 stone", f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 1} 7 air",
                    f"setblock {ox + 6} {Y + 3} 6 {src}"]
        fl(f"fluidx_basin_{src}", ts, b)
        def b2(ox, src=src):
            c = [put(ox, 1, Y + 4, 6, src)]
            for i in range(5):
                c.append(f"fill {ox + 1 + 2 * i} {Y} 2 {ox + 2 + 2 * i} {Y + 3 - i} 10 stone" if False else f"fill {ox + 1 + 2 * i} {Y} 5 {ox + 2 + 2 * i} {Y + 3 - i} 7 stone")
            return c
        fl(f"fluidx_stairs_{src}", ts, b2)
    # two sources side by side falling, source over a source
    for src, ts in (("water", (4, 30)), ("lava", (35, 200))):
        fl(f"fluidx_stack_{src}", ts, lambda ox, src=src: [put(ox, 5, Y + 3, 6, src), put(ox, 5, Y + 1, 6, src), put(ox, 8, Y + 2, 6, src), put(ox, 8, Y, 6, src)])
        fl(f"fluidx_line_{src}", ts, lambda ox, src=src: [f"fill {ox + 2} {Y} 6 {ox + 9} {Y} 6 {src}"])
        fl(f"fluidx_two_levels_{src}", ts, lambda ox, src=src: [put(ox, 4, Y, 6, src), put(ox, 8, Y + 1, 6, src), f"fill {ox + 6} {Y} 4 {ox + 6} {Y} 8 stone"])

    # ------------------------------------------------------------------ levels meeting the other fluid
    for k in (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 15):
        for first, second in (("lava", "water"), ("water", "lava")):
            for geom in ("above", "side", "below"):
                def b(ox, k=k, first=first, second=second, geom=geom):
                    c = [put(ox, 6, Y, 6, f"{first}[level={k}]")]
                    if geom == "above":
                        c.append(put(ox, 6, Y + 1, 6, second))
                    elif geom == "side":
                        c.append(put(ox, 7, Y, 6, second))
                    else:
                        c += [put(ox, 6, Y - 1, 6, "air"), put(ox, 6, Y - 2, 6, "stone"), put(ox, 6, Y, 6, f"{second}")] if False else [put(ox, 6, Y + 1, 6, f"{second}[level={k}]"), put(ox, 6, Y, 6, "air"), put(ox, 6, Y - 1, 6, f"{first}"), put(ox, 6, Y - 2, 6, "stone")]
                    return c
                fl(f"fluidx_level_{first}{k}_{second}_{geom}", (3, 35), b)

    # ------------------------------------------------------------------ source conversion over floor blocks
    floors = ["stone", "oak_slab[type=bottom]", "oak_slab[type=top]", "oak_slab[type=double]", "oak_stairs[facing=east,half=bottom]", "oak_stairs[facing=east,half=top]",
              "glass", "ice", "packed_ice", "leaves", "oak_leaves[persistent=true]", "barrier", "soul_sand", "snow[layers=1]", "snow[layers=8]", "oak_fence", "oak_trapdoor[open=false,half=bottom]",
              "oak_trapdoor[open=true,half=bottom]", "white_carpet", "honey_block", "slime_block", "hopper", "chest", "cauldron", "farmland", "dirt_path", "glass_pane",
              "scaffolding", "lily_pad", "water", "lava", "air", "kelp", "composter", "end_portal_frame", "enchanting_table", "bell", "anvil", "campfire", "lantern",
              "oak_sign", "torch", "cobblestone_wall", "iron_bars", "chain[axis=y]", "sea_pickle", "turtle_egg", "powder_snow", "sculk_sensor", "cake", "bamboo",
              "grass_block", "magma_block", "bubble_column", "piston[facing=up,extended=false]", "dragon_egg", "heavy_core", "mud"]
    for src in ("water", "lava"):
        for blk in floors:
            def b(ox, src=src, blk=blk):
                return [put(ox, 4, Y, 6, src), put(ox, 6, Y, 6, src), f"fill {ox + 4} {Y} 5 {ox + 6} {Y} 5 stone", f"fill {ox + 4} {Y} 7 {ox + 6} {Y} 7 stone",
                        put(ox, 3, Y, 6, "stone"), put(ox, 7, Y, 6, "stone"), put(ox, 5, Y - 2, 6, "stone"), put(ox, 5, Y - 1, 6, blk)]
            nm = blk.split("[")[0] + ("_" + blk.split("[")[1].rstrip("]").replace("=", "").replace(",", "_") if "[" in blk else "")
            fl(f"fluidx_convert_{src}_{nm}", (12,) if src == "water" else (70,), b)
    # three sources, diagonal sources, source adjacent over flowing, re-conversion after removal
    fl("fluidx_convert_diag", (15, 40), lambda ox: [put(ox, 4, Y, 5, "water"), put(ox, 6, Y, 7, "water"), put(ox, 5, Y, 6, "air")])
    fl("fluidx_convert_three", (3, 15), lambda ox: [put(ox, 4, Y, 6, "water"), put(ox, 6, Y, 6, "water"), put(ox, 5, Y, 5, "water"), put(ox, 5, Y, 7, "water")])
    fl("fluidx_convert_falling_neighbours", (3, 15, 40), lambda ox: [put(ox, 4, Y, 6, "water[level=8]"), put(ox, 6, Y, 6, "water[level=8]"), put(ox, 4, Y + 1, 6, "water"), put(ox, 6, Y + 1, 6, "water")])
    fl("fluidx_convert_reflow", (2, 20, 60), lambda ox: [f"fill {ox + 3} {Y} 5 {ox + 7} {Y} 7 water", "tick 8", f"setblock {ox + 5} {Y} 6 air", "tick 4", f"setblock {ox + 4} {Y} 6 air",
                                                          f"setblock {ox + 6} {Y} 6 air"])

    # ------------------------------------------------------------------ flowing onto / falling onto block families
    fam = ["short_grass", "fern", "dead_bush", "poppy", "dandelion", "oak_sapling", "torch", "wall_torch[facing=east]",
           "redstone_torch", "redstone_wall_torch[facing=east]", "soul_torch", "rail", "powered_rail", "detector_rail", "activator_rail", "oak_sign", "oak_wall_sign[facing=east]",
           "oak_hanging_sign", "stone_button[face=floor]", "lever[face=floor]", "white_carpet",
           "oak_trapdoor[open=true,facing=east]", "oak_slab[type=bottom]", "oak_slab[type=top]", "oak_slab[type=double]", "oak_stairs[facing=east]", "snow[layers=1]", "snow[layers=5]",
           "vine[east=true]", "ladder[facing=east]", "cobweb", "redstone_wire", "repeater[facing=east]", "comparator[facing=east]", "tripwire", "tripwire_hook[facing=east]", "cactus",
           "sugar_cane", "fire", "soul_fire", "nether_wart", "wheat[age=3]", "pumpkin_stem", "lily_pad", "kelp", "seagrass", "tall_seagrass[half=lower]", "sea_pickle", "candle",
           "turtle_egg", "white_banner", "skeleton_skull", "flower_pot", "potted_poppy", "anvil", "chest", "lantern", "chain[axis=y]",
           "oak_fence", "cobblestone_wall", "glass_pane", "iron_bars", "end_rod", "lightning_rod", "cauldron", "hopper", "scaffolding", "powder_snow", "moss_carpet",
           "big_dripleaf", "bamboo", "cave_vines", "glow_lichen[down=true]", "sculk_vein[down=true]", "hanging_roots", "spore_blossom",
           "frogspawn", "oak_pressure_plate", "stone_pressure_plate", "light_weighted_pressure_plate", "oak_fence_gate", "oak_leaves[persistent=true]", "glass", "ice", "stone", "sand",
           "gravel", "tnt", "sponge", "wet_sponge", "sweet_berry_bush", "cocoa[facing=east]", "end_portal_frame", "nether_portal", "bubble_column", "water", "lava",
           "pale_moss_carpet", "leaf_litter", "firefly_bush", "bush", "short_dry_grass", "tall_dry_grass", "wildflowers", "cactus_flower", "dried_ghast", "copper_torch"]
    for blk in fam:
        nm = blk.split("[")[0] + ("_" + blk.split("[")[1].split("=")[1].split(",")[0].rstrip("]") if "[" in blk else "")
        fl(f"fluidx_onto_water_{nm}", (25,), lambda ox, blk=blk: [put(ox, 3, Y, 6, "water"), put(ox, 4, Y, 6, blk), put(ox, 8, Y, 6, blk)])
        fl(f"fluidx_fall_water_{nm}", (25,), lambda ox, blk=blk: [put(ox, 6, Y, 6, blk), put(ox, 6, Y + 1, 6, "water")])
        fl(f"fluidx_onto_lava_{nm}", (100,), lambda ox, blk=blk: [put(ox, 3, Y, 6, "lava"), put(ox, 4, Y, 6, blk), put(ox, 6, Y, 6, blk), put(ox, 6, Y + 1, 6, "lava") if False else put(ox, 9, Y, 6, blk)])
        fl(f"fluidx_fall_lava_{nm}", (100,), lambda ox, blk=blk: [put(ox, 6, Y, 6, blk), put(ox, 6, Y + 1, 6, "lava")])

    dbl = {"tall_grass": ("tall_grass[half=lower]", "tall_grass[half=upper]"), "large_fern": ("large_fern[half=lower]", "large_fern[half=upper]"),
           "oak_door": ("oak_door[half=lower,facing=east]", "oak_door[half=upper,facing=east]"), "iron_door": ("iron_door[half=lower,facing=east]", "iron_door[half=upper,facing=east]"),
           "small_dripleaf": ("small_dripleaf[half=lower]", "small_dripleaf[half=upper]"), "sunflower": ("sunflower[half=lower]", "sunflower[half=upper]"),
           "red_bed": ("red_bed[part=foot,facing=east]", "red_bed[part=head,facing=east]")}
    for nm, (lo, up) in dbl.items():
        two = (lambda ox, lo=lo, up=up, nm=nm, dx=0: [put(ox, 4, Y, 6, lo), put(ox, 4 + (1 if nm == "red_bed" else 0), Y + (0 if nm == "red_bed" else 1), 6, up)])
        fl(f"fluidx_onto_water_double_{nm}", (25,), lambda ox, lo=lo, up=up, nm=nm: [put(ox, 3, Y, 6, "water"), put(ox, 4, Y, 6, lo), put(ox, 5 if nm == "red_bed" else 4, Y if nm == "red_bed" else Y + 1, 6, up)])
        fl(f"fluidx_fall_water_double_{nm}", (25,), lambda ox, lo=lo, up=up, nm=nm: [put(ox, 6, Y, 6, lo), put(ox, 7 if nm == "red_bed" else 6, Y if nm == "red_bed" else Y + 1, 6, up), put(ox, 6, Y + 2, 6, "water")])
        fl(f"fluidx_onto_lava_double_{nm}", (100,), lambda ox, lo=lo, up=up, nm=nm: [put(ox, 3, Y, 6, "lava"), put(ox, 4, Y, 6, lo), put(ox, 5 if nm == "red_bed" else 4, Y if nm == "red_bed" else Y + 1, 6, up)])

    # ------------------------------------------------------------------ waterlogging
    wl = ["oak_slab[type=bottom]", "oak_slab[type=top]", "oak_slab[type=double]", "oak_stairs[facing=east,half=bottom]", "oak_stairs[facing=west,half=top]",
          "oak_fence", "glass_pane", "iron_bars", "chain[axis=x]", "lantern", "soul_lantern[hanging=true]", "campfire", "oak_sign", "oak_wall_sign[facing=east]", "ladder[facing=north]",
          "scaffolding", "sea_pickle[pickles=3]", "candle[candles=2]", "conduit", "lightning_rod[facing=up]", "chest", "ender_chest", "barrier", "tube_coral_fan", "tube_coral_wall_fan[facing=east]",
          "big_dripleaf", "oak_trapdoor[open=false,half=bottom]", "oak_trapdoor[open=true,half=top,facing=east]", "cobblestone_wall",
          "decorated_pot", "sculk_sensor", "calibrated_sculk_sensor", "sculk_shrieker", "amethyst_cluster[facing=up]", "glow_lichen[down=true]", "sculk_vein[down=true]",
          "mangrove_roots", "hanging_roots", "copper_grate", "oak_hanging_sign", "heavy_core", "oak_fence_gate", "stone", "glass", "dirt", "hopper", "cauldron",
          "copper_chest", "resin_clump[down=true]", "cave_vines", "end_rod", "bell[attachment=floor]", "composter", "stonecutter", "lectern", "chain[axis=y]"]
    for blk in wl:
        nm = blk.split("[")[0] + ("_" + blk.split("[")[1].split("=")[1].split(",")[0].rstrip("]") if "[" in blk else "")
        fl(f"fluidx_wlog_by_water_{nm}", (3, 30), lambda ox, blk=blk: [put(ox, 6, Y, 6, "water"), put(ox, 7, Y, 6, blk), put(ox, 5, Y, 6, blk)])
        fl(f"fluidx_wlog_into_{nm}", (3, 5, 6, 7, 9, 10, 11, 12, 13, 15), lambda ox, blk=blk: [put(ox, 6, Y, 6, blk)] + [f"setblock {ox + 6} {Y} 6 {blk}", f"setblock {ox + 6} {Y + 1} 6 water"])
        if "waterlogged" not in blk and ("[" not in blk or "]" in blk):
            wb = blk[:-1] + ",waterlogged=true]" if "[" in blk else blk + "[waterlogged=true]"
            fl(f"fluidx_wlog_leak_{nm}", (3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 20, 30), lambda ox, wb=wb: [put(ox, 6, Y, 6, wb), put(ox, 4, Y, 6, wb), put(ox, 8, Y + 1, 6, wb)])
    fl("fluidx_wlog_replace_water", (3, 10), lambda ox: [put(ox, 6, Y, 6, "water"), put(ox, 6, Y, 6, "oak_slab[type=bottom,waterlogged=true]"), put(ox, 6, Y, 6, "air")])
    fl("fluidx_wlog_slab_double", (3, 10), lambda ox: [put(ox, 6, Y, 6, "oak_slab[type=bottom,waterlogged=true]"), put(ox, 6, Y, 6, "oak_slab[type=double,waterlogged=false]")])
    fl("fluidx_wlog_support_break", (3, 5, 7, 10, 13, 20, 40), lambda ox: [put(ox, 6, Y, 6, "oak_sign[waterlogged=true]"), put(ox, 6, Y - 1, 6, "air"), put(ox, 6, Y - 2, 6, "stone")])
    fl("fluidx_wlog_stairs_wall", (3, 30), lambda ox: [put(ox, 6, Y, 6, "oak_stairs[facing=east,half=bottom,waterlogged=true]"), put(ox, 6, Y, 5, "stone"), put(ox, 6, Y, 7, "stone")])
    fl("fluidx_wlog_stairs_wall_top", (3, 30), lambda ox: [put(ox, 6, Y, 6, "oak_stairs[facing=east,half=top,waterlogged=true]"), put(ox, 6, Y, 5, "stone"), put(ox, 6, Y, 7, "stone")])
    fl("fluidx_wlog_slab_row", (3, 30), lambda ox: [f"fill {ox + 3} {Y} 6 {ox + 9} {Y} 6 oak_slab[type=bottom,waterlogged=true]", put(ox, 6, Y, 6, "air")])
    fl("fluidx_wlog_slab_top_row", (3, 30), lambda ox: [put(ox, 3, Y, 6, "water"), f"fill {ox + 4} {Y} 6 {ox + 9} {Y} 6 oak_slab[type=top]", f"fill {ox + 4} {Y + 1} 6 {ox + 9} {Y + 1} 6 oak_slab[type=bottom]"])

    # ------------------------------------------------------------------ lava / water contact (generators)
    nb = [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, 1, 0), (0, -1, 0)]
    for k in (0, 1, 2, 3, 7):
        for wk in (0, 3, 7):
            for di, (dx, dy, dz) in enumerate(nb):
                def b(ox, k=k, wk=wk, dx=dx, dy=dy, dz=dz):
                    c = []
                    if dy == -1:
                        c += [put(ox, 6, Y - 1, 6, "air"), put(ox, 6, Y - 2, 6, "stone")]
                    lav = put(ox, 6, Y, 6, f"lava[level={k}]")
                    wat = put(ox + dx, 6 + dx * 0 + 0, Y + dy, 6 + dz, f"water[level={wk}]") if False else f"setblock {ox + 6 + dx} {Y + dy} {6 + dz} water[level={wk}]"
                    return c + [lav, wat]
                fl(f"fluidx_contact_L{k}_W{wk}_d{di}", (2, 12, 40), b)
    # water first, lava arriving later (lava tick 30) and water flowing into lava sources
    fl("fluidx_contact_late_lava", (6, 31, 60), lambda ox: [put(ox, 6, Y, 6, "water"), "tick 3", put(ox, 6, Y + 1, 6, "lava")])
    fl("fluidx_contact_lava_pool_water_flows", (10, 40, 100), lambda ox: [f"fill {ox + 3} {Y} 4 {ox + 8} {Y} 8 lava", put(ox, 1, Y + 2, 6, "water"), put(ox, 2, Y + 1, 6, "water")])
    fl("fluidx_contact_water_pool_lava_flows", (10, 40, 100), lambda ox: [f"fill {ox + 3} {Y} 4 {ox + 8} {Y} 8 water", put(ox, 1, Y + 2, 6, "lava"), put(ox, 2, Y + 1, 6, "lava")])
    fl("fluidx_contact_both_sides", (10, 40, 100), lambda ox: [put(ox, 2, Y, 6, "lava"), put(ox, 10, Y, 6, "water")])
    fl("fluidx_contact_cascade", (10, 40, 100), lambda ox: [f"fill {ox + 5} {Y} 6 {ox + 5} {Y + 4} 6 stone", put(ox, 5, Y + 5, 6, "lava"), put(ox, 8, Y + 3, 6, "water")])
    fl("fluidx_contact_waterfall_on_lava", (5, 30, 100), lambda ox: [f"fill {ox + 3} {Y} 3 {ox + 9} {Y} 9 lava", put(ox, 6, Y + 3, 6, "water")])
    fl("fluidx_contact_lavafall_on_water", (5, 30, 100), lambda ox: [f"fill {ox + 3} {Y} 3 {ox + 9} {Y} 9 water", put(ox, 6, Y + 3, 6, "lava")])
    for below in ("soul_soil", "soul_sand", "stone", "blue_ice", "packed_ice", "dirt"):
        for adj in ("blue_ice", "packed_ice", "stone"):
            for geom in ("side", "up", "flow"):
                def b(ox, below=below, adj=adj, geom=geom):
                    c = [put(ox, 6, Y - 1, 6, below)]
                    if geom == "side":
                        c += [put(ox, 7, Y, 6, adj), put(ox, 6, Y, 6, "lava")]
                    elif geom == "up":
                        c += [put(ox, 6, Y + 1, 6, adj), put(ox, 6, Y, 6, "lava")]
                    else:
                        c += [put(ox, 5, Y - 1, 6, "stone"), put(ox, 7, Y, 6, adj), put(ox, 4, Y, 6, "lava")]
                    return c
                fl(f"fluidx_basalt_{below}_{adj}_{geom}", (3, 40), b)
    fl("fluidx_basalt_water_adjacent", (3, 40), lambda ox: [put(ox, 6, Y - 1, 6, "soul_soil"), put(ox, 7, Y, 6, "blue_ice"), put(ox, 5, Y, 6, "water"), put(ox, 6, Y, 6, "lava")])
    fl("fluidx_basalt_flowing_lava", (3, 40, 90), lambda ox: [f"fill {ox + 3} {Y - 1} 6 {ox + 9} {Y - 1} 6 soul_soil", put(ox, 9, Y, 6, "blue_ice"), put(ox, 3, Y, 6, "lava")])

    # ------------------------------------------------------------------ sponge
    fl("fluidx_sponge_cube_centre", (2, 5, 40), lambda ox: [f"fill {ox + 1} {Y} 3 {ox + 11} {Y + 3} 9 water", put(ox, 6, Y + 1, 6, "sponge")])
    fl("fluidx_sponge_cube_corner", (2, 5, 40), lambda ox: [f"fill {ox + 1} {Y} 3 {ox + 11} {Y + 3} 9 water", put(ox, 1, Y, 3, "sponge")])
    fl("fluidx_sponge_cube_edge_top", (2, 5, 40), lambda ox: [f"fill {ox + 1} {Y} 3 {ox + 11} {Y + 3} 9 water", put(ox, 6, Y + 3, 9, "sponge")])
    fl("fluidx_sponge_floor_layer", (2, 5, 40), lambda ox: [f"fill {ox} {Y} 2 {ox + 11} {Y} 10 water", put(ox, 6, Y, 6, "sponge")])
    fl("fluidx_sponge_wet", (3, 30), lambda ox: [f"fill {ox + 3} {Y} 3 {ox + 9} {Y} 9 water", put(ox, 6, Y, 6, "wet_sponge")])
    fl("fluidx_sponge_plants", (3, 30), lambda ox: [f"fill {ox + 3} {Y} 3 {ox + 9} {Y + 2} 9 water", put(ox, 5, Y, 6, "kelp"), put(ox, 7, Y, 6, "seagrass"),
                                                    put(ox, 4, Y, 4, "sea_pickle"), put(ox, 8, Y, 8, "oak_slab[type=bottom,waterlogged=true]"), put(ox, 6, Y + 1, 5, "tall_seagrass[half=lower]"),
                                                    put(ox, 6, Y + 2, 5, "tall_seagrass[half=upper]"), put(ox, 6, Y, 7, "sponge")])
    fl("fluidx_sponge_lava", (3, 30), lambda ox: [f"fill {ox + 3} {Y} 3 {ox + 9} {Y} 9 lava", put(ox, 6, Y, 6, "sponge")])
    fl("fluidx_sponge_flowing", (3, 8, 40), lambda ox: [put(ox, 3, Y, 6, "water"), put(ox, 7, Y, 6, "sponge")])
    fl("fluidx_sponge_flowing_behind", (3, 8, 40), lambda ox: [put(ox, 3, Y + 2, 6, "water"), put(ox, 7, Y, 6, "sponge"), put(ox, 7, Y + 1, 6, "sponge")])
    fl("fluidx_sponge_far", (3, 40), lambda ox: [f"fill {ox + 1} {Y} 6 {ox + 11} {Y} 6 water", put(ox, 6, Y, 5, "sponge")])
    fl("fluidx_sponge_tall_column", (3, 40), lambda ox: [f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 5} 6 water", put(ox, 6, Y + 3, 5, "sponge")])
    fl("fluidx_sponge_two", (3, 40), lambda ox: [f"fill {ox + 2} {Y} 3 {ox + 10} {Y + 1} 9 water", put(ox, 4, Y, 6, "sponge"), put(ox, 8, Y, 6, "sponge")])
    fl("fluidx_sponge_pushed", (3, 12, 40), lambda ox: [f"fill {ox + 5} {Y} 3 {ox + 9} {Y} 9 water", put(ox, 2, Y, 6, "sticky_piston[facing=east]"), put(ox, 3, Y, 6, "sponge"), put(ox, 2, Y + 1, 6, "redstone_block")])
    fl("fluidx_sponge_stairs", (3, 30), lambda ox: [f"fill {ox + 3} {Y} 3 {ox + 9} {Y} 9 oak_stairs[waterlogged=true,facing=east]", put(ox, 6, Y + 1, 6, "sponge")])
    fl("fluidx_sponge_bubble", (3, 30), lambda ox: [put(ox, 6, Y - 1, 6, "soul_sand"), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 3} 6 water", put(ox, 6, Y + 4, 6, "sponge")])
    fl("fluidx_sponge_by_neighbour", (3, 30), lambda ox: [f"fill {ox + 3} {Y} 3 {ox + 9} {Y} 9 air", put(ox, 6, Y, 6, "sponge"), put(ox, 7, Y, 6, "water")])
    fl("fluidx_sponge_replaced_dry", (3, 30), lambda ox: [put(ox, 6, Y, 6, "sponge"), put(ox, 6, Y, 7, "water")])

    # ------------------------------------------------------------------ bubble columns
    for base in ("soul_sand", "magma_block"):
        for h in (1, 2, 3, 5):
            for t in (1, 2, 4, 8, 40):
                add(f"fluidx_bubble_{base}_h{h}", lambda ox, base=base, h=h: walls(ox) + [put(ox, 6, Y - 1, 6, base), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + h - 1} 6 water"], t)
        for t in (1, 3, 10):
            add(f"fluidx_bubble_{base}_water_then_base", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 2} 6 water", "tick 4", put(ox, 6, Y - 1, 6, base)], t)
            add(f"fluidx_bubble_{base}_air_above", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), put(ox, 6, Y, 6, "water"), put(ox, 6, Y + 1, 6, "water"), "tick 6", put(ox, 6, Y + 2, 6, "stone")], t)
            add(f"fluidx_bubble_{base}_cut", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 4} 6 water", "tick 6", put(ox, 6, Y + 2, 6, "stone")], t)
            add(f"fluidx_bubble_{base}_remove_water", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 3} 6 water", "tick 6", put(ox, 6, Y + 1, 6, "air")], t)
            add(f"fluidx_bubble_{base}_remove_base", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 3} 6 water", "tick 6", put(ox, 6, Y - 1, 6, "stone")], t)
            add(f"fluidx_bubble_{base}_flowing_water", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), put(ox, 6, Y + 3, 6, "water")], t)
            add(f"fluidx_bubble_{base}_flowing_over", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), put(ox, 3, Y, 6, "water")], t)
            add(f"fluidx_bubble_{base}_two_cols", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), put(ox, 7, Y - 1, 6, "soul_sand" if base == "magma_block" else "magma_block"), f"fill {ox + 6} {Y} 6 {ox + 7} {Y + 2} 6 water"], t)
            add(f"fluidx_bubble_{base}_waterlogged_slab", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), put(ox, 6, Y, 6, "oak_slab[type=bottom,waterlogged=true]"), put(ox, 6, Y + 1, 6, "water")], t)
            add(f"fluidx_bubble_{base}_through_slab", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), put(ox, 6, Y, 6, "water"), put(ox, 6, Y + 1, 6, "oak_slab[type=bottom,waterlogged=true]"), put(ox, 6, Y + 2, 6, "water")], t)
            add(f"fluidx_bubble_{base}_ice_above", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 1} 6 water", put(ox, 6, Y + 2, 6, "ice")], t)
            add(f"fluidx_bubble_{base}_kelp", lambda ox, base=base: walls(ox) + [put(ox, 6, Y - 1, 6, base), put(ox, 6, Y, 6, "kelp[age=3]"), put(ox, 6, Y + 1, 6, "water")], t)
    for t in (1, 3, 10, 40):
        add("fluidx_bubble_orphan", lambda ox: walls(ox) + [put(ox, 6, Y, 6, "bubble_column[drag=true]")], t)
        add("fluidx_bubble_orphan_up", lambda ox: walls(ox) + [put(ox, 6, Y, 6, "bubble_column[drag=false]"), put(ox, 6, Y + 1, 6, "water")], t)
        add("fluidx_bubble_over_stone", lambda ox: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 6, Y, 6, "bubble_column[drag=false]")], t)
        add("fluidx_bubble_water_flows_in", lambda ox: walls(ox) + [put(ox, 6, Y - 1, 6, "soul_sand"), put(ox, 6, Y, 6, "air"), put(ox, 3, Y, 6, "water")], t)
        add("fluidx_bubble_replace_by_stone", lambda ox: walls(ox) + [put(ox, 6, Y - 1, 6, "soul_sand"), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 2} 6 water", "tick 5", put(ox, 6, Y, 6, "stone")], t)
        add("fluidx_bubble_fall_in_sand", lambda ox: walls(ox) + [put(ox, 6, Y - 1, 6, "soul_sand"), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 2} 6 water", put(ox, 6, Y + 4, 6, "sand")], t)
    for powder in ("white_concrete_powder", "red_concrete_powder", "black_concrete_powder"):
        for t in (3, 10, 25):
            add(f"fluidx_bubble_{powder}", lambda ox, powder=powder: walls(ox) + [put(ox, 6, Y - 1, 6, "soul_sand"), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 2} 6 water", put(ox, 6, Y + 5, 6, powder)], t)
            add(f"fluidx_bubble_magma_{powder}", lambda ox, powder=powder: walls(ox) + [put(ox, 6, Y - 1, 6, "magma_block"), f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 2} 6 water", put(ox, 6, Y + 5, 6, powder)], t)

    # ------------------------------------------------------------------ plants in water
    supports = ["sand", "dirt", "stone", "gravel", "glass", "ice", "packed_ice", "blue_ice", "magma_block", "soul_sand", "oak_slab[type=bottom]", "oak_slab[type=top]", "oak_leaves[persistent=true]", "air", "barrier",
                "kelp", "seagrass", "grass_block", "mud", "clay", "snow_block", "red_sand", "cobblestone", "farmland", "oak_fence", "water", "lava", "honey_block", "slime_block", "sea_pickle"]
    plants = [("kelp[age=0]", 3), ("seagrass", 1), ("tall_seagrass[half=lower]", 2), ("sea_pickle[pickles=2]", 1)]
    for pl, _ in plants:
        pn = pl.split("[")[0]
        for sup in supports:
            sn = sup.split("[")[0] + ("_" + sup.split("=")[1].rstrip("]") if "[" in sup else "")
            def b(ox, pl=pl, sup=sup):
                c = [put(ox, 6, Y - 2, 6, "stone"), put(ox, 6, Y - 1, 6, sup), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 3} 7 water", put(ox, 6, Y, 6, pl)]
                if pl.startswith("tall_seagrass"):
                    c.append(put(ox, 6, Y + 1, 6, "tall_seagrass[half=upper]"))
                return c
            fl(f"fluidx_plant_{pn}_on_{sn}", (3, 12), b)
        fl(f"fluidx_plant_{pn}_dry", (3, 12), lambda ox, pl=pl: [put(ox, 6, Y - 1, 6, "dirt"), put(ox, 6, Y, 6, pl)] + ([put(ox, 6, Y + 1, 6, "tall_seagrass[half=upper]")] if pl.startswith("tall_seagrass") else []))
        fl(f"fluidx_plant_{pn}_drain", (3, 12, 40), lambda ox, pl=pl: [put(ox, 6, Y - 1, 6, "dirt"), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 3} 7 water", put(ox, 6, Y, 6, pl)]
              + ([put(ox, 6, Y + 1, 6, "tall_seagrass[half=upper]")] if pl.startswith("tall_seagrass") else []) + ["tick 4", f"fill {ox + 5} {Y + 1} 5 {ox + 7} {Y + 3} 7 air"])
        fl(f"fluidx_plant_{pn}_remove_support", (3, 12, 40), lambda ox, pl=pl: [put(ox, 6, Y - 1, 6, "dirt"), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 3} 7 water", put(ox, 6, Y, 6, pl)]
              + ([put(ox, 6, Y + 1, 6, "tall_seagrass[half=upper]")] if pl.startswith("tall_seagrass") else []) + ["tick 3", put(ox, 6, Y - 1, 6, "air")])
        fl(f"fluidx_plant_{pn}_flow_in", (3, 12, 40), lambda ox, pl=pl: [put(ox, 6, Y - 1, 6, "dirt"), put(ox, 6, Y, 6, pl), put(ox, 3, Y, 6, "water")]
              + ([put(ox, 6, Y + 1, 6, "tall_seagrass[half=upper]")] if pl.startswith("tall_seagrass") else []))
    fl("fluidx_kelp_column", (3, 12, 40), lambda ox: [put(ox, 6, Y - 1, 6, "dirt"), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 5} 7 water", f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 3} 6 kelp_plant", put(ox, 6, Y + 4, 6, "kelp[age=7]")])
    fl("fluidx_kelp_on_kelp", (3, 12, 40), lambda ox: [put(ox, 6, Y - 1, 6, "dirt"), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 5} 7 water", put(ox, 6, Y, 6, "kelp_plant"), put(ox, 6, Y + 1, 6, "kelp[age=4]"), put(ox, 6, Y + 2, 6, "kelp[age=1]")])
    fl("fluidx_tall_seagrass_half_removed", (3, 12), lambda ox: [put(ox, 6, Y - 1, 6, "dirt"), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 3} 7 water", put(ox, 6, Y, 6, "tall_seagrass[half=lower]"), put(ox, 6, Y + 1, 6, "tall_seagrass[half=upper]"), "tick 3", put(ox, 6, Y + 1, 6, "water")])
    fl("fluidx_tall_seagrass_lower_removed", (3, 12), lambda ox: [put(ox, 6, Y - 1, 6, "dirt"), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 3} 7 water", put(ox, 6, Y, 6, "tall_seagrass[half=lower]"), put(ox, 6, Y + 1, 6, "tall_seagrass[half=upper]"), "tick 3", put(ox, 6, Y, 6, "water")])
    # coral: dies when no water (scheduled tick 60..99 ticks later); compared at 25 (alive) and 110 (dead)
    corals = ["tube_coral", "brain_coral", "bubble_coral", "fire_coral", "horn_coral", "tube_coral_block", "tube_coral_fan", "tube_coral_wall_fan[facing=east]", "brain_coral_fan",
              "horn_coral_wall_fan[facing=north]", "dead_tube_coral", "dead_tube_coral_fan"]
    for cn in corals:
        nm = cn.split("[")[0]
        for t in (25, 110):
            add(f"fluidx_coral_dry_{nm}", lambda ox, cn=cn: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 6, Y, 6, cn)], t)
            add(f"fluidx_coral_wet_{nm}", lambda ox, cn=cn: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 6, Y, 6, "water"), put(ox, 6, Y, 6, cn if "waterlogged" in cn else (cn[:-1] + ",waterlogged=true]" if "[" in cn else cn)) if "fan" in cn or cn.endswith("coral") else put(ox, 6, Y, 6, cn)], t)
            add(f"fluidx_coral_drain_{nm}", lambda ox, cn=cn: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 2} 7 water", put(ox, 6, Y, 6, cn), "tick 3", f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 2} 7 air"], t)
        add(f"fluidx_coral_beside_water_{nm}", lambda ox, cn=cn: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 7, Y, 6, "water"), put(ox, 6, Y, 6, cn)], 110)
        add(f"fluidx_coral_block_beside_{nm}", lambda ox, cn=cn: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 6, Y, 6, cn), put(ox, 7, Y, 6, "tube_coral_block")], 110)
    for t in (25, 110):
        add("fluidx_coral_block_dry", lambda ox: walls(ox) + [f"fill {ox + 4} {Y} 4 {ox + 8} {Y + 1} 8 brain_coral_block"], t)
        add("fluidx_coral_block_wet", lambda ox: walls(ox) + [f"fill {ox + 4} {Y} 4 {ox + 8} {Y + 1} 8 brain_coral_block", put(ox, 6, Y + 2, 6, "water")], t)

    # ------------------------------------------------------------------ concrete powder
    cols = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]
    for c in cols:
        fl(f"fluidx_concrete_{c}_beside", (3,), lambda ox, c=c: [put(ox, 6, Y, 6, f"{c}_concrete_powder"), put(ox, 7, Y, 6, "water")])
    for c in ("white", "red"):
        p = f"{c}_concrete_powder"
        fl(f"fluidx_concrete_{c}_in_water", (3, 12), lambda ox, p=p: [put(ox, 6, Y, 6, "water"), put(ox, 6, Y, 6, p)])
        fl(f"fluidx_concrete_{c}_below", (3, 12), lambda ox, p=p: [put(ox, 6, Y + 1, 6, "water"), put(ox, 6, Y, 6, p)])
        fl(f"fluidx_concrete_{c}_above_ok", (3, 12), lambda ox, p=p: [put(ox, 6, Y, 6, "water"), put(ox, 6, Y + 1, 6, p)])
        fl(f"fluidx_concrete_{c}_flow", (3, 12, 30), lambda ox, p=p: [put(ox, 6, Y, 6, p), put(ox, 3, Y, 6, "water")])
        fl(f"fluidx_concrete_{c}_lava", (3, 12), lambda ox, p=p: [put(ox, 6, Y, 6, p), put(ox, 7, Y, 6, "lava")])
        fl(f"fluidx_concrete_{c}_waterlogged", (3, 12), lambda ox, p=p: [put(ox, 6, Y, 6, p), put(ox, 7, Y, 6, "oak_slab[waterlogged=true]")])
        fl(f"fluidx_concrete_{c}_fall_into_water", (8, 25), lambda ox, p=p: [f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 1} 6 water", put(ox, 6, Y + 4, 6, p)])
        fl(f"fluidx_concrete_{c}_fall_beside_water", (8, 25), lambda ox, p=p: [put(ox, 7, Y, 6, "water"), put(ox, 6, Y + 4, 6, p)])
        fl(f"fluidx_concrete_{c}_fall_over_water_surface", (8, 25), lambda ox, p=p: [put(ox, 6, Y - 1, 6, "stone"), put(ox, 6, Y, 6, "water[level=3]"), put(ox, 6, Y + 4, 6, p)])
        fl(f"fluidx_concrete_{c}_fall_flowing_water", (8, 25), lambda ox, p=p: [put(ox, 6, Y, 6, "water[level=1]"), put(ox, 6, Y + 4, 6, p)])
        fl(f"fluidx_concrete_{c}_fall_through_lava", (8, 25), lambda ox, p=p: [f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 1} 6 lava", put(ox, 6, Y + 4, 6, p)])
        fl(f"fluidx_concrete_{c}_pushed", (4, 12, 30), lambda ox, p=p: [put(ox, 3, Y, 6, "piston[facing=east]"), put(ox, 4, Y, 6, p), put(ox, 5, Y, 6, "water") if False else put(ox, 5, Y + 1, 6, "water"), put(ox, 3, Y + 1, 6, "redstone_block")])

    # ------------------------------------------------------------------ pistons moving fluids
    fl("fluidx_piston_pull_water", (3, 12, 30), lambda ox: [put(ox, 3, Y, 6, "sticky_piston[facing=east]"), put(ox, 4, Y, 6, "stone"), put(ox, 5, Y, 6, "water"), put(ox, 3, Y + 1, 6, "redstone_block"), "tick 8", put(ox, 3, Y + 1, 6, "air")])
    fl("fluidx_piston_push_into_water", (3, 12, 30), lambda ox: [put(ox, 3, Y, 6, "piston[facing=east]"), put(ox, 4, Y, 6, "stone"), f"fill {ox + 5} {Y} 6 {ox + 7} {Y} 6 water", put(ox, 3, Y + 1, 6, "redstone_block")])
    fl("fluidx_piston_push_waterlogged", (3, 12, 30), lambda ox: [put(ox, 3, Y, 6, "piston[facing=east]"), put(ox, 4, Y, 6, "oak_slab[waterlogged=true,type=bottom]"), put(ox, 3, Y + 1, 6, "redstone_block")])
    fl("fluidx_piston_head_in_water", (3, 12, 30), lambda ox: [f"fill {ox + 3} {Y} 5 {ox + 8} {Y} 7 water", put(ox, 3, Y, 6, "piston[facing=east]"), put(ox, 3, Y + 1, 6, "redstone_block"), "tick 8", put(ox, 3, Y + 1, 6, "air")])
    fl("fluidx_piston_push_into_lava", (3, 12, 40), lambda ox: [put(ox, 3, Y, 6, "piston[facing=east]"), put(ox, 4, Y, 6, "stone"), f"fill {ox + 5} {Y} 6 {ox + 7} {Y} 6 lava", put(ox, 3, Y + 1, 6, "redstone_block")])
    fl("fluidx_piston_water_blocks", (3, 12, 30), lambda ox: [put(ox, 3, Y, 6, "piston[facing=east]"), put(ox, 4, Y, 6, "water"), put(ox, 3, Y + 1, 6, "redstone_block")])
    fl("fluidx_piston_vs_flow", (3, 12, 30), lambda ox: [put(ox, 3, Y, 6, "piston[facing=east]"), put(ox, 3, Y + 1, 6, "redstone_block"), put(ox, 6, Y + 3, 6, "water")])

    # ------------------------------------------------------------------ chunk and section borders
    def wide(ox, n):
        return [f"fill {ox - 1} {Y} 1 {ox + 16 * n - 4} {Y + 1} 1 glass", f"fill {ox - 1} {Y} 11 {ox + 16 * n - 4} {Y + 1} 11 glass",
                f"fill {ox - 1} {Y} 1 {ox - 1} {Y + 1} 11 glass", f"fill {ox + 16 * n - 4} {Y} 1 {ox + 16 * n - 4} {Y + 1} 11 glass"]
    for src, ts in (("water", (10, 60)), ("lava", (50, 260))):
        for sxo in (8, 11, 13):
            for dl in (None, 1, 3, 5):
                def b(ox, src=src, sxo=sxo, dl=dl):
                    c = wide(ox, 2) + [f"fill {ox} {Y} 5 {ox + 27} {Y} 5 stone", f"fill {ox} {Y} 7 {ox + 27} {Y} 7 stone", put(ox, sxo, Y, 6, src)]
                    if dl is not None:
                        c += hole(ox, 14 + dl - 1, 6)
                    return c
                b.span = 2
                for t in ts:
                    add(f"fluidx_border_x_{src}_{sxo}_{dl}", b, t)
    for src, ts in (("water", (10, 60)), ("lava", (50, 260))):
        for sz in (12, 14, 15):
            for dl in (None, 1, 3):
                def b(ox, src=src, sz=sz, dl=dl):
                    c = [f"fill {ox - 1} {Y} 1 {ox + 12} {Y + 1} 1 glass", f"fill {ox - 1} {Y} 27 {ox + 12} {Y + 1} 27 glass", f"fill {ox - 1} {Y} 1 {ox - 1} {Y + 1} 27 glass", f"fill {ox + 12} {Y} 1 {ox + 12} {Y + 1} 27 glass",
                         f"fill {ox + 5} {Y} 1 {ox + 5} {Y} 27 stone", f"fill {ox + 7} {Y} 1 {ox + 7} {Y} 27 stone", f"setblock {ox + 6} {Y} {sz} {src}"]
                    if dl is not None:
                        c += [f"setblock {ox + 6} {Y - 1} {17 + dl} air", f"setblock {ox + 6} {Y - 2} {17 + dl} stone"]
                    return c
                b.deep = 2
                for t in ts:
                    add(f"fluidx_border_z_{src}_{sz}_{dl}", b, t)
    for src, ts in (("water", (5, 40)), ("lava", (40, 200))):
        def b(ox, src=src):
            return walls(ox) + [put(ox, 6, Y + 9, 6, src)]
        b.top = Y + 10
        for t in ts:
            add(f"fluidx_border_y_{src}", b, t)
        def b2(ox, src=src):
            return walls(ox) + [f"fill {ox + 5} {Y} 5 {ox + 7} {Y + 9} 7 stone", f"fill {ox + 6} {Y} 6 {ox + 6} {Y + 9} 6 air", put(ox, 6, Y + 9, 6, src)]
        b2.top = Y + 10
        for t in ts:
            add(f"fluidx_border_y_shaft_{src}", b2, t)

    # ------------------------------------------------------------------ plant feeding (reduced variants of fluid_plants)
    base = [put(ox, 5, Y - 1, 6, "dirt") for ox in (0,)]
    feeds = {
        "all": lambda ox: [put(ox, 5, Y, 6, "kelp[age=0]"), put(ox, 7, Y, 6, "seagrass"), put(ox, 8, Y, 6, "tall_seagrass[half=lower]"), put(ox, 8, Y + 1, 6, "tall_seagrass[half=upper]"),
                           put(ox, 5, Y - 1, 6, "dirt"), put(ox, 6, Y, 6, "water"), put(ox, 5, Y + 1, 6, "water")],
        "kelp_only": lambda ox: [put(ox, 5, Y, 6, "kelp[age=0]"), put(ox, 5, Y - 1, 6, "dirt"), put(ox, 6, Y, 6, "water"), put(ox, 5, Y + 1, 6, "water")],
        "seagrass_only": lambda ox: [put(ox, 7, Y, 6, "seagrass"), put(ox, 6, Y, 6, "water")],
        "tall_only": lambda ox: [put(ox, 8, Y, 6, "tall_seagrass[half=lower]"), put(ox, 8, Y + 1, 6, "tall_seagrass[half=upper]"), put(ox, 6, Y, 6, "water")],
        "src_only": lambda ox: [put(ox, 6, Y, 6, "water"), put(ox, 5, Y + 1, 6, "water")],
    }
    feeds["kelp_air"] = lambda ox: [put(ox, 5, Y, 6, "kelp[age=0]"), put(ox, 5, Y - 1, 6, "dirt")]
    feeds["kelp_side"] = lambda ox: [put(ox, 5, Y, 6, "kelp[age=0]"), put(ox, 5, Y - 1, 6, "dirt"), put(ox, 6, Y, 6, "water")]
    feeds["kelp_top"] = lambda ox: [put(ox, 5, Y, 6, "kelp[age=0]"), put(ox, 5, Y - 1, 6, "dirt"), put(ox, 5, Y + 1, 6, "water")]
    feeds["kelp_after_water"] = lambda ox: [put(ox, 6, Y, 6, "water"), put(ox, 5, Y + 1, 6, "water"), put(ox, 5, Y - 1, 6, "dirt"), put(ox, 5, Y, 6, "kelp[age=0]")]
    feeds["seagrass_air"] = lambda ox: [put(ox, 5, Y - 1, 6, "dirt"), put(ox, 5, Y, 6, "seagrass")]
    feeds["tall_air"] = lambda ox: [put(ox, 5, Y - 1, 6, "dirt"), put(ox, 5, Y, 6, "tall_seagrass[half=lower]"), put(ox, 5, Y + 1, 6, "tall_seagrass[half=upper]")]
    feeds["pickle_air"] = lambda ox: [put(ox, 5, Y - 1, 6, "dirt"), put(ox, 5, Y, 6, "sea_pickle[waterlogged=true]")]
    feeds["slab_air"] = lambda ox: [put(ox, 5, Y - 1, 6, "dirt"), put(ox, 5, Y, 6, "oak_slab[waterlogged=true]")]
    feeds["kelp_plant_air"] = lambda ox: [put(ox, 5, Y - 1, 6, "dirt"), put(ox, 5, Y, 6, "kelp_plant"), put(ox, 5, Y + 1, 6, "kelp[age=3]")]
    for nm, f in feeds.items():
        fl(f"fluidx_feed_{nm}", tuple(range(1, 17)) if nm.endswith("_air") else (1, 3, 7, 12) if nm.startswith("kelp_") else tuple(range(3, 16)), f)
    for t in (5, 25, 55, 100):
        add("fluidx_coralblock_dry", lambda ox: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 6, Y, 6, "tube_coral_block")], t)
        add("fluidx_coralblock_wet", lambda ox: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 6, Y, 6, "water"), put(ox, 6, Y, 6, "tube_coral_block")], t)
        add("fluidx_coralblock_wet2", lambda ox: walls(ox) + [put(ox, 6, Y - 1, 6, "stone"), put(ox, 7, Y, 6, "water"), put(ox, 6, Y, 6, "tube_coral_block"), put(ox, 7, Y, 6, "air")], t)
    for t in (3, 6, 10, 15, 30):
        add("fluidx_sign_wall", lambda ox: walls(ox) + [put(ox, 6, Y, 6, "oak_wall_sign[facing=east,waterlogged=true]")], t)
        add("fluidx_sign_standing", lambda ox: walls(ox) + [put(ox, 6, Y, 6, "oak_sign[waterlogged=true]")], t)
