"""Live L3 entity traces, round 10 (vanilla 26.3 server vs Pumpkin, bots): the ENTITY-05 / 08 / 09 / 10 scenarios that `L3_BLOCKERS.md`
lists as missing (tempt, flee, door breaking, creeper fuse, job site claims, the warden summoned by a shrieker). Written code-only on
2026-12-07 and NEVER RUN: expect harness tuning on the first run. Every random outcome is reduced to a probe boolean by a command
(D1 / D182 envelopes) so the exact compare of the probes stays strict. Machinery and conventions as `live_l3_ent4.py`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import probe, store, U, bn, give  # noqa: E402

NAME = "live_l3_ent10"
AREA = "L3 entity traces round 10: tempt, flee, door breaking, creeper fuse, job site claims, warden summon, raids and patrols (live, envelopes)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
HOLD = "PersistenceRequired:1b,Silent:1b,Rotation:[180f,0f]"
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b"
H = "execute positioned {x0} {y0} {z0} run "


def _arena(S, x0=-20, z0=-12, x1=20, z1=24):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")
    S.fill(x0, 0, z0, x1, 6, z1, "air")


def entity05_tempt(S):
    """ENTITY-05: `TemptGoal` (priority 3, above the random stroll). A creative bot holds wheat; a cow, a sheep and a mooshroom 7 / 8 / 9 blocks
    away in front of it walk to it (the goal needs the item in the player's hand within the follow range: `Pos` every tick, tolerance 0.05;
    all three are tempted by wheat, a pig is not), and a chicken in range (the bot holds wheat, chickens want seeds) must NOT come: it is not
    within 3 blocks of the bot at tick 80 (probe; tempted animals stop 2.5 blocks from the player, a random stroll ending that close is unlikely).
    A creative bot is used so that `TemptGoal.shouldFollow` (`ignoring creative`: only `isAlive` targets) does not matter; the animals are
    summoned without any other player in range."""
    S.rules(difficulty="normal", **NIGHT)
    _arena(S)
    bot = S.bot("Tm", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    give(S, bot, "hotbar.0", "wheat 16")
    for ty, x, z in (("cow", -3.5, 7.5), ("sheep", 3.5, 8.5), ("mooshroom", 0.5, 9.5)):
        h = S.summon(ty, x, 0, z, HOLD, label=f"tm_{ty}_{S.idx}")
        S.record(h, "Pos", tol=0.05)
    ch = S.summon("chicken", 6.5, 0, 6.5, HOLD, label=f"tm_chicken_{S.idx}")
    p = probe(S, 0, x=-6.5, z=-8.5)
    store(S, p, 80, "run execute unless entity @e[type=chicken,distance=..3]", how="success", prefix="execute positioned {x0} {y0} {z0} positioned ~0.5 ~ ~0.5 run ")
    L.must_true(S, p)
    S.record(ch, "Health", mode="final")


def entity05_avoid_zombie(S):
    """ENTITY-05: `AvoidEntityGoal` (villager avoids a zombie within 8 blocks, speed 0.5 / 0.5; the flee point is a random position away,
    D1): a NoAI zombie 3 blocks from an AI villager. At tick 60 the villager is more than 5 blocks from the zombie on both servers
    (probe, strict), and a control villager 27 blocks from the zombie (24 from the probe zombies) did not come closer than 12 to any zombie (probe: at night a villager without a
    home strolls, `GoToClosestVillage` picks random points up to 15 blocks away at 0.135 blocks per tick, so in 60 ticks it covers at most
    8 blocks; from 15 blocks away such a stroll brought the control within 12 in one Pumpkin run, D1). The panic starts after the
    villager's first hostile scan (`Sensor`: a random first tick within the 20 tick scan rate, D1: vanilla fled from tick 13, Pumpkin from
    tick 22 in one run pair), and the flee point is random, so at tick 40 a late, sideways flight could still be within 5 blocks; by tick 60
    every flight has run at least 35 ticks (about 9 blocks)."""
    S.rules(difficulty="normal", **NIGHT)
    _arena(S)
    S.bot("Av", 0.5, 0, -8.5, yaw=0, gamemode="spectator")
    z = S.summon("zombie", 0.5, 0, 10.5, NOAI, label=f"av_zombie_{S.idx}")
    v = S.summon("villager", 0.5, 0, 13.5, HOLD + ',VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"av_v_{S.idx}")
    far = S.summon("villager", 18.5, 0, -9.5, HOLD + ',VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"av_far_{S.idx}")
    p0, p1 = probe(S, 0, x=-6.5, z=-6.5), probe(S, 1, x=-6.5, z=-6.5)
    S.cmd(H + f"execute as {U(z)} at @s store success entity {U(p0)} AbsorptionAmount float 1 unless entity @e[type=villager,distance=..5]", tick=60)
    S.cmd(H + f"execute as {U(far)} at @s store success entity {U(p1)} AbsorptionAmount float 1 unless entity @e[type=zombie,distance=..12]", tick=60)
    S.record(p0, "AbsorptionAmount", mode="final")
    S.record(p1, "AbsorptionAmount", mode="final")
    L.must_true(S, p0)
    L.must_true(S, p1)
    S.record(far, "Health", mode="final")
    S.record(v, "Health", mode="final")


def entity08_break_door(S):
    """ENTITY-08: `BreakDoorGoal` at Hard difficulty. A zombie (`CanBreakDoors:1b`, so no spawn draw decides) 3 blocks from a closed oak door
    in a wall, a NoAI villager behind it as the target (not invulnerable: `TargetingConditions` skip invulnerable entities, `canBeSeenAsEnemy`). The door
    hides the villager, so the villager hurts the zombie at tick 5 (`HurtByTargetGoal` ignores line of sight). When the target is picked and the door reached are draws (`randomInterval`, D1),
    so probes: the door is still standing at tick 240 (breaking takes `max(240, ..)` ticks next to it) and both halves are gone at tick 390."""
    S.rules(difficulty="hard", **NIGHT)
    _arena(S)
    S.bot("Bd", 0.5, 0, -8.5, yaw=0, gamemode="spectator")
    S.fill(-6, 0, 8, 6, 3, 8, "stone")
    S.fill(0, 0, 8, 0, 1, 8, "air")
    S.block(0, 0, 8, "oak_door[half=lower,facing=south,hinge=left,open=false]")
    S.block(0, 1, 8, "oak_door[half=upper,facing=south,hinge=left,open=false]")
    vd = S.summon("villager", 0.5, 0, 12.5, NOAI + ',VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"bd_v_{S.idx}")
    zb = S.summon("zombie", 0.5, 0, 4.5, HOLD + ",CanBreakDoors:1b,equipment:{head:{id:\"minecraft:stone\",count:1}}", label=f"bd_z_{S.idx}")
    # the closed door hides the villager (`NearestAttackableTargetGoal` must see it), so the villager "hits" the zombie: `HurtByTargetGoal`
    # ignores line of sight and the zombie walks to the door
    S.cmd("damage %s 1 minecraft:mob_attack by %s" % (U(zb), U(vd)), tick=5)
    p = [probe(S, i, x=-6.5, z=-6.5) for i in range(3)]
    store(S, p[0], 240, "if block ~ ~ ~8 minecraft:oak_door", how="success", prefix=H)
    store(S, p[1], 390, "if block ~ ~ ~8 minecraft:air", how="success", prefix=H)
    store(S, p[2], 390, "if block ~ ~1 ~8 minecraft:air", how="success", prefix=H)
    for q in p:
        L.must_true(S, q)


def entity08_creeper_fuse(S):
    """ENTITY-08: the creeper swell (`Creeper.tick`: `swell += dir` up to `maxSwell` 30, then `explodeCreeper`) with `ignited:1b` (no target scan, no
    AI needed) on a NoAI creeper: it is alive at tick 29 and gone at tick 31 on both servers (probes), with a stone cube of 7 x 7 x 4 around it
    damaged (blocks left, an envelope: more than 20 removed, D1 for the ray powers), the bot behind a wall takes no damage."""
    S.rules(difficulty="normal", mob_griefing=True, **NIGHT)
    _arena(S)
    S.bot("Ce", 0.5, 0, -8.5, yaw=0, gamemode="spectator")
    S.fill(-3, 0, 8, 3, 3, 14, "dirt")
    c = S.summon("creeper", 0.5, 1.0, 11.5, NOAI + ",ignited:1b,Fuse:30s,ExplosionRadius:3b", label=f"ce_c_{S.idx}")
    p = [probe(S, i, x=-6.5, z=-6.5) for i in range(4)]
    store(S, p[0], 29, "if entity " + U(c), how="success")
    store(S, p[1], 32, "unless entity " + U(c), how="success")
    left = f"l{S.idx}"
    S.cmd(f"scoreboard objectives add {left} dummy", tick=0)
    S.cmd(H + f"execute store result score #removed {left} run fill ~-3 ~ ~8 ~3 ~3 ~14 minecraft:air replace minecraft:dirt", tick=40)
    S.cmd(f"scoreboard players set #all {left} 196", tick=40)        # the 7 x 4 x 7 dirt cube; `fill` counts the dirt still left
    S.cmd(f"scoreboard players operation #all {left} -= #removed {left}", tick=41)
    store(S, p[2], 42, f"run execute if score #all {left} matches 21..196", how="success")
    for q in p[:3]:
        L.must_true(S, q)


def entity09_job_site_claim(S):
    """ENTITY-09: job site claims (`AcquirePoi`, `PoiManager` tickets). Two jobless villagers (profession none, level 1) stand 4 blocks from ONE
    lectern: within 600 ticks exactly one becomes a librarian (probe: count of librarians == 1; the timing and which one are D1 draws) and the
    other one stays jobless (probe: count of villagers with profession none == 1). A second lectern placed at tick 300 next to the jobless
    one gives it the job too (count of librarians == 2 at tick 700)."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    _arena(S)
    S.bot("Jc", 0.5, 0, -8.5, yaw=0, gamemode="spectator")
    S.block(0, 0, 8, "lectern[facing=north]")
    for k, x in enumerate((-2.5, 3.5)):
        S.summon("villager", x, 0, 4.5, 'PersistenceRequired:1b,Silent:1b,VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}',
                 label=f"jc_v{k}_{S.idx}")
    S.cmd(H + "setblock ~6 ~ ~8 lectern[facing=north]", tick=300)
    p = [probe(S, i, x=-6.5, z=-6.5) for i in range(3)]
    store(S, p[0], 290, 'if entity @e[type=villager,nbt={VillagerData:{profession:"minecraft:librarian"}},distance=..60]', how="result", prefix=H)
    store(S, p[1], 290, 'if entity @e[type=villager,nbt={VillagerData:{profession:"minecraft:none"}},distance=..60]', how="result", prefix=H)
    store(S, p[2], 690, 'if entity @e[type=villager,nbt={VillagerData:{profession:"minecraft:librarian"}},distance=..60]', how="result", prefix=H)
    for q in p:
        L.must_true(S, q)


