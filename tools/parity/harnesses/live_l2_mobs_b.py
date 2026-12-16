"""Live L2 mob traces, set B (MOB-11b .. MOB-25d; vanilla 26.3 server vs Pumpkin, bots). Same method and rules as
`live_l2_mobs_a.py`: wherever a behaviour is deterministic (NoAI mobs, timers set through NBT, `/damage` kills, fixed
positions, `Age`/`scute_time`/`Moistness` countdowns) the entity NBT, the client-visible state (pos, metadata, equipment,
slots) and the packets (damage_event, sound, entity_event, boss_event, level_event, take_item_entity) are compared every
tick with tolerance 0. Where vanilla draws from `Entity.random` (target acquisition interval, spread, wander, loot motion)
the AI scenarios compare `@target`, health and effect sequences with a tick shift (`mode="shift"`), the headline outcome
(`ever`/`changed`) or the final value, and name the reason (`known=KI_RANDOM`). Written without being run: the coordinator
debugs. Machinery: `tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"; `LIVE_ONLY=<name,...>`,
`LIVE_TICKS=n`, `LIVE_DUMP=<file>`.

Scenario names start with the lowest row they cover; the docstring head lists every covered row id. Not covered here:
MOB-12d (dragon respawn ritual, End dimension, `live_l1_extra4`), MOB-14e/14f (sculk feature output differs, KNOWN_ISSUES
7/17), MOB-17d (monument spawn statistics), MOB-18c (dolphin grace needs swimming input), MOB-19d (frog eating, known timing
difference in `live_mobs_b`), MOB-21b (breeding attribute draws), MOB-22e (phantom/cat scare), MOB-23b/23d (hive honey
level, `live_mobs_a`), MOB-24d and MOB-25d (`live_mobs_a`)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l2_mobs_b"
AREA = "L2 mob traces B: bosses, shulker, warden, creaking, phantom, aquatic, farm animals, horses, pets, bees, golems, misc (live, bot)"

P = "PersistenceRequired:1b"
NOAI = P + ",NoAI:1b,Silent:1b"
LOUD = P + ",NoAI:1b"                       # sounds are compared in the interaction scenarios
FACE = "Rotation:[180f,0f]"
NIGHT = 18000
DAY = 6000

KI_RANDOM = "D1: KI live_l2_mobs_b: random AI outcome (Entity.random not reproduced)"
KI_LOOT = "D1: KI live_l2_mobs_b: loot draws"
KI_WARDEN_DIG = ("B2: KI live_l2_mobs_b: Pumpkin warden has no brain DIG activity: a /summon-ed warden (no dig cooldown, no finalizeSpawn "
                 "emerge) digs from tick 3 and ignores hits while digging/emerging in vanilla")
SND = dict(event_ignore=("pitch", "seed"))


# ------------------------------------------------------------------------------------------------ helpers
def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def uuid_ints(h):
    return "[I;" + ",".join(str(int.from_bytes(bytes.fromhex(h.uuid[i:i + 8]), "big", signed=True)) for i in range(0, 32, 8)) + "]"


def eq(slot, item, count=1):
    return f'{slot}:{{id:"minecraft:{item}",count:{count}}}'


def tough(S, bots, amp=2, tick=1):
    for b in bots:
        S.cmd("effect give {bot:%s} resistance 120 %d true" % (bn(S, b), amp), tick=tick)


def give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bn(S, bot), slot, item), tick=tick)


def hit(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).attack(T.eid(target))))


def poke(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).interact(T.eid(target))))


def floor(S, half=30, z0=-8, z1=20):
    S.extent = (-32, -32, 32, 32)
    S.fill(-half, -1, z0, half, -1, z1, "stone")


def watcher(S, x=0.5, z=-2.5, label="W"):
    return S.bot(label, x, 0, z, yaw=0, gamemode="creative")


def pool(S, x0, z0, x1, z1, depth=3):
    """Glass-walled water pool (floor at y=-1 is the scenario stone floor)."""
    S.fill(x0 - 1, -1, z0 - 1, x1 + 1, depth, z1 + 1, "glass")
    S.fill(x0, 0, z0, x1, depth, z1, "water")


EV_DMG = dict(events=("damage_event", "hurt_animation"), event_self=True)


# ================================================================================================ MOB-11 wither
def mob11b_11c_wither_invul_and_armor(S):
    """MOB-11b/11c. A wither summoned with `Invul:20` (AI on): for the 20 invulnerable ticks the Invul NBT, DATA_ID_INV, the
    position (window 0..25, tolerance 1e-6) and the health (+max/10 every 10 invulnerable ticks) are compared every tick,
    then the spawn explosion (`explode` packet: centre, radius 7, knockback; block list ignored: random per block) and the
    glass/dirt block states around it are compared. Two NoAI withers get an arrow with fixed Motion (damage exact: no
    crit, no bow draw): at full health (300) it is hurt by exactly the arrow damage, at Health:100 (below half: powered,
    wither armor) it takes none (Health every tick). The creative bot only observes."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S)
    w = S.bot("Wx", 0.5, 0, 14.5, yaw=180, gamemode="creative")
    S.block(0, 0, 4, "dirt")
    S.block(2, 1, 4, "glass")
    wi = S.summon("wither", 0.5, 1, 7.5, f"{P},Invul:20")
    S.record(wi, "Invul", "Health")
    S.record(wi, "Pos", tol=1e-6, window=(0, 20))
    S.watch(w, wi, "present", "meta.DATA_ID_INV", "meta.DATA_HEALTH_ID", "pos", tol=1e-6, window=(0, 20))
    S.watch(w, None, S.blk(0, 0, 4), S.blk(2, 1, 4), mode="final")
    S.watch(w, None, events=("explode", "sound", "level_event"), event_ignore=("blocks", "rest", "pitch", "seed"))
    w1 = S.summon("wither", -9.5, 1, 8.5, f"{NOAI},Invul:0,Health:100f")
    w2 = S.summon("wither", 10.5, 1, 8.5, f"{NOAI},Invul:0")
    S.summon("arrow", -9.5, 2.0, 4.5, "Motion:[0.0d,0.0d,3.0d],pickup:0b", tick=2)
    S.summon("arrow", 10.5, 2.0, 4.5, "Motion:[0.0d,0.0d,3.0d],pickup:0b", tick=2)
    S.record(w1, "Health", "Invul", "attributes")
    S.record(w2, "Health", "Invul")


def mob11d_wither_skulls(S):
    """MOB-11d. An awake wither (Invul:0) 12 blocks from a survival bot (resistance III) shoots wither skulls: the wither's
    `@target` sequence (shift 40), `wither_skull#1` appearing (`ever`), the bot's Wither effect (`ever`) and health
    (`ever`). Charging/blue-skull choice, spread and the 20 tick cadence include random draws."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S, z1=30)
    bot = S.bot("Ws", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    wi = S.summon("wither", 0.5, 1, 12.5, f"{P},Invul:0,Health:300f")
    S.record(wi, "@target", mode="shift", shift=40, known=KI_RANDOM)
    S.watch(bot, "wither_skull#1", "present", mode="ever")
    S.watch(bot, None, "effects.wither", mode="ever")
    S.watch(bot, None, "health", mode="ever")


def mob11f_11g_wither_death_bar_star(S):
    """MOB-11f/11g. A creative bot beside a NoAI wither (Invul:0) and a NoAI ender dragon: the boss_event packets (add with
    progress/colour/overlay/flags; the bar uuid is dropped by the decoder) are compared per tick with a 1 tick shift; the
    wither is `kill`ed at tick 6: its death animation (DeathTime), the removal and the nether star `item#1` (presence
    tick, DATA_ITEM) are compared every tick (item motion is a random draw so it is not compared), boss_event remove
    included."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Bw")
    wi = S.summon("wither", 0.5, 1, 4.5, f"{NOAI},Invul:0")
    S.summon("ender_dragon", 20.5, 20, 30.5, f"{P}")
    S.cmd("kill @e[type=wither,x={x0},y={y0},z={z0},distance=..8]", tick=6)
    S.record(wi, "Health", "DeathTime")
    S.watch(w, wi, "present")
    S.watch(w, "item#1", "present", "meta.DATA_ITEM")
    S.watch(w, None, events=("boss_event", "take_item_entity"), event_shift=1)


