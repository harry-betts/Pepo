"""Live L3 item scenarios 2 (vanilla 26.3 server vs Pumpkin, bot): ITMS-04 entity and special placement items (armor stand, boat,
minecart on rail, end crystal on obsidian, scaffolding, lily pad on water, seeds on farmland, painting, item frame, spawn egg on ground and
on a spawner). The result is read by commands at tick 20 (counts of the entities by type near the bot and placed block states)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_blocks2 as B  # noqa: E402
from live_l2_mobs_a import dash  # noqa: E402

NAME = "live_l3_itms2"
AREA = "L3 item placement (entities, special blocks) and spawn eggs (live, bot)"
RULES = dict(difficulty="peaceful", time=6000)
floor = B.floor


def itms04_entity_items(S):
    """ITMS-04: armor stand, oak boat, minecart (on a rail), end crystal (on obsidian), painting and item frame (on a wall), scaffolding,
    lily pad (on water), wheat/melon/pumpkin seeds on farmland, zombie spawn egg on the ground and on a spawner: block states of the
    placed blocks (final), the inventory (counts left) and probes of the entity counts / facing."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Pe", 0.5, 0, 0.5, yaw=0, gamemode="survival")
    items = ("armor_stand", "oak_boat", "minecart", "end_crystal", "scaffolding", "lily_pad", "wheat_seeds", "melon_seeds", "pumpkin_seeds")
    for i, it in enumerate(items):
        B.give(S, bot, f"hotbar.{i}", it)
    S.block(-4, -1, 3, "stone")
    S.block(-3, -1, 3, "stone")
    S.block(-2, 0, 3, "rail")
    S.block(0, -1, 3, "obsidian")
    S.block(3, -1, 3, "water")
    S.block(4, -1, 3, "farmland")
    S.block(5, -1, 3, "farmland")
    S.block(6, -1, 3, "farmland")
    S.fill(-6, 0, 6, 6, 3, 6, "stone")      # wall for painting / frame (face north at z=6)
    S.block(-2, 0, 4, "spawner")
    S.block(-3, 0, 4, "spawner")
    seq = [(3, 0, -4, -1, 3, 1), (5, 1, -3, -1, 3, 1), (7, 2, -2, 0, 3, 1), (9, 3, 0, -1, 3, 1), (11, 4, 2, -1, 3, 1),
           (13, 5, 3, -1, 3, 1), (15, 6, 4, -1, 3, 1), (17, 7, 5, -1, 3, 1), (19, 8, 6, -1, 3, 1)]
    for t, n, x, y, z, face in seq:
        B.hotbar(S, bot, t, n)
        B.use_on(S, bot, t + 1, x, y, z, face)
    # inventory items need to be in the hotbar: move with commands
    S.cmd("item replace entity {bot:Pe} hotbar.0 with painting", tick=22)
    S.cmd("item replace entity {bot:Pe} hotbar.1 with item_frame", tick=22)
    S.cmd("item replace entity {bot:Pe} hotbar.2 with pig_spawn_egg 3", tick=22)
    S.cmd("item replace entity {bot:Pe} hotbar.3 with zombie_spawn_egg 2", tick=22)
    B.hotbar(S, bot, 23, 0)
    B.use_on(S, bot, 24, -3, 1, 6, 2)
    B.hotbar(S, bot, 25, 1)
    B.use_on(S, bot, 26, 0, 1, 6, 2)
    B.hotbar(S, bot, 27, 2)
    B.use_on(S, bot, 28, 1, -1, 3, 1)
    B.use_on(S, bot, 29, -2, 0, 4, 1)
    B.hotbar(S, bot, 30, 3)
    B.use_on(S, bot, 31, 1, -1, 3, 1)       # hostile egg on the ground in peaceful
    B.use_on(S, bot, 32, -3, 0, 4, 1)       # hostile egg on a spawner
    for p in ((-4, 0, 3), (-3, 0, 3), (-2, 0, 3), (0, 0, 3), (2, 0, 3), (3, 0, 3), (4, 0, 3), (5, 0, 3), (6, 0, 3), (-2, 0, 4), (-3, 0, 4)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.record(bot, "Inventory")
    ox, oy, oz = S.abs(0, 0, 3)
    probes = (("stand", "armor_stand", "Rotation[0] 1"), ("boat", "oak_boat", "Rotation[0] 1"), ("cart", "minecart", "Rotation[0] 1"),
              ("crystal", "end_crystal", "ShowBottom 1"), ("paint", "painting", "facing 1"), ("frame", "item_frame", "Facing 1"),
              ("pig", "pig", "Health 1"))
    for i, (tag, typ, path) in enumerate(probes):
        z1 = S.summon("chicken", -14.5 + i, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pe_{tag}_{S.idx}")
        z2 = S.summon("chicken", -14.5 + i, 0, -8.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pc_{tag}_{S.idx}")
        sel = f"@e[type={typ},x={ox},y={oy},z={oz},distance=..14,limit=1,sort=nearest]"
        S.cmd(f"execute store result entity {dash(z1)} AbsorptionAmount float 1 run data get entity {sel} {path}", tick=40)
        S.cmd(f"execute store result entity {dash(z2)} AbsorptionAmount float 1 if entity @e[type={typ},x={ox},y={oy},z={oz},distance=..14]", tick=40)
        S.record(z1, "AbsorptionAmount", window=(40, 41), tol=1)
        S.record(z2, "AbsorptionAmount", window=(40, 41), tol=1)
    for k, (sp, ent) in enumerate(((( -2, 0, 4), "pig"), ((-3, 0, 4), "zombie"))):
        sx, sy, sz = S.abs(*sp)
        zs = S.summon("chicken", -20.5 + k, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pe_spawner{k}_{S.idx}")
        S.cmd(f"execute store success entity {dash(zs)} AbsorptionAmount float 1 if data block {sx} {sy} {sz} SpawnData.entity{{id:\"minecraft:{ent}\"}}", tick=40)
        S.record(zs, "AbsorptionAmount", window=(40, 41), tol=1)


def itms01_cake_bowls_full(S):
    """ITMS-01 (cake, candle cake, bowl returns, using while full): bot Fc drained by `hunger` eats a placed cake slice by slice (the eighth click
    finds air), puts out a lit candle cake by clicking the candle empty-handed (cursor above y 0.5), then eats from it (the cake loses its first
    slice and the candle drops). Bot Fs is drained too and eats mushroom stew, rabbit stew and beetroot soup (each leaves a bowl), then starts a
    bread and releases early (not consumed). Bot Ff stays full: bread is refused, cake and candle cake clicks do nothing, a honey bottle and a
    suspicious stew can always be used (bottle / bowl returned). Creative bot Fk uses bread and stew: nothing is used up and no bowl appears.
    Compared per tick: food, saturation, effects, hotbar slots, block states; final inventories. The stray vanilla candle item entity at the candle cake (B112) is killed at ticks 1, 2 and 5."""
    S.rules(difficulty="easy", time=6000, natural_health_regeneration=False)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -3, 12, -1, 7, "stone")
    fc = S.bot("Fc", -8.5, 0, 0.5, yaw=0)
    fs = S.bot("Fs", -2.5, 0, 0.5, yaw=0)
    ff = S.bot("Ff", 4.5, 0, 0.5, yaw=0)
    fk = S.bot("Fk", 10.5, 0, 0.5, yaw=0, gamemode="creative")
    S.block(-9, 0, 2, "cake")
    S.block(-8, 0, 2, "candle_cake[lit=true]")
    S.block(4, 0, 2, "cake")
    S.block(5, 0, 2, "candle_cake[lit=true]")
    for i, it in enumerate(("mushroom_stew", "rabbit_stew", "beetroot_soup", "bread 3")):
        B.give(S, fs, f"hotbar.{i}", it, tick=2)
    stew = 'suspicious_stew[suspicious_stew_effects=[{id:"minecraft:night_vision",duration:100}]]'
    for i, it in enumerate(("bread 3", "honey_bottle", stew)):
        B.give(S, ff, f"hotbar.{i}", it, tick=2)
    B.give(S, fk, "hotbar.0", "bread 3", tick=2)
    B.give(S, fk, "hotbar.1", "mushroom_stew", tick=2)
    S.cmd("effect give {bot:Fc} hunger 3 255", tick=3)
    S.cmd("effect give {bot:Fs} hunger 3 255", tick=3)
    # B112: vanilla leaves a stray `candle` item entity next to the candle-cake cell at tick 0 and the bot picks it up at tick 10
    # (food/saturation shift 4 ticks). Remove item entities around the fixture before that (`execute` keeps the feedback empty).
    ix, iy, iz = S.abs(-2, 0, 2)
    for t in (1, 2, 5):
        S.cmd("execute as @e[type=item,x=%d,y=%d,z=%d,distance=..20] run kill @s" % (ix, iy, iz), tick=t)
    use = lambda b: (lambda T: T.bot(b).use_item())
    release = lambda b: (lambda T: T.bot(b).release_use())
    # full bot
    S.at(6, use(ff))
    S.at(12, release(ff))
    B.hotbar(S, ff, 14, 8)
    B.use_on(S, ff, 16, 4, 0, 2, 1)
    B.use_on(S, ff, 18, 5, 0, 2, 2)
    B.hotbar(S, ff, 20, 1)
    S.at(21, use(ff))
    B.hotbar(S, ff, 70, 2)
    S.at(71, use(ff))
    # creative bot
    S.at(6, use(fk))
    B.hotbar(S, fk, 46, 1)
    S.at(47, use(fk))
    # cake bot (hunger ends at tick 63)
    for k in range(8):
        B.use_on(S, fc, 70 + 4 * k, -9, 0, 2, 1)
    cx, cy, cz = S.abs(-8, 0, 2)
    S.at(106, lambda T: T.bot(fc).use_item_on(cx, cy, cz, 2, cursor=(0.5, 0.75, 0.5)))   # the candle: put it out
    S.at(110, lambda T: T.bot(fc).use_item_on(cx, cy, cz, 2, cursor=(0.5, 0.25, 0.0)))   # the cake: eat the first slice
    S.at(114, lambda T: T.bot(fc).use_item_on(cx, cy, cz, 2, cursor=(0.5, 0.25, 0.0)))
    # stew bot
    S.at(70, use(fs))
    B.hotbar(S, fs, 106, 1)
    S.at(107, use(fs))
    B.hotbar(S, fs, 143, 2)
    S.at(144, use(fs))
    B.hotbar(S, fs, 180, 3)
    S.at(181, use(fs))
    S.at(195, release(fs))
    for b in (fc, fs):
        S.watch(b, None, "food", "saturation", "effects", "slot.36", "slot.37", "slot.38", "slot.39")
    S.watch(ff, None, "food", "saturation", "effects", "slot.36", "slot.37", "slot.39")
    S.watch(ff, None, "slot.38", known="D60: Pumpkin resyncs the whole inventory after the refused use (multi-slot sync, same client state)")
    S.watch(fk, None, "slot.36", "slot.37", "slot.38")
    for p in ((-9, 0, 2), (-8, 0, 2), (4, 0, 2), (5, 0, 2)):
        S.watch(fc if p[0] < 0 else ff, None, S.blk(*p), window=(0, 205))   # diagnostic: from the join on (the stray candle item of vanilla)
    for b in (fc, fs, ff, fk):
        S.record(b, "Inventory", mode="final")


def itms04_orientations(S):
    """ITMS-04 (placement orientation and the remaining placement items): standing sign, banner and skull at three non-axis player yaws; wall
    banner, wall skull and wall hanging sign on the faces of a pillar; a ceiling hanging sign; two doors side by side (hinge pairing); a bed
    placed facing west; a chest minecart on a rail; an oak chest boat on the ground; a cow spawn egg used on an adult cow (baby). Block states
    of every target cell (final), counts left in the inventory, probes of the spawned entities."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Po", 0.5, 0, 0.5, yaw=0, gamemode="survival")
    items = ("oak_sign 3", "white_banner 3", "skeleton_skull 3", "oak_hanging_sign 3", "oak_door 3", "red_bed", "chest_minecart",
             "oak_chest_boat", "cow_spawn_egg 2")
    for i, it in enumerate(items):
        B.give(S, bot, f"hotbar.{i}", it)
    S.fill(3, 0, 3, 3, 1, 3, "stone")       # pillar for the wall variants
    S.block(0, 3, 3, "stone")               # ceiling for the hanging sign
    S.block(-4, 0, 1, "rail")
    cow = S.summon("cow", -3.5, 0, -1.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"po_cow_{S.idx}")

    def place(t, slot, yaw, x, y, z, face):
        B.hotbar(S, bot, t, slot)
        S.at(t, lambda T, yaw=yaw: T.bot(bot).look(yaw, 20.0))
        B.use_on(S, bot, t + 1, x, y, z, face)

    place(3, 0, 40.0, -3, -1, 3, 1)         # standing sign
    place(5, 1, -33.0, -2, -1, 3, 1)        # standing banner
    place(7, 2, 100.0, -1, -1, 3, 1)        # floor skull
    place(9, 1, -90.0, 3, 1, 3, 4)          # wall banner on the west face (2,1,3)
    place(11, 2, 0.0, 3, 0, 3, 2)           # wall skull on the north face (3,0,2)
    place(13, 3, -60.0, 3, 1, 3, 2)         # wall hanging sign (3,1,2)
    place(15, 3, 20.0, 0, 3, 3, 0)          # ceiling hanging sign (0,2,3)
    place(17, 4, 0.0, 1, -1, 3, 1)          # door
    place(19, 4, 0.0, 0, -1, 3, 1)          # second door beside it
    place(21, 5, 90.0, -2, -1, 1, 1)        # bed, head towards west
    place(23, 6, 90.0, -4, 0, 1, 1)         # chest minecart on the rail
    B.hotbar(S, bot, 25, 7)                 # chest boat: boats are placed by `use_item` along the view ray
    S.at(25, lambda T: T.bot(bot).look(0.0, 50.0))
    S.at(26, lambda T: T.bot(bot).use_item())
    B.hotbar(S, bot, 28, 8)
    S.at(30, lambda T: (T.bot(bot).look_at_entity(T.eid(cow)), T.bot(bot).interact(T.eid(cow))))
    cells = ((-3, 0, 3), (-2, 0, 3), (-1, 0, 3), (2, 1, 3), (3, 0, 2), (3, 1, 2), (0, 2, 3), (1, 0, 3), (1, 1, 3), (0, 0, 3), (0, 1, 3),
             (-2, 0, 1), (-3, 0, 1))
    for c in cells:
        S.watch(bot, None, S.blk(*c), mode="final")
    S.record(bot, "Inventory")
    ox, oy, oz = S.abs(0, 0, 3)
    sels = (("cart", "type=chest_minecart"), ("boat", "type=oak_chest_boat"), ("cows", "type=cow"))
    for i, (tag, sel) in enumerate(sels):
        z = S.summon("chicken", -14.5 + i, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"po_{tag}_{S.idx}")
        S.cmd(f"execute store result entity {dash(z)} AbsorptionAmount float 1 if entity @e[{sel},x={ox},y={oy},z={oz},distance=..14]", tick=40)
        S.record(z, "AbsorptionAmount", window=(40, 41), tol=0)
    bz = S.summon("chicken", -10.5, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"po_age_{S.idx}")
    S.cmd(f"execute store result entity {dash(bz)} AbsorptionAmount float 1 run data get entity @e[type=cow,x={ox},y={oy},z={oz},distance=..14,limit=1,sort=furthest] Age 0.001", tick=40)
    S.record(bz, "AbsorptionAmount", window=(40, 41), tol=1)


SCENARIOS = [
    ("itms04_orientations", itms04_orientations, 50),
    ("itms01_cake_bowls_full", itms01_cake_bowls_full, 205),
    ("itms04_entity_items", itms04_entity_items, 50),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
