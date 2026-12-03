"""Live L3 block traces 3 (vanilla 26.3 server vs Pumpkin, bots): the parts of the BLKS rows that `live_l3_blks_more` and
`l2_effx_blks_itms` did not cover (dispensers on hives, cakes, brewing stands, banners, skulls, flower pots, item frames and
paintings, amethyst, plants, block entity blocks, heads and eggs, break/place side effects). Scenario DSL as
`live_l3_blks_more.py` (`tools/parity/live_lib.py`); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_blks_more as M  # noqa: E402
sys.path.insert(0, str(HERE.parents[0] / "bot"))
from proto import W  # noqa: E402

NAME = "live_l3_blks3"
AREA = "L3 block traces 3: dispensers, cakes, brewing, banners, skulls, pots, frames, amethyst, plants, block entities (live, bot)"

RULES, EV, EV_IGN, D1 = M.RULES, M.EV, M.EV_IGN, M.D1
D46 = ("D46: block-break level events (2001) of neighbouring scenarios: vanilla sends them to players within 64 blocks, Pumpkin's chunk "
       "broadcast reaches the whole view distance (performance/view distance deviation)")
# block-break (2001) and composter (1500) level events of the natural terrain far below the arena: vanilla sends them to players within 64 blocks only (D46)
EVK = [('"event": 2001', D46), ('"event": 1500', D46)]
L.PHASE_ALIGN = 80          # block entities keyed to the game time (beacon % 80, conduit % 40, vault % 20, display cycle)
give, U, floor, use_on, stand, tp_to, cmd_at = M.give, M.U, M.floor, M.use_on, M.stand, M.tp_to, M.cmd_at

_PROBES = {}


def probe(S, k=None, path="AbsorptionAmount"):
    """A NoAI invulnerable zombie outside the floor whose AbsorptionAmount carries a number measured by a command."""
    n = getattr(S, "_probe_n", 0)
    S._probe_n = n + 1
    z = S.summon("zombie", -22.5 + (n % 46), 0, 14.5 + 1.5 * (n // 46), "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
    S.record(z, path, mode="final")
    return z


def count_items(S, tick, x, y, z, item, radius=3):
    """Number of items (sum of the stack counts) `item` within `radius` of the cell at `tick`, stored into a probe (the stacks merge and
    scatter at random, D1)."""
    pr = probe(S)
    sb = f"l3p{S.idx}"
    holder = f"#n{S._probe_n}"
    S.cmd(f"scoreboard objectives add {sb} dummy", tick=0)
    S.cmd(f"scoreboard players set {holder} {sb} 0", tick=tick)
    sel = "@e[type=item,distance=..%s,nbt={Item:{id:\"minecraft:%s\"}}]" % (radius, item)
    cmd_at(S, tick, f"execute positioned ~{x} ~{y} ~{z} as {sel} store result score @s {sb} run data get entity @s Item.count")
    cmd_at(S, tick, f"execute positioned ~{x} ~{y} ~{z} as {sel} run scoreboard players operation {holder} {sb} += @s {sb}")
    S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run scoreboard players get {holder} {sb}", tick=tick + 1)
    return pr


def block_number(S, tick, x, y, z, path, scale=1, rel_time=False):
    """`data get block` number at a cell stored into a probe (0 when the path is absent). `rel_time`: minus the game time (an absolute game
    time is not comparable: the two servers are only aligned modulo `PHASE_ALIGN`)."""
    pr = probe(S)
    holder = f"#b{S._probe_n}"
    S.cmd(f"scoreboard objectives add l3b{S.idx} dummy", tick=0)
    S.cmd(f"scoreboard players set {holder} l3b{S.idx} 0", tick=tick)
    cmd_at(S, tick, f"execute store result score {holder} l3b{S.idx} run data get block ~{x} ~{y} ~{z} {path} {scale}")
    if rel_time:
        S.cmd(f"execute store result score #gt{S._probe_n} l3b{S.idx} run time query gametime", tick=tick)
        S.cmd(f"scoreboard players operation {holder} l3b{S.idx} -= #gt{S._probe_n} l3b{S.idx}", tick=tick)
    S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run scoreboard players get {holder} l3b{S.idx}", tick=tick + 1)
    return pr


def block_has(S, tick, x, y, z, path_match):
    """1 when `data get block <cell> <path>` matches (`if data block`), stored into a probe."""
    pr = probe(S)
    cmd_at(S, tick, f"execute store success entity {U(pr)} AbsorptionAmount float 1 if data block ~{x} ~{y} ~{z} {path_match}")
    return pr



def count_blocks(S, tick, block, x0, y0, z0, x1, y1, z1):
    """Number of cells of the box (scenario-relative) holding `block`, counted by `execute if block` per cell into a probe."""
    pr = probe(S)
    sb = f"l3c{S.idx}"
    holder = f"#c{S._probe_n}"
    S.cmd(f"scoreboard objectives add {sb} dummy", tick=0)
    S.cmd(f"scoreboard players set {holder} {sb} 0", tick=tick)
    for x in range(x0, x1 + 1):
        for y in range(y0, y1 + 1):
            for z in range(z0, z1 + 1):
                cmd_at(S, tick, f"execute if block ~{x} ~{y} ~{z} {block} run scoreboard players add {holder} {sb} 1")
    S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run scoreboard players get {holder} {sb}", tick=tick + 1)
    return pr


# ------------------------------------------------------------------------------------------------ BLKS-07
def blks07_banners_skulls_pots_frames(S):
    """BLKS-07: banners, skulls, flower pots and item frames / paintings. A bot places a banner on the floor and on a wall
    (rotation from the yaw), a skeleton skull and a wither skeleton skull on the floor and a zombie head on a wall, and puts
    poppy, cactus, oak sapling, red mushroom, fern and dead bush into six flower pots (an unsuitable item stays in the hand), takes
    the poppy back with an empty hand; a note block under a zombie head plays the zombie instrument, a dragon head and a piglin
    head are powered by a redstone block (`powered`), and the banner is broken by hand (drop counted). Item frames (apple put in,
    rotated twice, taken out by a hit, then the frame broken; a glow item frame with a map-less stick) and a painting broken
    by a hit (the Item / ItemRotation / present state per tick). Block cells per tick, sound / level_event packets, slots."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bk", 0.5, 0, 0.5, yaw=0)
    cells = []

    def w(*cs):
        cells.extend(S.blk(*c) for c in cs)

    names = ["white_banner", "skeleton_skull", "wither_skeleton_skull", "zombie_head", "poppy", "cactus", "oak_sapling", "red_mushroom",
             "fern", "dead_bush"]
    # hotbar: 0 banner x4, 1 skeleton skull, 2 wither skull, 3 zombie head, 4 poppy x2 ... (flower items one per pot)
    give(S, bot, "hotbar.0", "white_banner 4")
    give(S, bot, "hotbar.1", "skeleton_skull 2")
    give(S, bot, "hotbar.2", "wither_skeleton_skull 2")
    give(S, bot, "hotbar.3", "zombie_head 2")
    give(S, bot, "hotbar.4", "poppy 2")
    give(S, bot, "hotbar.5", "cactus 2")
    give(S, bot, "hotbar.6", "oak_sapling 2")
    give(S, bot, "hotbar.7", "red_mushroom 2")
    give(S, bot, "hotbar.8", "stick 4")
    for i in range(6):
        S.block(-6 + 2 * i, 0, 4, "flower_pot")
        w((-6 + 2 * i, 0, 4))
    t = 3
    # banner floor + wall; skulls
    plan = [
        (0, -8, -1, 3, 1), (0, -8, 0, 7, 3),            # banner on the floor, then on the wall of a stone block
        (1, -6, -1, 3, 1), (2, -4, -1, 3, 1), (3, -2, 0, 7, 3),
    ]
    S.block(-8, 0, 7, "stone")
    S.block(-2, 0, 7, "stone")
    for slot, x, y, z, face in plan:
        stand(S, bot, t - 1, x + 0.5, 1.0)
        S.at(t, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        use_on(S, bot, t + 1, x, y, z, face)
        w((x, y + 1, z) if face == 1 else (x, y, z - 1))
        t += 3
    # fix: the wall placements put the block at z-1 of the clicked stone: they are watched above
    # flower pots: poppy, cactus, sapling, mushroom, then the stick (refused), then fern / dead bush (not held: skipped by hotbar 8)
    for i, slot in enumerate((4, 5, 6, 7, 8)):
        stand(S, bot, t - 1, -6 + 2 * i + 0.5, 2.0)
        S.at(t, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        use_on(S, bot, t + 1, -6 + 2 * i, 0, 4, 1)
        t += 3
    # poppy back with an empty hand: hotbar 8 is the stick; select an empty slot via give-less slot (the bot holds slot 3 zombie head after)
    stand(S, bot, t - 1, -5.5, 2.0)
    S.cmd("item replace entity {bot:Bk} hotbar.8 with air", tick=t - 2)
    use_on(S, bot, t + 1, -6, 0, 4, 1)
    t += 3
    # note block under a zombie head (instrument), dragon and piglin heads powered by a redstone block
    S.block(4, 0, 4, "note_block")
    S.block(4, 1, 4, "zombie_head[rotation=0]")
    S.block(6, 0, 4, "dragon_head[rotation=0,powered=false]")
    S.block(8, 0, 4, "piglin_head[rotation=0,powered=false]")
    S.block(10, 0, 4, "wither_skeleton_wall_skull[facing=south,powered=false]")
    w((4, 0, 4), (4, 1, 4), (6, 0, 4), (8, 0, 4), (10, 0, 4))
    for x in (3, 7, 9):
        cmd_at(S, t, f"setblock ~{x} ~ ~4 redstone_block")
        cmd_at(S, t + 8, f"setblock ~{x} ~ ~4 air")
    cmd_at(S, t, "setblock ~11 ~ ~4 redstone_block")
    cmd_at(S, t + 8, "setblock ~11 ~ ~4 air")
    # the banner on the floor is broken by hand (creative-free: haste) and its drop counted
    cmd_at(S, 2, "effect give {bot:Bk} minecraft:haste 1000 100 true")
    cmd_at(S, 2, "kill @e[type=item,distance=..40]")
    stand(S, bot, t + 10, -8 + 0.5, 0.0)
    X, Y, Z = S.abs(-8, 0, 3)
    S.at(t + 11, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).dig(X, Y, Z, 1, 0)))
    S.at(t + 13, lambda T: T.bot(bot).dig(X, Y, Z, 1, 2))
    count_items(S, t + 18, -8, 0, 3, "white_banner", radius=5)
    # item frames on a stone wall
    S.fill(-6, 0, 11, 6, 1, 11, "stone")
    f1 = S.summon("item_frame", -4.5, 0.5, 10.5, "Facing:2b,Silent:1b")
    f2 = S.summon("glow_item_frame", 0.5, 0.5, 10.5, "Facing:2b,Silent:1b,Item:{id:\"minecraft:stick\",count:1}")
    pt = S.summon("painting", 4.5, 0.5, 10.5, "facing:2b,variant:\"minecraft:alban\"")
    S.record(f1, "Item", "ItemRotation", "Facing")
    S.record(f2, "Item", "ItemRotation", "Facing")
    S.record(pt, "variant", "facing")
    S.watch(bot, f1, "present")
    S.watch(bot, f2, "present")
    S.watch(bot, pt, "present")
    t2 = t + 22
    S.cmd("item replace entity {bot:Bk} hotbar.4 with apple 4", tick=t2 - 4)
    for k, f in enumerate((f1, f2)):
        x = -4 if k == 0 else 0
        tp_to(S, "Bk", t2 - 2 + 20 * k, x + 0.5, 8.5)
        S.at(t2 - 1 + 20 * k, lambda T: T.bot(bot).hotbar(4))
        if k == 0:
            for j in range(3):        # insert, rotate, rotate
                S.at(t2 + 2 * j, lambda T, f=f: (T.bot(bot).look_at_entity(T.eid(f)), T.bot(bot).interact(T.eid(f))))
            S.at(t2 + 7, lambda T, f=f: (T.bot(bot).look_at_entity(T.eid(f)), T.bot(bot).attack(T.eid(f))))     # hit: item out
            S.at(t2 + 11, lambda T, f=f: (T.bot(bot).look_at_entity(T.eid(f)), T.bot(bot).attack(T.eid(f))))    # hit: frame broken
            tp_to(S, "Bk", t2 + 13, -3.5, 3.0)       # away from the drops (their pickup is random, D1)
        else:
            S.at(t2 + 20, lambda T, f=f: (T.bot(bot).look_at_entity(T.eid(f)), T.bot(bot).interact(T.eid(f))))   # rotate the stick
            S.at(t2 + 24, lambda T, f=f: (T.bot(bot).look_at_entity(T.eid(f)), T.bot(bot).attack(T.eid(f))))
    tp_to(S, "Bk", t2 + 28, 4.5, 8.5)
    S.at(t2 + 30, lambda T: (T.bot(bot).look_at_entity(T.eid(pt)), T.bot(bot).attack(T.eid(pt))))
    S.at(t2 + 33, lambda T: (T.bot(bot).look_at_entity(T.eid(pt)), T.bot(bot).attack(T.eid(pt))))
    tp_to(S, "Bk", t2 + 35, 4.5, 2.0)      # away from the drops (the pickup of a dropped painting is random, D1)
    count_items(S, t2 + 40, -4, 0, 10, "apple", radius=8)
    count_items(S, t2 + 40, 0, 0, 10, "stick", radius=3)
    count_items(S, t2 + 40, 4, 0, 10, "painting", radius=3)
    count_items(S, t2 + 40, -4, 0, 10, "item_frame", radius=3)
    count_items(S, t2 + 40, 0, 0, 10, "glow_item_frame", radius=3)
    S.watch(bot, None, *cells, *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN,
            event_known=EVK)
    S.record(bot, "Inventory", mode="final")


