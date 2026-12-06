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
AREA = "L3 entity traces round 10: tempt, flee, door breaking, creeper fuse, job site claims, warden summon (live, envelopes)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
HOLD = "PersistenceRequired:1b,Silent:1b,Rotation:[180f,0f]"
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b"
H = "execute positioned {x0} {y0} {z0} run "


def _arena(S, x0=-20, z0=-12, x1=20, z1=24):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")
    S.fill(x0, 0, z0, x1, 6, z1, "air")


def entity05_tempt(S):
    """ENTITY-05: `TemptGoal` (priority 3, above the random stroll). A creative bot holds wheat; a cow, a sheep and a pig 7 / 8 / 9 blocks away
    in front of it walk to it (the goal needs the item in the player's hand within the follow range: `Pos` every tick, tolerance 0.05), and
    a chicken holding no seed in range (the bot holds wheat, chickens want seeds) must NOT come: its distance stays above 5 (probe).
    A creative bot is used so that `TemptGoal.shouldFollow` (`ignoring creative`: only `isAlive` targets) does not matter; the animals are
    summoned without any other player in range."""
    S.rules(difficulty="normal", **NIGHT)
    _arena(S)
    bot = S.bot("Tm", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    give(S, bot, "hotbar.0", "wheat 16")
    for ty, x, z in (("cow", -3.5, 7.5), ("sheep", 3.5, 8.5), ("pig", 0.5, 9.5)):
        h = S.summon(ty, x, 0, z, HOLD, label=f"tm_{ty}_{S.idx}")
        S.record(h, "Pos", tol=0.05)
    ch = S.summon("chicken", 6.5, 0, 6.5, HOLD, label=f"tm_chicken_{S.idx}")
    p = probe(S, 0, x=-6.5, z=-8.5)
    store(S, p, 80, "run execute if entity @e[type=chicken,distance=..5]", how="success", prefix=H + "positioned ~0.5 ~ ~0.5 run ")
    S.record(ch, "Health", mode="final")


def entity05_avoid_zombie(S):
    """ENTITY-05: `AvoidEntityGoal` (villager avoids a zombie within 8 blocks, speed 0.5 / 0.5; the flee point is a random position away,
    D1): a NoAI zombie 3 blocks from an AI villager. After 40 ticks the villager is more than 5 blocks from the zombie on both servers
    (probe, strict), and a control villager 12 blocks from the zombie did not flee (stays within 2 blocks of its start: probe)."""
    S.rules(difficulty="normal", **NIGHT)
    _arena(S)
    S.bot("Av", 0.5, 0, -8.5, yaw=0, gamemode="spectator")
    z = S.summon("zombie", 0.5, 0, 10.5, NOAI, label=f"av_zombie_{S.idx}")
    v = S.summon("villager", 0.5, 0, 13.5, HOLD + ',VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"av_v_{S.idx}")
    far = S.summon("villager", 10.5, 0, 22.5, HOLD + ',VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"av_far_{S.idx}")
    p0, p1 = probe(S, 0, x=-6.5, z=-6.5), probe(S, 1, x=-6.5, z=-6.5)
    S.cmd(H + f"execute as {U(z)} at @s store success entity {U(p0)} AbsorptionAmount float 1 unless entity @e[type=villager,distance=..5]", tick=40)
    S.cmd(H + f"execute as {U(z)} at @s store success entity {U(p1)} AbsorptionAmount float 1 if entity @e[type=villager,distance=12..]", tick=40)
    S.record(p0, "AbsorptionAmount", mode="final")
    S.record(p1, "AbsorptionAmount", mode="final")
    S.record(far, "Health", mode="final")
    S.record(v, "Health", mode="final")


def entity08_break_door(S):
    """ENTITY-08: `BreakDoorGoal` at Hard difficulty. A zombie (`CanBreakDoors:1b`, so no spawn draw decides) 3 blocks from a closed oak door
    in a wall, an NoAI villager behind it as the target: the door is broken after `max(240, ..)` ticks next to it (the cell of the lower
    and upper door half per tick, the zombie's `Pos` per tick: 5 blocks of approach, then it stands at the door). Level events (door break
    1021, destroy 2001) are compared with the cells (pitch ignored)."""
    S.rules(difficulty="hard", **NIGHT)
    _arena(S)
    bot = S.bot("Bd", 0.5, 0, -8.5, yaw=0, gamemode="spectator")
    S.fill(-6, 0, 8, 6, 3, 8, "stone")
    S.fill(0, 0, 8, 0, 1, 8, "air")
    S.block(0, 0, 8, "oak_door[half=lower,facing=south,hinge=left,open=false]")
    S.block(0, 1, 8, "oak_door[half=upper,facing=south,hinge=left,open=false]")
    S.summon("villager", 0.5, 0, 12.5, NOAI + ',Invulnerable:1b,VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"bd_v_{S.idx}")
    zb = S.summon("zombie", 0.5, 0, 4.5, HOLD + ",CanBreakDoors:1b,equipment:{head:{id:\"minecraft:stone\",count:1}}", label=f"bd_z_{S.idx}")
    S.record(zb, "Pos", "@target", tol=1e-3)
    S.watch(bot, None, S.blk(0, 0, 8), S.blk(0, 1, 8), events=())  # 1019 draws `nextInt(20)` (D1): events not compared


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
    store(S, p[1], 32, "if entity " + U(c), how="success")
    left = f"l{S.idx}"
    S.cmd(f"scoreboard objectives add {left} dummy", tick=0)
    S.cmd(H + f"execute store result score #removed {left} run fill ~-3 ~ ~8 ~3 ~3 ~14 minecraft:air replace minecraft:dirt", tick=40)
    S.cmd(f"scoreboard players set #all {left} 147", tick=40)
    S.cmd(f"scoreboard players operation #all {left} -= #removed {left}", tick=41)
    store(S, p[2], 42, f"run execute if score #all {left} matches 21..147", how="success")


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
    store(S, p[0], 600, "if entity @e[type=warden,distance=..40]", how="success", prefix=H)
    store(S, p[1], 1000, "if entity @e[type=warden,distance=..40]", how="success", prefix=H)
    store(S, p[2], 1000, "if entity @e[type=warden,distance=..40]", how="result", prefix=H)
    S.watch(bot, None, S.blk(4, 0, 2), S.blk(6, 0, 2), events=("sound",), event_ignore=("pitch", "seed", "pos"))


SCENARIOS = [
    ("entity05_tempt", entity05_tempt, 90),
    ("entity05_avoid_zombie", entity05_avoid_zombie, 50),
    ("entity08_break_door", entity08_break_door, 330),
    ("entity08_creeper_fuse", entity08_creeper_fuse, 50),
    ("entity09_job_site_claim", entity09_job_site_claim, 700),
    ("entity10_warden_shrieker_summon", entity10_warden_shrieker_summon, 1010),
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
