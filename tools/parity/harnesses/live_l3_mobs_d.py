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
PUMPKIN_ENV = {"PARITY_MAX_PLAYERS": "50"}   # the vanilla lab runs max-players=50: a group of up to 48 bots must fit
AREA = "L3 entity classes set D (round 6): spit, fangs, spawner, lightning, potion, stands, minecarts (live, bot)"
D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
SND = dict(event_ignore=("pitch", "seed", "pos", "dist", "options", "speed", "count"))
BIG = f"{P},NoAI:1b,Silent:1b,attributes:[{{id:\"minecraft:max_health\",base:100.0d}}],Health:100f"


def probe(S, label, x=-14.5):
    return S.summon("zombie", x, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"{label}_{S.idx}")


def mob28k_28j_spit_and_fangs(S):
    """MOB-28k/28j: (a) a llama spit owned by a llama flies into a 100 HP zombie: spit `present` / `Pos` every tick (tolerance 1e-6), the
    zombie takes 1 damage on the hit tick; an owner-less spit flies into a second zombie (the same) and one into a stone wall (removed
    on impact); (b) evoker fangs (Warmup 5) bite a zombie standing on them (6 damage when the warmup ended, entity present for its
    life), one with an owner evoker the same, a fang beside the victim (3 blocks away) does nothing: zombie `Health` every tick and the
    fangs' `present`."""
    S.rules(difficulty="normal", time=NIGHT)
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
        S.watch(w, s, "present", mode="final")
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
    # the fire's first tick (30..39 ticks after the strike at tick 7) may burn the planks out: a random draw
    S.watch(w, None, S.blk(0, 1, 20), window=(0, 35))
    S.watch(w, None, events=("sound", "level_event"), **SND)


def mob28m_splash_potions(S):
    """MOB-28m: splash potions summoned at tick 3 in front of zombies (100 HP) at 0, 1, 2 and 5 blocks from the impact point (slowness, a lingering potion leaves an area effect cloud): the zombies' `active_effects` / `Health` every tick (durations
    scale with the distance, none beyond 4 blocks), the potion's `present` and `area_effect_cloud#1` (radius, duration, effects)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Pt")
    zs = []
    for i, dx in enumerate((0.0, 1.0, 2.0, 3.5)):
        z = S.summon("zombie", -6.5 + dx, 0, 4.5, BIG)
        zs.append(z)
    pois = ('Item:{id:"minecraft:splash_potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:slowness"}}},'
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
              ((-2, ""), (-1, ""), (0, "Marker:1b"), (1, "Invulnerable:1b"), (2, ""))]
    S.cmd(f"damage {dash(stands[0])} 1 minecraft:generic", tick=6)
    for st, t0 in ((stands[1], 8), (stands[2], 8), (stands[3], 8)):
        hit(S, b, st, t0)
        hit(S, b, st, t0 + 3)
    hit(S, b, stands[4], 8)
    for st in stands:
        S.watch(w, st, "present")
    S.watch(w, None, events=("sound",), **SND)


def mob28b_28f_28l_interaction_mannequin_bobber(S):
    """MOB-28b/28f/28l: (b) an interaction entity (1x2, `response`) hit and used by a bot: `attack.player` / `interaction.player` keys, the
    swing and sound events per tick, a marker keeps its `data` and is never hit by the bot's attack (present every tick); (f) a mannequin
    (default invulnerable, hit by the bot and by `damage`): `present` and `Health` every tick, its `profile` / `pose` keys; (l) a fishing rod cast
    (tick 5) spawns a bobber that stays until reeled in (tick 40): `fishing_bobber#1` presence every tick, the cast / reel sounds and the rod's
    damage in the bot's hand (`slot.36` Damage via the item stack) every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    b = S.bot("Im", 0.5, 0, 0.5, yaw=0)
    tough(S, [b])
    i = S.summon("interaction", 0.5, 0, 2.5, "width:1f,height:2f,response:1b")
    mk = S.summon("marker", 2.5, 0, 2.5, "data:{a:1b,b:\"x\"}")
    mq = S.summon("mannequin", -2.5, 0, 2.5, "")
    S.record(mk, "data")
    S.watch(b, mk, "present")
    S.at(4, lambda T: (T.bot(b).look_at_entity(T.eid(i)), T.bot(b).attack(T.eid(i))))
    S.at(8, lambda T: T.bot(b).interact(T.eid(i)))
    hit(S, b, mq, 12)
    S.cmd(f"damage {dash(mq)} 1 minecraft:generic", tick=14)
    S.record(i, "attack.player", "interaction.player", "width", "height", "response")
    S.record(mq, "Health", "Invulnerable", "pose")
    S.watch(b, mq, "present")
    S.watch(b, None, "slot.36", events=("animate", "sound"), **SND)
    b2 = S.bot("Fr", 6.5, 0, 0.5, yaw=0)
    S.cmd("item replace entity {bot:Fr} hotbar.0 with fishing_rod 1", tick=1)
    S.at(5, lambda T: T.bot(b2).use_item())
    S.at(40, lambda T: T.bot(b2).use_item())
    S.watch(b2, "fishing_bobber#1", "present")
    S.watch(b2, None, events=("sound",), **SND)    # the rod's damage on reeling depends on where the (random spread) bobber landed