def blks07_hanging_signs_paintings(S):
    """BLKS-07 (hanging signs, painting items): a bot places hanging sign items under a stone ceiling (attached=true: the rotation
    from the yaw), on the side of a stone block (wall hanging sign facing), under a chain and on top of a floor (refused),
    then edits one with `sign_update`, dyes one (red dye), waxes one (honeycomb) and tries to edit the waxed one again; the
    sign blocks per tick and the `front_text` of each are compared. Painting items are used on the north wall, the east wall and
    the floor of a stone block (the floor is refused, the variant is random and not compared, D1): the painting count and the facing
    of the nearest painting after the placement. Block cells per tick, sound / level_event packets, slots."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bh", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "oak_hanging_sign 6")
    give(S, bot, "hotbar.1", "red_dye 4")
    give(S, bot, "hotbar.2", "honeycomb 4")
    give(S, bot, "hotbar.3", "painting 6")
    give(S, bot, "hotbar.4", "chain 2")
    cells = []
    # ceiling above the bot's reach at y=2 over cells x = -6, -2, 2; a chain column at x = 6
    for x in (-6, -2, 2):
        S.block(x, 2, 4, "stone")
    S.block(6, 2, 4, "stone")
    S.block(6, 1, 4, "chain[axis=y]")
    S.block(10, 0, 4, "stone")
    S.block(10, 1, 4, "stone")
    t = 4
    # hanging sign under the ceiling stone (face 0 = down)
    for k, x in enumerate((-6, -2, 2, 6)):
        stand(S, bot, t - 1, x + 0.5, 3.0)
        S.at(t, lambda T: T.bot(bot).hotbar(0))
        use_on(S, bot, t + 1, x, 2 if x != 6 else 1, 4, 0)
        cells.append(S.blk(x, 1, 4) if x != 6 else S.blk(x, 0, 4))
        t += 4
    # on the side of a stone block (face 3 = south): wall hanging sign at z = 5
    stand(S, bot, t - 1, 10.5, 7.0)
    use_on(S, bot, t + 1, 10, 0, 4, 3)
    cells.append(S.blk(10, 0, 5))
    t += 4
    # on top of a floor stone: refused (hanging signs need a support below / side)
    use_on(S, bot, t + 1, 10, 1, 4, 1)
    cells.append(S.blk(10, 2, 4))
    t += 4
    # edit, dye, wax, edit again of the first sign
    SX, SY, SZ = S.abs(-6, 1, 4)

    def edit(T):
        T.bot(bot).send("sign_update", W().blockpos(SX, SY, SZ).string("h one").string("h two").string("").string("h4").varint(1).bytes())
    stand(S, bot, t - 1, -6.5, 3.0)
    S.at(t, edit)
    S.at(t + 3, lambda T: T.bot(bot).hotbar(1))
    use_on(S, bot, t + 4, -6, 1, 4, 2, cursor=(0.5, 0.5, 0.5))
    S.at(t + 7, lambda T: T.bot(bot).hotbar(2))
    use_on(S, bot, t + 8, -6, 1, 4, 2, cursor=(0.5, 0.5, 0.5))
    S.at(t + 11, edit)
    pr = probe(S)
    S.cmd("data modify entity %s CustomName set from block %d %d %d front_text.messages[0]" % (U(pr), SX, SY, SZ), tick=t + 13)
    S.record(pr, "CustomName", mode="final")
    store_color = probe(S)
    S.cmd("execute store success entity %s AbsorptionAmount float 1 if data block %d %d %d front_text{color:\"red\"}" % (U(store_color), SX, SY, SZ), tick=t + 13)
    waxed = probe(S)
    S.cmd("execute store success entity %s AbsorptionAmount float 1 if data block %d %d %d {is_waxed:1b}" % (U(waxed), SX, SY, SZ), tick=t + 13)
    t += 16
    # painting items: north wall of the stone block (face 2), east face (face 5), floor (face 1: refused)
    S.block(-8, 0, 9, "stone")
    S.block(-8, 1, 9, "stone")
    S.block(-8, 0, 10, "stone")
    S.block(-8, 1, 10, "stone")
    for k, (px, py, pz, face) in enumerate(((-8, 0, 9, 2), (-8, 0, 10, 5), (-8, 1, 10, 1))):
        stand(S, bot, t - 1, px + 0.5, pz + 3.0)
        S.at(t, lambda T: T.bot(bot).hotbar(3))
        use_on(S, bot, t + 1, px, py, pz, face)
        t += 4
    cnt = probe(S)
    cmd_at(S, t + 2, f"execute store result entity {U(cnt)} AbsorptionAmount float 1 if entity @e[type=painting,distance=..40]")
    fc = probe(S)
    cmd_at(S, t + 2, f"execute store result entity {U(fc)} AbsorptionAmount float 1 run data get entity @e[type=painting,sort=nearest,limit=1,distance=..40] facing")
    S.watch(bot, None, *cells, *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN, event_known=EVK)
    S.record(bot, "Inventory", mode="final")


# ------------------------------------------------------------------------------------------------ BLKS-06
def blks06_dispense_cake_brewing(S):
    """BLKS-06: dispensers on hives (shears on a full beehive: honey level 0 and 3 honeycomb; a glass bottle on a full bee nest: honey
    bottle into the dispenser; a bottle on a half full hive: refused), a lectern (a written book put on it, the screen, next / next /
    previous page buttons with the redstone pulse and the comparator, taking the book), a campfire on a hay bale and a soul campfire, cakes (empty-hand bites 0..2, a candle placed on a cake:
    candle_cake, flint and steel lights it, an empty hand then eats it) and brewing stands (one loaded with fuel and an ingredient
    that starts brewing at once and finishes after 400 ticks, one resumed with `BrewTime:30`; potion slots, fuel and brew time read
    by probes, has_bottle states per tick). Block cells per tick, bot slots/food and the sound / level_event packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bq", 0.5, 0, 0.5, yaw=0)
    cells = []

    def w(*cs):
        cells.extend(S.blk(*c) for c in cs)

    disp = lambda items: "dispenser[facing=north,triggered=false]{Items:[%s]}" % items
    S.block(-14, 0, 3, "beehive[facing=south,honey_level=5]")
    S.block(-14, 0, 4, disp('{Slot:0b,id:"minecraft:shears",count:1}'))
    S.block(-8, 0, 3, "bee_nest[facing=south,honey_level=5]")
    S.block(-8, 0, 4, disp('{Slot:0b,id:"minecraft:glass_bottle",count:1}'))
    S.block(-2, 0, 3, "beehive[facing=south,honey_level=2]")
    S.block(-2, 0, 4, disp('{Slot:0b,id:"minecraft:glass_bottle",count:2}'))
    S.block(4, 0, 3, "beehive[facing=south,honey_level=3]")
    S.block(4, 0, 4, disp('{Slot:0b,id:"minecraft:shears",count:1}'))
    w((-14, 0, 3), (-8, 0, 3), (-2, 0, 3), (4, 0, 3), (-14, 0, 4), (-8, 0, 4), (-2, 0, 4), (4, 0, 4))
    cmd_at(S, 2, "kill @e[type=item,distance=..40]")
    for x in (-14, -8, -2, 4):
        cmd_at(S, 5, f"setblock ~{x} ~ ~5 redstone_block")
        cmd_at(S, 9, f"setblock ~{x} ~ ~5 air")
        cmd_at(S, 12, f"setblock ~{x} ~ ~5 redstone_block")
        cmd_at(S, 16, f"setblock ~{x} ~ ~5 air")
    count_items(S, 20, -14, 0, 3, "honeycomb", radius=5)
    count_items(S, 20, -8, 0, 3, "glass_bottle", radius=2)
    count_items(S, 20, -8, 0, 3, "honey_bottle", radius=2)
    count_items(S, 20, 4, 0, 3, "honeycomb", radius=5)
    for k, x in enumerate((-14, -8, -2, 4)):
        block_number(S, 20, x, 0, 4, "Items")
        block_number(S, 20, x, 0, 4, "Items[0].count")
    # cakes: bites, candle on a cake, flint and steel, empty hand
    S.cmd("item replace entity {bot:Bq} hotbar.0 with candle 4", tick=1)
    S.cmd("item replace entity {bot:Bq} hotbar.1 with flint_and_steel", tick=1)
    S.cmd("item replace entity {bot:Bq} hotbar.2 with red_candle 2", tick=1)
    S.cmd("effect give {bot:Bq} minecraft:hunger 1 0 true", tick=1)
    for x in (6, 8, 10):
        S.block(x, 0, 3, "cake[bites=0]")
        w((x, 0, 3))
    for i, (x, slot) in enumerate(((6, 8), (6, 8), (6, 8), (8, 0), (8, 1), (8, 8), (10, 2), (10, 1))):
        t = 24 + 3 * i
        stand(S, bot, t - 2, x + 0.5, 1.0)
        S.at(t - 1, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        use_on(S, bot, t, x, 0, 3, 1)
    # brewing stands
    bw = ('brewing_stand{Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}},'
          '{Slot:1b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}},'
          '{Slot:3b,id:"minecraft:nether_wart",count:2},{Slot:4b,id:"minecraft:blaze_powder",count:2}]%s}')
    S.block(-8, 0, 8, "air")
    cmd_at(S, 4, "setblock ~-8 ~ ~8 " + bw % ",Fuel:0b,BrewTime:0s")
    cmd_at(S, 4, "setblock ~-4 ~ ~8 " + bw % ",Fuel:20b,BrewTime:30s")
    cmd_at(S, 4, "setblock ~0 ~ ~8 " + bw % ",Fuel:20b,BrewTime:0s")
    w((-8, 0, 8), (-4, 0, 8), (0, 0, 8))
    for x in (-8, -4, 0):
        for t in (10, 60, 200, 404, 420):
            block_number(S, t, x, 0, 8, "BrewTime")
            block_number(S, t, x, 0, 8, "Fuel")
        block_has(S, 420, x, 0, 8, 'Items[{Slot:0b,components:{"minecraft:potion_contents":{potion:"minecraft:awkward"}}}]')
        block_has(S, 420, x, 0, 8, 'Items[{Slot:3b}]')
        block_number(S, 420, x, 0, 8, "Items[{Slot:3b}].count")
    # lectern (book, pages, redstone pulse on a page turn, comparator) and campfires on a hay bale (signal fire) and on soul soil
    S.block(13, 0, 8, "lectern[facing=south,has_book=false,powered=false]")
    S.block(14, 0, 8, "comparator[facing=east,mode=compare,powered=false]")
    S.block(15, 0, 8, "redstone_lamp[lit=false]")
    S.block(18, -1, 8, "hay_block[axis=y]")
    S.block(21, -1, 8, "soul_soil")
    w((13, 0, 8), (14, 0, 8), (15, 0, 8), (18, 0, 8), (21, 0, 8))
    S.cmd('item replace entity {bot:Bq} hotbar.3 with written_book[written_book_content={title:"T",author:"A",pages:["a","b","c"]}]', tick=1)
    S.cmd("item replace entity {bot:Bq} hotbar.4 with campfire 2", tick=1)
    S.cmd("item replace entity {bot:Bq} hotbar.5 with soul_campfire", tick=1)
    tp_to(S, "Bq", 59, 13.5, 6.0)
    S.at(60, lambda T: T.bot(bot).hotbar(3))
    use_on(S, bot, 61, 13, 0, 8, 1)                       # the book is put on the lectern
    S.at(62, lambda T: T.bot(bot).hotbar(8))
    use_on(S, bot, 64, 13, 0, 8, 1)                       # empty hand: the lectern screen opens
    for k, (t, btn) in enumerate(((68, 2), (72, 2), (76, 1), (80, 3))):          # next, next, previous page, take the book
        S.at(t, lambda T, btn=btn: T.bot(bot).send("container_button_click", W().varint(T.bot(bot).open_container_id()).varint(btn).bytes()))
    S.at(84, lambda T: T.bot(bot).close_container())
    tp_to(S, "Bq", 89, 18.5, 5.5)
    S.at(90, lambda T: T.bot(bot).hotbar(4))
    use_on(S, bot, 91, 18, -1, 8, 1)                      # a campfire on a hay bale: signal fire
    tp_to(S, "Bq", 93, 21.5, 5.5)
    S.at(94, lambda T: T.bot(bot).hotbar(5))
    use_on(S, bot, 95, 21, -1, 8, 1)                      # a soul campfire on soul soil
    S.watch(bot, None, events=("open_screen", "container_set_content", "container_set_slot", "container_close", "container_set_data"),
            event_ignore=("state",))
    S.watch(bot, None, *cells, "food", "saturation", *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN,
            event_known=EVK)
    S.record(bot, "Inventory", mode="final")


# ------------------------------------------------------------------------------------------------ BLKS-18
def _pyramid(S, layers, iron="iron_block"):
    for k in range(layers):
        r = 1 + k
        S.fill(-r, -1 - k, 3 - r, r, -1 - k, 3 + r, iron)


def blks18_beacon_levels(S):
    """BLKS-18: a beacon over a 4-layer iron pyramid (level 4: primary speed, secondary speed = amplifier 1) with the bot 5 blocks away,
    and a beacon over a 1-layer pyramid (level 1, primary regeneration -> speed only for level 1 and a secondary refused). The
    activation sound, the effects the bot receives (every 80 ticks, duration by level) and the `Levels` of the block entity (probe)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bb", 6.5, 0, 3.5, yaw=0)
    _pyramid(S, 4)
    S.cmd("effect clear {bot:Bb}", tick=0)         # a pulse during the join steps (their number differs between the servers) left an effect
    S.block(0, 0, 3, 'beacon{primary_effect:"minecraft:speed",secondary_effect:"minecraft:speed"}')
    for t in (2, 10, 90, 170):
        block_number(S, t, 0, 0, 3, "Levels")
    S.watch(bot, None, "effects", events=EV, event_ignore=EV_IGN, event_known=EVK)


def blks18_beacon_level1(S):
    """BLKS-18: a beacon over a one-layer iron pyramid with primary `minecraft:regeneration` (not allowed on level 1 in vanilla only through
    the UI: the NBT is applied as loaded) and a second beacon whose pyramid is covered by a stone block above the beacon (no
    effect, beam blocked, `Levels` 0 after the check). Effects of the bot and `Levels` probes."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bc", 6.5, 0, 3.5, yaw=0)
    _pyramid(S, 1)
    S.cmd("effect clear {bot:Bc}", tick=0)         # see blks18_beacon_levels
    S.block(0, 0, 3, 'beacon{primary_effect:"minecraft:haste"}')
    S.block(-12, -1, 3, "iron_block")
    S.fill(-13, -1, 2, -11, -1, 4, "iron_block")
    S.block(-12, 0, 3, 'beacon{primary_effect:"minecraft:speed"}')
    S.block(-12, 1, 3, "stone")
    for t in (2, 10, 90, 170):
        block_number(S, t, 0, 0, 3, "Levels")
        block_number(S, t, -12, 0, 3, "Levels")
    S.watch(bot, None, "effects", events=EV, event_ignore=EV_IGN, event_known=EVK)


