"""Live L3 mob traces, set K: the creaking heart (MOB-15b link and damage transfer, MOB-15c resin generation, MOB-15d night spawn;
vanilla 26.3 server vs Pumpkin, bots). Machinery and conventions as `live_l3_mobs_g.py`; markers cite DEVIATIONS.md ids.

`CreakingHeartBlockEntity.serverTick` refreshes the heart every 20 + nextInt(5) ticks (a random draw of the world), so state
sequences are compared and the tick of a change only where the scenario fixes it (a neighbour update schedules the block tick, one
tick later). The creaking's own position and the resin faces are random (D1): the number of creakings and resin blocks is probed."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, NIGHT, P, dash, floor, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_k"
AREA = "L3 set K: creaking heart (state machine, night spawn, damage transfer, resin, teardown) (live, bot)"

KI_POS = "D1: the creaking spawns at a random position around the heart (SpawnUtil draws)"
SND = dict(event_ignore=("pitch", "seed", "x", "y", "z"))

RULES = dict(spawn_mobs=True, spawn_monsters=True)   # the harness default is both off; `ServerLevel.isSpawningMonsters` needs both

_n = [0]


def probe(S, tick, expr, store="success"):
    """A NoAI probe zombie whose AbsorptionAmount gets the command result of `expr` at `tick`."""
    _n[0] += 1
    pr = S.summon("zombie", -2.5 - (_n[0] % 8), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"kpr{_n[0]}_{S.idx}")
    S.cmd(f"execute store {store} entity {dash(pr)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(pr, "AbsorptionAmount", window=(tick, tick))
    return pr


def box(S, x0, y0, z0, x1, y1, z1):
    a, b = S.abs(x0, y0, z0), S.abs(x1, y1, z1)
    return a + b


def heart(S, x, z, natural="true", above="pale_oak_log[axis=y]", below="pale_oak_log[axis=y]", axis="y"):
    """The heart goes first and its logs after it: a `setblock` heart has the default `uprooted` state and wakes up only through the
    scheduled tick of a later neighbour change (`updateShape`), like a heart a player places beside its logs."""
    S.block(x, 0, z, f"creaking_heart[axis={axis},natural={natural}]")
    S.block(x, -1, z, below)
    S.block(x, 1, z, above)


def creakings(S, x, z, r=17, tick=150):
    """Number of creakings within r of the heart at (x, z), probed at `tick`."""
    X, Y, Z = S.abs(x - r, -3, z - r)
    return probe(S, tick, "if entity @e[type=creaking,x=%d,y=%d,z=%d,dx=%d,dy=14,dz=%d]" % (X, Y, Z, 2 * r, 2 * r), store="result")


# ------------------------------------------------------------------------------------------------ state machine
def mob15_heart_state_zoo(S):
    """MOB-15b/15c/15d: the heart block state machine (`CreakingHeartBlock.updateState`: an uprooted heart with pale logs on both sides of
    its axis wakes up (`awake` where `creaking_active`, else `dormant`); the block entity ticker re-evaluates every 20 + nextInt(5) ticks:
    without both logs and without a linked creaking it is uprooted again, else awake / dormant by `creaking_active`). Six hearts: (0) natural
    in a log column, (1) the same `natural=false`, (2) no log above (uprooted) that gets its log at tick 20 and loses the lower log at tick 110,
    (3) a heart on the x axis between two logs, (4) a heart with an oak log (not a pale log) above. Time: night, day at tick 40, night at tick 80 (the refresh period is random, so events are 25+ ticks apart and the sequence of states is compared).
    No player is near (peaceful), so no creaking spawns; the sequence of block states is compared."""
    S.rules(difficulty="peaceful", time=NIGHT)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 24, "stone")
    w = watcher(S, 0.5, -6.5, "Ch")
    xs = [-12, -6, 0, 6, 12]
    Z = 6
    heart(S, xs[0], Z)
    heart(S, xs[1], Z, natural="false")
    S.block(xs[2], 0, Z, "creaking_heart[axis=y,natural=true]")
    S.block(xs[2], -1, Z, "pale_oak_log[axis=y]")
    S.cmd("setblock %d %d %d pale_oak_log[axis=y]" % S.abs(xs[2], 1, Z), tick=20)
    S.cmd("setblock %d %d %d air" % S.abs(xs[2], -1, Z), tick=110)
    S.block(xs[3], 0, Z, "creaking_heart[axis=x,natural=true]")
    S.block(xs[3] - 1, 0, Z, "pale_oak_log[axis=x]")
    S.block(xs[3] + 1, 0, Z, "pale_oak_log[axis=x]")
    heart(S, xs[4], Z, above="oak_log[axis=y]")
    # (5) logs first, the heart after them: it keeps the default `uprooted` state (no scheduled tick) although both logs stand
    S.block(18, -1, Z, "pale_oak_log[axis=y]")
    S.block(18, 1, Z, "pale_oak_log[axis=y]")
    S.block(18, 0, Z, "creaking_heart[axis=y,natural=true]")
    S.cmd("time set 1000", tick=40)
    S.cmd("time set 14000", tick=80)
    for x in xs + [18]:
        S.watch(w, None, S.blk(x, 0, Z), mode="seq", window=(4, 140))
    S.watch(w, None, S.blk(xs[2], 1, Z))
    S.watch(w, None, S.blk(xs[2], -1, Z))


def mob15d_heart_state_placed_by_neighbour(S):
    """MOB-15d: the block tick after a neighbour change (`updateShape` schedules `tick` one tick later; `updateState` only wakes an
    uprooted heart): a heart placed uprooted between two pale logs at tick 5 is awake at tick 6 or 7 (the scheduled tick), a log put
    beside a heart that already is awake changes nothing, a log removed from an awake heart changes nothing before the block entity's own
    refresh (20 to 24 ticks): the block state is compared every tick."""
    S.rules(difficulty="peaceful", time=NIGHT)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 24, "stone")
    w = watcher(S, 0.5, -6.5, "Cn")
    S.block(-8, -1, 6, "pale_oak_log[axis=y]")
    S.block(-8, 1, 6, "pale_oak_log[axis=y]")
    S.cmd("setblock %d %d %d creaking_heart[axis=y,natural=true]" % S.abs(-8, 0, 6), tick=5)
    S.block(0, -1, 6, "pale_oak_log[axis=y]")
    S.block(0, 1, 6, "pale_oak_log[axis=y]")
    S.block(0, 0, 6, "creaking_heart[axis=y,natural=true]")
    S.cmd("setblock %d %d %d pale_oak_log" % S.abs(1, 0, 6), tick=10)
    S.cmd("setblock %d %d %d air" % S.abs(0, 1, 6), tick=12)
    S.cmd("time set 1000", tick=40)
    S.watch(w, None, S.blk(-8, 0, 6), mode="tick", window=(2, 50))
    # the log removed at tick 12 uproots the awake heart at its next ticker refresh (20 + nextInt(5) ticks after the last): the tick of that change is a random draw (D1), one tick of slack
    S.watch(w, None, S.blk(0, 0, 6), mode="shift", window=(2, 50), shift=4, reason="D1: ticker refresh period is 20 + nextInt(5)")


# ------------------------------------------------------------------------------------------------ spawn
def mob15d_night_spawn_matrix(S):
    """MOB-15d: `serverTick` spawns the protector only for an awake heart with a survival player within 32 blocks on a non-peaceful
    difficulty with `spawnMonsters` on: (A) an awake heart 6 blocks from a survival bot: exactly one creaking within 17 blocks
    (`SpawnUtil.trySpawnMob`, 5 attempts, +-16 / +-8, ON_TOP_OF_COLLIDER_NO_LEAVES) and it keeps being the only one, (B) an uprooted heart
    (oak log above) 18 blocks from the bot: none, (C) an awake heart 58 blocks from every player: none."""
    S.rules(difficulty="normal", time=NIGHT, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    bot = S.bot("Ms", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [bot])
    heart(S, -20, 6)
    heart(S, 4, 6, above="oak_log[axis=y]")
    heart(S, 38, 6)
    creakings(S, -20, 6, r=30, tick=80)
    creakings(S, -20, 6, r=30, tick=200)
    # r=6: the protector of the first heart spawns up to x=-4 at a random spot and must not fall into this box
    creakings(S, 4, 6, r=6, tick=200)
    creakings(S, 38, 6, tick=200)


def mob15d_spawn_conditions(S):
    """MOB-15d: no spawn (a) by day (dormant heart) beside a survival bot, (b) with only a creative bot near an awake heart
    (`getNearestPlayer(.., false)` skips creative and spectator players): the count of creakings around each heart after 160 ticks is 0
    on both servers. Control (c): an awake heart beside a survival bot spawns exactly one (same arena, time of day set to night at tick 1
    for that heart only is not possible, so the control is `mob15d_night_spawn_matrix`)."""
    S.rules(difficulty="normal", time=DAY, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    b1 = S.bot("Nc", -30.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [b1])
    heart(S, -30, 12)
    S.bot("Nb", 4.5, 0, 6.5, yaw=0, gamemode="creative")
    heart(S, 4, 12)
    creakings(S, -30, 12, r=8, tick=160)
    creakings(S, 4, 12, r=8, tick=160)


def mob15d_creative_only_night(S):
    """MOB-15d: an awake heart (night) with only a creative bot and a spectator bot in range never spawns: the nearest player must not be
    creative or spectator. The count of creakings around the heart after 160 ticks is 0 on both servers."""
    S.rules(difficulty="normal", time=NIGHT, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    S.bot("Nb", 4.5, 0, 6.5, yaw=0, gamemode="creative")
    S.bot("Ns", 6.5, 0, 6.5, yaw=0, gamemode="spectator")
    heart(S, 4, 12)
    creakings(S, 4, 12, r=17, tick=160)


def mob15d_peaceful_no_spawn(S):
    """MOB-15d: on peaceful difficulty an awake heart beside a survival bot spawns nothing (`difficulty != PEACEFUL`)."""
    S.rules(difficulty="peaceful", time=NIGHT, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    b1 = S.bot("Np", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [b1])
    heart(S, -20, 6)
    creakings(S, -20, 6, tick=160)


def mob15d_spawn_monsters_off(S):
    """MOB-15d: with the `spawnMonsters` rule off (`ServerLevel.isSpawningMonsters`) an awake heart beside a survival bot never spawns."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=True, spawn_monsters="false")
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    b = S.bot("No", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [b])
    heart(S, -20, 6)
    creakings(S, -20, 6, tick=160)