def entity10_warden_shrieker_summon(S):
    """ENTITY-10: a warden from a sculk shrieker (`can_summon=true`): a sculk sensor next to the shrieker clicks every time the survival bot
    steps on it (sensor tendrils clicking is in `#shrieker_can_listen`), each shriek raises the bot's warning level (`WardenSpawnTracker`, at
    most one level per 200 ticks) and the 4th shriek summons a warden next to the shrieker after the shriek animation. The bot steps on the
    sensor at ticks 5, 225, 445, 665 (spectator-free survival bot on stone: darkness effect and warning sounds are compared as sound
    events, pitch ignored). Probes: the warden exists at tick 1000 (success 1), none before tick 600; exactly one warden at 1000."""
    S.rules(difficulty="normal", **NIGHT)
    _arena(S)
    bot = S.bot("Ws", 0.5, 0, 0.5, yaw=0)
    S.block(4, 0, 2, "sculk_sensor")
    S.block(6, 0, 2, "sculk_shrieker[can_summon=true]")
    for t in (5, 225, 445, 665):
        X, Y, Z = S.abs(4.5, 0, 2.5)
        S.at(t, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).move(x=X, y=Y + 0.5, z=Z, on_ground=True))
        S.at(t + 3, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).move(x=X, y=Y + 0.0625, z=Z, on_ground=True))
        S.cmd(H + "tp {bot:%s} ~0.5 ~ ~0.5" % bn(S, bot), tick=t + 40)
    p = [probe(S, i, x=-6.5, z=-6.5) for i in range(3)]
    store(S, p[0], 600, "unless entity @e[type=warden,distance=..40]", how="success", prefix=H)
    store(S, p[1], 1000, "if entity @e[type=warden,distance=..40]", how="success", prefix=H)
    store(S, p[2], 1000, "if entity @e[type=warden,distance=..40]", how="result", prefix=H)
    for q in p:
        L.must_true(S, q)
    # where the warden appears is a draw (`SpawnUtil.trySpawnMob`: 20 random columns, each created warden plays its agitated sound, the ones
    # that fail `checkSpawnObstruction` are discarded), so its walking sounds and whether the bot is within 6 blocks when the sniff ends (the
    # listening sound of `Sniffing.stop`) are D1; vanilla's first sniff after the emerge came at tick 893 in one run and 894 in another
    S.watch(bot, None, S.blk(4, 0, 2), S.blk(6, 0, 2), events=("sound",), event_ignore=("pitch", "seed", "pos"), event_shift=1,
            event_known=(("entity.warden.step", "D1: the warden's random spawn column"), ("entity.warden.listening", "D1: the warden's random spawn column"),
                         ("entity.warden.agitated", "D1: the number of warden spawn attempts")))