def blks18_conduit_vault(S):
    """BLKS-18: a conduit (waterlogged, in a 3x3x3 dark prismarine cube): its activation, `conduit_power` on a bot standing in water within
    range (effects per tick) and the hostile mob attack (a NoAI zombie in water within 8 blocks, health per tick); a vault with a trial
    key loot (`blocks/diamond_block` table): the bot uses a trial key (state inactive -> active -> unlocking -> ejecting -> active),
    the key is consumed and the item is ejected (item count probe); an ominous vault refuses a normal key; reinforced deepslate
    survives a primed TNT beside it and a barrier and a structure void are placed (block cells). Block cells per tick,
    effects, sounds and the bot's slots."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bv", -2.5, 0, 1.5, yaw=0)
    # conduit at (-6, 1, 5) inside a 3x3x3 cube, water pool around it for the bot and the zombie
    S.fill(-12, 0, 2, 0, 5, 9, "water")
    S.fill(-7, 0, 4, -5, 2, 6, "dark_prismarine")
    S.block(-6, 1, 5, "conduit[waterlogged=true]")
    zb = S.summon("zombie", -10.5, 0.1, 7.5, "NoAI:1b,Silent:1b,PersistenceRequired:1b,Health:20.0f")
    S.record(zb, "Health")
    S.cmd("tp {bot:Bv} ~ ~ ~", tick=0)
    cmd_at(S, 1, "tp {bot:Bv} ~-9.5 ~0.5 ~3.5")
    S.watch(bot, None, "effects", "health")
    # vaults
    S.block(6, 0, 4, 'vault[facing=south,ominous=false,vault_state=inactive]{config:{key_item:{id:"minecraft:trial_key",count:1},'
                     'loot_table:"minecraft:blocks/diamond_block",activation_range:4.5d,deactivation_range:4.5d}}')
    S.block(10, 0, 4, 'vault[facing=south,ominous=true,vault_state=inactive]{config:{key_item:{id:"minecraft:ominous_trial_key",count:1},'
                      'loot_table:"minecraft:blocks/diamond_block",activation_range:4.5d,deactivation_range:4.5d}}')
    S.block(12, 0, 6, "barrier")
    S.block(13, 0, 6, "structure_void")
    cells = [S.blk(6, 0, 4), S.blk(10, 0, 4), S.blk(22, 0, 4), S.blk(20, 0, 4), S.blk(12, 0, 6), S.blk(13, 0, 6), S.blk(-6, 1, 5)]
    give(S, bot, "hotbar.0", "trial_key 2")
    give(S, bot, "hotbar.1", "ominous_trial_key")
    give(S, bot, "hotbar.2", "stick")
    cmd_at(S, 2, "kill @e[type=item,distance=..40]")
    S.block(22, 0, 4, "reinforced_deepslate")
    S.block(20, 0, 4, "stone")
    cmd_at(S, 40, "summon tnt ~21 ~ ~4 {fuse:20s}")
    # the bot swims out and goes to the vault
    cmd_at(S, 12, "tp {bot:Bv} ~6.5 ~ ~1.5")
    S.at(14, lambda T: T.bot(bot).hotbar(0))
    use_on(S, bot, 30, 6, 0, 4, 3)
    S.at(60, lambda T: T.bot(bot).hotbar(1))
    use_on(S, bot, 61, 10, 0, 4, 3)
    use_on(S, bot, 100, 6, 0, 4, 3)
    count_items(S, 150, 6, 0, 3, "diamond_block", radius=6)
    for t in (30, 70, 150):
        block_number(S, t, 6, 0, 4, "server_data.state_updating_resumes_at", rel_time=True)
        block_number(S, t, 6, 0, 4, "shared_data.display_item.count")
    S.watch(bot, None, *cells, *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN,
            event_known=EVK)
    S.record(bot, "Inventory", mode="final")


def blks18_catalyst(S):
    """BLKS-18: a sculk catalyst on stone with a NoAI zombie killed beside it (the catalyst blooms for 8 ticks, the cursor charge comes from
    the zombie's experience: no xp orb drops, sculk blocks around counted by probes). Block cells per tick and the sound / level
    event packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bt", 0.5, 0, 0.5, yaw=0)
    S.block(-6, 0, 3, "sculk_catalyst[bloom=false]")
    zc = S.summon("zombie", -5.5, 0, 3.5, "NoAI:1b,Silent:1b,PersistenceRequired:1b,DeathLootTable:\"minecraft:empty\"", tick=0)
    cmd_at(S, 6, "kill " + U(zc))
    cells = [S.blk(-6, 0, 3)]
    pr = probe(S)
    cmd_at(S, 60, f"execute store result entity {U(pr)} AbsorptionAmount float 1 if entity @e[type=experience_orb,distance=..16]")
    count_blocks(S, 100, "sculk", -9, -1, 0, -3, 0, 6)
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=EVK)


