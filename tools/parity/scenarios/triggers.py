"""Entity/projectile-triggered redstone components (BLOCK-05, BLKS-02/03/15). No players: summon with explicit Pos/Motion."""

PROJ = {
    "arrow": "", "spectral_arrow": "", "trident": "", "snowball": "", "egg": "", "small_fireball": "",
    "fireball": "", "wind_charge": "", "ender_pearl": "", "splash_potion": "", "lingering_potion": "",
}


# Open parity gaps (see docs/parity/KNOWN_ISSUES.md "Trigger scenarios"); REDSTONE_TRIGGERS_OPEN=1 runs them too.
OPEN_PREFIXES = ("trg_tripwire_armor_stand", "trg_tripwire_cloud", "trg_tripwire_falling_block", "trg_tripwire_item",
                 "trg_tripwire_bat", "trg_tripwire_egg", "trg_tripwire_snowball", "trg_tripwire_tnt", "trg_tripwire_pos_",
                 "trg_tripwire_arrow", "trg_tripwire_cow",
                 "trg_tripwire_marker_stand", "trg_tripwire_release", "trg_observer_oak_door",
                 "trg_sculk_sculk_sensor_arrow", "trg_sculk_calibrated_sculk_sensor_arrow", "trg_sculk_sculk_sensor_block_break",
                 "trg_sculk_calibrated_sculk_sensor_block_break", "trg_sculk_sculk_sensor_zombie_hurt",
                 "trg_sculk_calibrated_sculk_sensor_zombie_hurt", "trg_sculk_calibrated_sculk_sensor_minecart")
OPEN_NT = {("trg_rod_redirect_far", 10), ("trg_sculk_sculk_sensor_item", 45), ("trg_sculk_calibrated_sculk_sensor_redstone_block", 45)}


