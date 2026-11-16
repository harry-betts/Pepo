"""Pass A (L0 -> L1) smoke families for block/item rows that need no player (`pa_*`).

Every family is a short both-server smoke scenario: the saved blocks/containers of the instance box are compared as usual
and entity outcomes are turned into marker blocks (`gold_block` row at y = Y0+6, z = 12) with `execute if entity` /
`execute if items` right before the instance ends. Rows: BLKS-04 dispenser behaviours (`pa_disp_*`), BLKS-19 golem build
patterns (`pa_golem_*`), BLKS-05 command/structure blocks (`pa_cmdblk_*`, `pa_strblk_*`), BLOCK-08m falling block damage
(`pa_fallhurt_*`), BLOCK-13h/13i portal frames at the build limit and dispenser ignition (`pa_portal_*`), BLOCK-14e jukebox
record ejection (`pa_jbeject_*`), ITMS-13d/e bundle and shulker box contents (`pa_bundle_*`), BLKS-18/DIMN-02 end gateway
teleport (`pa_gateway_*`), BIOM-01 lightning conversions (`pa_lightning_*`), BIOM-09/BIOM-02h snow golem trail and melting,
powder snow freezing (`pa_snow_*`), ITMS-07 firework rocket lifetime (`pa_firework_*`), BLOCK-06r waterlogged pointed
dripstone (`pa_drip_*`).

Random outcomes are reduced to their headline: bone meal growth (BLOCK-12s/t) is marked as "grew" and the grown blocks are
cleared before the save; projectile and drop positions are only checked for existence inside the box.
"""