def blks18_trial_spawner(S):
    """BLKS-18: a trial spawner with a one-zombie configuration (`spawn_mobs` true) and a survival bot in range: the block state each tick
    (inactive -> waiting_for_players -> active -> ...), the detect / open shutter sounds and level events, and the number of mobs
    it spawned (probe; their positions are random, D1). Block cells per tick."""
    S.rules(**dict(RULES, spawn_mobs=True))
    floor(S)
    bot = S.bot("Bu", 0.5, 0, 0.5, yaw=0)
    S.block(8, 0, 6, 'trial_spawner[trial_spawner_state=inactive,ominous=false]{spawn_range:4,required_player_range:14,'
                     'normal_config:{simultaneous_mobs:2.0f,total_mobs:4.0f,ticks_between_spawn:20,spawn_potentials:[{weight:1,'
                     'data:{entity:{id:"minecraft:zombie",NoAI:1b,Silent:1b,PersistenceRequired:1b}}}]}}')
    cells = [S.blk(8, 0, 6)]
    # D1: the spawner is live during the join / warm-up (the bot is in range before the harness re-applies the setup), and how many
    # mobs it spawned there depends on the real-time join; the re-applied setup resets the spawner but not those mobs, so they are
    # removed at tick 1 (the probes are 25+ blocks from the spawner)
    cmd_at(S, 1, "execute positioned ~8 ~ ~6 run kill @e[type=zombie,distance=..10]")
    for t in (60, 100, 140):
        # round 30: value lives in Rotation[1] (mobs clamp AbsorptionAmount on a periodic tick, see l2_player_game_net.py)
        pr = probe(S, path="Rotation[1]")
        cmd_at(S, t, f"execute positioned ~8 ~ ~6 store result entity {U(pr)} Rotation[1] float 1 if entity @e[type=zombie,distance=..9,nbt={{NoAI:1b}}]")
    # from tick 1: the first observation of the cell at tick 0 is the setup update of the block, which a spawner that already went
    # waiting during the warm-up changes differently on the two servers
    S.watch(bot, None, *cells, window=(1, 150), events=EV, event_ignore=EV_IGN,
            event_known=EVK + [('"event": 3011', "D1: trial spawner mob spawn roll (random position, a failed roll retries next tick): the spawn level events 3011 / 3012 land on a random tick"), ('"event": 3012', "D1: trial spawner mob spawn roll (random position, a failed roll retries next tick): the spawn level events 3011 / 3012 land on a random tick")])


# ------------------------------------------------------------------------------------------------ BLKS-11
SOILS = ["grass_block", "dirt", "sand", "farmland[moisture=7]", "soul_sand", "clay", "netherrack", "moss_block", "mycelium", "stone", "podzol"]
SOIL_X = [-10 + 2 * k for k in range(len(SOILS))]
# plants whose drop is the item itself and is not random (counted after the soil is removed)
SELF_DROP = {"oak_sapling", "mangrove_propagule", "dandelion", "brown_mushroom", "crimson_roots", "sweet_berry_bush", "bamboo", "big_dripleaf",
             "small_dripleaf", "azalea", "nether_sprouts", "wither_rose", "cherry_sapling", "pale_oak_sapling", "dark_oak_sapling",
             "jungle_sapling", "birch_sapling", "acacia_sapling", "spruce_sapling", "flowering_azalea", "crimson_fungus", "cactus",
             "sugar_cane", "torchflower", "pitcher_plant", "pale_moss_carpet", "leaf_litter", "warped_roots", "red_mushroom",
             "warped_fungus", "azure_bluet", "lily_of_the_valley"}


def _plants(S, items, bn):
    # no random ticks: saplings, propagules and bamboo would grow at random in the 230 ticks (D1)
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot(bn, 0.5, 0, 0.5, yaw=0, gamemode="creative")
    cells = []
    # a support layer under the soils: the sand soil would fall away at a random tick otherwise (air below the arena platform)
    S.fill(-12, -2, 1, 12, -2, 3 + len(items), "stone")
    for i, it in enumerate(items):
        give(S, bot, f"hotbar.{i}", f"{it} 64")
        z = 2 + i
        for k, soil in enumerate(SOILS):
            S.block(SOIL_X[k], -1, z, soil)
            cells.extend([S.blk(SOIL_X[k], 0, z), S.blk(SOIL_X[k], 1, z)])
    t = 3
    # the rows are placed from the last one (largest z) to the first: the bot stands 3 blocks north of its row, so it never stands
    # inside a plant of a row placed earlier (vanilla rejects a move into a carpet or a tall plant as "moved wrongly")
    for i in reversed(range(len(items))):
        it = items[i]
        z = 2 + i
        S.at(t - 1, lambda T, i=i: T.bot(bot).hotbar(i))
        # the first soil of a row is 19 blocks from the last soil of the previous row: a console teleport (a client move that far
        # in one tick is "moved too quickly" on vanilla)
        tp_to(S, bn, t - 1, SOIL_X[0] + 0.5, z - 3.0)
        for k in range(len(SOILS)):
            if k:
                stand(S, bot, t, SOIL_X[k] + 0.5, z - 3.0)
            use_on(S, bot, t + 1, SOIL_X[k], -1, z, 1)
            t += 2
        t += 1
    # survival after the placement: remove every soil (shape update: the plants break and drop themselves)
    t += 4
    cmd_at(S, 2, "kill @e[type=item,distance=..60]")
    cmd_at(S, t, f"fill ~-10 ~-1 ~2 ~10 ~-1 ~{1 + len(items)} air")
    for i, it in enumerate(items):
        if it in SELF_DROP:
            count_items(S, t + 8, 0.5, 0.5, 2.5 + i, it, radius=12)   # the whole row of eleven soils (other plants drop other items)
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=EVK)
    return t + 12


def blks11_plants_matrix_a(S):
    """BLKS-11: a creative bot places oak sapling, mangrove propagule, short grass, tall grass, dandelion, brown mushroom, crimson roots,
    dead bush and cactus on each of eleven soils (grass, dirt, sand, wet farmland, soul sand, clay, netherrack, moss, mycelium,
    stone, podzol): which placements survive `canSurvive` (every cell, both halves, per tick). Then every soil is removed (shape
    updates break the plants); the drops of the plants that drop themselves are counted by probes."""
    _plants(S, ["oak_sapling", "mangrove_propagule", "short_grass", "tall_grass", "dandelion", "brown_mushroom", "crimson_roots",
                "dead_bush", "cactus"], "Pa")


