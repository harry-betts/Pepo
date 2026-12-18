"""Live L3 command traces (vanilla 26.3 server vs Pumpkin, bots), family CMD: the world-editing commands (fill modes, setblock, clone,
fillbiome, forceload), the entity commands (ride/rotate/damage/effect/attribute/tag/enchant/give/clear/item/loot/tp/spectate),
selector sort/limit/player-only options, `/execute` geometry (positioned/rotated/facing/align/anchored/in/on/summon) and
conditions/stores, functions and `/schedule` (data pack), scoreboard/team/bossbar/trigger/title commands, game administration
commands, player management (`op`/`deop`, ban list, list), `/place template` variants and data/text component edge cases.
Every command's headline result is read back with `execute store result|success entity <probe> AbsorptionAmount` (the probe is an
invulnerable NoAI zombie, as in live_misc3) and compared at the end of the run; entity/state effects are compared with `record`. Game
rules carry the sentinel `players_sleeping_percentage=100` (default value) so every scenario here has its own server run.
NOT RUN when written (code-only round): command syntax follows the 26.3 vanilla grammar as far as known; a command a server rejects
simply stores 0 and both servers must agree."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_cmd"
AREA = "L3 command traces: world editing, entity commands, selectors, execute, functions, scoreboard/team/bossbar, admin (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
P = "execute positioned {x0} {y0} {z0} run "
P6 = "execute positioned {x0} {y0} {z0} positioned ~3 ~8 ~3 run "
D1 = "D1: random draw"


def U(h):
    return L.hyphen(h.uuid)


def probes(S, n):
    """Invulnerable NoAI zombies (labels unique per scenario) whose AbsorptionAmount receives stored command results."""
    nbt = NOAI + ",Invulnerable:1b"
    return [S.summon("zombie", -6.5 + i % 14, 0, 6.5 + (i // 14), nbt, label=f"dp{i}_{S.idx}") for i in range(n)]


def store(S, p, tick, expr, how="result", prefix="", known=""):
    """`execute store <how> entity <p> AbsorptionAmount float 1 <expr>`; the probe's final value is compared."""
    S.cmd(f"{prefix}execute store {how} entity {U(p)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final", known=known)


def run_all(S, items, t0=3, prefix="", step=1):
    """items: (expr, how) executed in order; returns the probes."""
    ps = probes(S, len(items))
    for i, item in enumerate(items):
        expr, how = item[0], item[1]
        store(S, ps[i], t0 + i * step, expr, how, prefix, item[2] if len(item) > 2 else "")
    return ps


def nm(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{nm(S, bot)}}} {slot} with {item}", tick=tick)