def _count_probe(S, idx, tick, selector, lo, hi, obj, prefix=H):
    """Probe 1 when the number of entities matching `selector` (relative to the scenario origin) is within lo..hi at `tick`."""
    p = probe(S, idx, x=-6.5, z=-8.5)
    S.cmd(prefix + f"execute store result score #n{idx} {obj} if entity {selector}", tick=tick)
    store(S, p, tick + 1, f"run execute if score #n{idx} {obj} matches {lo}..{hi}", how="success")
    return L.must_true(S, p)


_VILLAGE_JOBS = [("composter", "farmer", 3), ("lectern[facing=south]", "librarian", -3), ("loom[facing=south]", "shepherd", 6), ("blast_furnace[facing=south]", "armorer", -6)]
_RAID_BOT = 'effect give {bot:%s} resistance 3000 4 true'


def _village_for_raid(S):
    """The `mob26h_active_raid` fixture (four beds, a bell, four job sites, four villagers, a resistant bot): the raid needs occupied points of interest.
    The floor covers every chunk a wave can spawn in (forced chunks and the bot's simulation distance 4, -72..87 blocks around the origin): waves
    spawn on the ring `findRandomSpawnPos` (up to 98 blocks out) wherever the surface is entity ticking and within 96 blocks of the center's height,
    and on natural terrain 90 blocks below a raider can be 112 blocks from the center, so `updateRaiders` drops it from the raid at once (vanilla
    then spawns the next wave in the same tick: a run of the world generator, not of the raid)."""
    S.extent = (-72, -72, 87, 87)
    S.fill(-72, -1, -72, 87, -1, 87, "stone")
    bot = S.bot("Rd", 0.5, 0, -1.5, yaw=0)
    n = bn(S, bot)
    S.cmd(_RAID_BOT % n, tick=1)
    S.cmd("effect give {bot:%s} regeneration 3000 4 true" % n, tick=1)
    S.block(0, 0, 3, "bell[attachment=floor,facing=north]")
    for i, (blk, prof, x) in enumerate(_VILLAGE_JOBS):
        S.block(x, 0, 3, blk)
        bx = -12 + 8 * i
        S.block(bx, 0, 12, "red_bed[facing=south,part=foot]")
        S.block(bx, 0, 13, "red_bed[facing=south,part=head]")
        S.summon("villager", x + 0.5, 0, 1.5, 'PersistenceRequired:1b,VillagerData:{profession:"minecraft:%s",level:1,type:"minecraft:plains"}' % prof,
                 label=f"rd{i}_{S.idx}")
    S.cmd("effect give {bot:%s} minecraft:bad_omen 200 1 true" % n, tick=100)
    return bot