def blks11_plants_matrix_b(S):
    """BLKS-11: the same eleven-soil survival matrix for sweet berry bush, bamboo, big dripleaf, small dripleaf, azalea, nether sprouts,
    wither rose, large fern and sugar cane (placement result per cell and tick, then soil removal and the self drops)."""
    _plants(S, ["sweet_berry_bush", "bamboo", "big_dripleaf", "small_dripleaf", "azalea", "nether_sprouts", "wither_rose", "large_fern",
                "sugar_cane"], "Pb")


def blks11_plants_matrix_c(S):
    """BLKS-11: the survival matrix for the saplings (cherry, pale oak, dark oak, jungle, birch, acacia, spruce), flowering azalea and
    crimson fungus on the eleven soils (placement result per cell and tick, then soil removal and the self drops)."""
    _plants(S, ["cherry_sapling", "pale_oak_sapling", "dark_oak_sapling", "jungle_sapling", "birch_sapling", "acacia_sapling",
                "spruce_sapling", "flowering_azalea", "crimson_fungus"], "Pc")


def blks11_plants_matrix_d(S):
    """BLKS-11: the survival matrix for torchflower, pitcher plant (two tall), pale moss carpet, leaf litter, warped roots, red mushroom,
    warped fungus, azure bluet and lily of the valley on the eleven soils (placement result per cell and tick, then soil removal and
    the self drops)."""
    _plants(S, ["torchflower", "pitcher_plant", "pale_moss_carpet", "leaf_litter", "warped_roots", "red_mushroom", "warped_fungus",
                "azure_bluet", "lily_of_the_valley"], "Pd")


def cell_is(S, tick, x, y, z, block):
    """1 when the cell holds `block` (any state), stored into a probe (the growing plant heads place with a random `age`, D1: only the block is compared)."""
    pr = probe(S)
    cmd_at(S, tick, f"execute store success entity {U(pr)} AbsorptionAmount float 1 if block ~{x} ~{y} ~{z} {block}")
    return pr


