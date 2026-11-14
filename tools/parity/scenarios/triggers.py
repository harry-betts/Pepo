"""Entity/projectile-triggered redstone components (BLOCK-05, BLKS-02/03/15). No players: summon with explicit Pos/Motion."""

PROJ = {
    "arrow": "", "spectral_arrow": "", "trident": "", "snowball": "", "egg": "", "small_fireball": "",
    "fireball": "", "wind_charge": "", "ender_pearl": "", "splash_potion": "", "lingering_potion": "",
}


def register(add, ctx):
    Y = ctx.Y0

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
    for kind in ("arrow", "spectral_arrow", "trident", "snowball", "egg", "fireball", "small_fireball", "wind_charge"):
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
