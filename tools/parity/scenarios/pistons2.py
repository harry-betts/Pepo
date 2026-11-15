"""BLOCK-11 pistons: all six directions, power from every neighbour, quasi-connectivity, pulse widths, sticky chains with
slime/honey, pistons moving pistons, moving plants/components, portals/fire/fluids, waterlogged blocks.
EXCLUDED (explicit): entities riding/standing on a piston (entities are not part of the saved-block comparison; see
entity_trace); `setblock moving_piston` (vanilla leaves the engine block without block entity, Pumpkin removes it: not
reachable in play); `trial_spawner` (default spawner state differs, KNOWN_ISSUES, trial spawner row); a lone
`white_bed` foot (Pumpkin's `placed` hook creates the head for /setblock, KNOWN_ISSUES)."""

DIRS = {"east": (1, 0, 0), "west": (-1, 0, 0), "south": (0, 0, 1), "north": (0, 0, -1), "up": (0, 1, 0), "down": (0, -1, 0)}
OPP = {"east": "west", "west": "east", "south": "north", "north": "south", "up": "down", "down": "up"}


def register(add, ctx):
    Y = ctx.Y0
    walls = ctx.walls

    def P(ox, d, k, n=0):
        # position of the cell `k` steps from the centre in direction d (centre y+3 so vertical chains fit)
        dx, dy, dz = DIRS[d]
        return ox + 6 + dx * k, Y + 3 + dy * k, 6 + dz * k

    def sb(ox, d, k, blk):
        x, y, z = P(ox, d, k)
        return f"setblock {x} {y} {z} {blk}"

    # push count 1..13 in every direction, plain and sticky, with a trailing retract
    for d in DIRS:
        for n in (1, 3, 4):
            for kind in ("piston", "sticky_piston"):
                for t in (1, 3, 8):
                    def build(ox, d=d, n=n, kind=kind):
                        c = [sb(ox, d, 0, f"{kind}[facing={d}]")]
                        c += [sb(ox, d, 1 + i, "gold_block") for i in range(n)]
                        c += [sb(ox, OPP[d], 1, "redstone_block")] if d not in ("up", "down") else [sb(ox, "east", 1, "redstone_block")]
                        if kind == "sticky_piston":
                            c += ["tick 6"] + ([sb(ox, OPP[d], 1, "air")] if d not in ("up", "down") else [sb(ox, "east", 1, "air")])
                        return c
                    add(f"pst_dir_{kind}_{d}_{n}", build, t)
    # powering a piston from each of the six neighbours with a redstone block, and quasi-connectivity at each offset
    for pd in DIRS:
        for t in (0, 1, 2, 4):
            def build(ox, pd=pd):
                dx, dy, dz = DIRS[pd]
                return [f"setblock {ox + 6} {Y + 2} 6 piston[facing=north]", f"setblock {ox + 6} {Y + 2} 5 gold_block",
                        f"setblock {ox + 6 + dx} {Y + 2 + dy} {6 + dz} redstone_block"]
            add(f"pst_power_from_{pd}", build, t)
    for off in ((0, 1, 0), (0, 2, 0), (1, 1, 0), (-1, 1, 0), (0, 1, 1), (0, 1, -1), (1, 2, 0), (0, 2, 1), (1, 1, 1)):
        for t in (0, 1, 2, 4):
            for src in ("redstone_block", "lever[face=floor,facing=north,powered=true]", "redstone_torch"):
                def build(ox, off=off, src=src):
                    return [f"setblock {ox + 6} {Y + 1} 6 sticky_piston[facing=east]", f"setblock {ox + 7} {Y + 1} 6 gold_block",
                            f"setblock {ox + 6 + off[0]} {Y + 1 + off[1]} {6 + off[2]} {src}"]
                add(f"pst_qc_{off[0]}_{off[1]}_{off[2]}_{src.split('[')[0]}", build, t)
    # pulse widths 1..4 ticks, sticky and plain, then settle
    for w in (1, 2, 3, 4, 5):
        for kind in ("piston", "sticky_piston"):
            for t in (1, 2, 3, 4, 5, 6, 8, 12):
                def build(ox, w=w, kind=kind):
                    return [f"setblock {ox + 1} {Y} 3 {kind}[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block", f"setblock {ox + 3} {Y} 3 slime_block",
                            f"setblock {ox + 1} {Y + 1} 3 redstone_block", f"tick {w}", f"setblock {ox + 1} {Y + 1} 3 air"]
                add(f"pst_pulse{w}_{kind}", build, t)
    # repeated pulses (rapid toggling, quick retract / head cut)
    for gap in (1, 2, 3):
        for w in (1, 2):
            for t in (2, 4, 8, 14, 30):
                def build(ox, gap=gap, w=w):
                    c = [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block"]
                    for _ in range(4):
                        c += [f"setblock {ox + 1} {Y + 1} 3 redstone_block", f"tick {w}", f"setblock {ox + 1} {Y + 1} 3 air", f"tick {gap}"]
                    return c
                add(f"pst_rapid_g{gap}_w{w}", build, t)
    # repeater clock driving a piston
    for delay in (1, 2, 3, 4):
        for t in (2, 5, 9, 15, 30):
            def build(ox, delay=delay):
                return [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block",
                        f"setblock {ox + 1} {Y + 1} 3 repeater[facing=west,delay={delay}]", f"setblock {ox + 2} {Y + 1} 3 redstone_torch[lit=true]",
                        f"setblock {ox + 3} {Y + 1} 3 redstone_wire"]
            add(f"pst_repeater_clock_d{delay}", build, t)
    # slime / honey sticky structures in 3D, honey does not stick to slime
    for glue in ("slime_block", "honey_block"):
        for d in ("east", "up", "south"):
            for t in (1, 4, 10):
                def build(ox, glue=glue, d=d):
                    c = [sb(ox, d, 0, f"piston[facing={d}]"), sb(ox, d, 1, glue)]
                    for off in ((0, 0, 1), (0, 1, 0), (0, 0, -1), (0, -1, 0), (1, 0, 0), (-1, 0, 0)):
                        x, y, z = P(ox, d, 1)
                        c.append(f"setblock {x + off[0]} {y + off[1]} {z + off[2]} gold_block")
                    c.append(sb(ox, "west" if d != "west" else "east", 1, "redstone_block"))
                    return c
                add(f"pst_glue_{glue}_{d}", build, t)
    for a in ("slime_block", "honey_block"):
        for b in ("honey_block", "slime_block"):
            for t in (1, 4, 10):
                def build(ox, a=a, b=b):
                    return [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 {a}", f"setblock {ox + 2} {Y} 4 {b}", f"setblock {ox + 2} {Y} 5 gold_block",
                            f"setblock {ox + 3} {Y} 4 gold_block", f"setblock {ox + 1} {Y + 1} 3 redstone_block", "tick 6", f"setblock {ox + 1} {Y + 1} 3 air"]
                add(f"pst_glue_chain_{a}_{b}", build, t)
    # glue block with a chain of blocks, push limit 12 counted over attached blocks
    for extra in (0, 5, 8, 9, 10, 11, 12):
        for glue in ("slime_block", "honey_block"):
            def build(ox, extra=extra, glue=glue):
                c = [f"setblock {ox + 1} {Y} 3 piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block"]
                for i in range(extra):
                    c.append(f"setblock {ox + 3} {Y} {3 + (i % 6)} {glue if i == 0 else 'gold_block'}" if False else f"setblock {ox + 2} {Y + 1 + (i // 4)} {3 + i % 4} {glue if i == 0 else 'gold_block'}")
                c.append(f"setblock {ox + 1} {Y + 1} 3 redstone_block")
                return c
            add(f"pst_glue_limit_{glue}_{extra}", build, 6)
    # pistons moving pistons, extended/retracted/powered
    for kind in ("piston", "sticky_piston"):
        for st in ("extended=false", "extended=true"):
            for t in (1, 4, 10):
                def build(ox, kind=kind, st=st):
                    c = [f"setblock {ox + 1} {Y} 3 piston[facing=east]", f"setblock {ox + 2} {Y} 3 {kind}[facing={'north' if st=='extended=false' else 'east'},{st}]"]
                    if st == "extended=true":
                        c.append(f"setblock {ox + 3} {Y} 3 piston_head[facing=east,type={'sticky' if kind=='sticky_piston' else 'normal'}]")
                    c.append(f"setblock {ox + 1} {Y + 1} 3 redstone_block")
                    return c
                add(f"pst_moves_{kind}_{st}", build, t)
    for t in (1, 4, 10):
        def build(ox):
            # pushed piston that is itself powered (retract hits its own pending event)
            return [f"setblock {ox + 1} {Y} 3 piston[facing=east]", f"setblock {ox + 2} {Y} 3 piston[facing=east]", f"setblock {ox + 3} {Y + 1} 3 redstone_block",
                    f"setblock {ox + 1} {Y + 1} 3 redstone_block"]
        add("pst_moves_powered_piston", build, t)
    # components, plants, fluids etc. at both a push and a pull
    comps = ["redstone_wire", "repeater[facing=east,powered=true]", "comparator[facing=east]", "observer[facing=east]", "observer[facing=east,powered=true]", "redstone_torch",
             "redstone_wall_torch[facing=east]", "rail", "powered_rail[powered=true]", "detector_rail", "activator_rail", "target", "redstone_lamp[lit=true]", "note_block", "tripwire_hook[facing=east]",
             "wheat[age=7]", "carrots[age=3]", "oak_sapling[stage=1]", "cactus", "sugar_cane[age=3]", "bamboo[age=1]", "nether_wart[age=2]", "pumpkin_stem[age=7]", "sweet_berry_bush[age=2]", "cocoa[age=1,facing=east]",
             "kelp[age=3]", "chorus_flower[age=1]", "chorus_plant", "fire[age=3]", "soul_fire", "water[level=0]", "lava[level=0]", "water[level=5]", "oak_slab[type=bottom,waterlogged=true]",
             "oak_stairs[facing=east,waterlogged=true]", "oak_fence[waterlogged=true]", "scaffolding[waterlogged=true]", "sea_pickle[waterlogged=true]", "nether_portal[axis=z]", "end_portal", "end_gateway",
             "cave_vines[age=3]", "tripwire", "powder_snow", "bubble_column", "light_gray_shulker_box", "lectern[facing=east,powered=true]", "daylight_detector", "sculk_catalyst", "trapped_chest[facing=east]",
             "lightning_rod[facing=east,powered=true]", "copper_bulb[lit=true]", "crafter", "dispenser[facing=east]", "dropper[facing=up]", "jukebox", "furnace[lit=true,facing=east]", "barrel[facing=up]",
             "stone_pressure_plate[powered=true]", "oak_button[face=wall,facing=east,powered=true]", "lever[face=wall,facing=east,powered=true]", "bell[facing=east,attachment=ceiling]", "end_rod[facing=east]",
             "oak_door[half=lower,facing=east,open=true]", "large_fern[half=lower]", "pitcher_plant[half=lower]", "twisting_vines_plant", "weeping_vines[age=3]", "azalea",
             "mud", "moss_carpet", "snow[layers=5]", "pink_petals[flower_amount=3]", "leaf_litter[segment_amount=2]", "sniffer_egg[hatch=1]", "turtle_egg[eggs=3]", "frogspawn", "cobweb", "vault", "heavy_core", "conduit[waterlogged=true]"]
    for cp in comps:
        nm = cp.split("[")[0]
        for t in (1, 4, 9):
            def build(ox, cp=cp):
                head = [f"setblock {ox + 3} {Y} 3 red_bed[part=head,facing=east]"] if cp.startswith("white_bed") else []
                extra = [f"setblock {ox + 2} {Y + 1} 3 oak_door[half=upper,facing=east,open=true]"] if "oak_door" in cp else \
                    [f"setblock {ox + 2} {Y + 1} 3 large_fern[half=upper]"] if "large_fern" in cp else [f"setblock {ox + 2} {Y + 1} 3 pitcher_plant[half=upper]"] if "pitcher_plant" in cp else []
                return walls(ox) + [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 {cp}", *head, *extra, f"setblock {ox + 1} {Y + 1} 3 redstone_block",
                                    "tick 5", f"setblock {ox + 1} {Y + 1} 3 air"]
            add(f"pst_comp_{nm}", build, t)
    # soil/support below a moved plant, plants pushed upwards / sideways with support gone
    for pl in ("wheat[age=7]", "oak_sapling", "poppy", "sugar_cane", "cactus", "short_grass", "lily_pad", "nether_wart"):
        for t in (1, 3, 9):
            def build(ox, pl=pl):
                return [f"setblock {ox + 3} {Y} 3 sand", f"setblock {ox + 3} {Y} 4 farmland", f"setblock {ox + 3} {Y + 1} 3 {pl}", f"setblock {ox + 2} {Y + 1} 3 piston[facing=east]",
                        f"setblock {ox + 2} {Y + 2} 3 redstone_block"]
            add(f"pst_plant_side_{pl.split('[')[0]}", build, t)
    # pushed into / through other blocks: destroyable vs not, with fire, portal frames, fluids, waterlogged targets
    targets = ["torch", "short_grass", "fire", "water", "lava", "nether_portal[axis=x]", "end_portal", "snow[layers=1]", "snow[layers=3]", "oak_slab[type=bottom]", "oak_sign",
               "oak_button[face=wall,facing=east]", "lever[face=wall,facing=east]", "flower_pot", "white_carpet", "tripwire", "vine[east=true]", "cobweb", "dead_bush", "tall_grass[half=lower]",
               "kelp", "seagrass", "light[level=3]", "barrier", "structure_void", "oak_trapdoor[open=true,facing=east]", "oak_pressure_plate", "stone_pressure_plate", "redstone_wire", "repeater[facing=east]", "bubble_column", "powder_snow", "pointed_dripstone", "amethyst_cluster", "iron_bars"]
    for tg in targets:
        for mv in ("stone", "sand", "oak_slab[type=bottom]"):
            for t in (1, 3, 8):
                def build(ox, tg=tg, mv=mv):
                    extra = [f"setblock {ox + 5} {Y + 1} 3 tall_grass[half=upper]"] if tg.startswith("tall_grass") else []
                    return walls(ox) + [f"setblock {ox + 1} {Y} 3 piston[facing=east]", f"setblock {ox + 2} {Y} 3 {mv}", f"setblock {ox + 3} {Y} 3 {tg}", f"setblock {ox + 4} {Y} 3 gold_block", *extra,
                                        f"setblock {ox + 1} {Y + 1} 3 redstone_block"]
                add(f"pst_into_{tg.split('[')[0]}_{mv.split('[')[0]}", build, t)
    # waterlogged and fluid cells around a push/pull
    for fl in ("water", "lava"):
        for kind in ("piston", "sticky_piston"):
            for t in (2, 8, 20):
                def build(ox, fl=fl, kind=kind):
                    return walls(ox) + [f"fill {ox + 3} {Y} 5 {ox + 9} {Y} 7 {fl}", f"setblock {ox + 5} {Y} 6 {kind}[facing=east]", f"setblock {ox + 6} {Y} 6 gold_block", f"setblock {ox + 5} {Y + 1} 6 redstone_block",
                                        "tick 6", f"setblock {ox + 5} {Y + 1} 6 air"]
                add(f"pst_in_{fl}_{kind}", build, t)
    # observer chains / BUD / flying machine
    for t in (2, 4, 6, 8, 12, 20, 40):
        def build(ox):
            # two-observer flying machine with slime and a gold block
            return [f"setblock {ox + 8} {Y} 3 observer[facing=east]", f"setblock {ox + 7} {Y} 3 sticky_piston[facing=west,extended=false]", f"setblock {ox + 6} {Y} 3 slime_block",
                    f"setblock {ox + 7} {Y} 4 slime_block", f"setblock {ox + 8} {Y} 4 observer[facing=west]", f"setblock {ox + 9} {Y} 3 gold_block"]
        add("pst_flying_machine", build, t)
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 piston[facing=east]", f"setblock {ox + 2} {Y} 3 observer[facing=south]", f"setblock {ox + 2} {Y} 4 redstone_lamp", f"setblock {ox + 1} {Y + 1} 3 redstone_block"]
        add("pst_observer_side", build, t)
    # blocks that must not move: immovable, piston bases extended, hardness -1, block entities (pistons cannot push beyond limit)
    for imm in ("obsidian", "crying_obsidian", "bedrock", "respawn_anchor", "enchanting_table", "reinforced_deepslate", "command_block", "repeating_command_block", "chain_command_block",
                "jigsaw", "structure_block", "end_portal_frame", "ender_chest", "spawner", "beacon", "piston[facing=east,extended=true]", "nether_portal[axis=x]", "end_portal", "end_gateway", "barrier",
                "light[level=15]", "chest", "trapped_chest", "furnace", "blast_furnace", "smoker", "hopper", "dispenser[facing=north]", "brewing_stand", "bell[facing=north,attachment=floor]", "sculk_sensor", "calibrated_sculk_sensor", "sculk_shrieker", "decorated_pot", "shulker_box", "lectern[facing=north]", "chiseled_bookshelf", "crafter", "vault", "conduit", "daylight_detector", "jukebox", "beehive", "bee_nest", "skeleton_skull", "player_head", "oak_hanging_sign[attached=false]", "oak_sign", "white_banner", "copper_chest", "campfire", "soul_campfire", "end_rod[facing=east]"):
        for mode in ("push", "pull"):
            for t in (1, 6):
                def build(ox, imm=imm, mode=mode):
                    k = "piston" if mode == "push" else "sticky_piston"
                    c = [f"setblock {ox + 1} {Y} 3 {k}[facing=east]", f"setblock {ox + 2} {Y} 3 {imm}", f"setblock {ox + 1} {Y + 1} 3 redstone_block"]
                    if mode == "pull":
                        c += ["tick 5", f"setblock {ox + 1} {Y + 1} 3 air"]
                    return c
                add(f"pst_imm_{imm.split('[')[0]}_{mode}", build, t)
    # sticky retract with and without the pulled block, with the target moved/blocked meanwhile
    for t in (2, 3, 4, 5, 6, 8):
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block", f"setblock {ox + 1} {Y + 1} 3 redstone_block",
                    "tick 3", f"setblock {ox + 1} {Y + 1} 3 air", "tick 1", f"setblock {ox + 2} {Y} 3 stone"]
        add("pst_retract_target_replaced", build, t)
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block", f"setblock {ox + 1} {Y + 1} 3 redstone_block",
                    "tick 3", f"setblock {ox + 1} {Y + 1} 3 air", "tick 1", f"setblock {ox + 1} {Y + 1} 3 redstone_block"]
        add("pst_retract_repower", build, t)
        def build(ox):
            # head replaced while extended (broken head)
            return [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block", f"setblock {ox + 1} {Y + 1} 3 redstone_block",
                    "tick 3", f"setblock {ox + 2} {Y} 3 air"]
        add("pst_head_broken", build, t)
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block", f"setblock {ox + 1} {Y + 1} 3 redstone_block",
                    "tick 3", f"setblock {ox + 1} {Y} 3 air"]
        add("pst_base_broken", build, t)
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 sticky_piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block", f"setblock {ox + 1} {Y + 1} 3 redstone_block",
                    f"tick 1", f"setblock {ox + 1} {Y} 3 air"]
        add("pst_base_broken_early", build, t)
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 piston[facing=east]", f"setblock {ox + 2} {Y} 3 gold_block", f"setblock {ox + 1} {Y + 1} 3 redstone_block",
                    f"tick 1", f"setblock {ox + 3} {Y} 3 stone"]
        add("pst_block_added_midmove", build, t)
