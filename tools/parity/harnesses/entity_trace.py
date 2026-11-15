"""Entity trace corpus (ENB-03 / method M3): items, falling blocks, projectiles, xp orbs, tnt, vehicles with explicit
Pos/Motion/UUID, compared tick by tick between real vanilla and Pumpkin (see tools/parity/etrace_lib.py).
`ETRACE_ONLY=<substring>` selects scenarios, `ETRACE_SHARDS=n` sets parallel servers (default 2), `ETRACE_TICKS=n`.
"""
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import etrace_lib as et  # noqa: E402
from etrace_lib import motion  # noqa: E402

NAME = "entity_trace"
AREA = "entity physics tick trace (items, falling blocks, projectiles, orbs, tnt, vehicles) vs vanilla dedicated server"
TICKS = int(os.environ.get("ETRACE_TICKS", "40"))


def item(id_, count=1, extra=""):
    return f'Item:{{id:"minecraft:{id_}",count:{count}}}' + (("," + extra) if extra else "")


def scenarios():
    out = []

    def add(name, build):
        out.append((name, build))

    # ---- item entities: falling
    for h in (1, 2.5, 6, 20):
        def b(S, h=h):
            S.spawn("item", 2, h, 2, item("stone") + ",PickupDelay:10s")
        add(f"item_fall_h{h}", b)
    # ---- item entities: ground friction by floor block
    for floor in ("stone", "ice", "packed_ice", "blue_ice", "soul_sand", "slime_block", "honey_block", "mud",
                  "oak_planks", "dirt_path", "farmland", "magma_block", "cobweb"):
        def b(S, floor=floor):
            S.fill(0, -1, 0, 9, -1, 8, floor)
            S.spawn("item", 1, 0.5, 2, item("apple") + "," + motion(0.3, 0, 0.1))
            S.spawn("item", 1, 0.05, 5, item("stick") + "," + motion(-0.2, 0, 0.0))
        add(f"item_floor_{floor}", b)
    # ---- liquids and bubble columns
    for liq in ("water", "lava"):
        for h in (0, 3):
            def b(S, liq=liq, h=h):
                S.fill(0, -1, 0, 9, 3, 8, liq)
                S.spawn("item", 2, 3 + h, 2, item("apple") + "," + motion(0.1, 0, 0.05))
                S.spawn("item", 5, 0.5, 5, item("gold_ingot"))
                S.spawn("item", 7, -0.5, 3, item("diamond"))
            add(f"item_in_{liq}_{h}", b)
    for col in ("soul_sand", "magma_block"):
        def b(S, col=col):
            S.fill(0, -1, 0, 9, 6, 8, "water")
            S.fill(0, -1, 0, 9, -1, 8, col)
            S.spawn("item", 2, 1, 2, item("apple"))
            S.spawn("item", 5, 3, 5, item("stick"))
        add(f"item_bubble_{col}", b)
    # ---- merging, pickup delay, despawn age
    def b(S):
        S.spawn("item", 2, 0, 2, item("stone", 10))
        S.spawn("item", 2.3, 0, 2, item("stone", 20))
        S.spawn("item", 6, 0, 2, item("stone", 60))
        S.spawn("item", 6.3, 0, 2, item("stone", 20))
        S.spawn("item", 2, 0, 6, item("stone", 5) + ",Age:100s")
        S.spawn("item", 2.2, 0, 6, item("stone", 5) + ",Age:50s")
        S.spawn("item", 6, 0, 6, item("stone", 3) + ",PickupDelay:32767s")
        S.spawn("item", 6.2, 0, 6, item("stone", 3))
    add("item_merge", b)
    def b(S):
        S.spawn("item", 2, 0, 2, item("stone") + ",Age:5990s")
        S.spawn("item", 4, 0, 2, item("stone") + ",Age:-32768s")
        S.spawn("item", 6, 0, 2, item("stone") + ",Age:5999s,PickupDelay:3s")
        S.spawn("item", 8, 0, 2, item("stone") + ",Age:32767s")
    add("item_age", b)
    # ---- bounce / shapes
    for shape in ("oak_slab[type=bottom]", "oak_slab[type=top]", "oak_stairs[facing=east,half=bottom]", "oak_fence",
                  "cobblestone_wall", "ladder[facing=east]", "cactus", "snow[layers=3]", "oak_trapdoor[open=false,half=bottom]",
                  "iron_bars", "hopper", "cauldron", "oak_fence_gate[facing=east]", "iron_chain[axis=y]"):
        def b(S, shape=shape):
            S.block(2, 0, 2, shape)
            S.block(5, 0, 2, shape)
            S.spawn("item", 2.5, 3, 2.5, item("apple") + "," + motion(0.1, 0, 0))
            S.spawn("item", 4, 0.2, 2.5, item("stick") + "," + motion(0.3, 0.1, 0))
        add(f"item_shape_{shape.split('[')[0]}", b)
    # ---- falling blocks
    for blk in ("sand", "gravel", "anvil", "red_sand", "white_concrete_powder", "dragon_egg"):
        for h in (1, 4):
            def b(S, blk=blk, h=h):
                S.spawn("falling_block", 2, h, 2, f'BlockState:{{Name:"minecraft:{blk}"}},Time:1')
                S.spawn("falling_block", 5, h, 2, f'BlockState:{{Name:"minecraft:{blk}"}},Time:1,' + motion(0.2, 0.1, 0))
            add(f"falling_{blk}_{h}", b)
    # ---- projectiles
    for kind in ("arrow", "spectral_arrow", "trident", "snowball", "ender_pearl", "splash_potion", "experience_bottle"):
        for name, mot, y in (("up", motion(0.3, 0.8, 0.1), 1), ("flat", motion(1.5, 0.0, 0.2), 2), ("down", motion(0.2, -0.5, 0), 6)):
            def b(S, kind=kind, mot=mot, y=y):
                extra = ""
                if kind == "trident":
                    extra = ',item:{id:"minecraft:trident",count:1}'
                if kind in ("arrow", "spectral_arrow"):
                    extra = ",pickup:0b"
                if kind == "splash_potion":
                    extra = ',item:{id:"minecraft:splash_potion",count:1}'
                if kind == "experience_bottle":
                    extra = ""
                S.spawn(kind, 0, y, 2, mot + extra)
            add(f"proj_{kind}_{name}", b)
    for kind in ("arrow", "trident"):
        def b(S, kind=kind):
            S.fill(0, -1, 0, 9, 4, 8, "water")
            S.fill(0, -1, 0, 9, -1, 8, "stone")
            extra = ',item:{id:"minecraft:trident",count:1}' if kind == "trident" else ",pickup:0b"
            S.spawn(kind, 0, 1, 2, motion(1.0, 0.2, 0.0) + extra)
            S.spawn(kind, 0, 3, 5, motion(1.0, -0.4, 0.0) + extra)
        add(f"proj_{kind}_water", b)
    # ---- experience orbs
    def b(S):
        S.spawn("experience_orb", 2, 3, 2, "Value:5s,Age:0s," + motion(0.1, 0.2, 0))
        S.spawn("experience_orb", 5, 0, 5, "Value:7s")
    add("xp_orb_ground", b)
    def b(S):
        S.fill(0, -1, 0, 9, 4, 8, "water")
        S.spawn("experience_orb", 2, 3, 2, "Value:5s")
        S.spawn("experience_orb", 5, 0, 5, "Value:7s")
    add("xp_orb_water", b)
    def b(S):
        S.spawn("experience_orb", 2, 0, 2, "Value:3s")
        S.spawn("experience_orb", 2.2, 0, 2, "Value:4s")
        S.spawn("experience_orb", 6, 0, 2, "Value:1s")
        S.spawn("experience_orb", 6.2, 0, 2, "Value:1s")
    add("xp_orb_merge", b)
    # ---- tnt
    for fuse in (10, 30):
        def b(S, fuse=fuse):
            S.spawn("tnt", 2, 3, 2, f"fuse:{fuse}s")
        add(f"tnt_fuse{fuse}", b)
    def b(S):
        S.spawn("tnt", 2, 0, 2, "fuse:60s," + motion(0.3, 0.2, 0.1))
        S.fill(0, -1, 0, 9, 4, 8, "water")
        S.spawn("tnt", 6, 2, 2, "fuse:60s")
    add("tnt_motion_water", b)
    # ---- vehicles
    def b(S):
        S.fill(0, 0, 3, 9, 0, 3, "rail")
        S.spawn("minecart", 1, 0, 3, motion(0.3, 0, 0))
    add("minecart_rail", b)
    def b(S):
        S.fill(0, -1, 0, 9, 0, 8, "water")
        S.spawn("oak_boat", 3, 0, 3, motion(0.1, 0, 0.05))
    add("boat_water", b)
    def b(S):
        S.fill(0, -1, 0, 9, -1, 8, "ice")
        S.spawn("oak_boat", 3, 0, 3, motion(0.3, 0, 0.1))
    add("boat_ice", b)
    return out


def run(lab, fresh=False, show=8):
    return et.run_corpus(lab, scenarios, TICKS, fresh, show, ignore=("id", "__id"))  # `data get entity` omits the type id
