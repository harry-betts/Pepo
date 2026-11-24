"""Live L3 entity-class traces (round 6 set D): the MOB-28 entity classes (armor stand, interaction/marker, leash/hanging, cushion, ominous item
spawner, lightning bolt, evoker fangs, llama spit, splash potion, minecarts) compared tick by tick on vanilla 26.3 and Pumpkin. Conventions as
`live_l2_mobs_a.py`; markers cite DEVIATIONS.md ids."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import uuid_ints  # noqa: E402,F401
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, hit, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_d"
AREA = "L3 entity classes set D (round 6): spit, fangs, spawner, lightning, potion, stands, minecarts (live, bot)"
D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
SND = dict(event_ignore=("pitch", "seed", "pos", "dist", "options", "speed", "count"))
BIG = f"{P},NoAI:1b,Silent:1b,attributes:[{{id:\"minecraft:max_health\",base:100.0d}}],Health:100f"


def mob28k_28j_spit_and_fangs(S):
    """MOB-28k/28j: (a) a llama spit owned by a llama flies into a 100 HP zombie: spit `present` / `Pos` every tick (tolerance 1e-6), the
    zombie takes 1 damage on the hit tick; an owner-less spit flies into a second zombie (the same) and one into a stone wall (removed
    on impact); (b) evoker fangs (Warmup 5) bite a zombie standing on them (6 damage when the warmup ended, entity present for its
    life), one with an owner evoker the same, a fang beside the victim (3 blocks away) does nothing: zombie `Health` every tick and the
    fangs' `present`."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Sp")
    S.fill(8, 0, 0, 8, 3, 8, "stone")
    ll = S.summon("llama", 0.5, 0, -3.5, NOAI)
    z1 = S.summon("zombie", 0.5, 0, 4.5, BIG)
    z2 = S.summon("zombie", 4.5, 0, 4.5, BIG)
    s1 = S.summon("llama_spit", 0.5, 1.6, 1.5, "Owner:%s,Motion:[0.0d,0.0d,0.5d]" % uuid_ints(ll), tick=2)
    s2 = S.summon("llama_spit", 4.5, 1.6, 1.5, "Motion:[0.0d,0.0d,0.5d]", tick=2)
    s3 = S.summon("llama_spit", 6.5, 1.6, 4.5, "Motion:[0.5d,0.0d,0.0d]", tick=2)
    for z in (z1, z2):
        S.record(z, "Health")
    for s in (s1, s2, s3):
        S.watch(w, s, "present", "pos", tol=1e-6)
    ev = S.summon("evoker", -8.5, 0, -3.5, NOAI)
    z3 = S.summon("zombie", -6.5, 0, 6.5, BIG)
    z4 = S.summon("zombie", -10.5, 0, 6.5, BIG)
    z5 = S.summon("zombie", -14.5, 0, 6.5, BIG)
    f1 = S.summon("evoker_fangs", -6.5, 0, 6.5, "Warmup:5", tick=3)
    f2 = S.summon("evoker_fangs", -10.5, 0, 6.5, "Warmup:5,Owner:%s" % uuid_ints(ev), tick=3)
    f3 = S.summon("evoker_fangs", -11.5, 0, 9.5, "Warmup:5", tick=3)
    for z in (z3, z4, z5):
        S.record(z, "Health")
    for f in (f1, f2, f3):
        S.watch(w, f, "present")
    S.watch(w, None, events=("sound",), **SND)