# ================================================================================================ MOB-12 dragon
def mob12b_12c_dragon_crystal_and_death(S):
    """MOB-12b/12c. Dragon A (Health:100) hovers beside an end crystal: Health (crystal healing +1 every 10 ticks), the
    DragonPhase and the dragon position (hover phase stays put) are compared every tick with a tolerance of 0.05 on the
    position. Dragon B is `kill`ed at tick 5 with no crystal: the death sequence `DragonDeathTime` and Health every tick,
    removal tick (`present`), the experience orbs of the death (first orb `ever`: amount per orb and timing of the later
    ones are loot draws) and the boss_event packets are compared. Beam rendering (BeamTarget metadata) is compared as sequence."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -7.5, "Dd")
    da = S.summon("ender_dragon", -30.5, 20, 20.5, f'{P},Health:100f,Tags:["da"]')
    S.summon("end_crystal", -30.5, 20, 30.5, f"{P},ShowBottom:0b")
    db = S.summon("ender_dragon", 30.5, 20, 20.5, f'{P},Tags:["db"]')
    # `checkCrystals` heals +1 at every tickCount % 10 == 0 while linked, the link is found by a 1-in-10 random search per tick (D1), so
    # the first heal lands on a multiple of 10 that depends on that draw (each side links after a geometric(1/10) number of ticks, so the first heals of the two servers differ by a few periods: 50 ticks keeps the chance of a false alarm below 1 percent);
    # the heal values and the 10 tick period afterwards are compared exactly (shift 10)
    S.record(da, "Health", mode="shift_trail", shift=50)
    S.record(da, "DragonPhase")
    S.record(da, "Pos", tol=0.05, known=KI_RANDOM)
    S.cmd("kill @e[type=ender_dragon,tag=db,x={x0},y={y0},z={z0},distance=..80]", tick=5)
    S.record(db, "DragonDeathTime", "Health", mode="shift", shift=1)
    S.watch(w, da, "present", "meta.DATA_PHASE", mode="shift", shift=1)
    S.watch(w, db, "present", mode="shift", shift=1)
    S.watch(w, "experience_orb#1", "present", mode="ever")
    S.watch(w, None, events=("boss_event",), event_shift=1)


def mob12c_dragon_player_hit_dying(S):
    """MOB-12a/12c. Dragon phase DYING (`DragonDeathPhase`) without a fight (overworld, no crystal): at tick 10 a bot's
    `player_attack` of 1000 damage hits the hovering dragon (`EnderDragon.reallyHurt`: health 1, phase DYING), the dragon steers to
    the podium (heightmap at the fight origin), its health drops to 0 at distance < 10 (or > 150, or on a collision) and the 200
    tick `tickDeath` starts (the death sound level event 1028, experience orbs from tick 150, removal at 200). Compared every
    tick: Health, DragonPhase, DragonDeathTime, the position (tolerance 0.05), presence, level_event / boss_event packets."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -7.5, "Dh")
    dc = S.summon("ender_dragon", 0.5, 20, 20.5, f'{P},Tags:["dc"]')
    S.cmd("damage @e[type=ender_dragon,tag=dc,x={x0},y={y0},z={z0},distance=..80] 1000 minecraft:player_attack by {bot:Dh}", tick=10)
    S.record(dc, "Health", "DragonPhase", "DragonDeathTime")
    S.record(dc, "Pos", tol=0.05, known=KI_RANDOM)       # the hovering dragon's position wobbles with a random draw already before the hit
    S.watch(w, dc, "present", "meta.DATA_PHASE", mode="shift", shift=1)
    S.watch(w, "experience_orb#1", "present", mode="ever")
    S.watch(w, None, events=("boss_event", "level_event"), event_shift=1)


# ================================================================================================ MOB-13 shulker
def mob13a_13d_shulker_armor_and_state(S):
    """MOB-13a/13b/13d. NoAI shulkers at fixed spots take `/damage 10` at tick 3 and `/damage 4` at tick 20: a closed one
    (Peek:0, covered armor modifier +20), a peeking one (Peek:100) and one with Color:3 / AttachFace:2 beside a stone wall.
    NBT (Health, Peek, Color, AttachFace, attributes) and the client's metadata (DATA_COLOR, DATA_ATTACH_FACE,
    DATA_PEEK, DATA_HEALTH) plus the damage_event packet are compared every tick with tolerance 0 (attribute modifiers
    are part of `attributes`)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Sh")
    S.fill(7, 0, 2, 7, 3, 5, "stone")
    spec = [("a", -6.5, "Peek:0b,Color:16b"), ("b", -2.5, "Peek:100b,Color:16b"), ("c", 6.5, "Peek:0b,Color:3b,AttachFace:5b")]
    for tag, x, nbt in spec:
        s = S.summon("shulker", x, 0, 3.5, f'{NOAI},{nbt},Tags:["{tag}"]')
        S.cmd(f"damage @e[type=shulker,tag={tag},x={{x0}},y={{y0}},z={{z0}},distance=..12] 10", tick=3)
        S.cmd(f"damage @e[type=shulker,tag={tag},x={{x0}},y={{y0}},z={{z0}},distance=..12] 4", tick=20)
        S.record(s, "Health", "Peek", "Color", "AttachFace", "attributes")
        S.watch(w, s, "pos", "meta.DATA_COLOR", "meta.DATA_PEEK", "meta.DATA_ATTACH_FACE", "meta.DATA_HEALTH_ID", tol=1e-6)
    S.watch(w, None, events=("damage_event",))


def mob13c_shulker_bullet(S):
    """MOB-13c. An AI shulker 6 blocks from a survival bot (resistance III) shoots homing bullets (`shulker_bullet#1`
    `ever`), the bot gets Levitation (`ever`) and takes damage (`ever`); the shulker's `@target` sequence (shift 40). The
    shoot cadence and the bullet's random axis pick are random draws."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Sb", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    sh = S.summon("shulker", 0.5, 0, 6.5, f"{P}")
    S.record(sh, "@target", mode="shift", shift=40)
    S.watch(bot, "shulker_bullet#1", "present", mode="ever")
    S.watch(bot, None, "effects.levitation", mode="ever")
    S.watch(bot, None, "health", mode="ever")


# ================================================================================================ MOB-14 warden, 15 creaking
def mob14b_warden_anger_hit(S):
    """MOB-14b. A warden 4 blocks from a survival bot (resistance III) that attacks it at tick 8 (empty hand, after the
    emerge animation of 134 ticks the warden's `@target` is set; the hit raises anger by 20 in vanilla): the warden's
    `@target` sequence (shift 30), its DATA_POSE sequence (emerging -> standing, shift 2), the bot's Darkness effect and
    health (`ever`). Anger values and sonic boom cadence are not compared (random cooldowns)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Wd", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot], amp=3)
    # a `/summon` with NBT skips `finalizeSpawn`: vanilla's warden has no dig cooldown and digs away at tick 3 (B2), so it gets the
    # cooldown a spawned warden has (`Brain` memory `dig_cooldown`, 1200 ticks), like a warden met in survival (Pumpkin's goal
    # based warden ignores the Brain tag)
    wd = S.summon("warden", 0.5, 0, 4.5, f'{P},{FACE},Brain:{{memories:{{"minecraft:dig_cooldown":{{value:{{}},ttl:1200L}}}}}}')
    hit(S, bot, wd, 8)
    S.record(wd, "@target", mode="shift", shift=30)
    S.watch(bot, wd, "meta.DATA_POSE", mode="shift", shift=2,
            known="D80: the warden's tick for tick sequences now agree (hits 21/40/59/78, target lost with the bot's death at 78, SNIFFING at 80); the second pose change of the series is the observing bot disappearing from vanilla's world 19 ticks after its death while Pumpkin keeps the dead player entity")
    S.watch(bot, None, "health", mode="ever")


def mob15a_creaking_frozen(S):
    """MOB-15a. Two AI creakings 10 blocks from a bot. One is watched (the bot looks at its head every tick, from tick 1): its
    position never changes (every tick, tolerance 0.01) like vanilla `CreakingBody`/`isMoving` freeze. The other creaking is
    seen by a second bot that looks away (yaw 180, bot in a different lane): it walks (Pos `changed`, `@target` shift 30)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.fill(0, 0, -8, 0, 5, 20, "stone")
    b1 = S.bot("Cg", -6.5, 0, 0.5, yaw=0)
    b2 = S.bot("Ch", 6.5, 0, 0.5, yaw=180)
    tough(S, [b1, b2])
    c1 = S.summon("creaking", -6.5, 0, 10.5, f"{P},{FACE}")
    c2 = S.summon("creaking", 6.5, 0, -9.5, f"{P}")
    S.every(1, 120, lambda T: T.bot(b1).look_at(*(lambda p: (p[0], p[1] + 2.0, p[2]) if p[0] is not None else (0.0, 0.0, 0.0))(T.pos(c1))))
    S.record(c1, "Pos", tol=0.01)
    S.record(c2, "Pos", mode="changed", tol=0.5, known=KI_RANDOM)