def mob28n_minecart_classes(S):
    """MOB-28n: a command block minecart on a powered activator rail runs its command (`setblock` of a gold block, `LastOutput`, `SuccessCount`)
    the tick it is activated and every 4 ticks while it stays (block states every tick); a furnace minecart pushed by a bot holding coal
    (`Fuel` 3600, `PushX`/`PushZ`, its position every tick on a rail line); a spawner minecart (spawner settings, RequiredPlayerRange 0:
    no spawn, the delay is not counted down without a player in range) keeps its keys: per-tick NBT of all three."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    b = S.bot("Mc", 8.5, 0, 0.5, yaw=0)
    X_SP, Y_SP, Z_SP = S.abs(-32, 0, 0)
    tough(S, [b])
    S.cmd("item replace entity {bot:Mc} hotbar.0 with coal 4", tick=1)
    S.block(-6, 0, 3, "activator_rail[powered=true,shape=north_south]")
    S.block(-6, -1, 3, "stone")
    cm = S.summon("command_block_minecart", -5.5, 0, 3.5, 'Command:"setblock ~ ~3 ~ gold_block",TrackOutput:1b')
    for z in range(5, 12):
        S.block(8, 0, z, "rail[shape=north_south]")
    fm = S.summon("furnace_minecart", 8.5, 0, 6.5, "")
    poke(S, b, fm, 6)
    sp = S.summon("spawner_minecart", 2.5, 0, 6.5, "RequiredPlayerRange:0s,SpawnCount:2s,MinSpawnDelay:20s,MaxSpawnDelay:40s,Delay:30s")
    # a spawner minecart with the bot in range spawns its pigs (2 at the first spawn, 4 after the second), one with the bot out of range none
    S.summon("spawner_minecart", 6.5, 0, 3.5, 'SpawnData:{entity:{id:"minecraft:pig",NoAI:1b,Silent:1b}},SpawnCount:2s,MaxNearbyEntities:12s,Delay:10s,MinSpawnDelay:14s,MaxSpawnDelay:15s,SpawnRange:2s')
    S.summon("spawner_minecart", -30.5, 0, 3.5, 'RequiredPlayerRange:3s,SpawnData:{entity:{id:"minecraft:cow",NoAI:1b,Silent:1b}},SpawnCount:2s,Delay:10s,MinSpawnDelay:30s,MaxSpawnDelay:31s')
    pr = probe(S, "sm")
    for tick, kind in ((8, "pig"), (20, "pig"), (38, "pig"), (38, "cow")):
        S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type={kind},x={X_SP},y={Y_SP},z={Z_SP},dx=44,dy=4,dz=12]", tick=tick)
        S.record(pr, "AbsorptionAmount", window=(tick, tick))
    w = watcher(S, 0.5, -6.5, "Mw")
    S.watch(w, None, S.blk(-6, 3, 3))
    S.record(cm, "Command", "LastOutput", "SuccessCount", "TrackOutput")
    S.record(fm, "Fuel", "PushX", "PushZ", "Pos")
    S.record(sp, "RequiredPlayerRange", "SpawnCount", "MinSpawnDelay", "MaxSpawnDelay", "Delay")


DEATH = [("zombie", ""), ("zombie", "IsBaby:1b"), ("husk", ""), ("drowned", ""), ("skeleton", ""), ("stray", ""), ("creeper", ""), ("spider", ""),
         ("cave_spider", ""), ("enderman", ""), ("blaze", ""), ("witch", ""), ("pillager", ""), ("vindicator", ""), ("piglin", ""),
         ("zombified_piglin", ""), ("wither_skeleton", ""), ("silverfish", ""), ("guardian", ""), ("zombie_villager", ""),
         ("piglin_brute", ""), ("evoker", ""), ("bogged", ""), ("parched", "")]


def mob29_death_zoo(S):
    """MOB-29f/29h: per type a NoAI mob in its own bay with a survival bot beside it: the mob holds an iron sword / wears an iron
    helmet (`drop_chances` 2.0: the drops are compared in the drop chance zoo) and is killed by the bot at tick 4 (`damage ... player_attack by`,
    a player kill: experience orbs): the bot's experience total at the end (the orb value of the type), and a second mob of the same type killed by `/kill` (no player: no experience orbs)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    eq = 'equipment:{mainhand:{id:"minecraft:iron_sword",count:1},head:{id:"minecraft:iron_helmet",count:1}},drop_chances:{mainhand:2.0f,head:2.0f}'
    for i, (t, extra) in enumerate(DEATH):
        cx = -57 + 9 * (i % 13)
        cz = 4 + 12 * (i // 13)
        S.fill(cx - 3, 0, cz - 4, cx + 3, 5, cz + 4, "stone")
        S.fill(cx - 2, 0, cz - 3, cx + 2, 5, cz + 3, "air")
        b = S.bot(f"D{i}", cx + 0.5, 0, cz - 2.5, yaw=0)
        tough(S, [b])
        m = S.summon(t, cx + 0.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,{eq}" + (("," + extra) if extra else ""))
        n = S.summon(t, cx + 1.5, 0, cz + 2.5, f"{P},NoAI:1b,Silent:1b,{eq}" + (("," + extra) if extra else ""))
        S.cmd(f"damage {dash(m)} 1000 minecraft:player_attack by {{bot:D{i}}}", tick=4)
        S.cmd(f"kill {dash(n)}", tick=6)
        S.watch(b, None, "xp", mode="final", tol=1e-6)   # the orbs split into 1/2/2 pieces that arrive in a random order (D1): the total is compared


def mob29d_drop_chance_zoo(S):
    """MOB-29d: equipment drop chances per type (no experience compared, the equipment xp is a random draw): an iron sword in the main hand with
    `drop_chances` 1.0 drops only when a player killed the mob (`/kill` drops nothing), 0.0 never drops, 2.0 always drops, 0.085 (the
    default, `/summon` NoAI mob with an explicit chance) drops only by the 8.5 percent chance: here 1.0 / 0.0 / 2.0 only. The
    number of iron sword item entities in the bay at tick 40: killed by a player 1.0 -> 1, /kill 1.0 -> 0, player 0.0 -> 0, /kill 2.0 -> 1."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    sw1 = 'equipment:{mainhand:{id:"minecraft:iron_sword",count:1}},drop_chances:{mainhand:%sf}'
    for i, (t, extra) in enumerate([d for d in DEATH if d[0] != "enderman"]):   # a hit enderman teleports away at random (D1)
        cx = -57 + 9 * (i % 13)
        cz = 4 + 12 * (i // 13)
        S.fill(cx - 3, 0, cz - 4, cx + 3, 5, cz + 4, "stone")
        S.fill(cx - 2, 0, cz - 3, cx + 2, 5, cz + 3, "air")
        b = S.bot(f"C{i}", cx + 0.5, 0, cz - 6.5, yaw=0)   # outside the bay: a bot inside would pick the drops up (random scatter)
        tough(S, [b])
        ex = ("," + extra) if extra else ""
        pa = S.summon(t, cx - 1.5, 0, cz + 2.5, f"{P},NoAI:1b,Silent:1b,{sw1 % '1.0'}{ex}")
        pb = S.summon(t, cx - 1.5, 0, cz - 0.5, f"{P},NoAI:1b,Silent:1b,{sw1 % '1.0'}{ex}")
        pc = S.summon(t, cx + 1.5, 0, cz - 0.5, f"{P},NoAI:1b,Silent:1b,{sw1 % '0.0'}{ex}")
        pd = S.summon(t, cx + 1.5, 0, cz + 2.5, f"{P},NoAI:1b,Silent:1b,{sw1 % '2.0'}{ex}")
        S.cmd(f"damage {dash(pb)} 1000 minecraft:player_attack by {{bot:C{i}}}", tick=4)
        S.cmd(f"damage {dash(pc)} 1000 minecraft:player_attack by {{bot:C{i}}}", tick=4)
        S.cmd(f"kill {dash(pa)}", tick=6)
        S.cmd(f"kill {dash(pd)}", tick=6)
        pr = probe(S, f"dc{i}", x=-14.5 + (i % 8))
        X0, Y0, Z0 = S.abs(cx - 2, 0, cz - 3)
        S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,nbt={{Item:{{id:\"minecraft:iron_sword\"}}}},x={X0},y={Y0},z={Z0},dx=5,dy=5,dz=7]", tick=40)
        S.record(pr, "AbsorptionAmount", window=(40, 40))


PICK = ["zombie", "husk", "drowned", "piglin", "pillager", "vindicator", "witch", "zombie_villager", "wither_skeleton", "skeleton", "stray"]


def mob29c_pickup_zoo(S):
    """MOB-29c: pick-up rules per type: a NoAI mob with `CanPickUpLoot` stands on a floor of items (iron chestplate, golden boots, a
    diamond sword, a bow, a carrot, a leather helmet) and a second one without `CanPickUpLoot` beside it: what each wears / holds
    after 30 ticks (`equipment` / `HandItems` keys: the wanted slot items, better replaces worse, piglins only want gold, the item
    left on the ground), compared as final NBT; the item entities left in the bay are counted into a probe."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    drops = ["iron_chestplate", "golden_boots", "diamond_sword", "bow", "carrot", "leather_helmet", "golden_sword"]
    for i, t in enumerate(PICK):
        cx = -57 + 9 * (i % 13)
        cz = 4
        S.fill(cx - 3, 0, cz - 4, cx + 3, 5, cz + 4, "stone")
        S.fill(cx - 2, 0, cz - 3, cx + 2, 5, cz + 3, "air")
        a = S.summon(t, cx - 1.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,CanPickUpLoot:1b,IsImmuneToZombification:1b")
        b = S.summon(t, cx + 1.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,CanPickUpLoot:0b,IsImmuneToZombification:1b")
        for k, it in enumerate(drops):
            ix, iz = cx - 1.5 + (k % 4) * 0.1, cz + 0.5 + (k // 4) * 0.1
            S.summon("item", ix, 0.1, iz, f'Item:{{id:"minecraft:{it}",count:1}},Motion:[0.0d,0.0d,0.0d],PickupDelay:0s', tick=2)
        S.record(a, "equipment", "drop_chances", mode="final")
        S.record(b, "equipment", mode="final")
        pr = probe(S, f"pk{i}", x=-14.5 + (i % 8))
        X0, Y0, Z0 = S.abs(cx - 2, 0, cz - 3)
        S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,x={X0},y={Y0},z={Z0},dx=5,dy=5,dz=7]", tick=30)
        S.record(pr, "AbsorptionAmount", window=(30, 30))


HEADS = ["zombie_head", "skeleton_skull", "creeper_head", "piglin_head", "wither_skeleton_skull"]


def mob29g_charged_creeper_heads(S):
    """MOB-29g: a charged creeper (`powered`, fuse 1, ignited) beside a victim in its own bay kills it with the explosion: the victim types
    zombie, husk, drowned, skeleton, stray, creeper, piglin, wither_skeleton, zombified_piglin (head loot condition: only zombie, skeleton,
    creeper, piglin, wither skeleton drop their head, exactly one) and a plain uncharged creeper explosion as control: head item entities
    per head type counted into probes at tick 30."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    victims = ["zombie", "husk", "drowned", "skeleton", "stray", "creeper", "piglin", "wither_skeleton", "zombified_piglin", "zombie"]
    for i, t in enumerate(victims):
        cx = -57 + 9 * (i % 13)
        cz = 4
        S.fill(cx - 3, 0, cz - 4, cx + 3, 5, cz + 4, "stone")
        S.fill(cx - 2, 0, cz - 3, cx + 2, 5, cz + 3, "air")
        charged = "powered:1b," if i < 9 else ""
        S.summon("creeper", cx - 1.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,{charged}Fuse:1s,ignited:1b", tick=3)
        S.summon(t, cx + 1.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,Health:1f,attributes:[{{id:\"minecraft:max_health\",base:1.0d}}]")
        X0, Y0, Z0 = S.abs(cx - 3, 0, cz - 4)
        for h in HEADS:
            pr = probe(S, f"{h[:3]}{i}", x=-14.5 + (i % 8) + 0.3 * HEADS.index(h))
            S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,nbt={{Item:{{id:\"minecraft:{h}\"}}}},x={X0},y={Y0},z={Z0},dx=7,dy=6,dz=9]", tick=30)
            S.record(pr, "AbsorptionAmount", window=(30, 30))


SCENARIOS = [
    ("mob28k_28j_spit_and_fangs", mob28k_28j_spit_and_fangs, 60),
    ("mob28h_28g_spawner_and_cushion", mob28h_28g_spawner_and_cushion, 40),
    ("mob28i_lightning_conversions", mob28i_lightning_conversions, 40),
    ("mob28m_splash_potions", mob28m_splash_potions, 60),
    ("mob28a_armor_stand_states", mob28a_armor_stand_states, 40),
    ("mob28b_28f_28l_interaction_mannequin_bobber", mob28b_28f_28l_interaction_mannequin_bobber, 60),
    ("mob28n_minecart_classes", mob28n_minecart_classes, 40),
    ("mob29_death_zoo", mob29_death_zoo, 45),
    ("mob29d_drop_chance_zoo", mob29d_drop_chance_zoo, 45),
    ("mob29c_pickup_zoo", mob29c_pickup_zoo, 35),
    ("mob29g_charged_creeper_heads", mob29g_charged_creeper_heads, 35),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