def blks11_ceiling_plants(S):
    """BLKS-11: hanging plants clicked on the underside of ceilings of grass, dirt, moss, stone, netherrack and a leaf block (spore
    blossom, hanging roots: block states per tick; weeping vines, glow berries = cave vines and twisting vines from the floor: the
    heads get a random `age` when placed, D1, so only the presence of the block is compared by probes after the placements and
    after the ceiling is removed (shape updates: the plants break and drop). The drops are counted by probes."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Pe", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    items = ["spore_blossom", "hanging_roots", "weeping_vines", "glow_berries", "twisting_vines"]
    heads = {"weeping_vines": ("weeping_vines", 2), "glow_berries": ("cave_vines", 2), "twisting_vines": ("twisting_vines", 0)}
    ceilings = ["grass_block", "dirt", "moss_block", "stone", "netherrack", "oak_leaves[persistent=true]"]
    cells = []
    for i, it in enumerate(items):
        give(S, bot, f"hotbar.{i}", f"{it} 64")
        z = 3 + 2 * i
        for k, c in enumerate(ceilings):
            x = -10 + 4 * k
            S.block(x, 3, z, c)
            if it not in heads:
                cells.extend([S.blk(x, 2, z), S.blk(x, 1, z)])
    t = 3
    for i, it in enumerate(items):
        z = 3 + 2 * i
        S.at(t - 1, lambda T, i=i: T.bot(bot).hotbar(i))
        tp_to(S, "Pe", t - 1, -9.5, z - 3.0)
        for k in range(len(ceilings)):
            x = -10 + 4 * k
            if k:
                stand(S, bot, t, x + 0.5, z - 3.0)
            # hanging plants go on the underside (face 0); twisting vines grow up from the floor
            if it == "twisting_vines":
                use_on(S, bot, t + 1, x, -1, z, 1)
            else:
                use_on(S, bot, t + 1, x, 3, z, 0)
            t += 2
        t += 1
    cmd_at(S, 2, "kill @e[type=item,distance=..60]")
    t += 4
    for it, (blk, y) in heads.items():
        z = 3 + 2 * items.index(it)
        for k in range(len(ceilings)):
            cell_is(S, t - 2, -10 + 4 * k, y, z, blk)
    cmd_at(S, t, f"fill ~-10 ~3 ~3 ~14 ~3 ~{3 + 2 * len(items)} air")
    for it, (blk, y) in heads.items():
        z = 3 + 2 * items.index(it)
        for k in range(len(ceilings)):
            cell_is(S, t + 6, -10 + 4 * k, y, z, blk)
    for i, it in enumerate(items):
        count_items(S, t + 8, 2, 1, 3 + 2 * i, it, radius=14)
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=EVK)


def blks11_water_plants(S):
    """BLKS-11: plants placed on water by an item use in the air (a bot looks at a water source and uses the item): lily pad (also next
    to an existing lily pad and on a water cell that has no free surface above: stone), frogspawn, and the pitcher pod and torchflower
    seeds on farmland (crops); a lily pad on dirt is refused. Block cells per tick and the bot's slots."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Pw", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.fill(-6, -2, 3, 6, -2, 6, "stone")
    S.fill(-6, -1, 3, 0, -1, 6, "water")
    S.fill(2, -1, 3, 6, -1, 6, "farmland[moisture=7]")
    S.block(1, -1, 4, "dirt")
    give(S, bot, "hotbar.0", "lily_pad 8")
    give(S, bot, "hotbar.1", "frogspawn 8")
    give(S, bot, "hotbar.2", "pitcher_pod 8")
    give(S, bot, "hotbar.3", "torchflower_seeds 8")
    cells = []
    for x in range(-6, 7):
        for z in range(3, 7):
            cells.append(S.blk(x, 0, z))
    t = 3
    for slot, targets in ((0, [(-5, 4), (-4, 4), (-5, 5), (-3, 5), (1, 4)]), (1, [(-2, 4), (-2, 5)])):
        S.at(t, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        for x, z in targets:
            X, Y, Z = S.abs(x, -1, z)
            S.at(t + 1, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.9, Z + 0.5), T.bot(bot).use_item()))
            t += 3
    for slot, targets in ((2, [(3, 4), (3, 5)]), (3, [(4, 4), (4, 5)])):
        S.at(t, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        for x, z in targets:
            use_on(S, bot, t + 1, x, -1, z, 1)
            t += 3
    S.watch(bot, None, *cells, *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN, event_known=EVK)
    S.record(bot, "Inventory", mode="final")


def blks11_shears_and_replace(S):
    """BLKS-11: shears and hands on plants: a bot with shears breaks short grass, tall grass, fern, large fern, dead bush,
    hanging roots and a glow lichen (the block itself drops, counted by probes), a flower placed on tall grass replaces it, a
    sapling placed on a short grass cell replaces the grass and a sapling on a dead bush does too; vines are placed on a stone
    side by clicking it. Block cells per tick and the bot's slots (shears durability: one per block)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ps", 0.5, 0, 0.5, yaw=0)
    cells = []
    cmd_at(S, 2, "kill @e[type=item,distance=..60]")
    cmd_at(S, 2, "effect give {bot:Ps} minecraft:haste 1000 100 true")
    give(S, bot, "hotbar.0", "shears")
    give(S, bot, "hotbar.1", "poppy 4")
    give(S, bot, "hotbar.2", "oak_sapling 4")
    give(S, bot, "hotbar.3", "vine 4")
    plan = [("short_grass", 0), ("tall_grass[half=lower]", 1), ("fern", 0), ("large_fern[half=lower]", 1), ("dead_bush", 0),
            ("hanging_roots[waterlogged=false]", 0), ("glow_lichen[down=true]", 0)]
    names = ["short_grass", "tall_grass", "fern", "large_fern", "dead_bush", "hanging_roots", "glow_lichen"]
    for i, (st, tall) in enumerate(plan):
        x = -8 + 2 * i
        base = st.split("[")[0]
        S.block(x, -1, 3, "grass_block")
        if base == "hanging_roots":
            S.block(x, 1, 3, "dirt")
            S.block(x, 0, 3, st)
        elif base == "glow_lichen":
            S.block(x, 0, 3, st)
        else:
            S.block(x, 0, 3, st)
            if tall:
                S.block(x, 1, 3, st.replace("lower", "upper"))
        cells.extend([S.blk(x, 0, 3), S.blk(x, 1, 3)])
    t = 4
    for i in range(7):
        x = -8 + 2 * i
        X, Y, Z = S.abs(x, 0, 3)
        stand(S, bot, t, x + 0.5, -0.5)         # 4 blocks away: the drops must not reach the pickup range
        S.at(t + 1, lambda T, i=i: T.bot(bot).hotbar(0))
        S.at(t + 2, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).dig(X, Y, Z, 3, 0)))
        S.at(t + 3, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 3, 2))
        t += 5
    # the drops of the whole row by id (tall grass drops short grass, large fern drops fern; the stacks scatter a little, D1)
    for nm in ("short_grass", "fern", "dead_bush", "hanging_roots", "glow_lichen", "tall_grass", "large_fern"):
        count_items(S, t + 6, -2, 0.5, 3.5, nm, radius=12)
    # replace: poppy on tall grass, sapling on short grass and on dead bush; vines on a stone side (row z = 12, away from the drops)
    S.block(-8, -1, 12, "grass_block")
    S.block(-8, 0, 12, "tall_grass[half=lower]")
    S.block(-8, 1, 12, "tall_grass[half=upper]")
    S.block(-6, -1, 12, "grass_block")
    S.block(-6, 0, 12, "short_grass")
    S.block(-4, -1, 12, "sand")
    S.block(-4, 0, 12, "dead_bush")
    S.block(0, 0, 12, "stone")
    cells.extend([S.blk(-8, 0, 12), S.blk(-8, 1, 12), S.blk(-6, 0, 12), S.blk(-4, 0, 12), S.blk(0, 0, 11), S.blk(0, 0, 13), S.blk(1, 0, 12), S.blk(-1, 0, 12)])
    for slot, x, face, y in ((1, -8, 1, -1), (2, -6, 1, -1), (2, -4, 1, -1), (3, 0, 2, 0), (3, 0, 3, 0), (3, 0, 4, 0), (3, 0, 5, 0)):
        t += 2
        z = 12
        tp_to(S, "Ps", t, x + 0.5, 9.0)
        S.at(t + 1, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        use_on(S, bot, t + 2, x, y, z, face)
        t += 3
    S.watch(bot, None, *cells, *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN, event_known=EVK)
    S.record(bot, "Inventory", mode="final")


# ------------------------------------------------------------------------------------------------ BLKS-19
def blks19_wither_eggs_brush(S):
    """BLKS-19: a creative bot builds the wither (soul sand T, the third wither skeleton skull placed on top of the arms summons it: the
    skulls and sand are removed, the wither is invulnerable for 220 ticks: Invul / Health / Pos / Rotation per tick, the spawn sound),
    places a turtle egg four times on the same cell (eggs 1..4, the fifth click is refused) and a sniffer egg on moss, and three bots
    brush a suspicious sand (desert pyramid seed 5), a suspicious gravel (trail ruins seed 7) and a second sand (seed 11): `dusted` per
    tick and the ejected item (id copied into a probe's name, count). Block cells per tick, sounds, level events."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bw", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    cells = []
    # wither: soul sand T at z=6: arms at y=1 (x -1..1), stem at y=0 (x=0); skulls on the three arm blocks
    S.fill(-1, 1, 6, 1, 1, 6, "soul_sand")
    S.block(0, 0, 6, "soul_sand")
    give(S, bot, "hotbar.0", "wither_skeleton_skull 3")
    give(S, bot, "hotbar.1", "turtle_egg 8")
    give(S, bot, "hotbar.2", "sniffer_egg 2")
    for k, x in enumerate((-1, 1, 0)):
        stand(S, bot, 3 + 3 * k, x + 0.5, 3.0)
        S.at(4 + 3 * k, lambda T: T.bot(bot).hotbar(0))
        use_on(S, bot, 5 + 3 * k, x, 1, 6, 1)
    for x in (-1, 0, 1):
        cells.extend([S.blk(x, 2, 6), S.blk(x, 1, 6)])
    cells.append(S.blk(0, 0, 6))
    wi = S.select("@e[type=wither,x={x0},y={y0},z={z0},distance=..20,limit=1]", "wither")
    S.record(wi, "Invul", "Health", "Pos", "Rotation")
    cmd_at(S, 40, "kill @e[type=wither,distance=..20]")
    # turtle egg stacks, sniffer egg
    S.block(-8, -1, 5, "sand")
    S.block(-5, -1, 5, "moss_block")
    cells.extend([S.blk(-8, 0, 5), S.blk(-5, 0, 5)])
    stand(S, bot, 14, -6.5, 2.0)
    S.at(15, lambda T: T.bot(bot).hotbar(1))
    for j in range(5):
        use_on(S, bot, 16 + 2 * j, -8, -1, 5, 1) if j == 0 else use_on(S, bot, 16 + 2 * j, -8, 0, 5, 1)
    S.at(27, lambda T: T.bot(bot).hotbar(2))
    use_on(S, bot, 28, -5, -1, 5, 1)
    # brushing: three bots
    names = [("Bx", -12, 'suspicious_sand{LootTable:"minecraft:archaeology/desert_pyramid",LootTableSeed:5L}', 5),
             ("By", -16, 'suspicious_gravel{LootTable:"minecraft:archaeology/trail_ruins_common",LootTableSeed:7L}', 7),
             ("Bz", -20, 'suspicious_sand{LootTable:"minecraft:archaeology/desert_pyramid",LootTableSeed:11L}', 11)]
    cmd_at(S, 2, "kill @e[type=item,distance=..60]")
    for lab, x, st, seed in names:
        b = S.bot(lab, x + 0.5, 0, 0.5, yaw=0, pitch=60.0)
        give(S, b, "hotbar.0", "brush")
        S.block(x, 0, 3, st)
        cells.append(S.blk(x, 0, 3))
        X, Y, Z = S.abs(x, 0, 3)
        S.at(5, lambda T, b=b, X=X, Y=Y, Z=Z: (T.bot(b).hotbar(0), T.bot(b).look_at(X + 0.5, Y + 0.9, Z + 0.5)))
        S.at(6, lambda T, b=b, X=X, Y=Y, Z=Z: T.bot(b).use_item_on(X, Y, Z, 1))
        S.at(110, lambda T, b=b: T.bot(b).release_use())
        pr = probe(S)
        cmd_at(S, 118, f"execute positioned ~{x} ~0 ~3 run data modify entity {U(pr)} CustomName set from entity @e[type=item,distance=..3,limit=1,sort=nearest] Item.id")
        S.record(pr, "CustomName", mode="final")
        pc = probe(S)
        cmd_at(S, 118, f"execute positioned ~{x} ~0 ~3 run execute store result entity {U(pc)} AbsorptionAmount float 1 run data get entity @e[type=item,distance=..3,limit=1,sort=nearest] Item.count")
        S.watch(b, None, "held", *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN, event_known=EVK)
        S.record(b, "Inventory", mode="final")
    S.watch(bot, None, *cells, *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN, event_known=EVK)


# ------------------------------------------------------------------------------------------------ BLKS-20
def blks20_pick_block_and_components(S):
    """BLKS-20: block entity item components on placement and pick-block: a creative bot picks (with data, ctrl pick) a chest with items and
    a custom name, a shulker box with items, an oak sign with text, a white banner with patterns and a plain stone (no data; a
    matching hotbar item is selected instead of a new stack), then places a chest item carrying a `container` and a custom name
    and a shulker box item carrying a container; the block entity data of the placed blocks is read back by probes (`Items`
    length and first count, `CustomName` copied into a probe's name). The bot's slots per tick and the final inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bp", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.block(-6, 0, 3, 'chest[facing=south,type=single]{CustomName:"Loot",Items:[{Slot:0b,id:"minecraft:diamond",count:3},{Slot:5b,id:"minecraft:stick",count:7}]}')
    S.block(-3, 0, 3, 'blue_shulker_box[facing=up]{Items:[{Slot:2b,id:"minecraft:apple",count:5}],CustomName:"Box"}')
    S.block(0, 0, 3, 'oak_sign[rotation=0]{front_text:{messages:["a","b","",""]}}')
    S.block(3, 0, 3, 'white_banner[rotation=0]{patterns:[{pattern:"minecraft:stripe_bottom",color:"red"}]}')
    S.block(6, 0, 3, "stone")
    cmd_at(S, 2, "item replace entity {bot:Bp} hotbar.8 with stone")
    cells = []
    for i, x in enumerate((-6, -3, 0, 3, 6)):
        cells.append(S.blk(x, 0, 3))
        stand(S, bot, 3 + 4 * i, x + 0.5, 1.0)
        X, Y, Z = S.abs(x, 0, 3)
        data = x != 6
        S.at(4 + 4 * i, lambda T, X=X, Y=Y, Z=Z, data=data: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).pick_block(X, Y, Z, include_data=data)))
    S.cmd('item replace entity {bot:Bp} hotbar.0 with chest[container=[{slot:1,item:{id:"minecraft:emerald",count:2}}],custom_name="Named"] 1', tick=30)
    S.cmd('item replace entity {bot:Bp} hotbar.1 with red_shulker_box[container=[{slot:0,item:{id:"minecraft:bread",count:4}}]] 1', tick=30)
    for i, (slot, x) in enumerate(((0, -6), (1, -3))):
        S.at(31 + 4 * i, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        stand(S, bot, 32 + 4 * i, x + 0.5, 6.0)
        use_on(S, bot, 33 + 4 * i, x, -1, 8, 1)
        cells.append(S.blk(x, 0, 8))
    for t in (50,):
        block_number(S, t, -6, 0, 8, "Items")
        block_number(S, t, -6, 0, 8, "Items[0].count")
        block_number(S, t, -3, 0, 8, "Items")
        block_number(S, t, -3, 0, 8, "Items[0].count")
        pr = probe(S)
        cmd_at(S, t, f"data modify entity {U(pr)} CustomName set from block ~-6 ~ ~8 CustomName")
        S.record(pr, "CustomName", mode="final")
    S.watch(bot, None, *cells, "held", *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN, event_known=EVK)
    S.record(bot, "Inventory", mode="final")


def blks20_setblock_fill_modes_and_dig_time(S):
    """BLKS-20: `/setblock` replace / keep / destroy and `/fill` replace (with a filter), keep, hollow, outline and destroy on known cells
    (block cells per tick; the items `destroy` drops counted by probes), and mining time by tool: a survival bot (no haste) digs
    stone with a wooden, a stone and an iron pickaxe, dirt with the hand and an iron shovel and a log with an iron axe, each at the tick
    before, at and after the break tick of the formula (the stop-destroy packet arrives at tick start + k; the block must be gone exactly
    when the server's progress reaches the threshold)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bf", 0.5, 0, 0.5, yaw=0)
    cells = []
    cmd_at(S, 2, "kill @e[type=item,distance=..60]")
    S.block(-8, 0, 8, "dirt")
    S.block(-6, 0, 8, "dirt")
    S.block(-4, 0, 8, "air")
    S.block(-2, 0, 8, "stone")
    S.fill(0, 0, 8, 3, 3, 11, "stone")
    S.fill(6, 0, 8, 8, 2, 10, "dirt")
    cmd_at(S, 3, "setblock ~-8 ~ ~8 stone replace")
    cmd_at(S, 3, "setblock ~-6 ~ ~8 stone keep")
    cmd_at(S, 3, "setblock ~-4 ~ ~8 stone keep")
    cmd_at(S, 3, "setblock ~-2 ~ ~8 dirt destroy")
    cmd_at(S, 4, "fill ~0 ~0 ~8 ~3 ~3 ~11 glass hollow")
    cmd_at(S, 6, "fill ~0 ~0 ~8 ~3 ~3 ~11 oak_planks outline")
    cmd_at(S, 8, "fill ~0 ~0 ~8 ~1 ~1 ~9 air replace glass")
    cmd_at(S, 10, "fill ~6 ~0 ~8 ~8 ~2 ~10 sand keep")
    cmd_at(S, 12, "fill ~6 ~0 ~8 ~8 ~2 ~10 gravel destroy")
    cmd_at(S, 14, "fill ~6 ~0 ~8 ~8 ~2 ~10 air replace gravel")
    cells.extend(S.blk(x, y, z) for x in (-8, -6, -4, -2) for y in (0,) for z in (8,))
    cells.extend(S.blk(x, y, z) for x in range(0, 4) for y in range(0, 4) for z in (8, 9, 10, 11))
    cells.extend(S.blk(x, y, z) for x in range(6, 9) for y in range(0, 3) for z in (8, 9, 10))
    count_items(S, 20, -5, 0, 8, "dirt", radius=6)
    count_items(S, 20, 7, 0, 9, "dirt", radius=8)
    count_items(S, 20, 7, 0, 9, "gravel", radius=8)
    count_items(S, 20, 7, 0, 9, "sand", radius=8)
    # dig times
    tools = ["stone:wooden_pickaxe", "stone:stone_pickaxe", "stone:iron_pickaxe", "dirt:", "dirt:iron_shovel", "oak_log:iron_axe"]
    # block break tick (formula): progress per tick = speed / hardness / (30 correct tool & drops | 100); the stop packet is tried at
    # three delays around the break tick
    spd = {"": 1.0, "wooden_pickaxe": 2.0, "stone_pickaxe": 4.0, "iron_pickaxe": 6.0, "iron_shovel": 6.0, "iron_axe": 6.0}
    hard = {"stone": 1.5, "dirt": 0.5, "oak_log": 2.0}
    t = 24
    row = 0
    import math
    for spec in tools:
        blk, tool = spec.split(":")
        good = (blk == "stone" and "pickaxe" in tool and tool != "") or (blk == "dirt" and tool == "iron_shovel") or (blk == "oak_log" and tool == "iron_axe")
        need_tool = blk == "stone"
        speed = spd[tool] if (good or tool == "") else 1.0
        per = speed / hard[blk] / (30.0 if (good or not need_tool) else 100.0)
        t_break = math.ceil(1.0 / per)
        for dk in (-2, 0, 1):
            k = max(1, t_break + dk)
            x = -23 + 2 * row
            S.block(x, 0, 4, blk + ("[axis=y]" if blk == "oak_log" else ""))
            cells.append(S.blk(x, 0, 4))
            X, Y, Z = S.abs(x, 0, 4)
            if tool:
                S.cmd("item replace entity {bot:Bf} hotbar.0 with " + tool, tick=t - 3)
            else:
                S.cmd("item replace entity {bot:Bf} hotbar.0 with air", tick=t - 3)
            stand(S, bot, t - 2, x + 0.5, 1.5)
            S.at(t - 1, lambda T: T.bot(bot).hotbar(0))
            S.at(t, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).dig(X, Y, Z, 3, 0)))
            S.at(t + k, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 3, 2))
            t += k + 3
            row += 1
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=EVK)