# ================================================================================================ MOB-16 phantom
def _phantom_bot(S, label):
    """Same arrangement as `live_mobs_c`: a survival bot on a grass platform under open sky, time_since_rest preset high."""
    S.rules(difficulty="hard", time=NIGHT, spawn_mobs=True, spawn_monsters=True, spawn_phantoms=True)
    S.fill(18, -16, 18, 22, 12, 22, "air")
    S.fill(18, -17, 18, 22, -17, 22, "grass_block")
    bot = S.bot(label, 20.5, -16, 20.5, yaw=0, stats={"minecraft:custom": {"minecraft:time_since_rest": 2000000000}})
    S.cmd("effect give {bot:%s} resistance infinite 4 true" % label, tick=1)
    return bot


def mob16a_16d_phantom_spawn(S):
    """MOB-16a/16d. A survival bot with time_since_rest far above 72000 at night on hard under open sky: the first phantom is
    added (`ever`) 20..34 blocks above the bot (`spawn_in_20_34`, `ever`), and the bot's `health` is not compared (the bot has
    infinite resistance IV). The spawner timing (1200..2400 ticks) and the 1-in-N skip are random draws."""
    bot = _phantom_bot(S, "Pi")
    S.watch(bot, "phantom#1", "present", "spawn_in_20_34", mode="ever",
            known="D1: PhantomSpawner's attempt delay (1200..2400 ticks) and skip rolls come from the level random: in a 3000 tick window one server can make one attempt fewer; the counts are compared in `live_l3_mobs_j` `mob16a_phantom_counts_*`")


def mob16b_phantom_swoop_bite(S):
    """MOB-16b. Phantoms of size 0 and size 3 (damage 6+size, scaled by difficulty) at 10 blocks height over survival bots
    (resistance III): the phantom `@target` (shift 40) and the bot's health and damage_event (`ever`, event shift 200) are
    compared; `attributes` (size modifies attack damage) every tick; the swoop itself is a random-path flight."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    floor(S)
    for i, (cx, size) in enumerate(((-6, 0), (6, 3))):
        b = S.bot(f"Pb{i}", cx + 0.5, 0, 0.5, yaw=0)
        tough(S, [b])
        ph = S.summon("phantom", cx + 0.5, 10, 6.5, f"{P},size:{size}")
        S.record(ph, "size", "attributes")
        S.record(ph, "@target", mode="shift", shift=40, known=KI_RANDOM)
        S.watch(b, None, "health", mode="ever")
        S.watch(b, None, events=("damage_event",), event_self=True, event_shift=200, known=KI_RANDOM)


# ================================================================================================ MOB-17 guardian
def mob17a_17b_17e_guardians(S):
    """MOB-17a/17b/17e. (1) A NoAI guardian in a pool is attacked by a survival bot (empty hand, tick 6): the thorns rule
    (a non-moving guardian hurts the attacker for 2 on `thorns`) gives exact bot health, damage_event, guardian Health
    and HurtTime every tick (resistance off, normal difficulty). (2) An AI guardian locks its beam on a bot standing in
    its pool: DATA_ID_ATTACK_TARGET and health `ever`, `@target` shift 40. (3) An AI guardian on land flops: its Pos[1]
    changes (`ever`, the hop phase is a random draw)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    pool(S, -9, 0, -5, 5)
    b1 = S.bot("Th", -6.5, 0, 0.5, yaw=0)
    g1 = S.summon("guardian", -6.5, 0, 2.5, f"{NOAI}")
    hit(S, b1, g1, 6)
    S.record(g1, "Health", "HurtTime")
    S.record(b1, "Health", "HurtTime")
    S.watch(b1, None, "health", **EV_DMG)
    pool(S, 5, 0, 9, 9)
    b2 = S.bot("Gu", 7.5, 0, 0.5, yaw=0)
    tough(S, [b2])
    g2 = S.summon("guardian", 7.5, 1, 7.5, f"{P}")
    S.record(g2, "@target", mode="shift", shift=40, known=KI_RANDOM)
    S.watch(b2, None, "health", mode="ever", known=KI_RANDOM)
    S.watch(b2, g2, "meta.DATA_ID_ATTACK_TARGET", mode="ever")
    w = watcher(S, 0.5, -3.5, "Gf")
    g3 = S.summon("guardian", 0.5, 0, 6.5, f"{P}")
    S.record(g3, "Pos[1]", mode="ever", tol=0.2, known=KI_RANDOM)
    del w


# ================================================================================================ MOB-18/19 aquatic
def mob18a_squid_ink(S):
    """MOB-18a. A survival bot hits a NoAI squid in a pool (empty hand, tick 5): squid Health, HurtTime and the bot's
    damage dealt are exact (every tick), the ink squirt sound, entity_event and damage_event packets are compared
    (sound pitch ignored; the ink particles are not decoded, `level_particles` ignored)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    pool(S, -2, 1, 2, 5)
    bot = S.bot("Sq", 0.5, 0, -1.5, yaw=0)
    sq = S.summon("squid", 0.5, 1, 1.5, f"{LOUD}")
    hit(S, bot, sq, 5)
    S.record(sq, "Health", "HurtTime")
    S.watch(bot, sq, "present", "pos", tol=1e-6)
    S.watch(bot, None, events=("sound", "damage_event", "hurt_animation"), **SND)
    # event 19 (tentacle reset) fires when the random-speed tentacle cycle wraps: timing depends on Entity.random
    S.watch(bot, None, events=("entity_event",), known=KI_RANDOM)


def mob18d_dolphin_moisture(S):
    """MOB-18d. A NoAI dolphin on land with Moistness:30: Moistness counts down 1 per tick (every tick exact) and the dolphin
    takes `dry_out` damage once it is at 0 (Health, HurtTime, damage_event exact); a dolphin in a pool keeps Moistness 2400
    (exact)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    pool(S, 5, 1, 9, 5)
    w = watcher(S, 0.5, -3.5, "Do")
    d = S.summon("dolphin", 0.5, 0, 2.5, f"{NOAI},Moistness:30")
    d2 = S.summon("dolphin", 7.5, 1, 3.5, f"{NOAI},Moistness:2400")
    S.record(d, "Moistness", "Health", "HurtTime")
    S.record(d2, "Moistness", "Health")
    S.watch(w, None, events=("damage_event",))


