"""Live L3 block traces 4 (vanilla 26.3 server vs Pumpkin, bots): the gaps of `L3_BLOCKERS.md` B100 / BLKS-15 / BLKS-16 / BLKS-19 /
BLKS-20 that need an envelope check instead of a per-tick compare (random draws): every random outcome is reduced by a command to a
boolean or a count inside a range (a probe, `AbsorptionAmount` of a NoAI zombie, compared exactly), so both servers must land in the same
envelope. Written code-only (2026-12-07, never run): expect harness tuning on the first run. Scenario DSL as `live_l3_blks3.py`;
`LIVE_ONLY=<name,...>`."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_blks3 as B3  # noqa: E402
from live_l3_blks3 import EVK  # noqa: E402  (a `from` import: the static marker reader of raise_l3.py resolves it to the D46 citations)
import live_l3_blks_more as M  # noqa: E402

NAME = "live_l3_blks4"
AREA = "L3 block traces 4: dragon egg, turtle egg trampling, frogspawn support, explosion drops, plates and detector rail kinds (live, envelopes)"

RULES, EV_IGN = M.RULES, M.EV_IGN
give, U, floor, use_on, stand, cmd_at, probe = M.give, M.U, M.floor, M.use_on, M.stand, M.cmd_at, B3.probe


def store_probe(S, tick, how, expr):
    """A probe (NoAI zombie) whose `AbsorptionAmount` receives the number / success of the command `expr` at `tick`
    (scenario-relative `~`); compared exactly between the servers (`final`)."""
    pr = probe(S)
    cmd_at(S, tick, f"execute store {how} entity {U(pr)} AbsorptionAmount float 1 {expr}")
    return pr


def in_range(S, tick, score_expr, lo, hi, tag):
    """A probe holding 1 when the integer produced by `score_expr` (a command fragment ending in `run <command that returns a
    number>`) lies in lo..hi, else 0: the random outcome becomes an exact envelope compare."""
    sb = f"l4{S.idx}"
    holder = f"#r{getattr(S, '_probe_n', 0)}{tag}"
    S.cmd(f"scoreboard objectives add {sb} dummy", tick=0)
    S.cmd(f"scoreboard players set {holder} {sb} -1", tick=tick - 1)
    cmd_at(S, tick, f"execute store result score {holder} {sb} {score_expr}")
    return want(S, tick + 1, f"run execute if score {holder} {sb} matches {lo}..{hi}"), holder, sb


def want(S, tick, expr, how="success"):
    """`store_probe` whose condition must hold on vanilla too (a probe false on both servers is reported, `L.must_true`)."""
    return L.must_true(S, store_probe(S, tick, how, expr))


# ------------------------------------------------------------------------------------------------ BLKS-16 dragon egg
def blks16_dragon_egg_teleport(S):
    """BLKS-16: a bot right-clicks a dragon egg with an empty hand (`DragonEggBlock.useWithoutItem` -> `teleport`: up to 1000 tries of an
    offset of x/z -15..15 and y -7..7 to an air cell). The destination is random (D1) so the check is the envelope: after 10 ticks the
    egg has left its cell (`unless block`), exactly one dragon egg exists in the 31 x 31 x 31 box around the old cell (`fill ... air replace
    dragon_egg` counts it and removes it), and a second, undisturbed egg 8 blocks away is still there."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qe", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "dragon_egg")
    S.block(8, 0, 3, "dragon_egg")
    S.block(8, -1, 3, "obsidian")
    give(S, bot, "hotbar.0", "air")
    use_on(S, bot, 5, 0, 0, 3, 2)
    want(S, 12, "unless block ~ ~ ~3 minecraft:dragon_egg")
    want(S, 12, "if block ~8 ~ ~3 minecraft:dragon_egg")
    want(S, 13, how="result", expr="run fill ~-15 ~-7 ~-12 ~15 ~7 ~18 minecraft:air replace minecraft:dragon_egg")
    # the dragon egg particle level event is random-position only: not compared
    S.watch(bot, None, events=())