def blks07_shelves(S):
    """BLKS-07 (B99): wooden shelves. A bot swaps items with an unpowered oak shelf through the three slots of its front face
    (place a stack into slot 0, swap it for a stick, place into slot 1, take it back with an empty hand, an empty hand on an
    empty slot does nothing); redstone blocks power a row of shelves one after the other (the side chain parts: single, pair,
    centre of three, a fourth one that stays apart, the row of three powered by one command), a powered shelf of the chain
    swaps the whole chain with the hotbar (the first chain is clicked in the middle, then at its end: the slot order differs),
    unpowering the middle one splits the chain, breaking the middle of another chain. Block states per tick (the `side_chain`
    part), sound / game event packets and the stack counts of the shelf slots (the counts are distinct per item)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sh", 0.5, 0, 0.5, yaw=0)
    cells = []
    rows = [-12] + list(range(0, 5)) + [8, 9, 10]
    for x in rows:
        S.block(x, 0, 4, "oak_shelf[facing=north,powered=false,side_chain=unconnected]")
        cells.append(S.blk(x, 0, 4))
    items = ["apple 1", "stick 2", "bone 3", "coal 4", "diamond 5", "iron_ingot 6", "gold_ingot 7", "string 8", "feather 9"]

    def hot(tick):
        for i, it in enumerate(items):
            give(S, bot, f"hotbar.{i}", it, tick=tick)

    def click(t, x, slot_x=0.5, hotbar=None):
        stand(S, bot, t - 1, x + 0.5, 2.0)
        if hotbar is not None:
            S.at(t, lambda T, hotbar=hotbar: T.bot(bot).hotbar(hotbar))
        use_on(S, bot, t + 1, x, 0, 4, 2, cursor=(slot_x, 0.5, 0.0))

    # part A: the unpowered shelf at x=-12
    give(S, bot, "hotbar.0", "apple 5")
    give(S, bot, "hotbar.1", "stick 3")
    give(S, bot, "hotbar.2", "air")
    click(4, -12, 0.9, 0)       # place the apple stack into slot 0 (the hand ends empty)
    click(8, -12, 0.9, 1)       # swap: the shelf gets the sticks, the hand the apples
    click(12, -12, 0.5, 0)      # hotbar 0 is empty now: nothing in slot 1: pass
    click(16, -12, 0.9, 2)      # empty hand takes the sticks
    click(20, -12, 0.1, 2)      # empty hand on an empty slot: nothing
    for k in range(3):
        block_number(S, 24, -12, 0, 4, "Items[{Slot:%db}].count" % k)
    # part B: a row of five shelves, powered one by one
    hot(26)
    for tick, x in ((30, 2), (32, 1), (34, 3), (36, 0), (38, 4)):
        cmd_at(S, tick, f"setblock ~{x} ~ ~5 redstone_block")
    click(42, 2, 0.5, 4)        # the middle of the chain (shelves 1..3): slot order 2, 3, 1
    for x in (1, 2, 3):
        for k in range(3):
            block_number(S, 46, x, 0, 4, "Items[{Slot:%db}].count" % k)
    click(48, 2, 0.5, 4)        # swap back
    click(54, 1, 0.5, 4)        # the end of the chain: slot order 1, 2, 3
    for x in (1, 2, 3):
        for k in range(3):
            block_number(S, 58, x, 0, 4, "Items[{Slot:%db}].count" % k)
    cmd_at(S, 60, "setblock ~2 ~ ~5 air")        # unpower the middle one: the chain splits
    # part C: three shelves powered by one command, then the middle one broken
    for x in (8, 9, 10):        # `/fill` does not update the neighbours of its blocks on Pumpkin (reported), so single setblocks
        cmd_at(S, 64, f"setblock ~{x} ~ ~5 redstone_block")
    # `destroy`: a plain `setblock ... air` (flag 2) does not run `on_state_replaced` on Pumpkin (reported)
    cmd_at(S, 72, "setblock ~9 ~ ~4 air destroy")
    for x in (8, 9, 10):
        cmd_at(S, 80, f"setblock ~{x} ~ ~5 air")
    S.watch(bot, None, *cells, *[f"slot.{n}" for n in range(36, 45)], events=EV, event_ignore=EV_IGN, event_known=EVK)
    S.record(bot, "Inventory", mode="final")


def blks07_fill_setblock_updates(S):
    """BLKS-07 / BLKS-20 (engine gaps of the blocks agent): `/fill` runs `updateNeighboursOnBlockSet` for every changed position
    (redstone blocks placed by fill power shelves, lamps and trapdoors beside them in every mode: replace, outline, hollow, keep,
    destroy, with a filter; `strict` updates nothing), a plain `/setblock ... air` runs the removal handling of the replaced block
    (a shelf chain splits, a bed loses its other half), and a shelf set beside a redstone block stays unpowered until a
    neighbour changes. Block states per tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Fs", 0.5, 0, 0.5, yaw=0)
    cells = []
    dev = ["oak_shelf[facing=north,powered=false,side_chain=unconnected]", "redstone_lamp", "iron_trapdoor[facing=north,half=bottom,open=false]"]
    # rows (z = 4 devices, z = 5 redstone fill) for each mode; each row has 3 devices side by side at x0..x0+2
    modes = [("", 0), ("outline", 4), ("hollow", 8), ("keep", 12), ("destroy", 16), ("strict", 20)]
    for mode, x0 in modes:
        for i, d in enumerate(dev):
            S.block(x0 + i, 0, 4, d)
            cells.append(S.blk(x0 + i, 0, 4))
        for i in range(3):
            cells.append(S.blk(x0 + i, 0, 5))
        cmd_at(S, 4, f"fill ~{x0} ~ ~5 ~{x0 + 2} ~ ~5 redstone_block {mode}".strip())
    # a fill with a filter over stone placed in front of devices (replace only the stone)
    for i, d in enumerate(dev):
        S.block(24 + i, 0, 4, d)
        S.block(24 + i, 0, 5, "stone")
        cells.append(S.blk(24 + i, 0, 4))
        cells.append(S.blk(24 + i, 0, 5))
    cmd_at(S, 4, "fill ~24 ~ ~5 ~26 ~ ~5 redstone_block replace stone")
    # removal by fill (air) unpowers them again
    cmd_at(S, 12, "fill ~0 ~ ~5 ~2 ~ ~5 air")
    cmd_at(S, 12, "fill ~24 ~ ~5 ~26 ~ ~5 air")
    # shelf chain split by a plain setblock air of the middle one, bed half removal
    for x in (-10, -9, -8):
        S.block(x, 0, 4, "oak_shelf[facing=north,powered=false,side_chain=unconnected]")
        S.block(x, 0, 5, "redstone_block")
        cells.append(S.blk(x, 0, 4))
    S.block(-5, 0, 4, "red_bed[facing=north,part=foot]")
    S.block(-5, 0, 3, "red_bed[facing=north,part=head]")
    cells.extend([S.blk(-5, 0, 4), S.blk(-5, 0, 3)])
    for x in (-10, -9, -8):
        cmd_at(S, 6, f"setblock ~{x} ~ ~5 air")
        cmd_at(S, 6, f"setblock ~{x} ~ ~5 redstone_block")
    cmd_at(S, 20, "setblock ~-9 ~ ~4 air")
    cmd_at(S, 22, "setblock ~-5 ~ ~4 air")
    # a shelf set beside an existing redstone block stays unpowered until a neighbour update
    S.block(-14, 0, 5, "redstone_block")
    cmd_at(S, 8, "setblock ~-14 ~ ~4 oak_shelf[facing=north,powered=false,side_chain=unconnected]")
    cmd_at(S, 24, "setblock ~-15 ~ ~4 stone")
    cells.extend([S.blk(-14, 0, 4), S.blk(-14, 0, 5), S.blk(-15, 0, 4)])
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=EVK + [('"event": 1501', D46)])