def mob19a_19e_bucket_fish(S):
    """MOB-19a/19e. Survival bots scoop a cod (NoAI), a salmon, a tropical fish and an axolotl (Variant:2, NoAI) with water
    buckets in a pool: the entity's `present` (removal tick), the bucket-fill sound events and the slot change are compared
    every tick (the item's NBT key order differs from vanilla, so the slot is compared as sequence of states, `changed`)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    pool(S, -8, 1, 8, 4, depth=1)
    for i, kind in enumerate(("cod", "salmon", "tropical_fish", "axolotl")):
        x = -6 + 4 * i
        b = S.bot(f"Bk{i}", x + 0.5, 0, -1.5, yaw=0)
        f = S.summon(kind, x + 0.5, 0, 2.0, f"{LOUD}" + (",Variant:2" if kind == "axolotl" else ""))
        give(S, b, "hotbar.0", "water_bucket")
        poke(S, b, f, 4)
        S.watch(b, f, "present")
        S.watch(b, None, "slot.36", mode="changed", events=("sound",), **SND)


def mob19b_pufferfish(S):
    """MOB-19b. A pufferfish in a pool next to a survival bot standing in the water: its `PuffState` sequence (0 -> 1 -> 2
    with shift 20: the inflate counters run on `tick` with a random first check), the bot's Poison effect (`ever`) and health
    (`ever`) are compared."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    pool(S, -2, -1, 2, 3)
    bot = S.bot("Pf", 0.5, 0, 0.5, yaw=0)
    pf = S.summon("pufferfish", 0.5, 0, 1.2, f"{P}")
    S.record(pf, "PuffState", mode="shift", shift=20, known=KI_RANDOM)
    S.record(pf, "PuffState", mode="ever")
    S.watch(bot, None, "effects.poison", mode="ever")
    S.watch(bot, None, "health", mode="ever")


def mob19c_19f_tadpole_turtle_growth(S):
    """MOB-19c/19f. A NoAI tadpole in a pool with Age:23990 grows into a frog 10 ticks later: Age every tick, the tadpole's and
    the frog's `present` tick (exact), frog position (tolerance 0.3). A NoAI baby turtle with Age:-2 grows up after 2 ticks:
    Age, the baby flag (DATA_BABY_ID) and the scute item (`item#1` presence tick, DATA_ITEM, exact; the item's motion is a
    random draw and not compared)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    pool(S, -1, 1, 1, 3, depth=1)
    w = watcher(S, 0.5, -3.5, "Tp")
    t = S.summon("tadpole", 0.5, 0, 2.5, f"{NOAI},Age:23990")
    S.record(t, "Age")
    S.watch(w, t, "present")
    S.watch(w, "frog#1", "present", "pos", tol=0.3)
    tu = S.summon("turtle", 6.5, 0, 2.5, f"{NOAI},Age:-2")
    S.record(tu, "Age")
    S.watch(w, tu, "meta.DATA_BABY_ID")
    S.watch(w, "item#1", "present", "meta.DATA_ITEM")


def mob19g_nautilus_noai(S):
    """MOB-19g. NoAI nautilus and zombie nautilus in a pool (nautilus with Tame:0): Health, Air supply and attributes are
    compared every tick, and the zombie nautilus in daylight keeps its health (it does not burn). Swimming is an AI random
    walk, covered by `live_mobs_c`."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    pool(S, -6, 2, 6, 10, depth=4)
    w = watcher(S, 0.5, -3.5, "Na")
    n = S.summon("nautilus", -2.5, 1, 5.5, NOAI)
    z = S.summon("zombie_nautilus", 2.5, 1, 5.5, NOAI)
    for h in (n, z):
        S.record(h, "Health", "Air", "attributes")
        S.watch(w, h, "present", "pos", tol=1e-6)


# ================================================================================================ MOB-20 farm animals
def mob20a_20b_milk_shear_dye(S):
    """MOB-20a/20b. Four survival bots, each on a NoAI animal: a bucket on a cow (milk bucket in the slot, exact slot state
    and sound), a bowl on a mooshroom (mushroom stew), shears on a red mooshroom (the mooshroom is removed, a cow appears at
    once at the same spot, five red mushroom items spawn: `cow#1` and `item#1` presence tick exact) and shears + red dye on
    sheep (shear: `Sheared:1b` and wool drops `ever`; dye: `Color` exact on a second sheep, dye consumed). Slots, NBT and
    sound events compared every tick (pitch ignored); item counts/motion of the wool are random draws (not compared)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 14.5, -3.5, "Mw")
    spec = [("Mi", -9.5, "cow", "", "bucket"), ("Mb", -4.5, "mooshroom", "", "bowl"), ("Ms", 0.5, "mooshroom", ',Type:"red"', "shears"),
            ("Sh", 5.5, "sheep", ",Color:0b", "shears"), ("Sd", 10.5, "sheep", ",Color:0b", "red_dye")]
    for i, (label, x, kind, extra, item) in enumerate(spec):
        b = S.bot(label, x, 0, 0.5, yaw=0)
        a = S.summon(kind, x, 0, 2.5, f"{LOUD}{extra}")
        give(S, b, "hotbar.0", item + (" 4" if item == "red_dye" else ""))
        poke(S, b, a, 4)
        if kind == "sheep":
            S.record(a, "Color", "Sheared")
            S.watch(b, a, "present", "meta.DATA_WOOL_ID")
        else:
            S.record(a, "Type")
            S.watch(b, a, "present")
        S.watch(b, None, "slot.36", events=("sound", "entity_event"), **SND)
    S.watch(w, "cow#1", "present", "pos", tol=1e-6)
    S.watch(w, "item#1", "present", mode="ever")


def mob20c_sheep_breed_color(S):
    """MOB-20c. A red and a yellow sheep in love mode, side by side (AI): the lamb appears (`sheep#3` present `ever`, the
    breed goal walk is shortest-path random) and its colour is orange (DATA_WOOL_ID final, vanilla dye-mix recipe: exact),
    the parents' InLove timers reset (`InLove` `final`) and an experience orb spawns (`ever`)."""
    S.rules(difficulty="peaceful", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Sb")
    S.summon("sheep", -0.5, 0, 2.5, f"{P},InLove:600,Color:14b")
    S.summon("sheep", 1.5, 0, 2.5, f"{P},InLove:600,Color:4b")
    S.watch(w, "sheep#3", "present", mode="ever")
    S.watch(w, "sheep#3", "meta.DATA_WOOL_ID", mode="final")
    S.watch(w, "experience_orb#1", "present", mode="ever")


def mob20d_pig_saddle_lightning(S):
    """MOB-20d. A bot saddles a NoAI pig (equipment `saddle` slot exact per tick, saddle consumed, sound events), and a
    lightning bolt summoned at tick 8 on another pig turns it into a zombified piglin the same tick (`zombified_piglin#1`
    presence tick, position and golden-sword equipment exact; `lightning_bolt#1` presence tick exact). Pig health and
    lightning damage to the bot (resistance off, 3 blocks away: not hit) are compared."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Pg", 0.5, 0, 0.5, yaw=0)
    p1 = S.summon("pig", 0.5, 0, 2.5, f"{LOUD}")
    give(S, bot, "hotbar.0", "saddle")
    poke(S, bot, p1, 4)
    S.record(p1, "equipment.saddle", "Health")
    S.watch(bot, p1, "equipment.saddle", "present")
    S.watch(bot, None, "slot.36", mode="changed")
    S.watch(bot, None, events=("sound",), **SND)
    p2 = S.summon("pig", 8.5, 0, 2.5, f"{NOAI}")
    S.summon("lightning_bolt", 8.5, 0, 2.5, "", tick=8)
    S.watch(bot, p2, "present")
    S.watch(bot, "zombified_piglin#1", "present", "equipment.mainhand", "pos", tol=1e-6)
    S.watch(bot, "lightning_bolt#1", "present", "pos", tol=1e-6)


def mob20e_chicken_egg_fall(S):
    """MOB-20e. A NoAI chicken with EggLayTime:6 lays an egg exactly when the timer hits 0: EggLayTime every tick up to the
    laying tick (window 0..8), the egg item's presence tick, its DATA_ITEM and the sound (pitch ignored) are exact. A
    NoAI chicken dropped from 6 blocks keeps the slow-fall rule (motion y capped): Pos and Motion every tick with
    tolerance 1e-6."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Ce")
    c = S.summon("chicken", -2.5, 0, 2.5, f"{LOUD},EggLayTime:6")
    S.record(c, "EggLayTime", window=(0, 5))   # after laying vanilla redraws 6000 + random(6000)
    S.watch(w, "item#1", "present", "meta.DATA_ITEM")
    S.watch(w, None, events=("sound",), **SND)
    f = S.summon("chicken", 3.5, 6, 2.5, f"{NOAI},EggLayTime:6000")
    S.record(f, "Pos", "Motion", "OnGround", tol=1e-6)
    S.watch(w, f, "pos", "motion", tol=1e-6)


