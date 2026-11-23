"""Live movement / non-mob entity smoke traces (pass A, L1): mob physics per environment (floors, fluids, cobweb,
powder snow), climbing, fall damage, minecarts on powered rails, riding and dismounting, teleports, entity lifecycle and
NBT persistence, tamed wolf sitting, item frames, armor stands, display entities. NoAI mobs keep their physics
(`travel`), so their motion is deterministic. Day, normal difficulty. `tools/parity/live_lib.py`, METHODS.md "Writing a
live scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>` as for live_trace."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_move"
AREA = "entity movement per environment, climbing, vehicles, riding, teleports, hanging/display entities (live, bot)"

RULES = dict(difficulty="normal", time=6000)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[0f,0f]"


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bot.label[:-len(str(S.idx))]}}} {slot} with {item}", tick=tick)


def uuid_ints(h):
    out = []
    for i in range(0, 32, 8):
        v = int(h.uuid[i:i + 8], 16)
        out.append(str(v - (1 << 32) if v >= 1 << 31 else v))
    return ",".join(out)


def floors(S):
    """MOVE-01/ENTITY-02: NoAI pigs pushed along +x (Motion 0.6) over stone, ice, soul sand, honey, slime and into a
    stone wall (collision); a falling pig onto a slime block (bounce)."""
    S.rules(**RULES)
    bot = S.bot("Fl", -7.5, 0, -7.5)
    lanes = ("stone", "ice", "soul_sand", "honey_block", "slime_block", "blue_ice")
    pigs = []
    for i, fl in enumerate(lanes):
        z = -6 + 2 * i
        S.fill(-7, -1, z, 7, -1, z, fl)
        pigs.append(S.summon("pig", -6.5, 0, z + 0.5, NOAI + ",Motion:[0.6d,0.0d,0.0d]", tick=1))
    S.fill(5, 0, -6, 5, 1, -6, "stone")                     # wall in the stone lane
    S.block(3, -1, 7, "slime_block")
    drop = S.summon("pig", 3.5, 6, 7.5, NOAI, tick=1)
    for p in pigs + [drop]:
        S.record(p, "Pos", "Motion", "OnGround")
    S.watch(bot, pigs[0], "pos", mode="final", tol=1e-3)


def fluids_climb(S):
    """MOVE-01/MOVE-07/MOVE-15: NoAI pigs falling into water (2 deep), into lava, into cobweb, into powder snow, down a
    ladder column, a vine column and a scaffolding column."""
    S.rules(**RULES)
    bot = S.bot("Fc", -7.5, 0, -7.5)
    S.fill(-6, 0, -6, -4, 1, -4, "water")
    S.fill(-6, 0, 4, -4, 0, 6, "lava")
    S.fill(0, 0, -6, 0, 3, -6, "cobweb")
    S.fill(0, 0, 4, 0, 2, 4, "powder_snow")
    S.fill(5, 0, -6, 5, 6, -6, "stone")
    S.fill(5, 0, -5, 5, 6, -5, "ladder[facing=south]")
    S.fill(5, 0, 0, 5, 6, 0, "stone")
    S.fill(5, 0, 1, 5, 6, 1, "vine[north=true]")
    S.fill(5, 0, 5, 5, 6, 5, "scaffolding[distance=0]")
    ents = [S.summon("pig", x, y, z, NOAI, tick=1) for x, y, z in
            ((-4.5, 5, -4.5), (-4.5, 3, 5.5), (0.5, 6, -5.5), (0.5, 5, 4.5), (5.5, 6, -4.5), (5.5, 6, 1.5), (5.5, 7.5, 5.5))]
    for e in ents:
        S.record(e, "Pos", "Motion")
    S.record(ents[1], "Fire", "Health", mode="seq")
    S.record(ents[0], "Air", mode="seq")


def fall_damage(S):
    """MOVE-14: NoAI zombies dropped from 5, 10 and 23 blocks (3, 8, 21 damage... minus none: fall damage ignores armour),
    and onto a hay bale (x0.2)."""
    S.rules(**RULES)
    bot = S.bot("Fd", -7.5, 0, -7.5)
    S.block(4, -1, 4, "hay_block")
    # a non damageable helmet: no (random) sun burn at noon, which would add 1 damage at a random tick on either side (debug16)
    HELM = NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}'
    zs = [S.summon("zombie", x, y, z, HELM, tick=1) for x, y, z in ((-4.5, 5, 0.5), (0.5, 10, 0.5), (4.5, 23, 0.5), (4.5, 10, 4.5))]
    for z in zs:
        S.record(z, "Health", "Pos", "fall_distance")


def minecart_ride(S):
    """MOVE-09/MOVE-10/ENTITY-12: a minecart on a powered-rail line (redstone block underneath) with a NoAI zombie
    passenger, and an empty cart that the bot right-clicks to ride, then dismounts by sneaking."""
    S.rules(**RULES)
    S.extent = (-32, -32, 64, 32)
    S.fill(-7, -1, 0, 7, -1, 0, "redstone_block")
    S.fill(-7, 0, 0, 7, 0, 0, "powered_rail[shape=east_west,powered=true]")
    S.fill(-7, 0, 4, 7, 0, 4, "rail[shape=east_west]")
    bot = S.bot("Mr", 0.5, 0, 2.5)
    c1 = S.summon("minecart", -6.5, 0, 0.5, 'Motion:[0.1d,0.0d,0.0d],Passengers:[{id:"minecraft:zombie",NoAI:1b,PersistenceRequired:1b}]')
    c2 = S.summon("minecart", 0.5, 0, 4.5, "")
    S.at(3, lambda T: T.bot(bot).interact(T.eid(c2)))
    S.at(20, lambda T: T.bot(bot).sneak(True))
    S.at(22, lambda T: T.bot(bot).sneak(False))
    S.record(c1, "Pos", "Motion")
    S.record(c2, "Pos", "Motion")
    S.watch(bot, None, events=("set_passengers",))
    S.watch(bot, c1, "pos", tol=0.05, mode="final",
            known="D59: vehicle physics/sync one tick apart (KNOWN_ISSUES round 5: entity12 boats and minecarts lag vanilla by one tick, 0.4 blocks at full cart speed)")


def teleports(S):
    """MOVE-11: `/tp` of an entity to coordinates with rotation, relative, to another entity, facing; `/tp` of the bot
    (teleport packet and position after the confirm)."""
    S.rules(**RULES)
    bot = S.bot("Tp", 0.5, 0, 0.5)
    p = S.summon("pig", 3.5, 0, 3.5, NOAI)
    q = S.summon("pig", -3.5, 0, 3.5, NOAI)
    u, v = L.hyphen(p.uuid), L.hyphen(q.uuid)
    S.cmd(f"tp {u} {{x0}} 203 {{z0}} 45 10", tick=2)
    S.cmd(f"execute as {u} at @s run tp @s ~1 ~ ~-1", tick=5)   # (a console-relative ~ would tp to the world spawn, unloaded)
    S.cmd(f"tp {u} {v}", tick=8)
    S.cmd(f"execute as {v} at @s run tp @s ~ ~ ~ facing entity {u}", tick=11)
    S.cmd("execute as {bot:Tp} at @s run tp @s ~2 ~ ~2 90 0", tick=14)
    S.record(p, "Pos", "Rotation")
    S.record(q, "Rotation")
    S.record(bot, "Pos", "Rotation")
    S.watch(bot, None, events=("player_position",))
    S.watch(bot, p, "pos", "yaw", mode="final")


def lifecycle_nbt(S):
    """ENTITY-01/ENTITY-16: summon with common entity NBT (CustomName, Tags, Silent, Glowing, NoGravity, Invulnerable,
    Fire, CustomNameVisible) is kept by the entity; `/kill` gives a 20-tick death animation and removal; `/data merge`
    changes are visible on the next read."""
    S.rules(**RULES)
    bot = S.bot("Lc", 0.5, 0, 0.5)
    z = S.summon("husk", 0.5, 0, 4.5, NOAI + ',CustomName:"Bob",CustomNameVisible:1b,Tags:["a","b"],Glowing:1b,'
                 'NoGravity:1b,Invulnerable:1b,PortalCooldown:40')
    p = S.summon("pig", 3.5, 0, 4.5, NOAI, tick=2)
    S.cmd(f"data merge entity {L.hyphen(z.uuid)} {{Invulnerable:0b,Tags:[\"c\"]}}", tick=4)
    S.cmd(f"kill {L.hyphen(p.uuid)}", tick=6)
    S.record(z, "CustomName", "CustomNameVisible", "Tags", "Glowing", "NoGravity", "Invulnerable", "Silent", "PortalCooldown",
             "PersistenceRequired", "Pos")
    S.record(p, "Health", "DeathTime")
    S.watch(bot, p, "present")
    S.watch(bot, z, "meta.DATA_SHARED_FLAGS_ID", "meta.DATA_CUSTOM_NAME_VISIBLE", "meta.DATA_NO_GRAVITY")


def wolf_sit(S):
    """ENTITY-17: a wolf owned by the bot (Owner set by summon) is ordered to sit and to stand by the owner's empty-hand
    right click; a stranger wolf ignores it."""
    S.rules(**RULES)
    bot = S.bot("Wf", 0.5, 0, 0.5)
    w = S.summon("wolf", 0.5, 0, 2.5, f"PersistenceRequired:1b,Owner:[I;{uuid_ints(bot)}]")
    s = S.summon("wolf", -2.5, 0, 2.5, "PersistenceRequired:1b")
    S.at(3, lambda T: T.bot(bot).interact(T.eid(w)))
    S.at(10, lambda T: T.bot(bot).interact(T.eid(s)))
    S.at(15, lambda T: T.bot(bot).interact(T.eid(w)))
    S.record(w, "Sitting", "Owner")
    S.record(s, "Sitting")
    S.watch(bot, w, "meta.DATA_FLAGS_ID", "meta.DATA_POSE", mode="seq")


def item_frame(S):
    """ENTITY-18: a bot puts a diamond into a wall item frame, rotates it, knocks it out (item entity), then breaks the
    frame (item frame dropped)."""
    S.rules(**RULES)
    S.fill(-1, 0, 3, 1, 2, 3, "stone")
    bot = S.bot("Fr", 0.5, 0, 0.5, yaw=0)
    f = S.summon("item_frame", 0.5, 1.5, 2.96875, "Facing:2b")
    give(S, bot, "hotbar.0", "diamond 2")
    S.at(3, lambda T: T.bot(bot).interact(T.eid(f)))
    S.at(6, lambda T: T.bot(bot).interact(T.eid(f)))
    S.at(9, lambda T: T.bot(bot).attack(T.eid(f)))
    S.at(20, lambda T: T.bot(bot).attack(T.eid(f)))
    S.record(f, "Item", "ItemRotation", "Facing", "Pos")
    S.record(bot, "Inventory", known="D59: Pumpkin ticks an item entity in its spawn tick: pickup delay ends one tick early")
    S.watch(bot, f, "present", "meta.DATA_ITEM", "meta.DATA_ROTATION")
    S.watch(bot, "item#1", "present", mode="seq", reason="drop motion is a random draw",
            known="D59: Pumpkin ticks an item entity in its spawn tick: picked up one tick early")
    S.watch(bot, "item#2", "present", mode="seq", reason="drop motion is a random draw (the frame's item may land within the bot's reach by tick 29-30)",
            known="D59: Pumpkin ticks an item entity in its spawn tick: its 10-tick pickup delay ends one tick early (tick 29 instead of 30, the last tick of the run)")
    S.watch(bot, "item#1", "pos", mode="tick", known="D1: PROBE (round 8): per-tick view of the item, compare the vanishing tick and position with vanilla")


def armor_stand(S):
    """ENTITY-19: the bot equips an iron helmet on an armor stand by right click, then breaks it with two punches inside
    5 ticks (drops). A block display gets a new transformation and interpolation via `/data merge`; a text display
    keeps its text."""
    S.rules(**RULES)
    bot = S.bot("As", 0.5, 0, 0.5, yaw=0)
    a = S.summon("armor_stand", 0.5, 0, 2.5, "ShowArms:1b,Rotation:[180f,0f]")
    d = S.summon("block_display", 3.5, 0, 3.5, 'block_state:{Name:"minecraft:stone"}')
    t = S.summon("text_display", -3.5, 1, 3.5, 'text:"hi",billboard:"center"')
    give(S, bot, "hotbar.0", "iron_helmet")
    S.at(3, lambda T: T.bot(bot).interact(T.eid(a)))
    S.at(10, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(12, lambda T: T.bot(bot).attack(T.eid(a)))
    S.cmd(f"data merge entity {L.hyphen(d.uuid)} {{transformation:{{left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f],"
          f"translation:[0f,1f,0f],scale:[2f,2f,2f]}},interpolation_duration:10,start_interpolation:0}}", tick=4)
    S.record(a, "equipment", "ShowArms", "Pose")
    S.record(bot, "Inventory")
    S.record(d, "transformation", "interpolation_duration")
    S.record(d, "block_state", known="D59: vanilla reads the display's block state as air in the summon tick, Pumpkin has it at once")
    S.record(t, "text", "billboard")
    S.watch(bot, a, "present", "equipment.5")
    S.watch(bot, d, "meta.DATA_SCALE_ID", "meta.DATA_TRANSLATION_ID", "meta.DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID")


def item_despawn(S):
    """MOVE-12e/12f: item entities with Age 5990 despawn at 6000 (and Age -32768 never), a stone with PickupDelay and
    fixed Motion keeps its spawn velocity and drag; the bot stands far away so nothing is picked up."""
    S.rules(**RULES)
    bot = S.bot("Id", -7.5, 0, -7.5)
    a = S.summon("item", 0.5, 0, 0.5, 'Item:{id:"minecraft:stone",count:1},Age:5990s,PickupDelay:32767s')
    b = S.summon("item", 2.5, 0, 0.5, 'Item:{id:"minecraft:stone",count:1},Age:-32768s,PickupDelay:32767s')
    c = S.summon("item", 4.5, 1, 0.5, 'Item:{id:"minecraft:dirt",count:1},Motion:[0.2d,0.3d,0.1d],PickupDelay:32767s')
    S.record(a, "Age", "Pos")
    S.record(b, "Age")
    S.record(c, "Pos", "Motion", "OnGround", "Age")
    S.watch(bot, a, "present")
    S.watch(bot, c, "pos", mode="final", tol=1e-3,
            known="D56: the item slides on the ground and the bot only sees the positions the tracker sent (interval 20 plus needsSync on a velocity change > 0.1): the server Pos NBT of both servers is identical, the last sent position differs by 0.02-0.04 in one run")


def xp_orbs(S):
    """MOVE-13/MOVE-12g smoke: xp orbs near the bot are absorbed (XpTotal, level); headline only, no per-tick orb NBT
    (orb Value/Age are not saved the same way when compared mid-flight)."""
    S.rules(**RULES)
    bot = S.bot("Xp", 0.5, 0, 0.5)
    S.summon("experience_orb", 4.5, 0, 0.5, "Value:7s,Age:0s")
    S.summon("experience_orb", -3.5, 0, 3.5, "Value:20s", tick=1)
    S.record(bot, "XpTotal", "XpLevel", mode="final")
    S.watch(bot, None, "xp")


def poses(S):
    """MOVE-04: the bot's pose and eye height while sneaking (crouching) and un-sneaking, and a ceiling placed one block
    above the sneaking bot's head level (forced crawl pose when it no longer fits standing)."""
    S.rules(**RULES)
    bot = S.bot("Po", 0.5, 0, 0.5)
    S.at(3, lambda T: T.bot(bot).sneak(True))
    S.at(10, lambda T: T.bot(bot).sneak(False))
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~1 ~ stone", tick=14)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~1 ~ air", tick=24)
    S.record(bot, "Pos")
    S.watch(bot, None, "meta.DATA_POSE", "meta.DATA_FLAGS_ID", mode="seq")