def blks15_block_change_vibrations(S):
    """BLKS-02f / BLKS-15 (BLOCK_CHANGE sources): the game event `BLOCK_CHANGE` is only visible through a sculk sensor (vibration
    frequency 6). Eight cells, each with a sculk sensor 7 blocks from the acted-on block and more than 8 blocks from the bot
    (its own equip / interact events stay out of range); a survival bot teleports from cell to cell and acts twice per cell,
    60 ticks apart: campfire (food put in, the preloaded slot finishes cooking), chiseled bookshelf (book in, book out), decorated
    pot (stick in, empty hand), sign (dye, honeycomb), jukebox (disc in, empty hand), berry bush then cave vines (harvest),
    item frame (item in, rotate), copper golem statue (pose) then water cauldron (bottle). (A big dripleaf tilted by the bot
    was dropped: the vanilla headless bot does not tilt it.) Every sensor's block state per tick (shift 1) plus the sound / level_event packets."""
    S.rules(**RULES)
    floor(S, -48, -24, 48, 56)
    S.extent = (-64, -32, 64, 64)
    bot = S.bot("Bv", 0.5, 0, 0.5, yaw=0)
    for i, it in enumerate(["potato 8", "book 8", "stick 8", "red_dye 8", "honeycomb 8", "music_disc_13 1", "apple 8", "glass_bottle 8", "air"]):
        give(S, bot, f"hotbar.{i}", it)
    cols, rows = (-30, -10, 10), (0, 14, 28)
    cells = []

    def pick(t, slot):
        S.at(t, lambda T, slot=slot: T.bot(bot).hotbar(slot))

    for k in range(8):
        bx, bz = cols[k % 3], rows[k // 3]
        sx = bx + 9
        S.block(sx, 0, bz, "sculk_sensor")
        cells.append(S.blk(sx, 0, bz))
        a = 40 + 3 * k
        b = a + 60
        tp_to(S, "Bv", a - 3, bx + 0.5, bz + 0.5)
        tp_to(S, "Bv", b - 3, bx + 0.5, bz + 0.5)
        X = bx + 2
        if k == 0:       # campfire
            S.block(X, 0, bz, 'campfire[lit=true]{Items:[{Slot:1b,id:"minecraft:potato",count:1}],CookingTimes:[I;0,480,0,0],CookingTotalTimes:[I;600,600,0,0]}')
            pick(a - 1, 0)
            use_on(S, bot, a, X, 0, bz, 1, cursor=(0.5, 1.0, 0.5))
        elif k == 1:     # chiseled bookshelf, slot 0 of the front (north) face
            S.block(X, 0, bz, "chiseled_bookshelf[facing=north]")
            pick(a - 1, 1)
            use_on(S, bot, a, X, 0, bz, 2, cursor=(0.9, 0.75, 0.0))
            pick(b - 1, 8)
            use_on(S, bot, b, X, 0, bz, 2, cursor=(0.9, 0.75, 0.0))
        elif k == 2:     # decorated pot
            S.block(X, 0, bz, "decorated_pot")
            pick(a - 1, 2)
            use_on(S, bot, a, X, 0, bz, 1, cursor=(0.5, 1.0, 0.5))
            pick(b - 1, 8)
            use_on(S, bot, b, X, 0, bz, 1, cursor=(0.5, 1.0, 0.5))
        elif k == 3:     # sign: dye, then honeycomb
            S.block(X, 0, bz, 'oak_sign[rotation=8]{front_text:{messages:[\'"hi"\',\'""\',\'""\',\'""\']}}')
            pick(a - 1, 3)
            use_on(S, bot, a, X, 0, bz, 2, cursor=(0.5, 0.5, 0.5))
            pick(b - 1, 4)
            use_on(S, bot, b, X, 0, bz, 2, cursor=(0.5, 0.5, 0.5))
        elif k == 4:     # jukebox
            S.block(X, 0, bz, "jukebox")
            pick(a - 1, 5)
            use_on(S, bot, a, X, 0, bz, 1, cursor=(0.5, 1.0, 0.5))
            pick(b - 1, 8)
            use_on(S, bot, b, X, 0, bz, 1, cursor=(0.5, 1.0, 0.5))
        elif k == 5:     # sweet berry bush, then cave vines
            S.block(X, -1, bz, "dirt")
            S.block(X, 0, bz, "sweet_berry_bush[age=3]")
            S.block(X + 1, 2, bz, "stone")
            S.block(X + 1, 1, bz, "cave_vines[age=0,berries=true]")
            pick(a - 1, 8)
            use_on(S, bot, a, X, 0, bz, 1, cursor=(0.5, 0.5, 0.5))
            use_on(S, bot, b, X + 1, 1, bz, 2, cursor=(0.5, 0.5, 0.0))
        elif k == 6:     # item frame on a stone block
            S.block(X, 0, bz + 1, "stone")
            f = S.summon("item_frame", X + 0.5, 0.5, bz + 0.5, "Facing:2b,Silent:1b")
            pick(a - 1, 6)
            S.at(a, lambda T, f=f: (T.bot(bot).look_at_entity(T.eid(f)), T.bot(bot).interact(T.eid(f))))
            pick(b - 1, 8)
            S.at(b, lambda T, f=f: (T.bot(bot).look_at_entity(T.eid(f)), T.bot(bot).interact(T.eid(f))))
        elif k == 7:     # copper golem statue (pose), water cauldron (bottle)
            S.block(X, 0, bz, "copper_golem_statue[facing=north]")
            S.block(X + 1, 0, bz, "water_cauldron[level=3]")
            pick(a - 1, 8)
            use_on(S, bot, a, X, 0, bz, 1, cursor=(0.5, 1.0, 0.5))
            pick(b - 1, 7)
            use_on(S, bot, b, X + 1, 0, bz, 1, cursor=(0.5, 1.0, 0.5))
        else:            # big dripleaf tilted by the bot standing on it
            S.block(X, -1, bz, "clay")
            S.block(X, 0, bz, "big_dripleaf[facing=north,tilt=none]")
            XX, YY, ZZ = S.abs(X + 0.5, 0.0, bz + 0.5)
            S.at(a, lambda T, XX=XX, YY=YY, ZZ=ZZ: T.bot(bot).move(x=XX, y=YY + 0.9375, z=ZZ, on_ground=True))
    # The first action is at tick 40: until then the far chunks are still being sent (pacing, not behaviour) and a sensor may
    # still be cooling down from block updates of the setup, so the sensor cells are compared from tick 36 on.
    cells = [L.F(c, mode="shift", shift=1, window=(36, 170)) for c in cells]
    # like the other scenarios of this file: drops of an earlier run would land (`hit_ground`) next to a sensor
    cmd_at(S, 2, "kill @e[type=item,distance=..80]")
    S.watch(bot, None, *cells, mode="shift", shift=1, events=("sound", "level_event"), event_shift=1, event_ignore=EV_IGN,
            event_known=EVK)


SCENARIOS = [
    ("blks19_wither_eggs_brush", blks19_wither_eggs_brush, 124),
    ("blks20_pick_block_and_components", blks20_pick_block_and_components, 60),
    ("blks20_setblock_fill_modes_and_dig_time", blks20_setblock_fill_modes_and_dig_time, 330),
    ("blks11_plants_matrix_a", blks11_plants_matrix_a, 232),
    ("blks11_plants_matrix_b", blks11_plants_matrix_b, 232),
    ("blks11_plants_matrix_c", blks11_plants_matrix_c, 232),
    ("blks11_plants_matrix_d", blks11_plants_matrix_d, 232),
    ("blks11_ceiling_plants", blks11_ceiling_plants, 180),
    ("blks11_water_plants", blks11_water_plants, 50),
    ("blks11_shears_and_replace", blks11_shears_and_replace, 130),
    ("blks18_beacon_levels", blks18_beacon_levels, 175),
    ("blks18_beacon_level1", blks18_beacon_level1, 175),
    ("blks18_conduit_vault", blks18_conduit_vault, 160),
    ("blks18_catalyst", blks18_catalyst, 110),
    # registered again in round 27 wave 2 (B98): Rust port of the 20 tick detection cadence (`pos.asLong() + gameTime) % 20`), the line of
    # sight of the first detection, and the spawn data entity compound loaded onto the spawned mob (code only, not yet run)
    ("blks18_trial_spawner", blks18_trial_spawner, 150),
    ("blks06_dispense_cake_brewing", blks06_dispense_cake_brewing, 424),
    ("blks07_banners_skulls_pots_frames", blks07_banners_skulls_pots_frames, 140),
    ("blks07_shelves", blks07_shelves, 96),
    ("blks07_hanging_signs_paintings", blks07_hanging_signs_paintings, 90),
    ("blks07_fill_setblock_updates", blks07_fill_setblock_updates, 40),
    ("blks15_block_change_vibrations", blks15_block_change_vibrations, 174),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