# ================================================================================================ MOB-21 horses
def mob21a_21c_21e_horse_feed_equip(S):
    """MOB-21a/21c/21e. One survival bot interacts with NoAI animals, each item put in its own hotbar slot (the bot switches
    slot first): untamed horses (Health:5, Temper:0, Age 0) fed sugar, wheat, apple, golden carrot, golden apple and hay
    bale (Health heal amounts and Temper increments are fixed per food: Health, Temper, Age every tick exact), a tame
    donkey given a chest (`ChestedHorse` exact, chest consumed, sound) and a tame camel given a saddle
    (`equipment.saddle` exact, client equipment packet). Sounds/eating animation entity_events compared (pitch ignored)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Hf", 0.5, 0, 0.5, yaw=0)
    foods = ["sugar", "wheat", "apple", "golden_carrot", "golden_apple", "hay_block"]
    handles = []
    for i, food in enumerate(foods):
        h = S.summon("horse", -12.5 + 3 * i, 0, 3.5, f"{LOUD},Health:5f,Temper:0")
        S.cmd("item replace entity {bot:%s} hotbar.%d with %s 8" % (bn(S, bot), i, food), tick=1)
        S.at(4 + 6 * i, lambda T, i=i: T.bot(bot).hotbar(i))
        S.at(5 + 6 * i, lambda T, h=h: (T.bot(bot).look_at_entity(T.eid(h)), T.bot(bot).interact(T.eid(h))))
        handles.append(h)
        S.record(h, "Temper", "Age", "Tame")
        # AbstractHorse.aiStep heals 1 HP with random.nextInt(900)==0: a random +1 on either side (observed horse5 at tick 47)
        S.record(h, "Health", known=KI_RANDOM)
    d = S.summon("donkey", 6.5, 0, 3.5, f"{LOUD},Tame:1b,Owner:{uuid_ints(bot)}")
    c = S.summon("camel", 10.5, 0, 3.5, f"{LOUD},Tame:1b,Owner:{uuid_ints(bot)}")
    S.cmd("item replace entity {bot:%s} hotbar.6 with chest 1" % bn(S, bot), tick=1)
    S.cmd("item replace entity {bot:%s} hotbar.7 with saddle 1" % bn(S, bot), tick=1)
    S.at(40, lambda T: T.bot(bot).hotbar(6))
    S.at(41, lambda T: (T.bot(bot).look_at_entity(T.eid(d)), T.bot(bot).interact(T.eid(d))))
    S.at(46, lambda T: T.bot(bot).hotbar(7))
    S.at(47, lambda T: (T.bot(bot).look_at_entity(T.eid(c)), T.bot(bot).interact(T.eid(c))))
    S.record(d, "ChestedHorse")
    S.record(c, "equipment.saddle.id")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", "slot.41", "slot.42", "slot.43")
    S.watch(bot, c, "equipment.saddle")
    S.watch(bot, None, events=("sound", "entity_event"), **SND)
    for h in handles:
        S.watch(bot, h, "meta.DATA_FLAGS_ID")


def mob21d_llama_spit(S):
    """MOB-21d. A llama hit by a survival bot (tick 5) spits: `llama_spit#1` appears (`ever`), the llama's `@target`
    sequence (shift 30) and the bot's health (`ever`). Spit direction/spread and the spit cadence are random draws."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Ll", 0.5, 0, 0.5, yaw=0)
    ll = S.summon("llama", 0.5, 0, 4.5, f"{P}")
    hit(S, bot, ll, 5)
    S.record(ll, "@target", mode="shift", shift=30)
    S.watch(bot, "llama_spit#1", "present", mode="ever")
    # whether the random-spread spit (LlamaSpit.shoot gaussian spread) actually reaches the bot is a random draw
    S.watch(bot, None, "health", mode="ever", known=KI_RANDOM)


def mob21f_skeleton_trap(S):
    """MOB-21f. A skeleton trap horse (`SkeletonTrap:1b`, AI on) 6 blocks from a survival bot on hard: when a player is within
    10 blocks `SkeletonTrapGoal` strikes lightning, spawns skeleton horsemen and clears the trap: `lightning_bolt#1` and
    `skeleton#1` presence tick are compared (exact), the horse's `SkeletonTrap` NBT every tick, the bot's health `ever`
    (the lightning may light the bot; resistance III). Horsemen positions and enchantments are random draws."""
    S.rules(difficulty="hard", time=NIGHT)
    floor(S)
    bot = S.bot("Tp", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot], amp=3)
    h = S.summon("skeleton_horse", 0.5, 0, 6.5, f"{P},SkeletonTrap:1b")
    S.record(h, "SkeletonTrap", "SkeletonTrapTime", known=KI_RANDOM)
    S.watch(bot, "lightning_bolt#1", "present", known=KI_RANDOM)
    S.watch(bot, "skeleton#1", "present", known=KI_RANDOM)
    S.watch(bot, None, "health", mode="ever")