# ------------------------------------------------------------------------------------------------ CMD-01
def cmd01_fill_clone_modes(S):
    """CMD-01: `/fill` modes and limits, `/setblock` modes, `/clone` modes, `/fillbiome` and `/forceload query`, 40 m above the arena:
    fill replace/keep/destroy/hollow/outline with block-state filters, a chest with NBT, the 32768 block limit error, setblock
    destroy/keep and an out-of-world position, clone replace/masked/filtered/move and an overlapping clone with and without `force`,
    fillbiome with and without a `replace` filter and an unknown biome. The stored result (changed block / biome cell count) of
    every command and the final counts of stone, dirt and glass."""
    S.rules(**RULES)
    S.bot("Cw", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    items = [("run fill ~ ~ ~ ~3 ~0 ~3 stone", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 dirt replace stone", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 stone keep", "result"),
             ("run fill ~ ~1 ~ ~3 ~1 ~3 glass keep", "result"),
             ("run fill ~ ~2 ~ ~4 ~4 ~4 oak_planks hollow", "result"),
             ("run fill ~ ~2 ~ ~4 ~4 ~4 glass outline", "result"),
             ("run fill ~ ~2 ~ ~4 ~4 ~4 air destroy", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 oak_stairs[facing=north,half=top] replace dirt", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 air replace oak_stairs[half=top]", "result"),
             ("run fill ~ ~ ~ ~40 ~40 ~40 stone", "result"),
             ('run fill ~ ~ ~ ~1 ~0 ~1 chest{Items:[{Slot:0b,id:"minecraft:apple",count:1}]}', "result"),
             ("run setblock ~ ~ ~ stone destroy", "result"),
             ("run setblock ~ ~ ~ dirt keep", "result"),
             ('run setblock ~5 ~ ~ furnace[facing=east]{Items:[{Slot:0b,id:"minecraft:coal",count:2}]}', "result"),
             ("run setblock ~ ~99999 ~ stone", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 stone", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~ masked", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~ filtered stone", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~ replace move", "result"),
             ("run clone ~ ~5 ~ ~3 ~5 ~3 ~1 ~5 ~", "result"),
             ("run clone ~ ~5 ~ ~3 ~5 ~3 ~1 ~5 ~ replace force", "result"),
             ("run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:desert", "result"),
             ("run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:plains replace minecraft:desert", "result"),
             ("run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:nonexistent_biome", "result"),
             ("run forceload query ~ ~", "result"),
             ("run fill ~-1 ~-1 ~-1 ~9 ~9 ~9 air replace stone", "result"),
             ("run fill ~-1 ~-1 ~-1 ~9 ~9 ~9 air replace dirt", "result"),
             ("run fill ~-1 ~-1 ~-1 ~9 ~9 ~9 air replace glass", "result")]
    run_all(S, items, 3, P6)


def cmd01_worldborder_spread_place(S):
    """CMD-01: `/worldborder` and `/spreadplayers` and `/place` (own server run: the border is global). `worldborder` get/set/add/center/
    damage amount|buffer/warning time|distance with valid, unchanged, out-of-range and negative values, a timed `set 80 2` read
    before and after it ends (`add` over time too), then back to the default; `spreadplayers` of four tagged NoAI zombies around the
    arena (the stored result, then the number of them inside the 2 x 7 block box, and the failed forms: a too small range, a distance
    larger than the area, a negative one); `place feature` / `place jigsaw` / `place structure` / `place template` error forms and
    the placed `minecraft:oak` feature near the floor (stored counts of logs)."""
    S.rules(**{**RULES, "max_command_forks": 65536})
    S.bot("Cx", 0.5, 0, 0.5)
    for i in range(4):
        S.summon("zombie", -2.5 + i * 1.5, 0, 3.5, NOAI + ',Tags:["l3sp"],Invulnerable:1b,NoGravity:1b')
    X, Y, Z = S.abs(0, 0, 0)
    items = [("run worldborder get", "result"), ("run worldborder set 100", "result"), ("run worldborder get", "result"),
             ("run worldborder set 100", "result"), ("run worldborder add 20", "result"), ("run worldborder get", "result"),
             ("run worldborder add -500", "result"), ("run worldborder set 0", "result"), ("run worldborder set 70000000", "result"),
             ("run worldborder center 3 4", "result"), ("run worldborder center 40000000 0", "result"),
             ("run worldborder damage amount 0.5", "result"), ("run worldborder damage amount 0.5", "result"),
             ("run worldborder damage amount -1", "result"), ("run worldborder damage buffer 3", "result"),
             ("run worldborder damage buffer -2", "result"), ("run worldborder warning time 20", "result"),
             ("run worldborder warning time -1", "result"), ("run worldborder warning distance 4", "result"),
             ("run worldborder warning distance 4", "result"), ("run worldborder set 80 2", "result"),
             ("run worldborder get", "result"),
             ("run worldborder get", "result"), ("run worldborder add 10 1", "result"), ("run worldborder get", "result"),
             ("run worldborder get", "result"), ("run worldborder set 59999968", "result"), ("run worldborder center 0 0", "result"),
             ("run worldborder damage amount 0.2", "result"), ("run worldborder damage buffer 5", "result"),
             ("run worldborder warning time 15", "result"), ("run worldborder warning distance 5", "result"),
             (f"run spreadplayers {X} {Z} 2 7 false @e[tag=l3sp]", "result"),
             (f"run execute if entity @e[tag=l3sp,x={X - 7},z={Z - 7},dx=14,dz=14]", "success"),
             ("run execute store result score #n l3x1 if entity @e[tag=l3sp,distance=..9]", "result", "D1: `spreadplayers` places the zombies at random positions, so how many of them end within 9 blocks of the command position varies (3 or 4)"),
             (f"run spreadplayers {X} {Z} 2 7 true @e[tag=l3sp]", "result"),
             (f"run spreadplayers {X} {Z} 20 7 false @e[tag=l3sp]", "result"),
             (f"run spreadplayers {X} {Z} -1 7 false @e[tag=l3sp]", "result"),
             (f"run spreadplayers {X} {Z} 2 1 false @e[tag=l3sp]", "result"),
             (f"run spreadplayers {X} {Z} 2 7 false @e[tag=nosuchtag]", "result"),
             ("run place feature minecraft:oak_checked ~ ~ ~", "result"), ("run place feature minecraft:nothing ~ ~ ~", "result"),
             ("run place jigsaw minecraft:nothing minecraft:nothing 3 ~ ~ ~", "result"),
             ("run place structure minecraft:nothing ~ ~ ~", "result")]
    S.cmd("scoreboard objectives add l3x1 dummy", tick=1)
    ps = run_all(S, items, 3, P)
    # after the timed changes ended (the last `add 10 1` ended before tick 70 only in the late probes)
    late = [S.summon("zombie", 7.5, 0, 6.5 + k * 0.5, NOAI + ",Invulnerable:1b,NoGravity:1b", label=f"lt{k}_{S.idx}") for k in range(2)]
    store(S, late[0], 60, "run worldborder get", "result", P)
    store(S, late[1], 66, "run worldborder get", "result", P)
    S.cmd("scoreboard objectives remove l3x1", tick=68)


def cmd02_entity_commands(S):
    """CMD-02: entity commands on a NoAI pig, cow and armor stand and a survival bot: `/ride` mount, dismount, evict and a self mount
    (error), `/rotate` absolute, relative and facing, `/damage` plain, by an entity and on an invulnerable target, `/effect`
    give/clear, `/attribute` base set/get and modifier add/remove, `/tag`, `/enchant` (valid, too high level and unsupported),
    `/give`, `/clear`, `/item replace` (entity, from entity) and `/item modify`-free `/loot give ... mine`, `/tp` forms (absolute,
    relative with `facing`, to an entity), `/kill` and `/data merge`. Every result is stored in a probe; the pig's Pos, Rotation,
    Tags, attributes, active_effects, Health, the cow's Passengers and the bot's Inventory/XpLevel are compared at the end."""
    S.rules(**RULES)
    bot = S.bot("Ce", 0.5, 0, 0.5)
    pig = S.summon("pig", -3.5, 0, 3.5, NOAI)
    cow = S.summon("cow", 3.5, 0, 3.5, NOAI)
    ast = S.summon("armor_stand", 0.5, 0, 3.5, NOAI)
    inv = S.summon("pig", 6.5, 0, 3.5, NOAI + ",Invulnerable:1b")
    give(S, bot, "hotbar.0", "iron_sword")
    pp, cc, aa, ii = U(pig), U(cow), U(ast), U(inv)
    X, Y, Z = S.abs(5, 0, 5)
    b = "{bot:%s}" % nm(S, bot)
    items = [(f"run ride {pp} mount {cc}", "result"), (f"run ride {pp} dismount", "result"), (f"run ride {pp} mount {cc}", "result"),
             (f"run ride {pp} mount {pp}", "success"), (f"run ride {cc} evict", "result"),
             (f"run rotate {pp} 90 45", "result"), (f"run rotate {pp} ~10 ~", "result"), (f"run rotate {pp} facing entity {cc} feet", "result"),
             (f"run damage {pp} 3 minecraft:generic", "result"), (f"run damage {pp} 3 minecraft:mob_attack by {cc}", "result"),
             (f"run damage {ii} 3 minecraft:generic", "result"),
             (f"run effect give {pp} minecraft:speed 30 2 true", "result"), (f"run effect give {pp} minecraft:instant_health 1 0", "result"),
             (f"run effect clear {pp}", "result"),
             (f"run attribute {pp} minecraft:max_health base set 30", "result"), (f"run attribute {pp} minecraft:max_health get", "result"),
             (f"run attribute {pp} minecraft:armor modifier add parity:m 4 add_value", "result"),
             (f"run attribute {pp} minecraft:armor modifier remove parity:m", "result"),
             (f"run tag {pp} add a", "result"), (f"run tag {pp} remove a", "result"), (f"run tag {pp} add b", "result"),
             (f"run enchant {b} minecraft:sharpness 3", "result"), (f"run enchant {b} minecraft:sharpness 9", "result"),
             (f"run enchant {b} minecraft:feather_falling 1", "result"),
             (f"run give {b} minecraft:stone 5", "result"), (f"run clear {b} minecraft:stone 2", "result"),
             (f"run item replace entity {pp} armor.head with minecraft:iron_helmet", "result"),
             (f"run item replace entity {b} hotbar.1 from entity {b} weapon.mainhand", "result"),
             (f"run loot give {b} mine {X} {Y} {Z} mainhand", "result"),
             (f"run tp {pp} ~1 ~2 ~3", "result"), (f"run tp {pp} ~ ~ ~ facing entity {cc}", "result"), (f"run tp {pp} {cc}", "result"),
             (f"run data merge entity {aa} {{Marker:1b,Invisible:1b}}", "result"), (f"run kill {aa}", "result"),
             (f"run swing {b} mainhand", "result"), (f"run spectate {cc} {b}", "result")]
    run_all(S, items, 3, P)
    S.record(pig, "Pos", "Rotation", "Tags", "attributes", "active_effects", "Health", "equipment", mode="final")
    S.record(cow, "Passengers", "Pos", mode="final")
    S.record(bot, "Inventory", "XpLevel", mode="final")


def prog10_loot_command_targets(S):
    """PROG-10 / CMD-02 (`/loot`): every target (`give`, `insert` into a chest, `replace entity`, `replace block`, `spawn`) with every source
    (`loot`, `kill`, `mine`, `fish`) on tables whose drops are fixed (diamond block, armor stand, a block mined with the hand), the stack counts
    of random tables (fishing, desert pyramid archaeology, piglin bartering, sniffer digging, a hero gift: each rolls exactly one item), and the
    errors (unknown table, a kill of a non-living entity, a replace into a missing slot). The command results are stored in probes; the
    items the fixed tables put into the bot's inventory, the chest, and the item entities spawned are compared (the random tables only go to
    `spawn` far from the bot; their stack content is a D1 draw)."""
    S.rules(**RULES)
    bot = S.bot("Lt", 0.5, 0, 0.5)
    ast = S.summon("armor_stand", 3.5, 0, 3.5, NOAI)
    S.block(-3, 0, 3, "chest")
    S.block(-5, 0, 3, "stone")
    S.cmd("kill @e[type=item,distance=..60]", tick=2)
    b = "{bot:%s}" % nm(S, bot)
    X, Y, Z = S.abs(-3, 0, 3)
    SX, SY, SZ = S.abs(-5, 0, 3)
    SPX, SPY, SPZ = S.abs(8, 0, 8)
    aa = U(ast)
    items = [(f"run loot give {b} loot minecraft:blocks/diamond_block", "result"),
             (f"run loot give {b} loot minecraft:no_such_table", "result"),
             (f"run loot give {b} mine {SX} {SY} {SZ} mainhand", "result"),
             (f"run loot give {b} kill {aa}", "result"),
             (f"run loot give {b} fish minecraft:gameplay/fishing {SX} {SY} {SZ} mainhand", "result"),
             (f"run loot give {b} fish minecraft:gameplay/fishing {SX} {SY} {SZ}", "result"),
             (f"run loot insert {X} {Y} {Z} loot minecraft:blocks/diamond_block", "result"),
             (f"run loot insert {X} {Y} {Z} kill {aa}", "result"),
             (f"run loot insert {X + 6} {Y} {Z} loot minecraft:blocks/diamond_block", "result"),
             (f"run loot replace entity {b} hotbar.4 loot minecraft:blocks/diamond_block", "result"),
             (f"run loot replace entity {b} hotbar.5 3 loot minecraft:blocks/diamond_block", "result"),
             (f"run loot replace entity {b} no.such.slot loot minecraft:blocks/diamond_block", "result"),
             (f"run loot replace block {X} {Y} {Z} container.5 2 loot minecraft:blocks/diamond_block", "result"),
             (f"run loot replace block {X} {Y} {Z} container.40 loot minecraft:blocks/diamond_block", "result"),
             (f"run loot spawn {SPX} {SPY} {SPZ} loot minecraft:blocks/diamond_block", "result"),
             (f"run loot spawn {SPX} {SPY} {SPZ} fish minecraft:gameplay/fishing {SX} {SY} {SZ} mainhand", "result"),
             (f"run loot spawn {SPX} {SPY} {SPZ} loot minecraft:archaeology/desert_pyramid", "result"),
             (f"run loot spawn {SPX} {SPY} {SPZ} loot minecraft:gameplay/piglin_bartering", "result"),
             (f"run loot spawn {SPX} {SPY} {SPZ} loot minecraft:gameplay/sniffer_digging", "result"),
             (f"run loot spawn {SPX} {SPY} {SPZ} loot minecraft:gameplay/hero_of_the_village/armorer_gift", "result"),
             (f"run loot spawn {SPX} {SPY} {SPZ} loot minecraft:gameplay/cat_morning_gift", "result"),
             (f"run execute if items block {X} {Y} {Z} container.* minecraft:diamond_block", "success"),
             (f"run execute if entity @e[type=item,x={SPX},y={SPY},z={SPZ},distance=..2,nbt={{Item:{{id:\"minecraft:diamond_block\"}}}}]", "success")]
    run_all(S, items, 4, P)
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", mode="final")


# ------------------------------------------------------------------------------------------------ CMD-03
def cmd03_sort_random_limit(S):
    """CMD-03f/CMD-03g: `sort=random` and global selector counts: with six tagged zombies, five tagged husks and a bot the stored count of
    `@e[tag=...,sort=random,limit=N]` for N = 1, 2, 5, 6, 20, the count with `type=`/`type=!`, `@r` and `@r[type=!player]` (limit 1),
    `sort=random` with `distance=`, `@e[tag=..,sort=arbitrary]`, `@e[tag=..,limit=3,sort=furthest|nearest]` counts and the number of
    entities visited by `execute as @e[tag=...,sort=random]`: counts only (which entities is a random draw, D1)."""
    S.rules(**RULES)
    S.bot("Cs", 0.5, 0, 0.5)
    for i in range(6):
        S.summon("zombie", -5.5 + 2 * i, 0, 3.5, NOAI + ',Tags:["l3r"]')
    for i in range(5):
        S.summon("husk", -4.5 + 2 * i, 0, 5.5, NOAI + ',Tags:["l3r"]')
    c = "if entity @e[tag=l3r%s]"
    items = [(c % ",sort=random,limit=1", "result"), (c % ",sort=random,limit=2", "result"), (c % ",sort=random,limit=5", "result"),
             (c % ",sort=random,limit=6", "result"), (c % ",sort=random,limit=20", "result"),
             (c % ",type=zombie,sort=random,limit=4", "result"), (c % ",type=!zombie,sort=random", "result"),
             (c % ",type=husk,sort=random,limit=9", "result"), (c % ",sort=arbitrary", "result"),
             (c % ",limit=3,sort=furthest", "result"), (c % ",limit=3,sort=nearest", "result"),
             (c % ",distance=..4,sort=random", "result"), (c % ",distance=4..,sort=random,limit=2", "result"),
             ("if entity @r", "result"), ("if entity @r[type=!player,tag=l3r]", "result"),
             ("if entity @r[type=zombie,tag=l3r,limit=3]", "result"), ("if entity @e[tag=l3r,limit=0]", "result"),
             ("if entity @a[sort=random,limit=2]", "result"), ("if entity @e[type=player,sort=random]", "result"),
             ("as @e[tag=l3r,sort=random] run say", "result"), ("as @e[tag=l3r,sort=random,limit=4] if entity @s", "result"),
             ("if entity @e[tag=l3r,type=minecraft:zombie,type=minecraft:husk]", "result"), ("if entity @e[tag=l3r,tag=!l3r]", "result")]
    run_all(S, items, 3, P)


def cmd03_player_options(S):
    """CMD-03h: player-only selector options: `gamemode` (also negated), `level` ranges, `advancements` with a criterion form and
    `=false`, `nbt` forms on players (`foodLevel`, `Inventory` item match, `SelectedItemSlot`), `scores`, `team`, `x_rotation` /
    `y_rotation` ranges, `distance` and `@p`/`@a` with `limit`/`sort` over three bots (survival, creative, adventure): the stored counts."""
    S.rules(**RULES)
    a = S.bot("Pa", 0.5, 0, 0.5, yaw=0, pitch=10)
    b = S.bot("Pb", 3.5, 0, 0.5, gamemode="creative", yaw=90, pitch=-20)
    c = S.bot("Pc", 6.5, 0, 0.5, gamemode="adventure", yaw=180, pitch=0)
    give(S, a, "hotbar.1", "diamond 3")
    S.cmd("xp set {bot:Pa} 5 levels", tick=2)
    S.cmd("xp set {bot:Pc} 12 levels", tick=2)
    S.cmd("advancement grant {bot:Pa} only minecraft:story/mine_stone", tick=2)
    S.cmd("scoreboard objectives add l3s dummy", tick=1)
    S.cmd("scoreboard players set {bot:Pb} l3s 4", tick=2)
    S.cmd("team add l3t", tick=1)
    S.cmd("team join l3t {bot:Pc}", tick=2)
    items = [("if entity @a[gamemode=creative]", "result"), ("if entity @a[gamemode=!survival]", "result"),
             ("if entity @a[gamemode=adventure,level=10..]", "result"), ("if entity @a[level=..5]", "result"),
             ("if entity @a[level=5]", "result"), ("if entity @a[advancements={minecraft:story/mine_stone=true}]", "result"),
             ("if entity @a[advancements={minecraft:story/mine_stone=false}]", "result"),
             ("if entity @a[advancements={minecraft:story/mine_stone={nope=true}}]", "result"),
             ("if entity @a[nbt={foodLevel:20}]", "result"), ("if entity @a[nbt={Inventory:[{id:\"minecraft:diamond\"}]}]", "result"),
             ("if entity @a[nbt={SelectedItemSlot:0}]", "result"), ("if entity @a[nbt=!{foodLevel:20}]", "result"),
             ("if entity @a[scores={l3s=3..5}]", "result"), ("if entity @a[scores={l3s=..3}]", "result"), ("if entity @a[team=l3t]", "result"),
             ("if entity @a[team=!l3t]", "result"), ("if entity @a[team=]", "result"), ("if entity @a[x_rotation=-30..0]", "result"),
             ("if entity @a[y_rotation=80..100]", "result"), ("if entity @a[distance=..2]", "result"), ("if entity @p[distance=..4]", "result"),
             ("if entity @a[sort=furthest,limit=1,gamemode=survival]", "result"), ("if entity @a[name=Pa%d]" % S.idx, "result"),
             ("if entity @a[type=player,limit=2,sort=nearest]", "result"), ("if entity @a[gamemode=spectator]", "result")]
    run_all(S, items, 4, P)
    for bot in (a, b, c):
        S.record(bot, "playerGameType", "XpLevel", mode="final")
    S.cmd("team remove l3t", tick=40)
    S.cmd("scoreboard objectives remove l3s", tick=40)


# ------------------------------------------------------------------------------------------------ CMD-04
def cmd04_execute_geometry(S):
    """CMD-04: `/execute` contexts that move a NoAI armor stand: positioned absolute/relative/`as`/`over`, rotated absolute and `as`,
    local `^ ^ ^` coordinates under rotation, facing a position and an entity (eyes/feet), align xyz/xz, anchored eyes/feet, `in` the
    overworld, `on vehicle|passengers|origin|attacker` and `summon`: each command `tp`s one stand to the resulting position
    (`~ ~ ~` or `^ ^ ^` of the context). Every stand's Pos and Rotation at the end."""
    S.rules(**RULES)
    bot = S.bot("Cg", 0.5, 0, 0.5, yaw=0, pitch=0)
    ref = S.summon("pig", 4.5, 0, 6.5, NOAI + ",Rotation:[45f,10f]")
    cow = S.summon("cow", -4.5, 0, 6.5, NOAI)
    mount = S.summon("pig", 8.5, 0, 6.5, NOAI + ",Passengers:[{id:\"minecraft:chicken\",NoAI:1b,PersistenceRequired:1b,Silent:1b}]")
    cases = [
        "positioned %d %d %d" % S.abs(1, 3, 5), "positioned ~2 ~ ~-1", "positioned as %s" % U(ref), "positioned over world_surface",
        "rotated 90 0 positioned ^ ^ ^3", "rotated 135 45 positioned ^1 ^2 ^3", "rotated as %s positioned ^ ^ ^2" % U(ref),
        "facing %d %d %d positioned ^ ^ ^2" % S.abs(10, 5, 10), "facing entity %s eyes positioned ^ ^ ^2" % U(cow), "facing entity %s feet positioned ^ ^ ^2" % U(cow),
        "align xyz", "align xz positioned ~1.7 ~1.7 ~1.7", "align y positioned ~1.7 ~1.7 ~1.7", "anchored eyes positioned ^ ^ ^1",
        "anchored feet positioned ^ ^ ^1", "in minecraft:overworld positioned %d %d %d" % S.abs(3, 4, 5),
        "as %s at @s" % U(ref), "as %s at @s anchored eyes positioned ^ ^ ^2" % U(ref), "as %s at @s rotated as @s positioned ^ ^1 ^" % U(cow),
        "on vehicle", "as %s on passengers" % U(mount), "positioned %d %d %d rotated 0 0 facing %d %d %d positioned ^ ^ ^5" % (*S.abs(0, 0, 0), *S.abs(5, 0, 5)),
        "align xyz positioned ~0.5 ~0.5 ~0.5 rotated 180 90 positioned ^ ^ ^2"]
    stands = []
    for i, c in enumerate(cases):
        st = S.summon("armor_stand", -7.5 + 0.9 * i, 0, 9.5 + (i // 17), NOAI + ",Marker:1b,NoGravity:1b,Invisible:1b")
        stands.append(st)
        S.cmd(P + "execute %s run tp %s ~ ~ ~ facing ^ ^ ^1" % (c, U(st)), tick=3 + i)
        S.record(st, "Pos", "Rotation", mode="final")
    S.cmd(P + "execute positioned ~1 ~ ~ summon armor_stand run data merge entity @s {Tags:[\"l3x\"],NoGravity:1b}", tick=3 + len(cases))
    q = S.summon("zombie", 0.5, 0, 12.5, NOAI + ",Invulnerable:1b")
    store(S, q, 5 + len(cases), "if entity @e[type=armor_stand,tag=l3x]", "result", P)


def cmd04_anchor_probe(S):
    """CMD-04: `tp <entity> ~ ~ ~ facing ^ ^ ^1` under `as <pig> at @s anchored eyes`: marker and normal armor stands, a pig and a cow as the
    teleported entity, with and without `positioned ^ ^ ^2`, local and relative facing coordinates (the look origin and the look target
    both depend on eye heights); every entity's Pos and Rotation at the end."""
    S.rules(**RULES)
    S.bot("Cq", 0.5, 0, 0.5, yaw=0, pitch=0)
    ref = S.summon("pig", 4.5, 0, 6.5, NOAI + ",Rotation:[45f,10f]")
    mk, nm_, pg, cw = ("Marker:1b,NoGravity:1b,Invisible:1b", "NoGravity:1b,Invisible:1b", "", "")
    cases = [("anchored eyes positioned ^ ^ ^2", "^ ^ ^1", "armor_stand", mk), ("anchored eyes positioned ^ ^ ^2", "^ ^ ^1", "armor_stand", nm_),
             ("anchored eyes", "^ ^ ^1", "armor_stand", mk), ("anchored eyes", "~ ~ ~1", "armor_stand", mk), ("", "^ ^ ^1", "armor_stand", mk),
             ("anchored eyes positioned ^ ^ ^2", "^ ^ ^1", "pig", ""), ("anchored eyes positioned ^ ^ ^2", "^ ^ ^1", "cow", ""),
             ("anchored eyes positioned ^ ^ ^2", "~ ~ ~", "armor_stand", mk), ("anchored eyes positioned ^ ^1 ^2", "^ ^ ^1", "armor_stand", mk)]
    for i, (ctx, face, et, nbt) in enumerate(cases):
        e = S.summon(et, -7.5 + 1.5 * i, 0, 9.5, NOAI + ("," + nbt if nbt else ""))
        S.cmd(P + "execute as %s at @s %s run tp %s ~ ~ ~ facing %s" % (U(ref), ctx, U(e), face), tick=3 + i)
        S.record(e, "Pos", "Rotation", mode="final")


def cmd04_fork_limit_stopwatch(S):
    """CMD-04: the fork limit of `execute as` (`max_command_forks` 3: eight tagged zombies, how many run the command) and the nested
    fork products (`as ... as ...`), `execute if|unless stopwatch` (a freshly created stopwatch in a time range that always holds and one
    that never does, an unknown stopwatch, after `stopwatch remove`) and the stored success/result values."""
    S.rules(**{**RULES, "max_command_forks": 3})
    S.bot("Cf", 0.5, 0, 0.5)
    for i in range(8):
        S.summon("zombie", -5.5 + i, 0, 9.5, NOAI + ',Invulnerable:1b,Tags:["l3f"]')
    ps = probes(S, 12)
    store(S, ps[11], 3, "run gamerule max_command_forks")
    S.cmd("scoreboard objectives add l3f dummy", tick=2)
    S.cmd("scoreboard players set #n l3f 0", tick=2)
    S.cmd("execute as @e[type=zombie,tag=l3f] run scoreboard players add #n l3f 1", tick=4)
    store(S, ps[0], 5, "run scoreboard players get #n l3f")
    S.cmd("scoreboard players set #m l3f 0", tick=6)
    S.cmd("execute as @e[type=zombie,tag=l3f] as @e[type=zombie,tag=l3f] run scoreboard players add #m l3f 1", tick=7)
    store(S, ps[1], 8, "run scoreboard players get #m l3f")
    store(S, ps[2], 9, "as @e[type=zombie,tag=l3f] run say forks", "result")
    S.cmd("stopwatch create l3:sw", tick=10)
    for i, (expr, how) in enumerate((("if stopwatch l3:sw 0..1000", "success"), ("if stopwatch l3:sw 100000..", "success"), ("unless stopwatch l3:sw 100000..", "success"),
                                     ("if stopwatch l3:nope 0..", "success"), ("run stopwatch query l3:sw", "success"), ("run stopwatch restart l3:sw", "success"),
                                     ("run stopwatch create l3:sw", "success"))):
        store(S, ps[3 + i], 12 + i, expr, how)
    S.cmd("stopwatch remove l3:sw", tick=20)
    store(S, ps[10], 22, "if stopwatch l3:sw 0..", "success")


def cmd04_execute_conditions(S):
    """CMD-04: `/execute if|unless` conditions and `store`: block (state/tag/nbt), blocks (all/masked), biome, dimension, loaded, entity,
    data (entity/block/storage), score (all comparison forms and `matches`), predicate, items (slot ranges), function and stopwatch-free
    forms, `store result|success` into a score, the bossbar-free `data` target and a nested `run`, each stored in a probe, plus the
    result value of `execute ... run function` with `return`. Counts and result values per command."""
    S.rules(**RULES)
    bot = S.bot("Ck", 0.5, 0, 0.5)
    S.block(2, 0, 3, 'chest[facing=north]{Items:[{Slot:0b,id:"minecraft:apple",count:3},{Slot:5b,id:"minecraft:stone",count:9}]}')
    S.block(3, 0, 3, "oak_log[axis=y]")
    S.block(4, 0, 3, "oak_log[axis=y]")
    z = S.summon("zombie", -3.5, 0, 3.5, NOAI + ",Health:12f")
    give(S, bot, "hotbar.0", "diamond_sword[damage=7]")
    give(S, bot, "hotbar.1", "stone 12")
    S.cmd("scoreboard objectives add l3c dummy", tick=1)
    S.cmd("scoreboard players set #a l3c 5", tick=1)
    S.cmd("scoreboard players set #b l3c 9", tick=1)
    S.cmd("data modify storage parity:l3 v set value {n:4,list:[1,2,3],s:\"x\"}", tick=1)
    b = "{bot:Ck}"
    items = [("if block ~2 ~ ~3 minecraft:chest", "result"), ("if block ~2 ~ ~3 minecraft:chest[facing=north]", "result"),
             ("if block ~2 ~ ~3 minecraft:chest[facing=south]", "result"), ("if block ~3 ~ ~3 #minecraft:logs", "result"),
             ('if block ~2 ~ ~3 minecraft:chest{Items:[{id:"minecraft:apple"}]}', "result"),
             ("if blocks ~3 ~ ~3 ~3 ~ ~3 ~4 ~ ~3 all", "result"), ("if blocks ~3 ~ ~3 ~3 ~ ~3 ~2 ~ ~3 masked", "result"),
             ("unless blocks ~3 ~ ~3 ~3 ~ ~3 ~2 ~ ~3 all", "result"),
             ("if biome ~ ~ ~ #minecraft:is_overworld", "result"), ("if dimension minecraft:overworld", "result"),
             ("if dimension minecraft:the_nether", "result"), ("if loaded ~ ~ ~", "result"), ("if loaded ~ ~500 ~", "result"),
             ("if entity @e[type=zombie,distance=..8]", "result"),
             ("if data entity %s Health" % U(z), "result"), ("if data entity %s {Health:12.0f}" % U(z), "result"),
             ("if data block ~2 ~ ~3 Items[1]", "result"), ("if data storage parity:l3 v.list[2]", "result"),
             ("if data storage parity:l3 v.list[3]", "result"), ("if score #a l3c = #b l3c", "result"), ("if score #a l3c < #b l3c", "result"),
             ("if score #a l3c >= #b l3c", "result"), ("if score #a l3c matches 3..7", "result"), ("if score #a l3c matches ..4", "result"),
             ("if score #zz l3c matches 0", "result"),
             ("if items entity %s weapon.mainhand minecraft:diamond_sword" % b, "result"),
             ("if items entity %s hotbar.* minecraft:stone" % b, "result"),
             ("if items block ~2 ~ ~3 container.* minecraft:apple", "result"),
             ("if items entity %s weapon.mainhand *[minecraft:damage=7]" % b, "result"),
             ("unless entity @e[type=pig,distance=..8]", "result"), ("if predicate minecraft:test", "result"),
             ("store result score #r l3c run scoreboard players get #b l3c", "result"),
             ("run scoreboard players get #r l3c", "result"),
             ("store success score #s l3c if entity @e[type=pig,distance=..8]", "result"),
             ("run scoreboard players get #s l3c", "result"),
             ("store result storage parity:l3 w int 3 run data get storage parity:l3 v.n", "result"),
             ("run data get storage parity:l3 w", "result"),
             ("as @e[type=zombie,distance=..8] if entity @s[nbt={Health:12.0f}]", "result")]
    run_all(S, items, 4, P)
    S.cmd("scoreboard objectives remove l3c", tick=60)
    S.record(z, "Health", mode="final")


# ------------------------------------------------------------------------------------------------ CMD-05
FUNCS = {
    "data/parity/function/inc.mcfunction": "scoreboard players add #c l3f 1\n",
    "data/parity/function/ret.mcfunction": "scoreboard players add #c l3f 10\nreturn 7\n",
    "data/parity/function/macro.mcfunction": "$scoreboard players set #m l3f $(a)\n",
    "data/parity/function/nest.mcfunction": "function parity:inc\nfunction parity:inc\nreturn run function parity:ret\n",
    "data/parity/function/load.mcfunction": "scoreboard objectives add l3f dummy\nscoreboard players set #l l3f 1\n",
    "data/minecraft/tags/function/load.json": json.dumps({"values": ["parity:load"]}),
}
DATAPACKS = {"l3cmd": {"pack.mcmeta": json.dumps({"pack": {"description": "l3cmd", "min_format": 121, "max_format": 121}}), **FUNCS}}


def cmd05_function_schedule(S):
    """CMD-05, GAME-04: functions, function tags (`#load`) and scheduling with a data pack: `/function` plain, with macro arguments (compound and storage), a nested
    function with `return run`, the `return` value stored through `execute store`, `/schedule function` (ticks, absolute-time `replace`
    and `append`, a later one for the same id replacing an earlier one, `schedule clear`), a load-tag function that ran at load, and
    `/function` with an unknown id. The score `#c` after each step is read at fixed ticks into probes (a delayed function
    fires exactly `delay` ticks after its schedule)."""
    S.rules(**RULES)
    S.bot("Cf", 0.5, 0, 0.5)
    S.cmd("scoreboard players set #c l3f 0", tick=1)
    get = "run scoreboard players get #c l3f"
    ps = probes(S, 22)
    n = [0]

    def at(t, expr, how="result"):
        store(S, ps[n[0]], t, expr, how, P)
        n[0] += 1
    at(2, "run scoreboard players get #l l3f")
    S.cmd("function parity:inc", tick=3)
    at(4, get)
    at(5, "run function parity:ret")
    at(6, get)
    S.cmd("function parity:macro {a:42}", tick=7)
    at(8, "run scoreboard players get #m l3f")
    S.cmd('data modify storage parity:l3 args set value {a:17}', tick=8)
    S.cmd("function parity:macro with storage parity:l3 args", tick=9)
    at(10, "run scoreboard players get #m l3f")
    at(11, "run function parity:nest")
    at(12, get)
    S.cmd("scoreboard players set #c l3f 0", tick=13)
    S.cmd("schedule function parity:inc 5t", tick=14)
    at(17, get)
    at(20, get)
    S.cmd("schedule function parity:inc 5t replace", tick=21)
    S.cmd("schedule function parity:inc 5t replace", tick=22)
    at(28, get)
    S.cmd("schedule function parity:inc 4t append", tick=29)
    S.cmd("schedule function parity:inc 4t append", tick=29)
    at(32, get)
    at(34, get)
    S.cmd("schedule function parity:inc 3t", tick=35)
    S.cmd("schedule clear parity:inc", tick=36)
    at(40, get)
    at(41, "run function parity:missing", "success")
    at(42, "run schedule clear parity:inc")
    at(43, "run schedule clear parity:nothing_scheduled")
    at(44, "run schedule function parity:inc 0t")
    at(46, get)
    S.cmd("scoreboard objectives remove l3f", tick=60)


# ------------------------------------------------------------------------------------------------ CMD-06
def cmd06_scoreboard_team_bossbar(S):
    """CMD-06: scoreboard, team, bossbar, trigger and message commands: every `scoreboard players operation` operator
    (`+= -= *= /= %= = < > ><`) with division by zero, `players add/remove/set/reset/enable/get/list`, objective add/modify
    (display name, render type, number format) and `setdisplay`, `team add/join/leave/modify` (color, friendlyFire, prefix) with counts
    read through `@e[team=...]`, `bossbar add/set/get/remove` (value, max, visible, players, color), a trigger set by the bot itself through a `chat_command` (`trigger l3t add 3`, `set 9`, `add 1` after `enable`), `random value/roll` over a one-value range and `list`. Results in probes; the
    bot's titles (`/title` title/subtitle/actionbar/times/clear/reset) and chat packets compared as exact bytes."""
    S.rules(**RULES)
    bot = S.bot("Cb", 0.5, 0, 0.5)
    b = "{bot:Cb}"
    S.cmd("scoreboard objectives add l3a dummy", tick=1)
    S.cmd("scoreboard objectives add l3t trigger", tick=1)
    S.cmd("scoreboard players set #x l3a 17", tick=2)
    S.cmd("scoreboard players set #y l3a 5", tick=2)
    S.cmd("scoreboard players set #z l3a 0", tick=2)
    ops = ["+=", "-=", "*=", "/=", "%=", "=", "<", ">", "><"]
    items = []
    for o in ops:
        items.append((f"run scoreboard players operation #x l3a {o} #y l3a", "result"))
        items.append(("run scoreboard players get #x l3a", "result"))
        items.append(("run scoreboard players set #x l3a 17", "result"))
    items += [("run scoreboard players operation #x l3a /= #z l3a", "result"), ("run scoreboard players operation #x l3a %= #z l3a", "result"),
              ("run scoreboard players add #y l3a 3", "result"), ("run scoreboard players remove #y l3a 20", "result"),
              ("run scoreboard players reset #y l3a", "result"), ("run scoreboard players get #y l3a", "result"),
              (f"run scoreboard players enable {b} l3t", "result"), (f"run scoreboard players get {b} l3t", "result"),
              ("run scoreboard players list #x", "result"),
              ("run scoreboard objectives modify l3a displayname {\"text\":\"L3\"}", "result"),
              ("run scoreboard objectives modify l3a rendertype hearts", "result"),
              ("run scoreboard objectives modify l3a numberformat fixed {\"text\":\"n\"}", "result"),
              ("run scoreboard objectives setdisplay sidebar l3a", "result"), ("run scoreboard objectives setdisplay sidebar", "result"),
              ("run scoreboard objectives add l3a dummy", "result"), ("run scoreboard players set #w nope 1", "result"),
              ("run team add l3r", "result"), ("run team add l3r", "result"), (f"run team join l3r {b}", "result"),
              ("run team modify l3r color red", "result"), ("run team modify l3r friendlyFire false", "result"),
              ("run team modify l3r prefix {\"text\":\"[L3]\"}", "result"), ("if entity @a[team=l3r]", "result"),
              (f"run team leave {b}", "result"), ("run team leave @e[type=zombie,limit=1]", "result"), ("run team list l3r", "result"),
              ("run bossbar add parity:l3 \"Boss\"", "result"), ("run bossbar add parity:l3 \"Boss\"", "result"),
              ("run bossbar set parity:l3 max 40", "result"), ("run bossbar set parity:l3 value 25", "result"),
              ("run bossbar get parity:l3 value", "result"), ("run bossbar get parity:l3 max", "result"),
              ("run bossbar get parity:l3 visible", "result"), ("run bossbar set parity:l3 color blue", "result"),
              (f"run bossbar set parity:l3 players {b}", "result"), ("run bossbar get parity:l3 players", "result"),
              ("run bossbar remove parity:l3", "result"), ("run bossbar remove parity:l3", "result"),
              ("run random value 3..3", "result"), ("run random roll 4..4", "result"), ("run random value 5..4", "result"),
              ("run list", "result")]
    import os as _os
    _lo, _hi = (int(x) for x in _os.environ.get("CMD06_SLICE", "0:9999").split(":"))
    items = items[_lo:_hi]
    ps = probes(S, len(items) + 4)
    for i, (expr, how) in enumerate(items):
        store(S, ps[i], 3 + i, expr, how, P)
    t = 3 + len(items) + 2
    S.at(t, lambda T: T.bot(bot).send("chat_command", __import__("proto").W().string("trigger l3t add 3").bytes()))
    store(S, ps[len(items)], t + 3, f"run scoreboard players get {b} l3t", "result", P)
    S.at(t + 4, lambda T: T.bot(bot).send("chat_command", __import__("proto").W().string("trigger l3t set 9").bytes()))
    store(S, ps[len(items) + 1], t + 7, f"run scoreboard players get {b} l3t", "result", P)
    S.at(t + 8, lambda T: T.bot(bot).send("chat_command", __import__("proto").W().string("trigger l3t add 1").bytes()))
    store(S, ps[len(items) + 2], t + 11, f"run scoreboard players get {b} l3t", "result", P)
    for k, c in enumerate(['title {bot:Cb} times 5 20 5', 'title {bot:Cb} title {"text":"T","color":"gold"}',
                           'title {bot:Cb} subtitle {"text":"S"}', 'title {bot:Cb} actionbar {"text":"A"}', 'title {bot:Cb} clear',
                           'title {bot:Cb} reset', 'say hello', 'tellraw {bot:Cb} {"text":"raw"}']):
        S.cmd(c, tick=t + 14 + k)
    S.cmd("scoreboard objectives remove l3a", tick=t + 26)
    S.cmd("scoreboard objectives remove l3t", tick=t + 26)
    S.cmd("team remove l3r", tick=t + 26)
    S.watch(bot, None, events=("set_title_text", "set_subtitle_text", "set_titles_animation", "clear_titles", "set_action_bar_text",
                               "system_chat", "disguised_chat"),
            event_known=[("set_title_text", "D60: a styled component's NBT keys go on the wire in another order (`color` before `text` in vanilla's hash order); the client reads the same component"),
                         ("set_subtitle_text", "D60: same NBT key order of a styled component"),
                         ("set_action_bar_text", "D60: same NBT key order of a styled component"),
                         ("commands.trigger.failed", "D60: a command error is wrapped as `{text:'', extra:[..], color:red}` by vanilla and sent as the translatable itself by Pumpkin (same rendering)")])


# ------------------------------------------------------------------------------------------------ CMD-07
def cmd07_admin_commands(S):
    """CMD-07: game administration commands: `/gamemode` for a selector with several targets, `/xp` (levels/points, add, set beyond the
    range, query), `/recipe give|take` (single, `*`, unknown), `/advancement grant|revoke` (only/from/until/through/everything,
    unknown id), `/difficulty` query and setting to the current value, `/gamerule` query forms, `/time` query forms, `/spawnpoint`,
    `/worldborder get`, `/defaultgamemode`-free: each result stored in a probe, then the players' gamemode, xp, recipe book
    and advancement data compared (bot NBT `playerGameType`, `XpLevel`, `XpTotal`, `recipeBook`)."""
    S.rules(**RULES)
    a = S.bot("Aa", 0.5, 0, 0.5)
    b = S.bot("Ab", 3.5, 0, 0.5)
    A, B = "{bot:Aa}", "{bot:Ab}"
    X, Y, Z = S.abs(5, 0, 2)
    items = [(f"run gamemode creative {A}", "result"), (f"run gamemode creative {A}", "result"), (f"run gamemode survival @a[name=Aa{S.idx}]", "result"),
             (f"run gamemode spectator {B}", "result"), (f"run gamemode adventure {B}", "result"), ("run gamemode survival @a[distance=..20]", "result"),
             (f"run xp set {A} 12 levels", "result"), (f"run xp add {A} 5 points", "result"), (f"run xp query {A} levels", "result"),
             (f"run xp query {A} points", "result"), (f"run xp add {A} -3 levels", "result"), (f"run xp set {A} 99999 levels", "result"),
             (f"run xp set {A} -1 levels", "result"), (f"run xp set {A} 2 levels", "result"),
             (f"run recipe give {A} minecraft:crafting_table", "result"), (f"run recipe give {A} minecraft:crafting_table", "result"),
             (f"run recipe give {A} *", "result"), (f"run recipe take {A} minecraft:crafting_table", "result"), (f"run recipe take {A} *", "result"),
             (f"run recipe give {A} minecraft:nonexistent", "result"),
             (f"run advancement grant {A} only minecraft:story/mine_stone", "result"), (f"run advancement grant {A} only minecraft:story/mine_stone", "result"),
             (f"run advancement grant {A} from minecraft:story/root", "result"), (f"run advancement grant {A} until minecraft:story/mine_stone", "result"),
             (f"run advancement revoke {A} through minecraft:story/mine_stone", "result"), (f"run advancement revoke {A} everything", "result"),
             (f"run advancement grant {A} only minecraft:nonexistent", "result"), (f"run advancement grant {A} everything", "result"),
             ("run difficulty", "result"), ("run difficulty normal", "result"), ("run gamerule keep_inventory", "result"),
             ("run gamerule players_sleeping_percentage", "result"), ("run gamerule respawn_radius", "result"), ("run time query daytime", "result"),
             ("run time query gametime", "success"), ("run time query day", "result"), (f"run spawnpoint {A} {X} {Y} {Z}", "result"),
             (f"run spawnpoint {B}", "result"), ("run worldborder get", "result")]
    run_all(S, items, 3, P)
    for bot in (a, b):
        S.record(bot, "playerGameType", "XpLevel", "XpTotal", "XpP", "recipeBook", "SpawnX", "SpawnZ", mode="final")
    S.cmd("advancement revoke @a everything", tick=len(items) + 6)


def cmd07_recipe_book_all(S):
    """CMD-07: the recipe book after `/recipe give <bot> *` (the whole set of recipe ids the vanilla recipe manager hands out) and after
    taking one recipe back; the unordered `recipeBook.recipes` list of the bot's NBT is compared as a set."""
    S.rules(**RULES)
    bot = S.bot("Rb", 0.5, 0, 0.5)
    S.cmd("recipe give {bot:Rb} *", tick=3)
    S.cmd("recipe take {bot:Rb} minecraft:crafting_table", tick=8)
    S.record(bot, "recipeBook", mode="final")


# ------------------------------------------------------------------------------------------------ CMD-08
def cmd08_player_management(S):
    """CMD-08: player management from the console: `/op` and `/deop` on a bot (permission level entity event: `entity_event` 24..28),
    `/list`, `/list uuids`, `/ban` and `/pardon` of an offline name (lowercase name, D26 rule not exercised), `/ban-ip` / `/pardon-ip` of a
    documentation address, `/banlist` forms, `/save-off`, `/save-on`, `/setidletimeout` query-free forms, `/version`, `/help` and
    `/me` / `/say`: results in probes (and an observer's entity events / chat packets). `kick` and `whitelist` change the roster of the
    shared run and are covered by `server_ops`."""
    S.rules(**RULES)
    a = S.bot("Pm", 0.5, 0, 0.5)
    b = "{bot:Pm}"
    items = [(f"run op {b}", "result"), (f"run op {b}", "result"), (f"run deop {b}", "result"), (f"run deop {b}", "result"),
             ("run list", "result"), ("run list uuids", "result"), ("run ban ParityGhostL3 test reason", "result"),
             ("run ban ParityGhostL3 again", "result"), ("run banlist players", "result"), ("run pardon ParityGhostL3", "result"),
             ("run pardon ParityGhostL3", "result"), ("run ban-ip 192.0.2.77 test", "result"), ("run ban-ip 192.0.2.77", "result"),
             ("run banlist ips", "result"), ("run banlist", "result"), ("run pardon-ip 192.0.2.77", "result"), ("run pardon-ip 192.0.2.77", "result"),
             ("run ban-ip notanaddress", "result"), ("run save-off", "result"), ("run save-off", "result"), ("run save-on", "result"),
             ("run save-on", "result"), ("run version", "result"), ("run help", "success"), ("run help gamemode", "result"),
             ("run help notacommand", "result"), ("run say hi", "result"), ("run me waves", "result"), ("run msg @e[type=zombie] hello", "result"),
             (f"run msg {b} hello", "result")]
    run_all(S, items, 3, P)
    S.watch(a, None, events=("entity_event", "system_chat", "disguised_chat"),
            event_known=[("commands.tick.step.success", "D58: vanilla's harness driver steps the game with console `tick step` commands whose feedback the opped bot receives; the Pumpkin probe steps internally"),
                         ('"entity": "cow@', "D1: natural animal spawns and their deaths in the shared flat world are random draws")])


def cmd07_defaultgamemode_waypoint_datapack(S):
    """GAME-03, CMD-07: `/defaultgamemode` (set, unchanged, invalid), `/seed`, `/datapack list|enable|disable` (listings and error forms; no pack is
    disabled), `/waypoint list` and `/waypoint modify` (color, hex, style, reset) on a waypoint-carrying probe and `/time set|add|query`
    forms: the stored result of every command and the final state of the probe's waypoint data."""
    S.rules(**RULES)
    S.bot("Wd", 0.5, 0, 0.5)
    wp = S.summon("zombie", 0.5, 0, 4.5, NOAI + ",Invulnerable:1b,Tags:[\"l3wp\"]")
    items = [("run defaultgamemode creative", "result"), ("run defaultgamemode creative", "result"), ("run defaultgamemode survival", "result"),
             ("run defaultgamemode no_such_mode", "result"), ("run seed", "success"),
             ("run datapack list", "result", "D15: Pumpkin lists its own pumpkin-unit-test pack and the feature packs (no feature flags) that vanilla hides"), ("run datapack list enabled", "result", "D15: Pumpkin lists its own pumpkin-unit-test pack and the feature packs (no feature flags) that vanilla hides"), ("run datapack list available", "result", "D15: Pumpkin lists its own pumpkin-unit-test pack and the feature packs (no feature flags) that vanilla hides"),
             ("run datapack enable vanilla", "result"), ("run datapack enable no_such_pack", "result"), ("run datapack disable no_such_pack", "result"),
             ("run waypoint list", "result"),
             ("run waypoint modify @e[tag=l3wp] color red", "result"), ("run waypoint modify @e[tag=l3wp] color hex ff8800", "result"),
             ("run waypoint modify @e[tag=l3wp] color reset", "result"), ("run waypoint modify @e[tag=l3wp] style set minecraft:default", "result"),
             ("run waypoint modify @e[tag=l3wp] style reset", "result"), ("run waypoint modify @e[tag=l3wp] color no_such", "result"),
             ("run waypoint modify @a[name=nobody] color red", "result"),
             ("run time set day", "result"), ("run time set noon", "result"), ("run time set 18000", "result"), ("run time add 5", "result"),
             ("run time query daytime", "result"), ("run time set night", "result"), ("run time set midnight", "result"),
             ("run time add -5", "result"), ("run time set 18000", "result"),
             ("run random value 5..5", "result"), ("run random roll 7..7", "result"), ("run random value 1..0", "result"),
             ("run random value 0..2147483647", "success"), ("run random reset l3:y", "result"), ("run random reset l3:x 7", "result"),
             ("run random reset l3:x 7 0 true", "result"), ("run random value 3..3 l3:x", "result")]
    run_all(S, items, 3, P)
    S.record(wp, "AbsorptionAmount", mode="final")


def cmd08_kick_ban_whitelist_targets(S):
    """CMD-08: player-target forms from the console: `/kick` of a bot (and of nobody, with and without a reason), `/ban` of a bot with a
    reason (the bot is disconnected), `/banlist players`, `/pardon`, `/whitelist add|remove|list|reload|off` of an offline name (repeated
    forms fail) and `/list`: the stored result of each and the presence of the kicked bots. A second bot stays online."""
    S.rules(**RULES)
    S.bot("Ka", 0.5, 0, 0.5)
    S.bot("Kb", 3.5, 0, 0.5)
    S.bot("Kc", -3.5, 0, 0.5)
    items = [("run kick {bot:Ka} bye now", "result"), ("run kick {bot:Ka}", "result"), ("run kick @a[name=nobody]", "result"),
             ("run ban {bot:Kb} banned for test", "result"), ("run ban {bot:Kb}", "result"), ("run banlist players", "result"),
             ("run pardon {bot:Kb}", "result"), ("run pardon {bot:Kb}", "result"),
             ("run whitelist add ParityWlL3", "result"), ("run whitelist add ParityWlL3", "result"), ("run whitelist list", "result"),
             ("run whitelist remove ParityWlL3", "result"), ("run whitelist remove ParityWlL3", "result"), ("run whitelist reload", "result"),
             ("run whitelist off", "result"), ("run whitelist off", "result"), ("run list", "result"),
             ("run execute if entity {bot:Ka}", "success"), ("run execute if entity {bot:Kb}", "success"), ("run execute if entity {bot:Kc}", "success")]
    run_all(S, items, 3, P)


def cmd08_permission_levels(S):
    """CMD-08: per-command permission defaults. A bot without operator rights runs commands of every permission level through `chat_command`
    (`/list`, `/me`, `/msg`, `/help` are open to everyone; `/effect`, `/gamemode`, `/give`, `/op`, `/ban`, `/kick`, `/whitelist`,
    `/save-all`, `/setidletimeout`, `/seed`, `/tp` and `/function` need rights: the answer is the
    unknown-command error). The same list is run once more after the console made the bot an operator and again after `/deop`. The
    received `system_chat` / `disguised_chat` lines and the permission-level `entity_event` are compared per tick."""
    S.rules(**RULES)
    bot = S.bot("Pl", 0.5, 0, 0.5)
    cmds = ["list", "me waves", "help", "list uuids", "effect clear @s", "gamemode creative", "give @s stick", "op @s", "pardon Nobody", "kick Nobody", "seed",
            "whitelist list", "save-all", "setidletimeout 0", "tp @s ~ ~ ~", "function l3cmd:inc", "difficulty",
            "weather clear", "tell Nobody hi"]
    t = 3
    for phase in range(3):
        for c in cmds:
            S.at(t, lambda T, c=c: T.bot(bot).send("chat_command", __import__("proto").W().string(c).bytes()))
            # D136 / vanilla `detectRateSpam`: every command adds 20 to the spam counter (decay 1 per tick) and a non-operator
            # is kicked (`disconnect.spam`) at 200; an operator's commands count too, so a fast operator phase got the bot
            # kicked right after the `/deop`. 21 ticks apart the counter never builds up.
            t += 21
        t += 8
        if phase == 0:
            S.cmd("op {bot:Pl}", tick=t - 1)
        elif phase == 1:
            S.cmd("deop {bot:Pl}", tick=t - 1)
    S.watch(bot, None, events=("system_chat", "disguised_chat", "entity_event"),
            event_known=[("commands.op.success", "D113: Pumpkin always relays console feedback to operators; the vanilla lab server runs with broadcast-console-to-ops=false"),
                         ("commands.deop.success", "D113: Pumpkin always relays console feedback to operators; the vanilla lab server runs with broadcast-console-to-ops=false"),
                         ("commands.tick.step.success", "D58: the vanilla lab server steps its ticks with the console `tick step`, whose feedback reaches an operator bot every tick"),
                         ("commands.list.players", "D128: max player count is configuration (vanilla lab server 50, Pumpkin default 1000)"),
                         ('"content": "/', "D134: vanilla's /help sends one usage line per command; Pumpkin's smart usage still differs for `msg` (no `<message>`), the redirect aliases (`/tell -> msg`), `/trigger` (`[add|set]`) and lists its own `/pumpkin`"),
                         ("<<<", "D134: Pumpkin's /help <page> is one paginated component"),
                         ("commands.seed.success", "D137: the world seed differs per server (each lab server has its own seed)"),
                         ("disguised_chat", "D135: NBT key order of the sender name component")])
    S.ticks_override = t + 4


def cmd08_idle_transfer_publish(S):
    """CMD-08: `/setidletimeout` (query-free set forms: valid, zero, negative, repeated), `/publish` and `/transfer` with a target that matches
    nobody (a bot would be sent away), `/debug` forms, `/perf stop` and `/jfr stop` without a running profile (D5: the profilers are not compared): the stored result / success of each from the console."""
    S.rules(**RULES)
    S.bot("It", 0.5, 0, 0.5)
    items = [("run setidletimeout 5", "result"), ("run setidletimeout 5", "result"), ("run setidletimeout 0", "result"),
             ("run setidletimeout -1", "result"), ("run setidletimeout 0", "result"),
             ("run publish", "success"), ("run publish 25999", "success"), ("run publish 70000", "success"),
             ("run transfer localhost 25566 @a[name=nobody]", "result"), ("run transfer localhost @a[name=nobody]", "result"),
             ("run transfer localhost 0 @a[name=nobody]", "result"), ("run transfer localhost", "success"),
             ("run debug start", "success"), ("run debug stop", "success"), ("run perf stop", "success"), ("run jfr stop", "success")]
    run_all(S, items, 3, P)


# ------------------------------------------------------------------------------------------------ CMD-10
def cmd10_place_templates(S):
    """CMD-10: `/place template` variants of the igloo templates 40 m above the arena: plain, mirrored (`left_right`, `front_back` mirrors),
    rotated (clockwise_90, 180, counterclockwise_90), integrity 0.5 with seed 5 (seeded block removal is deterministic), rotation +
    integrity, an unknown template and `place feature` / `place structure` error forms; the stored count (`fill ... replace snow_block`
    result) of placed snow blocks around each placement and the `locate` results in the generated-nothing flat test world (D3)."""
    S.rules(**RULES)
    S.bot("Cp", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    pl = [("none none 1.0 0", 0), ("none left_right 1.0 0", 1), ("none front_back 1.0 0", 2), ("clockwise_90 none 1.0 0", 3),
          ("180 none 1.0 0", 4), ("counterclockwise_90 none 1.0 0", 5), ("none none 0.5 5", 6), ("clockwise_90 left_right 0.7 11", 7)]
    ps = probes(S, len(pl) * 2 + 6)
    k = 0
    for i, (args, j) in enumerate(pl):
        ox = -12 + 5 * (i % 4)
        oz = 10 + 9 * (i // 4)
        S.cmd(P + "execute positioned ~%d ~8 ~%d run place template minecraft:igloo/top ~ ~ ~ %s" % (ox, oz, args), tick=3 + 3 * i)
        store(S, ps[k], 5 + 3 * i, "run fill ~%d ~7 ~%d ~%d ~16 ~%d minecraft:air replace minecraft:snow_block" % (ox - 3, oz - 3, ox + 8, oz + 8),
              "result", P)
        k += 1
    t = 3 + 3 * len(pl) + 2
    items = [("run place template minecraft:not_there ~ ~8 ~", "success"), ("run place feature minecraft:not_there ~ ~8 ~", "success"),
             ("run place structure minecraft:not_there ~ ~8 ~", "success"), ("run locate biome minecraft:plains", "success"),
             ("run locate structure minecraft:not_there", "success"), ("run locate poi minecraft:not_there", "success")]
    for expr, how in items:
        store(S, ps[k], t, expr, how, P)
        k += 1
        t += 2


# ------------------------------------------------------------------------------------------------ CMD-11
def cmd11_data_text_components(S):
    """CMD-11b/CMD-11c: item component edits and text component printing: armor stand custom names set through `data modify ... set value`
    with a plain string, a styled compound with a font and shadow colour, a translate with fallback, a `nbt` component with `interpret`,
    a `score` component, a nested `extra` list, a hover/click event and a keybind; the SNBT each name reads back as (`CustomName`) is
    compared; an item frame holding a named, enchanted sword edited through `data modify entity ... Item.components` (set, remove, merge a
    compound, append to a list) and an item entity whose stack count and components are merged; all read back through `record`."""
    S.rules(**RULES)
    S.bot("Cd", 0.5, 0, 0.5)
    A = NOAI + ",Marker:1b,Invisible:1b"
    names = ['\'{"text":"plain"}\'', '\'{"text":"f","font":"minecraft:uniform","shadow_color":-1}\'',
             '\'{"translate":"chat.type.text","fallback":"fb","with":["a",{"text":"b"}]}\'',
             '\'{"nbt":"CustomName","entity":"@s","interpret":true}\'', '\'{"score":{"name":"#x","objective":"o"}}\'',
             '\'{"text":"a","extra":["b",{"text":"c","bold":true},["d","e"]]}\'',
             '\'{"text":"h","hover_event":{"action":"show_text","value":"tip"},"click_event":{"action":"open_url","url":"https://example.org"}}\'',
             '\'{"keybind":"key.attack","italic":false,"underlined":true}\'', '\'"just a string"\'', '\'["a","b"]\'']
    stands = []
    for i, n in enumerate(names):
        st = S.summon("armor_stand", -8.5 + 1.6 * i, 0, 4.5, A)
        stands.append(st)
        S.cmd(f"data modify entity {U(st)} CustomName set value {n}", tick=3)
        S.record(st, "CustomName", mode="final")
    fr = S.summon("item_frame", 2.5, 1.0, 8.5, 'Facing:3b,Item:{id:"minecraft:diamond_sword",count:1,components:{"minecraft:custom_name":\'"Orig"\','
                                                 '"minecraft:enchantments":{"minecraft:sharpness":2}}}')
    f = U(fr)
    S.cmd(f'data modify entity {f} Item.components."minecraft:custom_name" set value \'{{"text":"New","italic":false}}\'', tick=5)
    S.cmd(f'data modify entity {f} Item.components."minecraft:enchantments"."minecraft:unbreaking" set value 3', tick=6)
    S.cmd(f'data modify entity {f} Item.components merge value {{"minecraft:lore":[\'"l1"\',\'"l2"\']}}', tick=7)
    S.cmd(f'data modify entity {f} Item.components."minecraft:lore" append value \'"l3"\'', tick=8)
    S.cmd(f'data remove entity {f} Item.components."minecraft:enchantments"."minecraft:sharpness"', tick=9)
    S.cmd(f'data modify entity {f} Item.count set value 1', tick=10)
    S.record(fr, "Item", mode="final")
    it = S.summon("item", 5.5, 0, 8.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s')
    S.cmd('data merge entity %s {Item:{id:"minecraft:stone",count:4,components:{"minecraft:custom_name":\'"Rock"\','
          '"minecraft:rarity":"epic","minecraft:max_stack_size":7}}}' % U(it), tick=5)
    S.cmd(f"data modify entity {U(it)} Item.count set value 70", tick=7)
    S.record(it, "Item", mode="final")


def cmd09d_feedback_texts(S):
    """CMD-09d: the feedback and error TEXT (`system_chat`, compared per tick as exact decoded components) of the everyday commands: `/effect`
    give / clear (with and without the effect, unknown effect), `/give` (amounts, unknown item, bad count), `/clear` (query, count, nothing to
    clear), `/enchant` (valid, too high, incompatible, empty hand), `/xp` add / set / query for points and levels (negative, over max),
    `/title` (title / subtitle / actionbar / times / clear / reset), `/playsound` (unknown sound, no target), `/particle`, `/attribute`
    (get / base get / base set / modifier add / remove), `/tag` (add / remove / list), `/recipe` give / take, `/gamemode`, `/list`,
    `/difficulty`, `/time` query / add and `/weather` run by an operator bot (one `chat_command` per tick) on itself. The commands are chosen
    so no random value reaches the text (no `/playsound` positions, no `/give` of random items)."""
    S.rules(random_tick_speed=7, **RULES)   # an own server run: the console feedback of other scenarios (relayed to operators) must not reach this bot
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Fb", 0.5, 0, 0.5)
    S.cmd("op {bot:Fb}", tick=1)
    give(S, bot, "weapon.mainhand", "diamond_sword", tick=2)
    seq = [
        "effect give @s minecraft:speed 30 1", "effect give @s minecraft:speed 30 1 true", "effect give @s minecraft:no_such_effect",
        "effect give @s minecraft:instant_health 1 1", "effect give @s minecraft:strength infinite 0", "effect clear @s minecraft:speed",
        "effect clear @s minecraft:speed", "effect clear @s", "effect clear @s", "effect give @s minecraft:speed 0",
        "effect give @s minecraft:speed 1000001", "effect give @a[name=nobody] minecraft:speed",
        "give @s minecraft:stick 3", "give @s minecraft:stick", "give @s minecraft:no_such_item", "give @s minecraft:stick 0",
        "give @s minecraft:stick -1", "give @s minecraft:diamond 64", "give @a[name=nobody] minecraft:stick",
        "clear @s minecraft:stick 0", "clear @s minecraft:stick 2", "clear @s minecraft:stick", "clear @s minecraft:stick", "clear @s minecraft:dirt",
        "clear @s minecraft:dirt 0", "clear @a[name=nobody]",
        "enchant @s minecraft:sharpness 3", "enchant @s minecraft:sharpness 7", "enchant @s minecraft:protection", "enchant @s minecraft:no_such",
        "enchant @s minecraft:fire_aspect 2", "enchant @a[name=nobody] minecraft:sharpness",
        "xp add @s 10 points", "xp add @s 3 levels", "xp query @s points", "xp query @s levels", "xp set @s 5 levels", "xp set @s -1 points",
        "xp set @s 0 levels", "xp add @s -5 points", "xp set @s 100000 points", "xp query @s levels", "xp set @s 0 points",
        "title @s title {\"text\":\"Hello\"}", "title @s subtitle {\"text\":\"Sub\"}", "title @s actionbar {\"text\":\"Act\"}",
        "title @s times 5 20 5", "title @s times -1 20 5", "title @s clear", "title @s reset", "title @a[name=nobody] title {\"text\":\"x\"}",
        "playsound minecraft:entity.pig.ambient master @s", "playsound minecraft:no_such_sound master @s", "playsound minecraft:entity.pig.ambient master @a[name=nobody]",
        "particle minecraft:flame ~ ~ ~", "particle minecraft:no_such_particle ~ ~ ~",
        "attribute @s minecraft:max_health get", "attribute @s minecraft:max_health base get", "attribute @s minecraft:max_health base set 18",
        "attribute @s minecraft:max_health base set 20", "attribute @s minecraft:no_such get",
        "attribute @s minecraft:armor modifier add l3:a 2 add_value", "attribute @s minecraft:armor modifier add l3:a 2 add_value",
        "attribute @s minecraft:armor modifier value get l3:a", "attribute @s minecraft:armor modifier remove l3:a",
        "attribute @s minecraft:armor modifier remove l3:a",
        "tag @s add l3t", "tag @s add l3t", "tag @s list", "tag @s remove l3t", "tag @s remove l3t", "tag @s list",
        "recipe give @s minecraft:stick", "recipe give @s minecraft:stick", "recipe take @s minecraft:stick", "recipe take @s minecraft:stick",
        "recipe give @s minecraft:no_such_recipe",
        "gamemode creative", "gamemode creative", "gamemode survival", "gamemode no_mode", "gamemode spectator @a[name=nobody]",
        "difficulty", "difficulty normal", "difficulty hard", "difficulty normal", "difficulty no_such",
        "time query daytime", "time query day", "time add 10", "time set 18000", "time set no_such",
        "weather clear", "weather rain 100", "weather clear", "list", "list uuids",
    ]
    for i, c in enumerate(seq):
        S.at(4 + i, lambda T, c=c: T.bot(bot).send("chat_command", __import__("proto").W().string(c).bytes()))
    S.watch(bot, None, events=("system_chat", "set_title_text", "set_subtitle_text", "set_action_bar_text", "set_titles_animation", "clear_titles"),
            event_known=[("commands.op.success", "D113: Pumpkin always relays console feedback (here the `/op` of the bot) to operators; the vanilla server runs with broadcast-console-to-ops=false"),
                         ("commands.tick.step.success", "D58: the vanilla lab server steps its ticks with the console `tick step`, whose feedback reaches an operator bot every tick (the Pumpkin probe steps internally)"),
                         ("commands.item.entity", "D113: Pumpkin always relays console feedback (here the `/item replace` of the setup) to operators; the vanilla server runs with broadcast-console-to-ops=false"),
                         ("enchant.failed.incompatible", "D127: vanilla sends the resolved English item name, Pumpkin the translatable one"),
                         ("chat.type.advancement.task", "D129: the advancement announced after `/give` comes one tick later on Pumpkin"),
                         ("commands.list.players", "D128: max player count is configuration (vanilla lab server 50, Pumpkin default 1000)")])
    S.ticks_override = 4 + len(seq) + 4


SCENARIOS = [
    ("cmd01_fill_clone_modes", cmd01_fill_clone_modes, 40),
    ("cmd09d_feedback_texts", cmd09d_feedback_texts, 130),
    ("cmd01_worldborder_spread_place", cmd01_worldborder_spread_place, 70),
    ("cmd02_entity_commands", cmd02_entity_commands, 50),
    ("prog10_loot_command_targets", prog10_loot_command_targets, 44),
    ("cmd03_sort_random_limit", cmd03_sort_random_limit, 32),
    ("cmd03_player_options", cmd03_player_options, 48),
    ("cmd04_execute_geometry", cmd04_execute_geometry, 40),
    ("cmd04_anchor_probe", cmd04_anchor_probe, 20),
    ("cmd04_fork_limit_stopwatch", cmd04_fork_limit_stopwatch, 26),
    ("cmd04_execute_conditions", cmd04_execute_conditions, 66),
    ("cmd05_function_schedule", cmd05_function_schedule, 66),
    ("cmd06_scoreboard_team_bossbar", cmd06_scoreboard_team_bossbar, 130 + int(__import__("os").environ.get("CMD06_TICKS", "0"))),
    ("cmd07_admin_commands", cmd07_admin_commands, 54),
    ("cmd07_recipe_book_all", cmd07_recipe_book_all, 14),
    ("cmd08_player_management", cmd08_player_management, 40),
    ("cmd07_defaultgamemode_waypoint_datapack", cmd07_defaultgamemode_waypoint_datapack, 48),
    ("cmd08_kick_ban_whitelist_targets", cmd08_kick_ban_whitelist_targets, 34),
    ("cmd08_permission_levels", cmd08_permission_levels, 420),
    ("cmd08_idle_transfer_publish", cmd08_idle_transfer_publish, 30),
    ("cmd10_place_templates", cmd10_place_templates, 50),
    ("cmd11_data_text_components", cmd11_data_text_components, 14),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