def register(add, ctx):
    Y = ctx.Y0
    walls = ctx.walls

    def sel(ox, extra):
        return f"@e[x={ox - 2},y={Y - 1},z=0,dx=15,dy=8,dz=12,{extra}]"

    def mark(ox, slot, cond):
        return f"execute {cond} run setblock {ox + slot} {Y + 6} 12 gold_block"

    def ent(ox, slot, extra):
        return mark(ox, slot, f"if entity {sel(ox, extra)}")

    # ------------------------------------------------------------------ BLKS-04 dispenser behaviours
    D = (3, 6)   # dispenser x offset / z; facing east, front F = (ox+4, Y, 6), power block behind it (ox+2)

    def disp(name, item, front=(), marks=(), ticks=(6, 25), enclose=False, wall=True, pulses=1, clear=(), count=1, at_y=0):
        for t in ticks:
            def build(ox, item=item, front=front, marks=marks, t=t, enclose=enclose, wall=wall, pulses=pulses, clear=clear, count=count, at_y=at_y):
                y = Y + at_y
                c = list(walls(ox)) if wall else []
                c += [f"setblock {ox + 3} {y} 6 dispenser[facing=east]", f"item replace block {ox + 3} {y} 6 container.0 with {item} {count}"]
                if enclose:
                    c += [f"setblock {ox + 5} {y} 6 glass", f"setblock {ox + 4} {y} 5 glass", f"setblock {ox + 4} {y} 7 glass", f"setblock {ox + 4} {y + 1} 6 glass"]
                c += [s.format(x=ox + 4, y=y, z=6, ox=ox) for s in front]
                c.append("tick 1")
                for p in range(pulses):
                    c += [f"setblock {ox + 2} {y} 6 redstone_block", "tick 5" if pulses > 1 else f"tick {t}"]
                    if pulses > 1:
                        c += [f"setblock {ox + 2} {y} 6 air", "tick 2"]
                if pulses > 1:
                    c.append(f"tick {t}")
                c += [m(ox) for m in marks]
                c += [s.format(x=ox + 4, x2=ox + 10, xd=ox + 3, y=y, z=6, ox=ox) for s in clear]
                return c
            add(f"pa_disp_{name}", build, 1)

    disp("water_bucket", "water_bucket")
    disp("lava_bucket", "lava_bucket")
    disp("powder_snow_bucket", "powder_snow_bucket")
    disp("bucket_water", "bucket", front=["setblock {x} {y} {z} water"], enclose=True)
    disp("bucket_lava", "bucket", front=["setblock {x} {y} {z} lava"], enclose=True)
    disp("bucket_powder_snow", "bucket", front=["setblock {x} {y} {z} powder_snow"])
    disp("bucket_air", "bucket")
    for fish in ("cod", "salmon", "axolotl", "tadpole", "tropical_fish", "pufferfish"):
        disp(f"{fish}_bucket", f"{fish}_bucket", marks=[lambda ox, fish=fish: ent(ox, 0, f"type={fish}")])
    disp("glass_bottle_water", "glass_bottle", front=["setblock {x} {y} {z} water"], enclose=True)
    disp("glass_bottle_beehive", "glass_bottle", front=["setblock {x} {y} {z} beehive[facing=west,honey_level=5]"])
    disp("glass_bottle_air", "glass_bottle")
    disp("shears_beehive", "shears", front=["setblock {x} {y} {z} beehive[facing=west,honey_level=5]"],
         marks=[lambda ox: ent(ox, 0, "type=item,nbt={Item:{id:\"minecraft:honeycomb\"}}")])
    disp("shears_sheep", "shears", front=["summon sheep {x}.5 {y} {z}.5 {{NoAI:1b,Color:1b}}"],
         marks=[lambda ox: ent(ox, 0, "type=sheep,nbt={Sheared:1b}"), lambda ox: ent(ox, 1, "type=item,nbt={Item:{id:\"minecraft:orange_wool\"}}")])
    disp("shears_air", "shears")
    disp("flint_air", "flint_and_steel")
    disp("flint_tnt", "flint_and_steel", front=["setblock {x} {y} {z} tnt"], marks=[lambda ox: ent(ox, 0, "type=tnt")], ticks=(6,))
    disp("flint_candle", "flint_and_steel", front=["setblock {x} {y} {z} candle[candles=2,lit=false]"])
    disp("flint_campfire", "flint_and_steel", front=["setblock {x} {y} {z} campfire[lit=false,facing=north]"])
    disp("flint_soul_campfire", "flint_and_steel", front=["setblock {x} {y} {z} soul_campfire[lit=false,facing=north]"])
    for b in ("copper_block", "exposed_cut_copper", "weathered_copper_door[half=lower]", "oxidized_copper_bulb", "copper_block_waxed_already"):
        if b == "copper_block_waxed_already":
            disp("honeycomb_waxed", "honeycomb", front=["setblock {x} {y} {z} waxed_copper_block"])
        else:
            disp(f"honeycomb_{b.split('[')[0]}", "honeycomb", front=["setblock {x} {y} {z} " + b])
    disp("honeycomb_air", "honeycomb")
    disp("tnt", "tnt", marks=[lambda ox: ent(ox, 0, "type=tnt")], ticks=(6,))
    for proj, kind in (("arrow", "arrow"), ("snowball", "snowball"), ("egg", "egg"), ("fire_charge", "small_fireball"),
                       ("splash_potion[potion_contents={potion:\"minecraft:water\"}]", "splash_potion"), ("experience_bottle", "experience_bottle"),
                       ("firework_rocket", "firework_rocket"), ("wind_charge", "wind_charge"), ("spectral_arrow", "spectral_arrow")):
        disp(f"proj_{kind}", proj, marks=[lambda ox, kind=kind: ent(ox, 0, f"type={kind}")], ticks=(5,), wall=False)
    disp("armor_stand", "armor_stand", marks=[lambda ox: ent(ox, 0, "type=armor_stand")])
    disp("helmet_stand", "iron_helmet", front=["summon armor_stand {x}.5 {y} {z}.5 {{NoGravity:1b}}"],
         marks=[lambda ox: mark(ox, 0, f"if items entity {sel(ox, 'type=armor_stand')} armor.head iron_helmet")])
    disp("elytra_stand", "elytra", front=["summon armor_stand {x}.5 {y} {z}.5 {{NoGravity:1b}}"],
         marks=[lambda ox: mark(ox, 0, f"if items entity {sel(ox, 'type=armor_stand')} armor.chest elytra")])
    disp("pumpkin_stand", "carved_pumpkin", front=["summon armor_stand {x}.5 {y} {z}.5 {{NoGravity:1b}}"],
         marks=[lambda ox: mark(ox, 0, f"if items entity {sel(ox, 'type=armor_stand')} armor.head carved_pumpkin")])
    disp("saddle_pig", "saddle", front=["summon pig {x}.5 {y} {z}.5 {{NoAI:1b}}"],
         marks=[lambda ox: mark(ox, 0, f"if items entity {sel(ox, 'type=pig')} saddle saddle")])
    disp("helmet_air", "iron_helmet", marks=[lambda ox: ent(ox, 0, "type=item,nbt={Item:{id:\"minecraft:iron_helmet\"}}")])
    disp("boat_water", "oak_boat", front=["setblock {x} {y} {z} water"], enclose=True, marks=[lambda ox: ent(ox, 0, "type=oak_boat")])
    disp("boat_land", "oak_boat", marks=[lambda ox: ent(ox, 0, "type=oak_boat")])
    disp("chest_boat_water", "birch_chest_boat", front=["setblock {x} {y} {z} water"], enclose=True, marks=[lambda ox: ent(ox, 0, "type=birch_chest_boat")])
    disp("minecart_rail", "minecart", front=["setblock {x} {y} {z} rail"], marks=[lambda ox: ent(ox, 0, "type=minecart")])
    disp("minecart_air", "minecart", marks=[lambda ox: ent(ox, 0, "type=minecart"), lambda ox: ent(ox, 1, "type=item")])
    disp("hopper_minecart_rail", "hopper_minecart", front=["setblock {x} {y} {z} powered_rail[shape=east_west]"], marks=[lambda ox: ent(ox, 0, "type=hopper_minecart")])
    for egg, kind in (("pig_spawn_egg", "pig"), ("zombie_spawn_egg", "zombie"), ("cod_spawn_egg", "cod")):
        disp(f"egg_{kind}", egg, marks=[lambda ox, kind=kind: ent(ox, 0, f"type={kind}")], ticks=(6,))
    disp("shulker_box", "shulker_box[container=[{slot:0,item:{id:\"minecraft:stone\",count:5}},{slot:7,item:{id:\"minecraft:dirt\",count:1}}]]")
    disp("shulker_box_blocked", "red_shulker_box", front=["setblock {x} {y} {z} stone"], marks=[lambda ox: ent(ox, 0, "type=item")])
    disp("wither_skull_plain", "wither_skeleton_skull")
    disp("carved_pumpkin_plain", "carved_pumpkin")
    disp("carved_pumpkin_snow_golem", "carved_pumpkin", at_y=2,
         front=["setblock {x} " + str(Y) + " {z} snow_block", "setblock {x} " + str(Y + 1) + " {z} snow_block"],
         marks=[lambda ox: ent(ox, 0, "type=snow_golem")], ticks=(6,))
    disp("wither_skull_wither", "wither_skeleton_skull", at_y=2,
         front=["setblock {x} " + str(Y) + " {z} soul_sand", "fill {x} " + str(Y + 1) + " 5 {x} " + str(Y + 1) + " 7 soul_sand",
                "setblock {x} {y} 5 wither_skeleton_skull[rotation=4]", "setblock {x} {y} 7 wither_skeleton_skull[rotation=4]"],
         marks=[lambda ox: ent(ox, 0, "type=wither")], ticks=(6,), wall=False)
    disp("glowstone_anchor", "glowstone", front=["setblock {x} {y} {z} respawn_anchor[charges=0]"], count=3)
    disp("stone_drop", "stone", marks=[lambda ox: ent(ox, 0, "type=item,nbt={Item:{id:\"minecraft:stone\"}}")])
    disp("dropper_like_bundle", "bundle", marks=[lambda ox: ent(ox, 0, "type=item,nbt={Item:{id:\"minecraft:bundle\"}}")])
    # bone meal: growth is random (unseeded here), so only "grew at all after N pulses" is compared, then the area is cleared
    for target, below, pulses in (("wheat[age=0]", "farmland[moisture=7]", 1), ("oak_sapling[stage=0]", "dirt", 12),
                                  ("azalea", "dirt", 24), ("flowering_azalea", "moss_block", 24), ("sweet_berry_bush[age=0]", "grass_block", 1)):
        def gmark(ox, target=target):
            return mark(ox, 0, f"unless block {ox + 4} {Y} 6 {target}")
        disp(f"bonemeal_{target.split('[')[0]}", "bone_meal", front=["setblock {x} " + str(Y - 1) + " {z} " + below, "setblock {x} {y} {z} " + target],
             marks=[gmark], ticks=(6,), wall=False, pulses=pulses, count=64,
             clear=["fill {x} " + str(Y) + " 0 {x2} " + str(Y + 6) + " 11 air", "fill {ox} " + str(Y + 1) + " 0 {x2} " + str(Y + 6) + " 11 air",
                    "fill {x} " + str(Y) + " 12 {x2} " + str(Y + 6) + " 12 air",
                    # the number of bone meal left depends on when the growth roll succeeded
                    "item replace block " + "{xd} {y} {z} container.0 with air"])

    # ------------------------------------------------------------------ BLKS-19 golem / wither build patterns via setblock
    def golem(name, setup, final, marks, ticks=(2, 10)):
        for t in ticks:
            def build(ox, setup=setup, final=final, marks=marks, t=t):
                x, z = ox + 6, 6
                c = [s.format(x=x, y=Y, z=z) for s in setup] + ["tick 1", final.format(x=x, y=Y, z=z), f"tick {t}"]
                return c + [m(ox) for m in marks]
            add(f"pa_golem_{name}", build, 1)
    iron_t = ["setblock {x} {y} {z} iron_block", "fill {x} " + str(Y + 1) + " " + "5 {x} " + str(Y + 1) + " 7 iron_block"]
    golem("iron", iron_t, "setblock {x} " + str(Y + 2) + " {z} carved_pumpkin[facing=east]", [lambda ox: ent(ox, 0, "type=iron_golem")])
    golem("iron_lantern", iron_t, "setblock {x} " + str(Y + 2) + " {z} jack_o_lantern[facing=east]", [lambda ox: ent(ox, 0, "type=iron_golem")])
    golem("iron_incomplete", ["setblock {x} {y} {z} iron_block", "fill {x} " + str(Y + 1) + " 5 {x} " + str(Y + 1) + " 6 iron_block"],
          "setblock {x} " + str(Y + 2) + " {z} carved_pumpkin[facing=east]", [lambda ox: ent(ox, 0, "type=iron_golem")])
    golem("iron_plain_pumpkin", iron_t, "setblock {x} " + str(Y + 2) + " {z} pumpkin", [lambda ox: ent(ox, 0, "type=iron_golem")])
    golem("snow", ["setblock {x} {y} {z} snow_block", "setblock {x} " + str(Y + 1) + " {z} snow_block"],
          "setblock {x} " + str(Y + 2) + " {z} carved_pumpkin[facing=east]", [lambda ox: ent(ox, 0, "type=snow_golem")])
    golem("copper", ["setblock {x} {y} {z} copper_block"], "setblock {x} " + str(Y + 1) + " {z} carved_pumpkin[facing=east]",
          [lambda ox: ent(ox, 0, "type=copper_golem")])
    golem("wither_setblock", ["setblock {x} {y} {z} soul_sand", "fill {x} " + str(Y + 1) + " 5 {x} " + str(Y + 1) + " 7 soul_sand",
                              "setblock {x} " + str(Y + 2) + " 5 wither_skeleton_skull", "setblock {x} " + str(Y + 2) + " 7 wither_skeleton_skull"],
          "setblock {x} " + str(Y + 2) + " {z} wither_skeleton_skull", [lambda ox: ent(ox, 0, "type=wither")], ticks=(2,))

    # ------------------------------------------------------------------ BLKS-05 command blocks, structure block load
    def cmd(name, cmds, ticks=(3, 12)):
        for t in ticks:
            def build(ox, cmds=cmds):
                return [s.format(x=ox + 4, y=Y, z=6, ox=ox) for s in cmds]
            add(f"pa_cmdblk_{name}", build, t)
    cmd("impulse_powered", ["setblock {x} {y} {z} command_block[facing=up]{{Command:\"setblock ~ ~3 ~ gold_block\"}}", "tick 1", "setblock {x} {y} 5 redstone_block"])
    cmd("impulse_unpowered", ["setblock {x} {y} {z} command_block[facing=up]{{Command:\"setblock ~ ~3 ~ gold_block\"}}", "tick 3"])
    cmd("impulse_auto", ["setblock {x} {y} {z} command_block[facing=up]{{Command:\"setblock ~ ~3 ~ gold_block\",auto:1b}}"])
    cmd("repeat_auto", ["setblock {x} {y} {z} repeating_command_block[facing=up]{{Command:\"execute if block ~1 ~ ~ stone run setblock ~ ~3 ~ gold_block\",auto:1b}}",
                        "tick 4", "execute positioned {x} {y} {z} run setblock ~1 ~ ~ stone"])
    cmd("chain", ["setblock {x} {y} {z} command_block[facing=east]{{Command:\"setblock ~ ~3 ~ gold_block\"}}",
                  "execute positioned {x} {y} {z} run setblock ~1 ~ ~ chain_command_block[facing=east]{{Command:\"setblock ~ ~3 ~ diamond_block\"}}",
                  "execute positioned {x} {y} {z} run setblock ~2 ~ ~ chain_command_block[facing=east]{{Command:\"setblock ~ ~3 ~ emerald_block\",auto:1b}}",
                  "tick 1", "setblock {x} {y} 5 redstone_block"])
    cmd("chain_conditional", ["setblock {x} {y} {z} command_block[facing=east]{{Command:\"execute if block ~ ~5 ~ stone\"}}",
                              "execute positioned {x} {y} {z} run setblock ~1 ~ ~ chain_command_block[facing=east,conditional=true]{{Command:\"setblock ~ ~3 ~ diamond_block\",auto:1b}}",
                              "execute positioned {x} {y} {z} run setblock ~2 ~ ~ chain_command_block[facing=east,conditional=false]{{Command:\"setblock ~ ~3 ~ emerald_block\",auto:1b}}",
                              "tick 1", "setblock {x} {y} 5 redstone_block"])
    cmd("chain_conditional_pass", ["setblock {x} {y} {z} command_block[facing=east]{{Command:\"execute if block ~ ~-1 ~ stone\"}}",
                                   "execute positioned {x} {y} {z} run setblock ~1 ~ ~ chain_command_block[facing=east,conditional=true]{{Command:\"setblock ~ ~3 ~ diamond_block\",auto:1b}}",
                                   "tick 1", "setblock {x} {y} 5 redstone_block"])
    cmd("bad_command", ["setblock {x} {y} {z} command_block[facing=east]{{Command:\"notacommand\"}}",
                        "execute positioned {x} {y} {z} run setblock ~1 ~ ~ chain_command_block[facing=east,conditional=true]{{Command:\"setblock ~ ~3 ~ diamond_block\",auto:1b}}",
                        "tick 1", "setblock {x} {y} 5 redstone_block"])
    cmd("comparator_success", ["setblock {x} {y} {z} command_block[facing=up]{{Command:\"setblock ~ ~3 ~ gold_block\"}}",
                               "execute positioned {x} {y} {z} run setblock ~1 ~ ~ comparator[facing=west]",
                               "execute positioned {x} {y} {z} run setblock ~2 ~ ~ redstone_lamp", "tick 1", "setblock {x} {y} 5 redstone_block"])
    for t in (3, 10):
        def build(ox):
            # vanilla built-in template from the jar's data pack; LOAD mode places it on a rising edge
            return [f"setblock {ox + 1} {Y} 6 structure_block{{mode:\"LOAD\",name:\"minecraft:igloo/top\",posX:1,posY:0,posZ:-5,rotation:\"NONE\",mirror:\"NONE\",integrity:1.0f,seed:0L}}",
                    "tick 1", f"setblock {ox} {Y} 6 redstone_block"]
        add("pa_strblk_load_igloo_top", build, t)

    # ------------------------------------------------------------------ BLOCK-08m falling block damage
    HP = ["white_wool", "orange_wool", "magenta_wool", "light_blue_wool", "yellow_wool", "lime_wool", "pink_wool", "gray_wool", "light_gray_wool",
          "cyan_wool", "purple_wool", "blue_wool", "brown_wool", "green_wool", "red_wool", "black_wool", "white_concrete", "orange_concrete",
          "magenta_concrete", "light_blue_concrete", "yellow_concrete"]

    def health_marks(ox, kind):
        return [f"execute if entity {sel(ox, f'type={kind},nbt={{Health:{h}.0f}}')} run setblock {ox + 11} {Y + 6} 12 {HP[h]}" for h in range(21)]

    for block, h in (("anvil", 3), ("anvil", 5), ("pointed_dripstone[vertical_direction=down,thickness=tip]", 4), ("sand", 4), ("damaged_anvil", 4)):
        for t in (20, 40):
            def build(ox, block=block, h=h):
                x = ox + 5
                return [f"summon villager {x}.5 {Y} 6.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}", f"setblock {x} {Y + h} 6 {block}"]
            def build2(ox, build=build, t=t):
                return build(ox) + [f"tick {t}"] + health_marks(ox, "villager") + [ent(ox, 0, "type=villager")]
            add(f"pa_fallhurt_{block.split('[')[0]}_{h}", build2, 1)

    # ------------------------------------------------------------------ BLOCK-13h/13i nether portal: build limit, dispenser ignition
    for top in (319, 318):
        def build(ox, top=top):
            x0, y0 = ox + 4, top - 4
            return [f"fill {x0} {y0} 6 {x0 + 3} {top} 6 obsidian", f"fill {x0 + 1} {y0 + 1} 6 {x0 + 2} {top - 1} 6 air", f"setblock {x0 + 1} {y0 + 1} 6 fire"]
        build.top = 319
        add(f"pa_portal_limit_{top}", build, 2)
    for t in (2, 8):
        def build(ox):
            x0 = ox + 4
            return [f"fill {x0} {Y} 6 {x0 + 3} {Y + 4} 6 obsidian", f"fill {x0 + 1} {Y + 1} 6 {x0 + 2} {Y + 3} 6 air",
                    f"setblock {x0 + 1} {Y + 1} 5 dispenser[facing=south]", f"item replace block {x0 + 1} {Y + 1} 5 container.0 with flint_and_steel 1",
                    f"setblock {x0 + 1} {Y} 5 stone", "tick 1", f"setblock {x0 + 1} {Y + 1} 4 redstone_block"]
        add("pa_portal_dispenser_flint", build, t)
        def build(ox):
            x0 = ox + 4
            return [f"fill {x0} {Y} 6 {x0 + 3} {Y + 4} 6 obsidian", f"fill {x0 + 1} {Y + 1} 6 {x0 + 2} {Y + 3} 6 air",
                    f"setblock {x0 + 1} {Y + 1} 5 dispenser[facing=south]", f"item replace block {x0 + 1} {Y + 1} 5 container.0 with fire_charge 1",
                    "tick 1", f"setblock {x0 + 1} {Y + 1} 4 redstone_block"]
        add("pa_portal_dispenser_fire_charge", build, t)

    # ------------------------------------------------------------------ BLOCK-14e jukebox record ejection
    for how in ("setblock {x} {y} {z} air", "setblock {x} {y} {z} air destroy", "setblock {x} {y} {z} stone", "item replace block {x} {y} {z} container.0 with air"):
        def build(ox, how=how):
            x = ox + 5
            return [f"setblock {x} {Y} 6 jukebox", f"item replace block {x} {Y} 6 container.0 with music_disc_cat 1", "tick 3",
                    how.format(x=x, y=Y, z=6), "tick 3", ent(ox, 0, "type=item,nbt={Item:{id:\"minecraft:music_disc_cat\"}}"),
                    ent(ox, 1, "type=item,nbt={Item:{id:\"minecraft:jukebox\"}}")]
        add(f"pa_jbeject_{how.split()[0]}_{how.split()[-1]}", build, 1)

    # ------------------------------------------------------------------ ITMS-13d/e bundle and shulker box contents
    for item in ("bundle[bundle_contents=[{id:\"minecraft:stone\",count:3},{id:\"minecraft:dirt\",count:2}]]",
                 "shulker_box[container=[{slot:0,item:{id:\"minecraft:stone\",count:3}},{slot:4,item:{id:\"minecraft:dirt\",count:2}}]]"):
        nm = item.split("[")[0]
        def build(ox, item=item):
            return [f"summon item {ox + 5}.5 {Y} 6.5 {{Item:{{id:\"minecraft:{item.split('[')[0]}\",count:1,components:{{{comp(item)}}}}},PickupDelay:32767s,Motion:[0.0,0.0,0.0]}}",
                    "tick 2", f"damage {sel(ox, 'type=item,limit=1')} 10", "tick 2",
                    ent(ox, 0, "type=item,nbt={Item:{id:\"minecraft:stone\",count:3}}"), ent(ox, 1, "type=item,nbt={Item:{id:\"minecraft:dirt\",count:2}}"),
                    ent(ox, 2, f"type=item,nbt={{Item:{{id:\"minecraft:{item.split('[')[0]}\"}}}}")]
        add(f"pa_bundle_destroyed_{nm}", build, 1)
    for t in (2, 10, 20):
        def build(ox):
            return [f"setblock {ox + 5} {Y + 1} 6 hopper[facing=down]", f"setblock {ox + 5} {Y} 6 chest",
                    f"item replace block {ox + 5} {Y + 1} 6 container.0 with bundle[bundle_contents=[{{id:\"minecraft:stone\",count:3}}]] 1",
                    f"item replace block {ox + 5} {Y + 1} 6 container.1 with shulker_box[container=[{{slot:0,item:{{id:\"minecraft:stone\",count:3}}}}]] 1"]
        add("pa_bundle_hopper", build, t)
        def build(ox):
            return [f"setblock {ox + 5} {Y + 1} 6 hopper[facing=down]", f"setblock {ox + 5} {Y} 6 shulker_box",
                    f"item replace block {ox + 5} {Y + 1} 6 container.0 with shulker_box 1", f"item replace block {ox + 5} {Y + 1} 6 container.1 with stone 2"]
        add("pa_bundle_hopper_into_shulker", build, t)

    # ------------------------------------------------------------------ BLKS-18 / DIMN-02 end gateway teleport of entities
    for kind, extra in (("item", "Item:{id:\"minecraft:stone\",count:1},PickupDelay:32767s,"), ("pig", "NoAI:1b,"), ("armor_stand", "")):
        for exact in (1, 0):
            def build(ox, kind=kind, extra=extra, exact=exact):
                gx = ox + 3
                return [f"setblock {gx} {Y} 6 end_gateway{{exit_portal:[I;{ox + 10},{Y + 1},6],ExactTeleport:{exact}b}}",
                        f"setblock {ox + 10} {Y} 6 stone", f"summon {kind} {gx}.5 {Y}.2 6.5 {{{extra}NoGravity:1b,Motion:[0.0,0.0,0.0]}}", "tick 10",
                        ent(ox, 0, f"type={kind},x={ox + 8},y={Y},z=4,dx=4,dy=4,dz=4"), ent(ox, 1, f"type={kind},x={gx},y={Y},z=6,dx=0,dy=1,dz=0")]
            add(f"pa_gateway_{kind}_{exact}", build, 1)

    # ------------------------------------------------------------------ BIOM-01 lightning conversions (water pool: no fire)
    for kind, nbt, after in (("pig", "", "type=zombified_piglin"), ("villager", "", "type=witch"), ("creeper", "", "type=creeper,nbt={powered:1b}"),
                             ("mooshroom", "Type:\"red\",", "type=mooshroom,nbt={Type:\"brown\"}"), ("pig", "Invulnerable:1b,", "type=zombified_piglin"),
                             ("turtle", "", "type=turtle"), ("item", "Item:{id:\"minecraft:stone\",count:1},", "type=item")):
        def build(ox, kind=kind, nbt=nbt, after=after):
            c = [f"fill {ox + 2} {Y} 3 {ox + 8} {Y + 2} 9 glass", f"fill {ox + 3} {Y} 4 {ox + 7} {Y + 2} 8 water"]
            c += [f"summon {kind} {ox + 5}.5 {Y}.5 6.5 {{{nbt}NoAI:1b,PersistenceRequired:1b}}" if kind != "item" else
                  f"summon item {ox + 5}.5 {Y}.5 6.5 {{{nbt}PickupDelay:32767s}}", "tick 1", f"summon lightning_bolt {ox + 5}.5 {Y} 6.5", "tick 5",
                  ent(ox, 0, after), ent(ox, 1, f"type={kind}")]
            return c
        add(f"pa_lightning_{kind}_{len(nbt)}", build, 1)

    # ------------------------------------------------------------------ BIOM-09 / BIOM-02h snow golem trail & melting, powder snow freezing
    for biome in ("snowy_plains", "desert", "plains"):
        for t in (5, 40):
            def build(ox, biome=biome, t=t):
                return [f"fillbiome {ox - 2} {Y - 4} 0 {ox + 13} {Y + 8} 12 {biome}", f"summon snow_golem {ox + 5}.5 {Y} 6.5 {{NoAI:1b,PersistenceRequired:1b}}",
                        f"tick {t}"] + health_marks(ox, "snow_golem") + [ent(ox, 0, "type=snow_golem")]
            add(f"pa_snow_golem_{biome}", build, 1)
    for kind, conv in (("skeleton", "stray"), ("zombie", "zombie")):
        for t in (150, 470):
            def build(ox, kind=kind, conv=conv, t=t):
                return [f"fill {ox + 4} {Y} 5 {ox + 6} {Y + 2} 7 powder_snow", f"summon {kind} {ox + 5}.5 {Y} 6.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}",
                        f"tick {t}", ent(ox, 0, f"type={conv}"), ent(ox, 1, f"type={kind},nbt={{TicksFrozen:140}}"), f"fill {ox + 4} {Y} 5 {ox + 6} {Y + 2} 7 air"]
            add(f"pa_snow_powder_{kind}", build, 1)

    # ------------------------------------------------------------------ ITMS-07 firework rocket lifetime
    for life, dy in ((10, 0), (30, 0), (10, 1), (30, 1)):
        for t in (5, 15, 35):
            def build(ox, life=life, dy=dy):
                return [f"summon firework_rocket {ox + 5}.5 {Y + dy} 6.5 {{LifeTime:{life},FireworksItem:{{id:\"minecraft:firework_rocket\",count:1}}}}"]
            def build2(ox, build=build, t=t):
                return build(ox) + [f"tick {t}", ent(ox, 0, "type=firework_rocket"),
                                    mark(ox, 1, f"if entity @e[type=firework_rocket,x={ox - 2},y={Y - 1},z=0,dx=15,dy=40,dz=12]")]
            add(f"pa_firework_life{life}" + ("_air" if dy else ""), build2, 1)

    # ------------------------------------------------------------------ BLOCK-06r waterlogged pointed dripstone survival
    for t in (1, 5):
        def build(ox):
            x = ox + 5
            return [f"setblock {x} {Y + 3} 6 stone", f"setblock {x} {Y + 2} 6 pointed_dripstone[vertical_direction=down,thickness=tip,waterlogged=true]",
                    f"setblock {x + 2} {Y} 6 pointed_dripstone[vertical_direction=up,thickness=tip,waterlogged=true]", "tick 2",
                    f"setblock {x} {Y + 3} 6 air", f"setblock {x + 2} {Y - 1} 6 air"]
        add("pa_drip_waterlogged_unsupported", build, t)
        def build(ox):
            x = ox + 5
            return [f"setblock {x} {Y + 3} 6 stone", f"setblock {x} {Y + 2} 6 pointed_dripstone[vertical_direction=down,thickness=tip,waterlogged=true]",
                    f"setblock {x + 2} {Y} 6 pointed_dripstone[vertical_direction=up,thickness=tip,waterlogged=true]"]
        add("pa_drip_waterlogged_supported", build, t)


def comp(item):
    """`bundle[a=b]` -> `"minecraft:a":b` (the component part of an item argument, as summon NBT)."""
    inner = item.split("[", 1)[1].rsplit("]", 1)[0]
    k, v = inner.split("=", 1)
    return f"\"minecraft:{k}\":{v}"