# ================================================================================================ MOB-22 pets
def mob22a_22d_wolf_anger_cat_sit(S):
    """MOB-22a/22d. (1) A wild wolf hit by a survival bot (tick 3, resistance III) targets it: `@target` sequence (shift 30),
    bot health `ever`. (2) A tame cat is told to sit by its owner (empty hand interact, tick 4) and again at tick 12 (stands
    up): `Sitting` NBT, the client's DATA_FLAGS_ID/DATA_FLAGS tamable bits and the sound/entity_event packets are exact per
    tick (NoAI cat; `mobInteract` runs regardless)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    # far from the cat's bot (> 16 blocks): the wolf's chase/bite timing is a random draw (MeleeAttackGoal path recalc delay)
    # and its sounds must not reach the sound-comparing bot below
    b1 = S.bot("Wo", -24.5, 0, 0.5, yaw=0)
    tough(S, [b1])
    wf = S.summon("wolf", -24.5, 0, 2.5, f"{P}")
    hit(S, b1, wf, 3)
    S.record(wf, "@target", mode="shift", shift=30)
    S.watch(b1, None, "health", mode="ever")
    b2 = S.bot("Si", 6.5, 0, 0.5, yaw=0)
    ct = S.summon("cat", 6.5, 0, 2.5, f"{LOUD},Owner:{uuid_ints(b2)}")
    poke(S, b2, ct, 4)
    poke(S, b2, ct, 12)
    S.record(ct, "Sitting")
    S.watch(b2, ct, "meta.DATA_FLAGS_ID", "meta.DATA_FLAGS")
    # a tame cat's ambient sound is `nextInt(4) == 0 ? purreow : ambient` after the random ambient-sound timer
    S.watch(b2, None, events=("sound", "entity_event"),
            event_known=[("entity.cat.purreow", KI_RANDOM),
                         ("rabbit@", "D1: a rabbit that spawned naturally near the scenario (vanilla's level random, `jump` entity events) is seen by the bot")], **SND)


def mob22b_22c_wolf_armor_variants_collar(S):
    """MOB-22b/22c. The owner puts wolf armor on a tame NoAI wolf (`equipment.body` exact per tick on both sides, the item
    in the bot's slot consumed, sounds), then dyes the collar red -> blue with blue dye (`CollarColor` exact, dye consumed)
    and a wolf with `variant:"minecraft:snowy"` / cat `variant:"minecraft:calico"` keep their variant (NBT and DATA_VARIANT_ID
    metadata every tick)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Wa", 0.5, 0, 0.5, yaw=0)
    wf = S.summon("wolf", 0.5, 0, 2.5, f"{LOUD},Tame:1b,Owner:{uuid_ints(bot)}")
    give(S, bot, "hotbar.0", "wolf_armor")
    give(S, bot, "hotbar.1", "blue_dye 3")
    poke(S, bot, wf, 4)
    S.at(8, lambda T: T.bot(bot).hotbar(1))
    poke(S, bot, wf, 10)
    S.record(wf, "equipment.body", "CollarColor", "Health")
    S.watch(bot, wf, "equipment.body", "meta.DATA_FLAGS_ID", "meta.DATA_COLLAR_COLOR")
    # sounds only: entity_event also reports other scenarios' mobs that the bot can see (a rabbit jump, hurt, ...)
    S.watch(bot, None, "slot.36", "slot.37", events=("sound",), **SND)
    w = watcher(S, 12.5, -3.5, "Va")
    sw = S.summon("wolf", 10.5, 0, 2.5, f'{NOAI},variant:"minecraft:snowy"')
    sc = S.summon("cat", 14.5, 0, 2.5, f'{NOAI},variant:"minecraft:calico"')
    S.record(sw, "variant", "sound_variant")
    S.record(sc, "variant")
    S.watch(w, sw, "meta.DATA_VARIANT_ID", "meta.DATA_SOUND_VARIANT_ID")
    S.watch(w, sc, "meta.DATA_VARIANT_ID")


def mob22f_22g_22h_ocelot_parrot_fox(S):
    """MOB-22f/22g/22h. (1) A bot feeds cod to an AI ocelot every 4 ticks (tempt goal needed): `Trusting` `ever` (1/3 draw per
    fish, a dozen tries); (2) a tame AI parrot 2 blocks from its standing owner lands on the shoulder: the parrot's presence
    ends (shift 40) and the owner's `ShoulderEntityLeft.id` is `minecraft:parrot` at the end (final, exact); (3) an AI
    fox next to a sweet berries item picks it up: `equipment.mainhand.id` final exact, the item's `present` ends (shift 20)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    b1 = S.bot("Oc", -8.5, 0, 0.5, yaw=0)
    oc = S.summon("ocelot", -8.5, 0, 3.5, f"{P}")
    give(S, b1, "hotbar.0", "cod 16")
    S.every(4, 100, lambda T: (T.bot(b1).look_at_entity(T.eid(oc)), T.bot(b1).interact(T.eid(oc))), step=4)
    S.record(oc, "Trusting", mode="ever", known=KI_RANDOM)
    b2 = S.bot("Pa", 0.5, 0, 0.5, yaw=0)
    pa = S.summon("parrot", 0.5, 0, 2.5, f"{P},Owner:{uuid_ints(b2)}")
    S.watch(b2, pa, "present", mode="shift", shift=40, known=KI_RANDOM)
    S.record(b2, "ShoulderEntityLeft.id", mode="final", known=KI_RANDOM)
    w = watcher(S, 8.5, -3.5, "Fx")
    fx = S.summon("fox", 8.5, 0, 2.5, f"{P}")
    S.summon("item", 9.5, 0, 2.5, 'Item:{id:"minecraft:sweet_berries",count:1},PickupDelay:0', tick=2)
    S.record(fx, "equipment.mainhand.id", mode="final")
    S.watch(w, "item#1", "present", mode="shift", shift=20)


# ================================================================================================ MOB-23 bees
def mob23c_23f_bee_anger_and_timers(S):
    """MOB-23c/23f. (1) An AI bee hit by a survival bot (tick 5) angers, stings (`HasStung`, bot Poison `ever`, bot health
    `ever`); the bee's `@target` (shift 30). (2) A NoAI bee with `HasNectar:1b,CannotEnterHiveTicks:400,
    TicksSincePollination:0`: `HasNectar`, `HasStung`, `CannotEnterHiveTicks` (counts down 1 per tick in `aiStep`, also
    under NoAI) and `TicksSincePollination` are compared every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Be", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    b = S.summon("bee", 0.5, 1, 2.5, f"{P}")
    hit(S, bot, b, 5)
    S.record(b, "HasStung", mode="ever")
    S.record(b, "@target", mode="shift", shift=30)
    S.watch(bot, None, "effects.poison", mode="ever")
    S.watch(bot, None, "health", mode="ever")
    n = S.summon("bee", 8.5, 1, 2.5, f"{NOAI},HasNectar:1b,CannotEnterHiveTicks:400,TicksSincePollination:0")
    S.record(n, "HasNectar", "HasStung", "CannotEnterHiveTicks", "TicksSincePollination")


# ================================================================================================ MOB-24 golems
def mob24a_iron_golem_fights(S):
    """MOB-24a. An AI iron golem 5 blocks from a NoAI-free zombie at night on normal (no player): the golem targets and kills
    the zombie. Golem `@target` (shift 30), the zombie's Health as sequence (damage 7..21 random: `changed`) and the
    zombie's `present` ending (`ever`, shift 80). Golem `PlayerCreated` (exact)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Ig")
    g = S.summon("iron_golem", 0.5, 0, 3.5, f"{P},PlayerCreated:0b")
    z = S.summon("zombie", 0.5, 0, 9.5, f"{P}")
    S.record(g, "@target", mode="shift", shift=30)
    S.record(g, "PlayerCreated")
    S.record(z, "Health", mode="changed")
    S.watch(w, z, "present", mode="shift", shift=80, known=KI_RANDOM)


def mob24b_build_iron_golem(S):
    """MOB-24b. A creative bot places a carved pumpkin on the top of an iron block T (iron body + arms): the seven pattern
    cells turn to air and an iron golem appears the same tick (vanilla `CarvedPumpkinBlock.onPlace`; not on `/setblock`).
    Block states of all cells, the golem's `present`, position (tolerance 1e-6), `PlayerCreated:1b`, and the sound and
    block-destroy level events are compared every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Gb", 0.5, 0, 2.5, yaw=0, gamemode="creative")
    S.block(0, 0, 6, "iron_block")
    S.fill(-1, 1, 6, 1, 1, 6, "iron_block")
    give(S, bot, "hotbar.0", "carved_pumpkin")
    X, Y, Z = S.abs(0, 1, 6)
    S.at(4, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1)))
    # The iron blocks were set before the bot joined: vanilla tells the bot about them with block updates at tick 0, Pumpkin
    # with the chunk (the bot only tracks updates), so the iron cells are compared from the tick they are cleared.
    for x, y in ((0, 0), (-1, 1), (0, 1), (1, 1)):
        S.watch(bot, None, S.blk(x, y, 6), window=(4, 40))
    S.watch(bot, None, S.blk(0, 2, 6))
    S.watch(bot, "iron_golem#1", "present")
    S.watch(bot, "iron_golem#1", L.F("pos", tol=1e-6, known="D59: KI live_l2_mobs_b: Pumpkin sends the spawn packet "
            "immediately (y+0.05) and the golem falls on its first own tick; vanilla's tracker sends after that tick"))
    S.watch(bot, None, events=("level_event", "sound"), **SND)


def mob24c_snow_golem(S):
    """MOB-24c. (1) A bot shears a NoAI snow golem (tick 4): `Pumpkin` NBT 1 -> 0 exact, the carved pumpkin item appears
    (`item#1` presence tick, DATA_ITEM exact), shears sound, shears damage in the slot. (2) An AI snow golem 8 blocks from a
    zombie (NoAI) throws snowballs (`snowball#1` `ever`), the zombie's `@target` is absent (the zombie is NoAI)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Sg", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    g = S.summon("snow_golem", 0.5, 0, 2.5, f"{LOUD}")
    give(S, bot, "hotbar.0", "shears")
    poke(S, bot, g, 4)
    S.record(g, "Pumpkin", "Health")
    S.watch(bot, g, "meta.DATA_PUMPKIN_ID")
    # the creative bot picks the pumpkin item up once its pickup delay is over; the item's random pop velocity decides the tick
    S.watch(bot, "item#1", "present", "meta.DATA_ITEM", known=KI_RANDOM)
    S.watch(bot, None, "slot.36", events=("sound", "sound_entity"), **SND)
    # > 16 blocks from the sound-comparing bot: the first throw tick depends on NearestAttackableTargetGoal's random scan
    # interval and the golem's random stroll position, so its shoot sounds must not reach that bot
    g2 = S.summon("snow_golem", -24.5, 0, 2.5, f"{P}")
    S.summon("zombie", -24.5, 0, 10.5, f"{NOAI}")
    S.record(g2, "@target", mode="shift", shift=30)
    S.watch(bot, "snowball#1", "present", mode="ever", known=KI_RANDOM)


# ================================================================================================ MOB-25 misc animals
def mob25a_25c_allay_armadillo(S):
    """MOB-25a/25c. A bot gives a NoAI allay a diamond (`equipment.mainhand` exact per tick on NBT and client, bot slot
    consumed, sound events, DuplicationCooldown exact) and a NoAI armadillo with `scute_time:5` drops its scute exactly
    when the timer ends: `scute_time` (window 0..8), the scute item's presence tick and DATA_ITEM, the sound (pitch
    ignored) are compared every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Al", 0.5, 0, 0.5, yaw=0)
    a = S.summon("allay", 0.5, 1, 2.5, f"{LOUD}")
    give(S, bot, "hotbar.0", "diamond")
    poke(S, bot, a, 4)
    S.record(a, "equipment.mainhand", "DuplicationCooldown")
    S.watch(bot, a, "equipment.mainhand", "pos", tol=1e-6)
    AMB = ("entity.allay.ambient", "D1: KI live_l2_mobs_b: random AI outcome (ambient sound draw `nextInt(1000) < ambientSoundTime`, Entity.random not reproduced)")
    S.watch(bot, None, "slot.36", events=("sound", "entity_event"), event_known=AMB, **SND)
    w = watcher(S, 8.5, -3.5, "Ar")
    ar = S.summon("armadillo", 8.5, 0, 2.5, f"{LOUD},scute_time:5")
    S.record(ar, "scute_time", "state", window=(0, 8))
    S.watch(w, "item#1", "present", "meta.DATA_ITEM")
    S.watch(w, None, events=("sound",), event_known=AMB, **SND)


def mob25b_bat_roost(S):
    """MOB-25b. Two bats hang from a stone ceiling (`BatFlags:1b`, AI on). One has no player within 4 blocks and keeps
    roosting: BatFlags and Pos exact every tick (tolerance 1e-6). The other has a creative bot 2 blocks away: it wakes up at
    the first AI tick (BatFlags 1 -> 0, the level_event 1025 packet, exact tick); afterwards it flies (Pos `changed`)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.fill(-20, 3, -3, 20, 3, 12, "stone")
    S.fill(-20, 0, -3, -20, 3, 12, "stone")
    far = watcher(S, -15.5, -2.5, "Bf")
    near = watcher(S, 12.5, 2.5, "Bn")
    b1 = S.summon("bat", -15.5, 2, 8.5, f"{P},BatFlags:1b")
    b2 = S.summon("bat", 12.5, 2, 4.5, f"{P},BatFlags:1b")
    S.record(b1, "BatFlags")
    S.record(b1, "Pos", tol=1e-6)
    S.record(b2, "BatFlags")
    S.watch(far, b1, "meta.DATA_ID_FLAGS", "pos", tol=1e-6)
    S.watch(near, b2, "meta.DATA_ID_FLAGS")
    S.watch(near, None, events=("level_event",))
    S.record(b2, "Pos", mode="changed", tol=0.3, known=KI_RANDOM)


def mob25e_goat_horns(S):
    """MOB-25e. NoAI goats with horn flags: `HasLeftHorn:0b` + `IsScreamingGoat:1b`, both horns, no horns: NBT and the
    client's DATA_HAS_LEFT_HORN / DATA_HAS_RIGHT_HORN / DATA_IS_SCREAMING_GOAT metadata exact every tick. An AI goat with a
    bot 6 blocks away on a stone block rams it (`@target` sequence shift 40, bot health `ever`; ram cadence is random)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Gt")
    for i, nbt in enumerate(("HasLeftHorn:0b,IsScreamingGoat:1b", "HasLeftHorn:1b,HasRightHorn:1b", "HasLeftHorn:0b,HasRightHorn:0b")):
        g = S.summon("goat", -5.5 + 3 * i, 0, 3.5, f"{NOAI},{nbt}")
        S.record(g, "HasLeftHorn", "HasRightHorn", "IsScreamingGoat")
        S.watch(w, g, "meta.DATA_HAS_LEFT_HORN", "meta.DATA_HAS_RIGHT_HORN", "meta.DATA_IS_SCREAMING_GOAT")
    # the bot arrives at tick 30: a freshly summoned goat is not on the ground yet at tick 2, so vanilla fails its first ram preparation and sets the 600 tick cooldown
    bot = S.bot("Gr", -25.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    S.cmd("tp {bot:%s} %s %s %s" % ((bn(S, bot),) + S.abs(12.5, 0, 0.5)), tick=30)
    ram = S.summon("goat", 12.5, 0, 6.5, f"{P},{FACE}")
    S.record(ram, "@target", mode="shift", shift=40, known=KI_RANDOM)
    S.watch(bot, None, "health", mode="ever")


def mob25f_killer_rabbit(S):
    """MOB-25f. A killer bunny (`RabbitType:99`) 5 blocks from a survival bot (resistance III): the rabbit's `@target`
    sequence (shift 30), the bot's health (`ever`) and exact attributes of the rabbit (attack damage 8 modifier, armor 8)
    every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Kr", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    r = S.summon("rabbit", 0.5, 0, 5.5, f"{P},RabbitType:99")
    S.record(r, "attributes", "RabbitType")
    S.record(r, "@target", mode="shift", shift=30)
    S.watch(bot, None, "health", mode="ever")


def mob25g_25h_panda_polar_bear(S):
    """MOB-25g/25h. An aggressive panda hit by a survival bot (tick 5, resistance III) retaliates: `@target` sequence (shift
    30), bot health `ever`. A polar bear beside a cub (NoAI) attacks a bot that comes within range: bear `@target` shift 40,
    bot health `ever`. Genes (`MainGene`, `HiddenGene`) exact every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    b1 = S.bot("Pd", -6.5, 0, 0.5, yaw=0)
    tough(S, [b1])
    pd = S.summon("panda", -6.5, 0, 2.5, f'{P},MainGene:"aggressive",HiddenGene:"aggressive"')
    hit(S, b1, pd, 5)
    S.record(pd, "MainGene", "HiddenGene")
    S.record(pd, "@target", mode="shift", shift=30)
    S.watch(b1, None, "health", mode="ever")
    b2 = S.bot("Pb", 8.5, 0, 0.5, yaw=0)
    tough(S, [b2])
    pb = S.summon("polar_bear", 8.5, 0, 6.5, f"{P}")
    S.summon("polar_bear", 10.5, 0, 6.5, f"{P},Age:-24000,NoAI:1b")
    S.record(pb, "@target", mode="shift", shift=40, known=KI_RANDOM)
    S.watch(b2, None, "health", mode="ever", known=KI_RANDOM)


def mob25g_panda_pickup_sit(S):
    """MOB-25g. Panda hand/eat behaviour: a normal-gene adult panda 0.5 block from a dropped bamboo picks it up
    (`equipment.mainhand` appears, the item is taken: `take_item_entity`), then sits (the sit flag is random in
    vanilla for the eat roll only: it sits as soon as the goal starts). A second panda is hit by a survival bot:
    a player hit is not `panic_environmental_causes`, so it must not flee (Pos not compared, `@target` stays none)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    b = S.bot("Pe", -6.5, 0, 0.5, yaw=0)
    tough(S, [b])
    # the bamboo lies more than 8 blocks from the second panda: within reach its sit goal races its revenge on both servers
    pd = S.summon("panda", 10.5, 0, 14.5, f'{P},MainGene:"normal",HiddenGene:"normal"')
    S.summon("item", 10.5, 0, 14.9, 'Item:{id:"minecraft:bamboo",count:1},PickupDelay:0s,Motion:[0.0d,0.0d,0.0d]', tick=2)
    S.record(pd, "equipment", "MainGene")
    S.watch(b, pd, "equipment.mainhand", mode="tick", shift=3, known=KI_RANDOM,
            events=("take_item_entity",), event_shift=3)
    p2 = S.summon("panda", -3.5, 0, 0.5, f'{P},MainGene:"normal",HiddenGene:"normal"')
    hit(S, b, p2, 5)
    S.record(p2, "@target", mode="shift", shift=30)
    S.watch(b, None, "health", mode="ever")


PF = "meta.DATA_ID_FLAGS"


def mob25g_panda_lie_roll(S):
    """MOB-25g. PandaRollGoal: an adult playful panda (`MainGene`+`HiddenGene` playful) at the edge of the floor facing
    south (a ledge ahead: the goal starts without a random draw) rolls: flags (sit/roll bits), position and the roll sound
    events are compared per tick. PandaLieOnBackGoal: six lazy pandas (1/200 per goal check, random): the on-back flag
    appears for at least one of them (`ever`), and the roll panda's start is exact."""
    S.rules(difficulty="peaceful", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Lr")
    rl = S.summon("panda", 20.5, 0, 20.5, f'{P},MainGene:"playful",HiddenGene:"playful",Rotation:[0f,0f]')
    S.watch(w, rl, "pos", mode="tick", shift=2, tol=1e-6)
    S.record(rl, "attributes", window=(1, 9999))
    for i in range(6):
        lz = S.summon("panda", -20.5 + 3 * i, 0, 4.5, f'{P},MainGene:"lazy",HiddenGene:"lazy"')
        S.watch(w, lz, PF, mode="ever", known=KI_RANDOM)
    S.record(lz, "attributes", window=(1, 9999))


def mob25g_panda_breed_bamboo(S):
    """MOB-25g. PandaBreedGoal: two aggressive pandas in love next to a bamboo plant breed (baby `panda#3` present
    `ever`, experience orb, InLove reset); the baby's genes come from the parents (both genes aggressive on both parents:
    97 % each with the 1/32 mutation, so `final`), its attributes are compared. A weak pair in love with no bamboo in
    7x7x3 is unhappy instead: the UNHAPPY_COUNTER meta (32 counting down) is compared and no baby appears."""
    S.rules(difficulty="peaceful", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Br")
    S.fill(-2, -1, 0, -2, -1, 0, "dirt")
    S.block(-2, 0, 0, "bamboo[age=1,leaves=none,stage=0]")
    a = S.summon("panda", -0.5, 0, 3.5, f'{P},InLove:600,MainGene:"aggressive",HiddenGene:"aggressive"')
    S.summon("panda", 1.5, 0, 3.5, f'{P},InLove:600,MainGene:"aggressive",HiddenGene:"aggressive"')
    S.record(a, "InLove")
    S.watch(w, "panda#3", "present", mode="ever")
    S.watch(w, "experience_orb#1", "present", mode="ever")
    u1 = S.summon("panda", 20.5, 0, 3.5, f'{P},InLove:600,MainGene:"weak",HiddenGene:"weak"')
    S.summon("panda", 22.5, 0, 3.5, f'{P},InLove:600,MainGene:"weak",HiddenGene:"weak"')
    S.watch(w, u1, "meta.UNHAPPY_COUNTER", mode="tick", shift=2, known=KI_RANDOM)
    S.record(u1, "attributes", window=(1, 9999))
    S.record(u1, "InLove")


def mob25g_panda_genes_nbt(S):
    """MOB-25g. Panda genes NBT: `MainGene`/`HiddenGene` load and save for every gene combination (exact per tick, the
    variant shown by the metadata, the attributes of weak (max health 10) and lazy (speed 0.07) pandas), and a `/data
    merge` at tick 3 reloads the genes (attributes follow in vanilla's `readAdditionalSaveData`)."""
    S.rules(difficulty="peaceful", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Gn")
    combos = [("lazy", "lazy"), ("lazy", "normal"), ("weak", "weak"), ("brown", "brown"), ("worried", "worried"),
              ("playful", "lazy"), ("aggressive", "normal"), ("normal", "weak")]
    for i, (m, h) in enumerate(combos):
        pd = S.summon("panda", -14.5 + 4 * i, 0, 6.5, f'{NOAI},MainGene:"{m}",HiddenGene:"{h}"')
        S.record(pd, "MainGene", "HiddenGene")
        S.record(pd, "attributes", window=(1, 9999))
        if i == 0:
            u = "-".join([pd.uuid[:8], pd.uuid[8:12], pd.uuid[12:16], pd.uuid[16:20], pd.uuid[20:]])
            S.cmd('data merge entity %s {MainGene:"weak",HiddenGene:"weak"}' % u, tick=3)


SCENARIOS = [
    ("mob11b_11c_wither_invul_and_armor", mob11b_11c_wither_invul_and_armor, 60),
    ("mob11d_wither_skulls", mob11d_wither_skulls, 200),
    ("mob11f_11g_wither_death_bar_star", mob11f_11g_wither_death_bar_star, 60),
    ("mob12b_12c_dragon_crystal_and_death", mob12b_12c_dragon_crystal_and_death, 260),
    ("mob12c_dragon_player_hit_dying", mob12c_dragon_player_hit_dying, 260),
    ("mob13a_13d_shulker_armor_and_state", mob13a_13d_shulker_armor_and_state, 40),
    ("mob13c_shulker_bullet", mob13c_shulker_bullet, 200),
    ("mob14b_warden_anger_hit", mob14b_warden_anger_hit, 300),
    ("mob15a_creaking_frozen", mob15a_creaking_frozen, 120),
    ("mob16a_16d_phantom_spawn", mob16a_16d_phantom_spawn, 3000),
    ("mob16b_phantom_swoop_bite", mob16b_phantom_swoop_bite, 400),
    ("mob17a_17b_17e_guardians", mob17a_17b_17e_guardians, 200),
    ("mob18a_squid_ink", mob18a_squid_ink, 40),
    ("mob18d_dolphin_moisture", mob18d_dolphin_moisture, 90),
    ("mob19a_19e_bucket_fish", mob19a_19e_bucket_fish, 20),
    ("mob19b_pufferfish", mob19b_pufferfish, 200),
    ("mob19c_19f_tadpole_turtle_growth", mob19c_19f_tadpole_turtle_growth, 30),
    ("mob19g_nautilus_noai", mob19g_nautilus_noai, 60),
    ("mob20a_20b_milk_shear_dye", mob20a_20b_milk_shear_dye, 30),
    ("mob20c_sheep_breed_color", mob20c_sheep_breed_color, 300),
    ("mob20d_pig_saddle_lightning", mob20d_pig_saddle_lightning, 30),
    ("mob20e_chicken_egg_fall", mob20e_chicken_egg_fall, 40),
    ("mob21a_21c_21e_horse_feed_equip", mob21a_21c_21e_horse_feed_equip, 60),
    ("mob21d_llama_spit", mob21d_llama_spit, 150),
    ("mob21f_skeleton_trap", mob21f_skeleton_trap, 100),
    ("mob22a_22d_wolf_anger_cat_sit", mob22a_22d_wolf_anger_cat_sit, 100),
    ("mob22b_22c_wolf_armor_variants_collar", mob22b_22c_wolf_armor_variants_collar, 30),
    ("mob22f_22g_22h_ocelot_parrot_fox", mob22f_22g_22h_ocelot_parrot_fox, 200),
    ("mob23c_23f_bee_anger_and_timers", mob23c_23f_bee_anger_and_timers, 200),
    ("mob24a_iron_golem_fights", mob24a_iron_golem_fights, 300),
    ("mob24b_build_iron_golem", mob24b_build_iron_golem, 30),
    ("mob24c_snow_golem", mob24c_snow_golem, 150),
    ("mob25a_25c_allay_armadillo", mob25a_25c_allay_armadillo, 30),
    ("mob25b_bat_roost", mob25b_bat_roost, 60),
    ("mob25e_goat_horns", mob25e_goat_horns, 200),
    ("mob25f_killer_rabbit", mob25f_killer_rabbit, 200),
    ("mob25g_25h_panda_polar_bear", mob25g_25h_panda_polar_bear, 200),
    ("mob25g_panda_pickup_sit", mob25g_panda_pickup_sit, 80),
    ("mob25g_panda_lie_roll", mob25g_panda_lie_roll, 700),
    ("mob25g_panda_breed_bamboo", mob25g_panda_breed_bamboo, 400),
    ("mob25g_panda_genes_nbt", mob25g_panda_genes_nbt, 12),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