def elytra_fall(S):
    """MOVE-06 smoke: a NoAI zombie with an elytra falls 20 blocks and takes fall damage (final health); a firework
    rocket exists next to the bot and expires (no raw rocket NBT comparison)."""
    S.rules(**RULES)
    bot = S.bot("El", -7.5, 0, -7.5)
    z = S.summon("husk", 0.5, 20, 0.5, NOAI + ',equipment:{chest:{id:"minecraft:elytra",count:1}}')
    f = S.summon("firework_rocket", 3.5, 0, 0.5, "LifeTime:20,FireworksItem:{id:\"minecraft:firework_rocket\",count:1}")
    S.record(z, "Health", mode="final")
    S.watch(bot, f, "present")


SCENARIOS = [
    ("floors", floors, 30),
    ("fluids_climb", fluids_climb, 50),
    ("fall_damage", fall_damage, 50),
    ("minecart_ride", minecart_ride, 40),
    ("teleports", teleports, 20),
    ("lifecycle_nbt", lifecycle_nbt, 30),
    ("wolf_sit", wolf_sit, 20),
    ("item_frame", item_frame, 30),
    ("armor_stand", armor_stand, 20),
    ("item_despawn", item_despawn, 30),
    ("xp_orbs", xp_orbs, 50),
    ("poses", poses, 30),
    ("elytra_fall", elytra_fall, 50),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