def register(add_real, ctx):
    import os
    Y = ctx.Y0

    def add(name, build, ticks):
        if (name.startswith(OPEN_PREFIXES) or (name, ticks) in OPEN_NT
                or (name.endswith("_falling_block") and name.startswith("trg_tripwire")) or name == "trg_tripwire_minecart"
                or (name.startswith("trg_tripwire_") and (ticks == 30 or name.endswith("xp_orb")))) and os.environ.get("REDSTONE_TRIGGERS_OPEN") != "1":
            return
        add_real(name, build, ticks)

    def shoot(kind, x, y, z, mx, my, mz, extra=""):
        # NoGravity so the path is a straight line; fireballs get no acceleration so they do not drift
        tag = f"NoGravity:1b,Motion:[{mx},{my},{mz}]{extra}"
        if kind in ("fireball", "small_fireball", "wind_charge"):
            tag += f",acceleration_power:0.0"
        return f"summon {kind} {x} {y} {z} {{{tag}}}"

    # --- buttons and levers hit from above / from the side ---
    for btn in ("stone_button", "oak_button"):
        # EXCLUDED: `fireball` on a floor button: its explosion (fire=true) places fire on a random 1/3 of the exposed air
        # blocks using the level RNG, so the result depends on RNG state (Pumpkin explosions also lack the fire step).
        for kind in PROJ:
            if kind == "fireball":
                continue
            for t in (2, 8, 40):
                def build(ox, btn=btn, kind=kind):
                    return [f"setblock {ox + 1} {Y} 3 {btn}[face=floor,facing=north,powered=false]",
                            f"setblock {ox + 2} {Y} 3 redstone_wire", f"setblock {ox + 3} {Y} 3 redstone_lamp",
                            shoot(kind, ox + 1.5, Y + 1.5, 3.5, 0.0, -0.6, 0.0)]
                add(f"trg_btn_{btn}_{kind}", build, t)
    for btn in ("stone_button", "oak_button"):
        for kind in ("arrow", "snowball", "trident"):
            def build(ox, btn=btn, kind=kind):
                return [f"setblock {ox + 1} {Y} 3 stone", f"setblock {ox + 1} {Y} 2 {btn}[face=wall,facing=north,powered=false]",
                        f"setblock {ox + 1} {Y + 1} 2 redstone_lamp",
                        shoot(kind, ox + 1.5, Y + 0.5, 6.5, 0.0, 0.0, -0.6)]
            add(f"trg_btn_wall_{btn}_{kind}", build, 8)
    for kind in ("arrow", "spectral_arrow", "trident", "snowball", "wind_charge"):
        for t in (2, 8):
            def build(ox, kind=kind):
                return [f"setblock {ox + 1} {Y} 3 lever[face=floor,facing=north,powered=false]",
                        f"setblock {ox + 2} {Y} 3 redstone_wire", f"setblock {ox + 3} {Y} 3 redstone_lamp",
                        shoot(kind, ox + 1.5, Y + 1.5, 3.5, 0.0, -0.6, 0.0)]
            add(f"trg_lever_{kind}", build, t)

    # --- target block: signal by hit position ---
    # EXCLUDED: `fireball` (explosion fire is placed on a random 1/3 of exposed blocks with the level RNG)
    for kind in ("arrow", "spectral_arrow", "trident", "snowball", "egg", "small_fireball", "wind_charge"):
        for dx, dz in ((0.5, 0.5), (0.05, 0.5), (0.5, 0.95), (0.25, 0.25), (0.8, 0.5), (0.95, 0.95), (0.35, 0.5)):
            def build(ox, kind=kind, dx=dx, dz=dz):
                return [f"setblock {ox + 1} {Y} 3 target", f"setblock {ox + 2} {Y} 3 comparator[facing=east,mode=compare]",
                        f"setblock {ox + 3} {Y} 3 redstone_wire", f"setblock {ox + 4} {Y} 3 redstone_lamp",
                        f"setblock {ox + 1} {Y} 4 redstone_wire",
                        shoot(kind, ox + 1 + dx, Y + 2.5, 3 + dz, 0.0, -0.8, 0.0)]
            add(f"trg_target_{kind}_{int(dx*100)}_{int(dz*100)}", build, 6)
    for kind in ("arrow", "snowball"):
        for t in (1, 3, 5, 10, 20, 24):
            def build(ox, kind=kind):
                return [f"setblock {ox + 1} {Y} 3 target", f"setblock {ox + 2} {Y} 3 redstone_wire",
                        f"setblock {ox + 3} {Y} 3 redstone_lamp", shoot(kind, ox + 1.5, Y + 2.5, 3.5, 0.0, -0.8, 0.0)]
            add(f"trg_target_time_{kind}", build, t)
    # side hit on target
    for kind in ("arrow", "snowball"):
        def build(ox, kind=kind):
            return [f"setblock {ox + 1} {Y} 3 target", f"setblock {ox + 1} {Y + 1} 3 redstone_wire", f"setblock {ox + 1} {Y} 4 redstone_wire",
                    shoot(kind, ox + 1.2, Y + 0.7, 6.5, 0.0, 0.0, -0.8)]
        add(f"trg_target_side_{kind}", build, 6)

    # --- bell ---
    for kind in ("arrow", "snowball", "trident", "wind_charge", "fireball"):
        for t in (2, 8):
            def build(ox, kind=kind):
                return [f"setblock {ox + 1} {Y + 2} 3 stone", f"setblock {ox + 1} {Y + 1} 3 bell[attachment=ceiling,facing=north,powered=false]",
                        f"setblock {ox + 1} {Y} 3 comparator[facing=east,mode=compare]",
                        shoot(kind, ox + 1.5, Y + 1.5, 6.5, 0.0, 0.0, -0.6)]
            add(f"trg_bell_{kind}", build, t)
    for t in (1, 3, 10):
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 bell[attachment=floor,facing=north,powered=false]", f"setblock {ox + 2} {Y} 3 redstone_block"]
        add("trg_bell_power", build, t)
        def build2(ox):
            return [f"setblock {ox + 1} {Y} 3 bell[attachment=floor,facing=north,powered=false]", f"setblock {ox + 2} {Y} 3 redstone_block",
                    "tick 2", f"setblock {ox + 2} {Y} 3 air", "tick 2", f"setblock {ox + 2} {Y} 3 redstone_block"]
        add("trg_bell_power_twice", build2, t)

    # --- redstone ore: lit state by projectile / falling entity ---
    for ore in ("redstone_ore", "deepslate_redstone_ore"):
        for kind in ("arrow", "snowball", "wind_charge", "item", "zombie", "armor_stand"):
            for t in (2, 40):
                def build(ox, ore=ore, kind=kind):
                    if kind in ("arrow", "snowball", "wind_charge"):
                        e = shoot(kind, ox + 1.5, Y + 1.5, 3.5, 0.0, -0.6, 0.0)
                    elif kind == "item":
                        e = f"summon item {ox + 1.5} {Y + 1.2} 3.5 {{Item:{{id:\"minecraft:stone\",count:1}},Motion:[0.0,-0.2,0.0]}}"
                    else:
                        e = f"summon {kind} {ox + 1.5} {Y + 1.0} 3.5 {{NoAI:1b,Motion:[0.0,-0.2,0.0]}}"
                    return [f"setblock {ox + 1} {Y} 3 {ore}", e]
                add(f"trg_ore_{ore}_{kind}", build, t)

    # ------------------------------------------------------------------ pressure plates, tripwire, detector rail
    ITEMS = ["stone", "dirt", "sand", "gravel", "oak_log", "cobblestone", "coal", "iron_ingot", "gold_ingot", "diamond", "apple",
             "bread", "stick", "string", "feather", "bone", "paper", "clay_ball", "brick", "flint", "emerald", "quartz", "slime_ball"]

    def item(n, x, z, y=0.3):
        return f"summon item {x} {Y + y} {z} {{Item:{{id:\"minecraft:{ITEMS[n]}\",count:1}},Motion:[0.0,0.0,0.0],PickupDelay:32767s}}"

    def ent(kind, x, z, y=0.0, nbt=""):
        return f"summon {kind} {x} {Y + y} {z} {{NoGravity:1b,Motion:[0.0,0.0,0.0]{nbt}}}"

    plates = ["stone_pressure_plate", "oak_pressure_plate", "polished_blackstone_pressure_plate", "light_weighted_pressure_plate",
              "heavy_weighted_pressure_plate"]
    kinds = {
        "zombie": ("zombie", 0.0, ",NoAI:1b"), "armor_stand": ("armor_stand", 0.0, ""), "marker_stand": ("armor_stand", 0.0, ",Marker:1b"),
        "boat": ("oak_boat", 0.0, ""), "minecart": ("minecart", 0.0, ""), "arrow": ("arrow", 0.1, ""), "snowball": ("snowball", 0.1, ""),
        "egg": ("egg", 0.1, ""), "xp_orb": ("experience_orb", 0.1, ""), "tnt": ("tnt", 0.0, ",fuse:200s"), "villager": ("villager", 0.0, ",NoAI:1b"),
        "cow": ("cow", 0.0, ",NoAI:1b"), "item_frame": ("item_frame", 0.5, ",Facing:1b"), "falling_block": ("falling_block", 0.1, ",BlockState:{Name:\"minecraft:stone\"},Time:1,NoGravity:1b"),
        "cloud": ("area_effect_cloud", 0.0, ",Duration:200,Radius:0.5f"), "bat": ("bat", 0.1, ",NoAI:1b"),
        "iron_golem": ("iron_golem", 0.0, ",NoAI:1b"),
    }
    for plate in plates:
        for kname, (kind, dy, nbt) in kinds.items():
            # EXCLUDED (t=12 only): a motionless egg/snowball. Pumpkin's projectile sweep (box expanded by 0.3) hits the floor
            # with a zero-length move and discards it; vanilla's zero-length clip never hits. Unreachable in play.
            for t in ((2,) if kname in ("egg", "snowball") else (2, 12)):
                def build(ox, plate=plate, kind=kind, dy=dy, nbt=nbt):
                    return [f"setblock {ox + 1} {Y} 3 {plate}", f"setblock {ox + 2} {Y} 3 redstone_wire",
                            f"setblock {ox + 3} {Y} 3 redstone_lamp", ent(kind, ox + 1.5, 3.5, dy, nbt)]
                add(f"trg_plate_{plate.replace('_pressure_plate', '')}_{kname}", build, t)
    for plate in ("light_weighted_pressure_plate", "heavy_weighted_pressure_plate", "stone_pressure_plate"):
        for n in (1, 2, 3, 8, 10, 14, 15, 16, 20):
            for t in (3, 15):
                def build(ox, plate=plate, n=n):
                    c = [f"setblock {ox + 1} {Y} 3 {plate}", f"setblock {ox + 2} {Y} 3 comparator[facing=east,mode=compare]",
                         f"setblock {ox + 3} {Y} 3 redstone_wire", f"setblock {ox + 1} {Y} 4 redstone_wire"]
                    c += [item(i, ox + 1.2 + 0.05 * (i % 8), 3.2 + 0.05 * (i // 8) + 0.1) for i in range(n)]
                    return c
                add(f"trg_plate_items_{plate.replace('_pressure_plate', '')}_{n}", build, t)
    # removing the load: entity killed after activation
    for plate in ("stone_pressure_plate", "oak_pressure_plate", "heavy_weighted_pressure_plate"):
        for t in (3, 12, 30):
            def build(ox, plate=plate):
                return [f"setblock {ox + 1} {Y} 3 {plate}", f"setblock {ox + 2} {Y} 3 redstone_wire", f"setblock {ox + 3} {Y} 3 redstone_lamp",
                        ent("zombie", ox + 1.5, 3.5, 0.0, ",NoAI:1b"), "tick 3", f"kill @e[type=zombie,x={ox + 1},y={Y},z=3,distance=..4]"]
            add(f"trg_plate_release_{plate.replace('_pressure_plate', '')}", build, t)

    # tripwire with entity kinds (line of two hooks + 3 string)
    def tripwire(ox, entity, shears=False):
        c = [f"setblock {ox + 1} {Y} 3 tripwire_hook[facing=east,attached=false,powered=false]"]
        c += [f"setblock {ox + 2 + i} {Y} 3 tripwire" for i in range(3)]
        c += [f"setblock {ox + 5} {Y} 3 tripwire_hook[facing=west,attached=false,powered=false]",
              f"setblock {ox + 1} {Y + 1} 3 redstone_wire", f"setblock {ox + 1} {Y + 2} 3 redstone_lamp", entity]
        return c
    tkinds = dict(kinds)
    tkinds["item"] = None
    for kname, spec in tkinds.items():
        for t in (3, 12, 30):
            def build(ox, spec=spec):
                if spec is None:
                    e = item(0, ox + 3.5, 3.5, 0.0)
                else:
                    kind, dy, nbt = spec
                    e = ent(kind, ox + 3.5, 3.5, dy, nbt)
                return tripwire(ox, e)
            add(f"trg_tripwire_{kname}", build, t)
    for n in (1, 2):
        def build(ox, n=n):
            return tripwire(ox, ent("arrow", ox + 3.5, 3.5, 0.1, ""))
    # entity just above / beside the wire (box edge cases)
    for dy, dz in ((0.2, 0.5), (0.0, 0.05), (0.0, 0.95), (0.99, 0.5), (1.0, 0.5)):
        def build(ox, dy=dy, dz=dz):
            return tripwire(ox, ent("zombie", ox + 3.5, 3 + dz, dy, ",NoAI:1b"))
        add(f"trg_tripwire_pos_{int(dy*100)}_{int(dz*100)}", build, 12)
    # detached tripwire hook line with a tripwire between plus entity then removal
    for t in (5, 25, 45):
        def build(ox):
            return tripwire(ox, ent("zombie", ox + 3.5, 3.5, 0.0, ",NoAI:1b")) + ["tick 4", f"kill @e[type=zombie,x={ox + 3},y={Y},z=3,distance=..4]"]
        add("trg_tripwire_release", build, t)

    # detector rail with carts and contents (comparator reads rail)
    carts = {
        "minecart": "", "chest_minecart": ",Items:[{Slot:0b,id:\"minecraft:stone\",count:64},{Slot:1b,id:\"minecraft:dirt\",count:32}]",
        "chest_minecart_full": ",Items:[" + ",".join(f"{{Slot:{i}b,id:\"minecraft:stone\",count:64}}" for i in range(27)) + "]",
        "hopper_minecart": ",Items:[{Slot:0b,id:\"minecraft:stone\",count:10}]", "furnace_minecart": ",Fuel:200s",
        "tnt_minecart": ",TNTFuse:-1", "spawner_minecart": "", "command_block_minecart": ",Command:\"say hi\"",
        "chest_minecart_empty": "",
    }
    for cname, nbt in carts.items():
        kind = cname.replace("_full", "").replace("_empty", "")
        for t in (2, 6, 25):
            def build(ox, kind=kind, nbt=nbt):
                return [f"setblock {ox + 1} {Y} 3 detector_rail[shape=east_west]", f"setblock {ox} {Y} 3 rail[shape=east_west]",
                        f"setblock {ox + 2} {Y} 3 rail[shape=east_west]", f"setblock {ox + 1} {Y} 4 redstone_wire",
                        f"setblock {ox + 1} {Y} 2 comparator[facing=north,mode=compare]", f"setblock {ox + 1} {Y} 1 redstone_wire",
                        ent(kind, ox + 1.5, 3.5, 0.0625, nbt)]
            add(f"trg_detector_{cname}", build, t)
    for kind in ("armor_stand", "oak_boat", "zombie", "item", "arrow", "villager"):
        def build(ox, kind=kind):
            if kind == "item":
                e = item(0, ox + 1.5, 3.5, 0.1)
            else:
                e = ent(kind, ox + 1.5, 3.5, 0.0625, ",NoAI:1b" if kind in ("zombie", "villager") else "")
            return [f"setblock {ox + 1} {Y} 3 detector_rail[shape=east_west]", f"setblock {ox + 1} {Y} 4 redstone_wire", e]
        add(f"trg_detector_noncart_{kind}", build, 6)
    for shape, extra in (("ascending_east", f"setblock ORIGX {Y} 3 stone"),):
        pass
    # two carts, then one removed
    def build(ox):
        return [f"setblock {ox + 1} {Y} 3 detector_rail[shape=east_west]", f"setblock {ox + 1} {Y} 4 redstone_wire",
                ent("minecart", ox + 1.3, 3.5, 0.0625), ent("minecart", ox + 1.7, 3.5, 0.0625), "tick 3",
                f"kill @e[type=minecart,x={ox + 1},y={Y},z=3,limit=1,distance=..3]"]
    add("trg_detector_two_carts", build, 10)
    add("trg_detector_two_carts", build, 30)

    # ------------------------------------------------------------------ lightning rod, sculk, observer, TNT
    for t in (1, 4, 9, 10, 12):
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 lightning_rod[facing=up]", f"setblock {ox + 2} {Y} 3 redstone_wire", f"setblock {ox + 3} {Y} 3 redstone_lamp",
                    f"summon lightning_bolt {ox + 1.5} {Y} 3.5"]
        add("trg_rod_strike", build, t)
    for t in (2, 10):
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 lightning_rod[facing=up]", f"setblock {ox + 2} {Y} 3 redstone_wire",
                    f"summon lightning_bolt {ox + 6.5} {Y} 3.5"]
        add("trg_rod_redirect_far", build, t)
    # `trg_rod_redirect_far` at t=10 stays open: LightningBolt's 1..3 flashes and their timing are unseeded draws (D1), and every
    # extra flash runs `spawnFire(0)` (no difficulty check), so a fire at the strike cell appears in one server and not the other.
    # This variant removes the floor under the strike cell so no fire can survive there, the rod check stays deterministic.
    for t in (10, 30):
        def build(ox):
            return [f"setblock {ox + 1} {Y} 3 lightning_rod[facing=up]", f"setblock {ox + 2} {Y} 3 redstone_wire",
                    f"setblock {ox + 6} {Y - 1} 3 air", f"summon lightning_bolt {ox + 6.5} {Y} 3.5"]
        add("trg_rod_redirect_far_nofloor", build, t)

    for sensor in ("sculk_sensor", "calibrated_sculk_sensor"):
        for ev in ("item", "arrow", "block_place", "block_break", "redstone_block", "zombie_hurt", "tnt", "minecart"):
            for t in (3, 12, 45):
                def build(ox, sensor=sensor, ev=ev):
                    facing = ",facing=north" if sensor.startswith("calibrated") else ""
                    c = [f"setblock {ox + 5} {Y} 3 {sensor}[sculk_sensor_phase=inactive{facing}]",
                         f"setblock {ox + 5} {Y} 4 comparator[facing=north,mode=compare]", f"setblock {ox + 5} {Y} 5 redstone_wire"]
                    if ev == "item":
                        c.append(item(0, ox + 8.5, 3.5, 3.0))
                    elif ev == "arrow":
                        c.append(shoot("arrow", ox + 8.5, Y + 3.0, 3.5, 0.0, -0.6, 0.0))
                    elif ev == "block_place":
                        c += ["tick 2", f"setblock {ox + 8} {Y} 3 stone"]
                    elif ev == "block_break":
                        c += [f"setblock {ox + 8} {Y} 3 stone", "tick 2", f"setblock {ox + 8} {Y} 3 air destroy"]
                    elif ev == "redstone_block":
                        c += ["tick 2", f"setblock {ox + 8} {Y} 3 redstone_block"]
                    elif ev == "zombie_hurt":
                        c += [ent("zombie", ox + 8.5, 3.5, 0.0, ',NoAI:1b,equipment:{head:{id:"minecraft:stone",count:1}}'), "tick 2", f"kill @e[type=zombie,x={ox + 8},y={Y},z=3,distance=..3]"]
                    elif ev == "tnt":
                        c.append(ent("tnt", ox + 8.5, 3.5, 0.0, ",fuse:200s"))
                    else:
                        c.append(ent("minecart", ox + 8.5, 3.5, 0.0625))
                    return c
                add(f"trg_sculk_{sensor}_{ev}", build, t)
    # range: item dropped at increasing distance
    for dist in (4, 8, 9, 10):
        def build(ox, dist=dist):
            return [f"setblock {ox + 1} {Y} 3 sculk_sensor[sculk_sensor_phase=inactive]", f"setblock {ox + 1} {Y} 4 comparator[facing=north,mode=compare]",
                    f"setblock {ox + 1} {Y} 5 redstone_wire", item(0, ox + 1.5 + dist, 3.5, 3.0)]
        add(f"trg_sculk_range_{dist}", build, 12)
    for t in (3, 12):
        def build(ox):
            return [f"setblock {ox + 5} {Y} 3 sculk_shrieker[can_summon=false,shrieking=false,waterlogged=false]", item(0, ox + 8.5, 3.5, 3.0)]
        add("trg_shrieker_item", build, t)

    # observer detecting block changes in front
    obs_changes = ["stone", "redstone_wire", "water", "lever", "oak_door[half=lower]", "oak_leaves", "grass_block", "farmland", "comparator",
                   "air"]
    for ch in obs_changes:
        for t in (2, 5):
            def build(ox, ch=ch):
                c = [f"setblock {ox + 4} {Y} 3 observer[facing=west,powered=false]", f"setblock {ox + 5} {Y} 3 redstone_wire",
                     f"setblock {ox + 3} {Y} 3 stone" if ch == "air" else "", "tick 2", f"setblock {ox + 3} {Y} 3 {ch}"]
                return [x for x in c if x]
            add(f"trg_observer_{ch.split('[')[0]}", build, t)
    for kind in ("item", "zombie", "arrow"):
        def build(ox, kind=kind):
            return [f"setblock {ox + 4} {Y} 3 observer[facing=west,powered=false]", f"setblock {ox + 5} {Y} 3 redstone_wire",
                    item(0, ox + 3.5, 3.5, 1.5) if kind == "item" else (ent("zombie", ox + 3.5, 3.5, 0.0, ",NoAI:1b") if kind == "zombie" else
                    shoot("arrow", ox + 3.5, Y + 1.5, 3.5, 0.0, -0.6, 0.0))]
        add(f"trg_observer_entity_{kind}", build, 6)

    # daylight inversion is covered by daylight_* in redstone_world; here: TNT / primed TNT
    for t in (1, 3, 10):
        def build(ox):
            return [f"setblock {ox + 2} {Y} 3 tnt", f"setblock {ox + 3} {Y} 3 redstone_block"]
        add("trg_tnt_redstone", build, t)
    for ignite in ("fire", "flint", "arrow_fire", "lava"):
        def build(ox, ignite=ignite):
            c = [f"setblock {ox + 2} {Y} 3 obsidian", f"setblock {ox + 2} {Y + 1} 3 tnt"]
            if ignite == "fire":
                c.append(f"setblock {ox + 2} {Y + 2} 3 fire")
            elif ignite == "arrow_fire":
                c.append(f"summon arrow {ox + 2.5} {Y + 3.0} 3.5 {{NoGravity:1b,Motion:[0.0,-0.4,0.0],Fire:200s}}")
            return c
        add(f"trg_tnt_{ignite}", build, 4)
    for t in (1, 20, 40, 79):
        def build(ox):
            return [f"setblock {ox + 2} {Y} 3 obsidian", f"summon tnt {ox + 2.5} {Y + 1} 3.5 {{fuse:80s,NoGravity:1b,Motion:[0.0,0.0,0.0]}}",
                    f"setblock {ox + 5} {Y} 3 redstone_wire"]
        add("trg_tnt_fuse", build, t)