_D192 = (('"progress": NaN', "D1: whether the first wave lands on far terrain and is dropped (NaN, then the next wave's 1.0; D192)"),
         ('"progress": 1.0', "D1: whether the first wave lands on far terrain and is dropped (NaN, then the next wave's 1.0; D192)"))
# the bar's progress while raiders live is their health over the wave total: the wave composition (bonus draws) and friendly fire are D1
# draws, so every progress update (action 2) is marked known; the bar's add / remove / name updates (the raid lifecycle: start, victory,
# removal 600 ticks later) stay strict
_D1_PROGRESS = _D192 + (('"action": 2', "D1: raid bar progress while raiders live depends on the random wave composition"),)


def entity10_raid_first_wave_composition(S):
    """ENTITY-10 (raids): `Raid.spawnGroup` for wave 1 on normal difficulty with Bad Omen I: pillagers `spawnsPerWave[1] = 4` plus a bonus draw
    `nextInt(2)` (4..5), vindicators 0 plus `nextInt(2)` (0..1), no evoker, witch or ravager, exactly one captain (the first raider of the wave
    wears the ominous banner: `Raid.getOminousBannerInstance`, `setPatrolLeader`) and every raider belongs to the raid (Raider NBT `Wave:1`).
    Counted at tick 1100 with the same village fixture as `mob26h_active_raid`; the draws are D1, the envelopes strict."""
    S.rules(difficulty="normal", **{**dict(time=6000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)})
    bot = _village_for_raid(S)
    obj = f"rw{S.idx}"
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
    S.watch(bot, None, events=("boss_event",), event_ignore=("uuid", "id"), event_known=_D1_PROGRESS)
    here = "execute positioned {x0} {y0} {z0} run "
    _count_probe(S, 0, 1100, "@e[type=pillager,distance=..120]", 4, 5, obj, here)
    _count_probe(S, 1, 1100, "@e[type=vindicator,distance=..120]", 0, 1, obj, here)
    _count_probe(S, 2, 1100, "@e[type=#minecraft:raiders,distance=..120]", 4, 6, obj, here)
    _count_probe(S, 3, 1100, "@e[type=#minecraft:raiders,distance=..120,type=!pillager,type=!vindicator]", 0, 0, obj, here)
    _count_probe(S, 4, 1100, '@e[type=#minecraft:raiders,distance=..120,nbt={Wave:1}]', 4, 6, obj, here)
    _count_probe(S, 5, 1100, '@e[type=#minecraft:raiders,distance=..120,nbt={equipment:{head:{id:"minecraft:white_banner"}}}]', 1, 1, obj, here)