# ------------------------------------------------------------------------------------------------ BLKS-19 turtle egg / frogspawn
def blks19_turtle_egg_trample_envelope(S):
    """BLKS-19: 48 single turtle eggs, an armor stand (a LivingEntity: `TurtleEggBlock.canDestroyEgg`) falls 1.5 blocks onto each (`fallOn`:
    `destroyEggs(.., 3)`, one in three chance) and stands on it for 40 ticks (`stepOn`: one in 100 per tick). Each egg survives with
    p = 2/3 * 0.99^40 ~ 0.45, so ~21 +- 3.4 eggs remain (counted by `fill ... air replace turtle_egg`): the check is the envelope 8..36
    (4 sigma) on both servers, not the count (D1: the chance draws)."""
    S.rules(**dict(RULES, random_tick_speed=0, mob_griefing=True))
    floor(S, -12, -4, 12, 12)
    bot = S.bot("Qt", 0.5, 0, -2.5, yaw=0, gamemode="spectator")
    for i in range(8):
        for j in range(6):
            x, z = -8 + 2 * i, 2 + 2 * j
            S.block(x, 0, z, "turtle_egg[eggs=1,hatch=0]")
            S.summon("armor_stand", x + 0.5, 1.5, z + 0.5, "Silent:1b", tick=3)
    in_range(S, 50, "run fill ~-9 ~ ~1 ~9 ~ ~13 minecraft:air replace minecraft:turtle_egg", 8, 36, "t")
    S.watch(bot, None, events=())