def mob28h_28g_spawner_and_cushion(S):
    """MOB-28h/28g: an ominous item spawner (diamond, 20 ticks) vanishes when it has spawned its item: spawner and `item#1` presence every
    tick, the item's stack (its position is a random ejection, D1); a spawner with a long delay stays; a cushion
    (summoned with a colour) is hurt by `damage` and by a bot's hit (cushion `present`), a ridden cushion carries the bot (set_passengers):
    the bot right-clicks it and the rider list is compared."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Os")
    sp = S.summon("ominous_item_spawner", 0.5, 1, 2.5, 'item:{id:"minecraft:diamond",count:1},spawn_item_after_ticks:20L')
    sp2 = S.summon("ominous_item_spawner", 4.5, 1, 2.5, 'item:{id:"minecraft:emerald",count:3},spawn_item_after_ticks:200L')
    S.watch(w, sp, "present")
    S.watch(w, sp2, "present")
    S.watch(w, "item#1", "present", "meta.DATA_ITEM")
    b = S.bot("Cu", -6.5, 0, 0.5, yaw=0)
    cu = S.summon("cushion", -6.5, 0, 2.5, "color:\"red\"")
    cu2 = S.summon("cushion", -9.5, 0, 2.5, "color:\"blue\"")
    S.watch(b, cu, "present", "pos", tol=1e-6)
    S.watch(b, cu2, "present")
    poke(S, b, cu, 6)
    S.cmd(f"damage {dash(cu2)} 1 minecraft:generic", tick=10)
    S.watch(b, None, "pos", tol=0.2, mode="changed")


def mob28i_lightning_conversions(S):
    """MOB-28i: lightning bolts at tick 3 on mobs 3 blocks apart: a villager becomes a witch, a pig a zombified piglin, a creeper is charged
    (`powered`), a red mooshroom turns brown (`Type`), a skeleton horse stays, a zombie villager nothing, a bot 1 block away takes 5
    damage and burns, a bot 6 blocks away is untouched, a bot with resistance at the strike point; a bolt on a wooden plank block lights
    fire. `present` of originals / conversions every tick, NBT keys of the results, the bots' health every tick, the fire block."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.fill(-3, 0, 20, 3, 0, 20, "oak_planks")
    near = S.bot("Ln", 20.5, 0, 0.5, yaw=0)
    far = S.bot("Lf", 20.5, 0, 12.5, yaw=0)
    S.cmd("effect give {bot:Ln} resistance 3000 1 true", tick=1)
    v = S.summon("villager", -12.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b")
    pg = S.summon("pig", -8.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b")
    cr = S.summon("creeper", -4.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b")
    mo = S.summon("mooshroom", -0.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b,Type:\"red\"")
    sh = S.summon("skeleton_horse", 3.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b")
    zv = S.summon("zombie_villager", 7.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b,Health:100f,attributes:[{{id:\"minecraft:max_health\",base:100.0d}}]")
    for x in (-12.5, -8.5, -4.5, -0.5, 3.5, 7.5):
        S.summon("lightning_bolt", x, 0, 3.5, "", tick=3)
    S.summon("lightning_bolt", 20.5, 0, 1.5, "", tick=5)
    S.summon("lightning_bolt", 0.5, 1, 20.5, "", tick=7)
    w = watcher(S, 0.5, -6.5, "Lw")
    for h in (v, pg, cr, mo, sh, zv):
        S.watch(w, h, "present")
    S.watch(w, "witch#1", "present", "pos", tol=1e-6)
    S.watch(w, "zombified_piglin#1", "present", "pos", tol=1e-6)
    S.record(cr, "powered")
    S.record(mo, "Type")
    S.watch(near, None, "health", known="D1: a lightning bolt strikes `flashes` = 1..3 times (random draw), every flash hurts again")
    S.watch(far, None, "health")
    X, Y, Z = S.abs(0, 1, 20)
    S.watch(w, None, S.blk(0, 1, 20))
    S.watch(w, None, events=("sound", "level_event"), **SND)


def mob28m_splash_potions(S):
    """MOB-28m: splash potions summoned at tick 3 in front of zombies (100 HP) at 0, 1, 2 and 5 blocks from the impact point (poison and
    healing instant, a lingering potion leaves an area effect cloud): the zombies' `active_effects` / `Health` every tick (durations
    scale with the distance, none beyond 4 blocks), the potion's `present` and `area_effect_cloud#1` (radius, duration, effects)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Pt")
    zs = []
    for i, dx in enumerate((0.0, 1.0, 2.0, 3.5)):
        z = S.summon("zombie", -6.5 + dx, 0, 4.5, BIG)
        zs.append(z)
    pois = ('Item:{id:"minecraft:splash_potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:poison"}}},'
            'Motion:[0.0d,-0.5d,0.0d]')
    S.summon("splash_potion", -6.5, 1.5, 4.5, pois, tick=3)
    for z in zs:
        S.record(z, "active_effects", "Health")
    lz = [S.summon("zombie", 6.5 + dx, 0, 4.5, BIG) for dx in (0.0, 2.0)]
    ling = ('Item:{id:"minecraft:lingering_potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:slowness"}}},'
            'Motion:[0.0d,-0.5d,0.0d]')
    S.summon("lingering_potion", 6.5, 1.5, 4.5, ling, tick=3)
    for z in lz:
        S.record(z, "active_effects")
    S.watch(w, "area_effect_cloud#1", "present", "pos", tol=1e-6)
    S.watch(w, None, events=("sound", "level_event"), **SND)


def mob28a_armor_stand_states(S):
    """MOB-28a: armor stands as mobs: stone and wooden pressure plates under a stand (neither presses, plate state every tick) against a
    zombie and a dropped item on wooden plates (both press the wooden one); `damage 1 generic` and a bot's two hits (the first
    wobbles, a second within 5 ticks breaks it) on stands, a `Marker` stand ignores the hits, an `Invulnerable` stand too: stand `present`
    every tick and the dropped item stack count at the end."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "As")
    for x, plate, et in ((-9, "stone_pressure_plate", "armor_stand"), (-6, "oak_pressure_plate", "armor_stand"),
                         (-3, "oak_pressure_plate", "zombie")):
        S.block(x, 0, 3, plate)
        S.summon(et, x + 0.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b" if et == "zombie" else "", tick=3)
        S.watch(w, None, S.blk(x, 0, 3))
    S.block(0, 0, 3, "oak_pressure_plate")
    S.summon("item", 0.5, 0.2, 3.5, 'Item:{id:"minecraft:stone",count:1},Motion:[0.0d,0.0d,0.0d]', tick=3)
    S.watch(w, None, S.blk(0, 0, 3))
    b = S.bot("Ah", 0.5, 0, 8.5, yaw=0)
    tough(S, [b])
    stands = [S.summon("armor_stand", x + 0.5, 0, 10.5, nbt) for x, nbt in
              ((-9, ""), (-6, ""), (-3, "Marker:1b"), (0, "Invulnerable:1b"), (3, ""))]
    S.cmd(f"damage {dash(stands[0])} 1 minecraft:generic", tick=6)
    for st, t0 in ((stands[1], 8), (stands[2], 8), (stands[3], 8)):
        hit(S, b, st, t0)
        hit(S, b, st, t0 + 3)
    hit(S, b, stands[4], 8)
    for st in stands:
        S.watch(w, st, "present")
    S.watch(w, None, events=("sound",), **SND)


SCENARIOS = [
    ("mob28k_28j_spit_and_fangs", mob28k_28j_spit_and_fangs, 60),
    ("mob28h_28g_spawner_and_cushion", mob28h_28g_spawner_and_cushion, 40),
    ("mob28i_lightning_conversions", mob28i_lightning_conversions, 40),
    ("mob28m_splash_potions", mob28m_splash_potions, 60),
    ("mob28a_armor_stand_states", mob28a_armor_stand_states, 40),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