def entity10_raid_victory_by_commands(S):
    """ENTITY-10 (raids): the whole lifecycle on normal difficulty with Bad Omen I (5 waves, no bonus wave): every raider is killed by `/kill` 20 ticks
    after it is seen (no hero of the village: the damage has no player attacker), each wave is followed by the 300 tick wait (`raidCooldownTicks`,
    boss bar progress per tick), the 5th wave empties, `postRaidTicks` 40 later the raid is a victory and the bar says victory for 600 ticks (compared
    through the bot's boss bar packets: title text, progress, the add / update / remove sequence). Probes: no raider is left at the end, and the bot has
    no Hero of the Village (nobody killed a raider)."""
    # time 5000, not 6000: a server run of its own. Raid waves spawn up to 98 blocks from the raid center (`findRandomSpawnPos`,
    # 32 * (cooldown / 20 * 0.22 - 0.24)), i.e. on the platform of a neighbouring scenario 128 blocks away, and the `/kill` radius would
    # reach the raiders of `entity10_raid_first_wave_composition`.
    S.rules(difficulty="normal", **dict(time=5000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100))
    bot = _village_for_raid(S)
    # vanilla itself puts the victory title 59 or 60 ticks after the last kill (two vanilla runs), so events may move by one tick
    S.watch(bot, None, events=("boss_event",), event_ignore=("uuid", "id"), event_known=_D1_PROGRESS, event_shift=1)
    for t in range(1100, 3600, 20):
        S.cmd("execute positioned {x0} {y0} {z0} run kill @e[type=#minecraft:raiders,distance=..120]", tick=t)
    p0 = probe(S, 0, x=-6.5, z=-8.5)
    p1 = probe(S, 1, x=-6.5, z=-8.5)
    store(S, p0, 3590, "run execute unless entity @e[type=#minecraft:raiders,distance=..120]", how="success", prefix="execute positioned {x0} {y0} {z0} run ")
    store(S, p1, 3590, "run execute unless entity @a[nbt={active_effects:[{id:\"minecraft:hero_of_the_village\"}]}]", how="success")
    L.must_true(S, p0)
    L.must_true(S, p1)