def blks19_frogspawn_support(S):
    """BLKS-19: frogspawn survives only on a water SOURCE with nothing above (`FrogspawnBlock.mayPlaceOn`: fluid type WATER and an empty
    fluid above). a: on a water source (kept); b: the water below is replaced by air at tick 5 (breaks at the shape update, no drop);
    c: on stone (set by command, breaks on the first neighbour update); d: on flowing water (level 3, between glass walls: breaks); e: on
    water with water above (breaks). Block cells per tick and the item count of frogspawn (probes). Hatching (3600..12000 ticks) is not
    covered."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qf", 0.5, 0, -2.5, yaw=0, gamemode="spectator")
    cells = []
    for k in range(5):
        x = -8 + 4 * k
        for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            S.block(x + dx, 0, 4 + dz, "glass")
            S.block(x + dx, 1, 4 + dz, "glass")
        S.block(x, -1, 4, "stone")
        cells.extend([S.blk(x, 0, 4), S.blk(x, 1, 4)])
    S.block(-8, 0, 4, "water")
    cmd_at(S, 3, "setblock ~-8 ~1 ~4 frogspawn")
    S.block(-4, 0, 4, "water")
    cmd_at(S, 3, "setblock ~-4 ~1 ~4 frogspawn")
    cmd_at(S, 5, "setblock ~-4 ~ ~4 air")
    cmd_at(S, 3, "setblock ~0 ~ ~4 frogspawn")
    S.block(4, 0, 4, "water[level=3]")
    cmd_at(S, 3, "setblock ~4 ~1 ~4 frogspawn")
    S.block(8, 0, 4, "water")
    S.block(8, 1, 4, "water")
    cmd_at(S, 3, "setblock ~8 ~2 ~4 frogspawn")
    cells.append(S.blk(8, 2, 4))
    store_probe(S, 30, "result", 'run execute if entity @e[type=item,distance=..40,nbt={Item:{id:"minecraft:frogspawn"}}]')
    S.watch(bot, None, *cells, events=("level_event", "sound"), event_ignore=EV_IGN, event_known=EVK)


# ------------------------------------------------------------------------------------------------ BLKS-20 explosion drops
def _tnt_cube(S, bot_name):
    S.block(0, 0, 0, "air")
    S.fill(-4, 0, 4, 4, 3, 12, "dirt")
    S.fill(-4, 4, 4, 4, 4, 12, "air")


def blks20_tnt_explosion_drops_no_decay(S):
    """BLKS-20: `tnt_explosion_drop_decay` false (the 26.x default): every dirt block a primed TNT destroys drops itself. The destroyed count
    is random (ray powers, D1) but the drops are exact: dirt items = dirt cells removed from a 9 x 4 x 9 cube (the TNT entity sits inside
    the cube, fuse 2). Probe: `items - removed == 0` (success flag) and both servers report removed > 100."""
    S.rules(**dict(RULES, random_tick_speed=0, tnt_explosion_drop_decay=False))
    floor(S, -12, -4, 12, 16)
    bot = S.bot("Qx", 0.5, 0, -3.5, yaw=0, gamemode="spectator")
    _tnt_cube(S, "Qx")
    S.cmd("execute positioned {x0} {y0} {z0} run summon tnt ~0.5 ~2 ~8.5 {fuse:2}", tick=3)
    _tnt_counts(S, 40, "dirt", 0, 4, 12, decay=False)
    S.watch(bot, None, events=())


def blks20_tnt_explosion_drops_decay(S):
    """BLKS-20: `tnt_explosion_drop_decay` true: each destroyed block keeps its drop with chance 1/power (`ExplosionDecay`, power 4: about a
    quarter). Envelope: dirt items / dirt cells removed within 12..40 per cent (300 blocks: 25 +- 2.5 per cent, 3 sigma) on both servers,
    and more than 100 cells removed."""
    S.rules(**dict(RULES, random_tick_speed=0, tnt_explosion_drop_decay=True))
    floor(S, -12, -4, 12, 16)
    bot = S.bot("Qy", 0.5, 0, -3.5, yaw=0, gamemode="spectator")
    _tnt_cube(S, "Qy")
    S.cmd("execute positioned {x0} {y0} {z0} run summon tnt ~0.5 ~2 ~8.5 {fuse:2}", tick=3)
    _tnt_counts(S, 40, "dirt", 0, 4, 12, decay=True)
    S.watch(bot, None, events=())


def _tnt_counts(S, tick, item, z0, z1, z2, decay):
    sb = f"l4d{S.idx}"
    S.cmd(f"scoreboard objectives add {sb} dummy", tick=0)
    S.cmd(f"scoreboard players set #items {sb} 0", tick=tick - 1)
    S.cmd(f"scoreboard players set #left {sb} 0", tick=tick - 1)
    sel = f'@e[type=item,distance=..16,nbt={{Item:{{id:"minecraft:{item}"}}}}]'
    cmd_at(S, tick, f"execute positioned ~0 ~2 ~8 as {sel} store result score @s {sb} run data get entity @s Item.count")
    cmd_at(S, tick, f"execute positioned ~0 ~2 ~8 as {sel} run scoreboard players operation #items {sb} += @s {sb}")
    # left = dirt cells still present: fill with `destroy`-free replace (air) counts them
    cmd_at(S, tick, f"execute store result score #left {sb} run fill ~-4 ~ ~4 ~4 ~3 ~12 minecraft:air replace minecraft:dirt")
    # removed = 324 - left ... the fill above removes the remaining ones, so removed = 324 - #left
    S.cmd(f"scoreboard players set #removed {sb} 324", tick=tick)
    S.cmd(f"scoreboard players operation #removed {sb} -= #left {sb}", tick=tick + 1)
    big = want(S, tick + 2, f"run execute if score #removed {sb} matches 101..324")
    if decay:
        S.cmd(f"scoreboard players operation #items {sb} *= #100 {sb}", tick=tick + 1)
        S.cmd(f"scoreboard players set #100 {sb} 100", tick=tick)
        S.cmd(f"scoreboard players operation #items {sb} /= #removed {sb}", tick=tick + 2)
        want(S, tick + 3, f"run execute if score #items {sb} matches 12..40")
    else:
        S.cmd(f"scoreboard players operation #items {sb} -= #removed {sb}", tick=tick + 1)
        want(S, tick + 2, f"run execute if score #items {sb} matches 0")


# ------------------------------------------------------------------------------------------------ BLKS-15 plates / detector rail
def blks15_plate_entity_kinds(S):
    """BLKS-15: pressure plates and the kinds of entity that press them. Stone plate (mobs and players only: `Sensitivity.MOBS`) and
    oak plate (everything): an item, an armor stand, a falling sand block (`entityInside` of the plate), an arrow, a NoAI zombie, a
    primed TNT (fuse 100). Each plate carries its entity from tick 3 and is released by `kill` at tick 40. `powered` per tick, with the
    click sounds (pitch ignored) shifted by one tick."""
    # block_drops off: the harness lays the setup twice and the second `fill air` takes the floor away under the ten plates inside
    # its box, which pop as items at random spots; such an item kept the oak plate of the landed falling block powered until the
    # `kill` in one vanilla run and not in another (released at tick 23 / 43)
    S.rules(**dict(RULES, random_tick_speed=0, block_drops=False))
    floor(S)
    bot = S.bot("Qp", 0.5, 0, -4.5, yaw=0, gamemode="spectator")
    kinds = [('item', '{Item:{id:"minecraft:stick",count:1},PickupDelay:32767s,Motion:[0.0,0.0,0.0]}'),
             ('armor_stand', '{Silent:1b}'),
             ('falling_block', '{BlockState:{Name:"minecraft:sand"},Time:1,DropItem:0b,HurtEntities:0b}'),
             ('arrow', '{Motion:[0.0,-0.01,0.0],pickup:0b}'),
             ('zombie', '{NoAI:1b,Silent:1b,PersistenceRequired:1b,equipment:{head:{id:"minecraft:stone",count:1}}}'),
             ('tnt', '{fuse:100}')]
    cells = []
    for row, plate in enumerate(("stone_pressure_plate", "oak_pressure_plate")):
        for k, (kind, nbt) in enumerate(kinds):
            x, z = -10 + 3 * k, 4 + 4 * row
            S.block(x, 0, z, plate)
            cells.append(S.blk(x, 0, z))
            cmd_at(S, 3, f"summon {kind} ~{x + 0.5} ~0.2 ~{z + 0.5} {nbt}")
    for kind, _ in kinds:
        cmd_at(S, 40, f"kill @e[type={kind},distance=..60]")
    S.watch(bot, None, *cells, events=("sound",), event_shift=1, event_ignore=EV_IGN, event_known=EVK)


def blks15_detector_rail_overlap(S):
    """BLKS-15: a detector rail with two minecarts (an empty one and a chest minecart) on it, then one is killed (still powered), then the
    other (released); a second rail with a minecart pushed over it (powered while it is on the rail only). A comparator behind the first
    rail reads the chest minecart's fullness (`detector_rail` comparator output: the first minecart with an inventory). Block cells per
    tick."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qd", 0.5, 0, -4.5, yaw=0, gamemode="spectator")
    S.block(-4, 0, 4, "detector_rail[shape=east_west]")
    S.block(-3, 0, 4, "comparator[facing=east]")
    S.block(-5, 0, 4, "rail[shape=east_west]")
    S.block(4, 0, 4, "detector_rail[shape=east_west]")
    S.fill(2, 0, 4, 3, 0, 4, "rail[shape=east_west]")
    S.fill(5, 0, 4, 8, 0, 4, "rail[shape=east_west]")
    cells = [S.blk(-4, 0, 4), S.blk(-3, 0, 4), S.blk(4, 0, 4)]
    cmd_at(S, 3, "summon minecart ~-3.5 ~0.1 ~4.5 {Tags:[\"da\"]}")
    cmd_at(S, 3, 'summon chest_minecart ~-3.5 ~0.1 ~4.5 {Tags:["db"],Items:[{Slot:0b,id:"minecraft:stone",count:30}]}')
    cmd_at(S, 20, "kill @e[tag=da,distance=..40]")
    cmd_at(S, 40, "kill @e[tag=db,distance=..40]")
    cmd_at(S, 60, 'summon minecart ~2.5 ~0.1 ~4.5 {Motion:[0.3d,0.0d,0.0d]}')
    cmd_at(S, 120, "kill @e[type=minecart,distance=..60]")
    S.watch(bot, None, *cells, events=("sound",), event_shift=1, event_ignore=EV_IGN, event_known=EVK)


SCENARIOS = [
    ("blks16_dragon_egg_teleport", blks16_dragon_egg_teleport, 20),
    ("blks19_turtle_egg_trample_envelope", blks19_turtle_egg_trample_envelope, 60),
    ("blks19_frogspawn_support", blks19_frogspawn_support, 40),
    ("blks20_tnt_explosion_drops_no_decay", blks20_tnt_explosion_drops_no_decay, 50),
    ("blks20_tnt_explosion_drops_decay", blks20_tnt_explosion_drops_decay, 50),
    ("blks15_plate_entity_kinds", blks15_plate_entity_kinds, 60),
    ("blks15_detector_rail_overlap", blks15_detector_rail_overlap, 130),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