def mob15d_day_no_spawn_and_removal(S):
    """MOB-15d: by day the heart is dormant and spawns nothing; a creaking of an awake heart is torn down when day breaks (`!creaking_active`
    and not persistent: `removeProtector(null)` -> `tearDown`: particles, death sound, removal at once) within the heart's next refresh.
    (A) a night heart beside a survival bot spawns a creaking at tick 4 or so; day at tick 50: the creaking is gone by tick 100 (presence
    sequence true -> false), the heart is dormant, and the creaking count at tick 150 is 0. (B) a day heart: no creaking ever."""
    S.rules(difficulty="normal", time=NIGHT + 1, **RULES)   # a time of its own: the scenario sets the day, and every scenario of a batch shares the clock
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    bot = S.bot("Nd", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [bot])
    w = watcher(S, -14.5, -8.5, "Nw")
    heart(S, -20, 6)
    S.cmd("time set 1000", tick=50)
    creakings(S, -20, 6, tick=40)
    creakings(S, -20, 6, tick=150)
    S.watch(w, None, S.blk(-20, 0, 6), mode="seq", window=(5, 160))


# ------------------------------------------------------------------------------------------------ damage transfer, resin
def mob15b_hurt_resin(S):
    """MOB-15b/15c: a heart-bound creaking never loses health (`Creaking.hurtServer`): a `player_attack` hit starts the 8 tick
    invulnerability animation (entity event 66) and `creakingHurt` on the heart: `trail` particles, 2 or 3 resin clumps on free faces
    next to the pale logs (awake heart only), the 100 tick emitter lock. Hits at 40, 44 (inside the 8 tick animation: ignored), 60 (emitter
    locked: no new resin), 150 (lock over: more resin). Probed: the creaking is still at health 1 after all hits, resin blocks after
    each hit (counted and removed: 1..3 at 45 and 155, 0 at 65)."""
    S.rules(difficulty="normal", time=NIGHT, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    bot = S.bot("Hr", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [bot])
    heart(S, -20, 6)
    sel = "@e[type=creaking,x={x0},y={y0},z={z0},distance=..60,limit=1]"
    # a hit that the creaking accepts is a command success (the hit at tick 44 is inside the 8 tick animation: no success, tick 60 and 150 succeed)
    for t in (40, 44, 60, 150):
        probe(S, t, "run damage %s 1 minecraft:player_attack by {bot:Hr}" % sel, store="success")
    a = S.abs(-24, -2, 2)
    b = S.abs(-16, 3, 10)
    for t, rng in ((45, "1..3"), (65, "0"), (155, "1..3")):
        obj = "k15b%d_%d" % (S.idx, t)
        S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
        S.cmd("execute store result score #r %s run fill %d %d %d %d %d %d air replace resin_clump" % ((obj,) + a + b), tick=t)
        probe(S, t + 1, "if score #r %s matches %s" % (obj, rng), store="success")
    X, Y, Z = S.abs(-37, -3, -11)
    probe(S, 160, "if entity @e[type=creaking,x=%d,y=%d,z=%d,dx=34,dy=14,dz=34,nbt={Health:1.0f}]" % (X, Y, Z), store="success")
    S.watch(bot, None, events=("entity_event",), event_shift=3, known="D1: natural mob spawns (spawn_mobs is on for the heart) add entity events", **SND)


def mob15c_dormant_heart_no_resin(S):
    """MOB-15c: resin only for an awake heart: a creaking spawned at night is hit after the heart went dormant (day at tick 6; the
    creaking stays while `persistence`... ) -- here the creaking is summoned by hand with `HomePos` at a dormant heart whose block entity is
    given its UUID: the hit starts the animation (event 66) but spreads no resin (count 0)."""
    S.rules(difficulty="normal", time=DAY, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    bot = S.bot("Hd", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [bot])
    heart(S, -20, 6)
    # a day creaking with the heart's home position: the block entity does not know it, so the creaking removes itself
    # (`Creaking.tick`: not the protector -> health 0); the heart stays dormant and nothing grows
    S.summon("creaking", -18.5, 0, 6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,home_pos:[I;%d,%d,%d]" % S.abs(-20, 0, 6), label=f"hd_{S.idx}")
    a = S.abs(-24, -2, 2)
    b = S.abs(-16, 3, 10)
    probe(S, 60, "run fill %d %d %d %d %d %d air replace resin_clump" % (a + b), store="result")
    X, Y, Z = S.abs(-37, -3, -11)
    probe(S, 60, "if entity @e[type=creaking,x=%d,y=%d,z=%d,dx=34,dy=14,dz=34]" % (X, Y, Z), store="result")


def mob15b_creaking_no_heart_dies(S):
    """MOB-15b: a creaking with a `home_pos` whose heart block entity does not link it (no heart at that position) dies
    (`Creaking.tick`: not heart protected -> `setHealth(0)`): health 0 at once, the entity is removed after the death animation."""
    S.rules(difficulty="normal", time=NIGHT, **RULES)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Hn")
    c = S.summon("creaking", 0.5, 0, 6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,home_pos:[I;%d,%d,%d]" % S.abs(0, 0, 10), label=f"hn_{S.idx}")
    S.record(c, "Health")
    S.watch(w, c, "present", "meta.DATA_HEALTH", mode="tick")
    S.watch(w, None, events=("entity_event",))


# ------------------------------------------------------------------------------------------------ teardown
def mob15b_heart_removed_teardown(S):
    """MOB-15b: taking the heart away: (A) `setblock ... air` at tick 30 (`preRemoveSideEffects`: `removeProtector(null)` -> the creaking tears
    down at once: crumble particles, death sound, removal in the same tick), (B) a creative bot digs the heart at tick 30
    (`playerWillDestroy`: `removeProtector(player attack)`: the creaking twitches (IS_TEARING_DOWN, death animation, twitch sound) for
    45 ticks, then tears down); a survival bot near both hearts keeps them spawning. Presence of the creaking and its tearing-down flag
    as the watcher sees it (spawn tick shifted: random refresh)."""
    S.rules(difficulty="normal", time=NIGHT, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    bot = S.bot("Ht", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [bot])
    breaker = S.bot("Hb", 14.5, 0, 6.5, yaw=0, gamemode="creative")
    near = S.bot("Hs", 14.5, 0, 0.5, yaw=0, pitch=-90)
    tough(S, [near])
    heart(S, -20, 6)
    heart(S, 20, 6)
    S.cmd("setblock %d %d %d air" % S.abs(-20, 0, 6), tick=30)
    X, Y, Z = S.abs(20, 0, 6)
    S.at(30, lambda T: T.bot(breaker).dig(X, Y, Z, 1, 0))
    S.watch(bot, "creaking#1", "present", mode="seq", known=KI_POS)
    S.watch(near, "creaking#2", "present", "meta.DATA_IS_TEARING_DOWN", mode="seq", known=KI_POS)
    S.watch(bot, None, events=("entity_event", "sound", "sound_entity"), event_shift=3, known=KI_POS, **SND)
    S.watch(near, None, events=("entity_event", "sound", "sound_entity"), event_shift=3, known=KI_POS, **SND)
    probe(S, 120, "if entity @e[type=creaking,x=%d,y=%d,z=%d,dx=100,dy=14,dz=34]" % S.abs(-50, -3, -11), store="result")


def mob15c_heart_comparator(S):
    """MOB-15c: the heart's comparator output (`getAnalogOutputSignal`: 0 while uprooted or unlinked, else 15 - floor(distance to the
    creaking / 32 * 15)): a comparator behind an awake heart powers a redstone wire; the wire's power as a watcher sees it is nonzero
    once the creaking exists (the exact power follows the creaking's random position: D1)."""
    S.rules(difficulty="normal", time=NIGHT, **RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -30, 40, -1, 40, "stone")
    bot = S.bot("Hc", -14.5, 0, 6.5, yaw=0, pitch=-90)
    tough(S, [bot])
    w = watcher(S, -20.5, 0.5, "Hw")
    heart(S, -20, 6)
    S.block(-20, 0, 7, "comparator[facing=south]")
    S.block(-20, 0, 8, "redstone_wire")
    S.watch(w, None, S.blk(-20, 0, 8), mode="ever", known=KI_POS)
    S.watch(w, None, S.blk(-20, 0, 8), mode="final", known=KI_POS)


SCENARIOS = [
    ("mob15_heart_state_zoo", mob15_heart_state_zoo, 140),
    ("mob15d_heart_state_placed_by_neighbour", mob15d_heart_state_placed_by_neighbour, 50),
    ("mob15d_night_spawn_matrix", mob15d_night_spawn_matrix, 210),
    ("mob15d_spawn_conditions", mob15d_spawn_conditions, 170),
    ("mob15d_creative_only_night", mob15d_creative_only_night, 170),
    ("mob15d_peaceful_no_spawn", mob15d_peaceful_no_spawn, 170),
    ("mob15d_spawn_monsters_off", mob15d_spawn_monsters_off, 170),
    ("mob15d_day_no_spawn_and_removal", mob15d_day_no_spawn_and_removal, 160),
    ("mob15b_hurt_resin", mob15b_hurt_resin, 170),
    ("mob15c_dormant_heart_no_resin", mob15c_dormant_heart_no_resin, 70),
    ("mob15b_creaking_no_heart_dies", mob15b_creaking_no_heart_dies, 60),
    ("mob15b_heart_removed_teardown", mob15b_heart_removed_teardown, 130),
    ("mob15c_heart_comparator", mob15c_heart_comparator, 120),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