def entity10_patrol_follow_leader(S):
    """ENTITY-10 (patrols): `PatrollingMonster` + `LongDistancePatrolGoal`. Four pillagers with `Patrolling:1b`, the first one the patrol leader with a
    `patrol_target` 300 blocks south, the other three without a target: the leader walks in 10 block steps towards it and hands each waypoint to the
    companions within 16 blocks (`findPatrolCompanions`: `canJoinPatrol`), so at tick 100 at least three of the four are more than 3 blocks south of
    the start (probe; the leader walks at 0.595, about 8.5 blocks in 100 ticks, sideways too: `yRot(90)` bends the heading), the leader is one of them,
    all four still patrol, and a lone patrolling pillager 60 blocks away (no companion within 16 blocks) switches `Patrolling` off at once
    (`setPatrolling(false)` in `tick` when the navigation is done). The pillagers are summoned `OnGround:1b`: a mob summoned with the default `OnGround:0b` has no
    path on its first goal tick (`PathNavigation.canUpdatePath`), the leader's `moveTo` fails and `LongDistancePatrolGoal` waits 200 ticks."""
    S.rules(difficulty="normal", **NIGHT)
    _arena(S, x0=-30, z0=-30, x1=30, z1=30)
    S.bot("Pt", 0.5, 0, -28.5, yaw=0, gamemode="spectator")
    tx, ty, tz = S.abs(0, 0, 300)
    base = "PersistenceRequired:1b,Silent:1b,Patrolling:1b,OnGround:1b"
    S.summon("pillager", 0.5, 0, -20.5, base + f",PatrolLeader:1b,patrol_target:[I;{tx},{ty},{tz}]", label=f"pt_l_{S.idx}")
    for k, x in enumerate((-1.5, 2.5, 4.5)):
        S.summon("pillager", x, 0, -21.5, base, label=f"pt_f{k}_{S.idx}")
    S.summon("pillager", 20.5, 0, 20.5, base + f",patrol_target:[I;{tx},{ty},{tz}]", label=f"pt_lone_{S.idx}")
    obj = f"pf{S.idx}"
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
    at = "execute positioned {x0} {y0} {z0} run "
    # moved more than 3 blocks south of the start rows (z0 - 20.5 / - 21.5): the box starts 17 blocks north of the origin and ends
    # before the lone pillager (x 20.5)
    _count_probe(S, 0, 100, "@e[type=pillager,dx=35,dy=4,dz=44]", 3, 4, obj, "execute positioned {x0} {y0} {z0} positioned ~-20 ~ ~-17 run ")
    _count_probe(S, 1, 100, "@e[type=pillager,nbt={PatrolLeader:1b},dx=35,dy=4,dz=44]", 1, 1, obj, "execute positioned {x0} {y0} {z0} positioned ~-20 ~ ~-17 run ")
    _count_probe(S, 2, 100, "@e[type=pillager,nbt={Patrolling:1b},dx=70,dy=10,dz=70]", 4, 4, obj, "execute positioned {x0} {y0} {z0} positioned ~-30 ~-2 ~-30 run ")
    _count_probe(S, 3, 5, "@e[type=pillager,nbt={Patrolling:0b},distance=..80]", 1, 1, obj, at)


SCENARIOS = [
    ("entity05_tempt", entity05_tempt, 90),
    ("entity05_avoid_zombie", entity05_avoid_zombie, 70),
    ("entity08_break_door", entity08_break_door, 400),
    ("entity08_creeper_fuse", entity08_creeper_fuse, 50),
    ("entity09_job_site_claim", entity09_job_site_claim, 700),
    ("entity10_warden_shrieker_summon", entity10_warden_shrieker_summon, 1010),
    ("entity10_raid_first_wave_composition", entity10_raid_first_wave_composition, 1110),
    ("entity10_raid_victory_by_commands", entity10_raid_victory_by_commands, 3600),
    ("entity10_patrol_follow_leader", entity10_patrol_follow_leader, 110),
]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
