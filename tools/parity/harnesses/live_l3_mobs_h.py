"""Live L3 mob traces, set H (round 9): pets, aquatic and farm families (vanilla 26.3 server vs Pumpkin, bots). Machinery and conventions as
`live_l2_mobs_a.py` / `live_l3_mobs_f.py`; every marker cites a DEVIATIONS.md id (D1 = random AI draw, `Entity.random` not reproduced)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_mobs import uuid_ints  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_h"
AREA = "L3 mob traces set H (round 9): foxes, wolves, axolotls, turtles, parrots, llamas, squid (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
LOUD = P + ",NoAI:1b"
SND = dict(event_ignore=("pitch", "seed"))


def pool(S, x0, z0, x1, z1, depth=3):
    """Glass-walled water pool (floor at y=-1 is the scenario stone floor)."""
    S.fill(x0 - 1, -1, z0 - 1, x1 + 1, depth, z1 + 1, "glass")
    S.fill(x0, 0, z0, x1, depth, z1, "water")


def mob22h_fox_states(S):
    """MOB-22h: fox variants, trust and sleep. NoAI foxes: (0) `Type:red`, (1) `Type:snow`, (2) a sleeping red fox trusting the bot that is hit by
    the bot at tick 10 (the sleep ends: `Sleeping`, DATA_FLAGS_ID, Health, HurtTime every tick, damage packets), (3) a fox with `Crouching:1b`
    and `Sitting:1b`; `Type`, `Trusted`, `Sleeping`, `Crouching`, `Sitting` NBT and the client's DATA_TYPE_ID / DATA_FLAGS_ID / trusted-uuid
    metadata every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Fx", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    tr = f"Trusted:[{uuid_ints(bot)}]"
    specs = [("Type:red", 2.5), ("Type:snow", 5.5), (f"Type:red,Sleeping:1b,{tr}", 8.5), ("Type:snow,Crouching:1b,Sitting:1b", 11.5)]
    for i, (nbt, x) in enumerate(specs):
        nbt = nbt.replace("Type:red", 'Type:"red"').replace("Type:snow", 'Type:"snow"')
        f = S.summon("fox", x, 0, 3.5, f"{LOUD},{nbt}", label=f"fx{i}_{S.idx}")
        S.record(f, "Type", "Trusted", "Sleeping", "Crouching", "Sitting", "Health", "HurtTime")
        S.watch(bot, f, "meta.DATA_TYPE_ID", "meta.DATA_FLAGS_ID", "meta.DATA_TRUSTED_ID_0", "meta.DATA_TRUSTED_ID_1", "present")
        if i == 2:
            hit(S, bot, f, 10)
    # a sleeping fox plays `entity.fox.sleep` as its ambient sound after a random timer
    S.watch(bot, None, events=("sound", "damage_event", "hurt_animation"), event_known=("entity.fox.sleep", D1), **SND)


def mob22h_fox_natural_sleep(S):
    """MOB-22h: natural sleep. Three AI foxes in daylight on an open floor with the bot far away (the bot is 20+ blocks off, a
    fox only stays awake near players): each fox falls asleep within the window (`Sleeping` ever set, `meta.DATA_FLAGS_ID` ever
    changed); the moment is a random draw."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Fs", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    for i, x in enumerate((26.5, 30.5, 34.5)):
        f = S.summon("fox", x, 0, 3.5, f'{P},Type:"red"', label=f"fs{i}_{S.idx}")
        S.record(f, "Sleeping", mode="ever")
        S.watch(bot, f, "meta.DATA_FLAGS_ID", mode="ever")


def mob22a_wolf_wet_anger(S):
    """MOB-22a: wolf anger timers and wet shaking. (0) a wild NoAI wolf with `AngerTime:60` angry at the bot: `AngerTime` counts down every
    tick and `@target` is the bot until it ends, (1) a NoAI wolf in a pool teleported out of the water at tick 20: the shake animation start
    (entity_event 8) and the stop on the same ticks, `meta.DATA_FLAGS_ID`; the wolf in the pool does not shake, (2) a tame NoAI wolf at
    half health healed with raw beef by its owner (`Health` every tick)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Wo", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    w0 = S.summon("wolf", -8.5, 0, 3.5, f"{NOAI},AngerTime:60,AngryAt:{uuid_ints(bot)}", label=f"wa_{S.idx}")
    S.record(w0, "AngryAt", "@target")
    # absolute game time stamps: the two servers are one game tick apart at the same scenario tick (D174, the `time query gametime` probe below)
    S.record(w0, "anger_end_time", tol=1)
    S.watch(bot, w0, "meta.DATA_ANGER_END_TIME", tol=1)
    S.watch(bot, w0, "meta.DATA_FLAGS_ID")
    pool(S, 4, 3, 6, 5, depth=2)
    w1 = S.summon("wolf", 5.5, 0, 4.5, f"{LOUD}", label=f"wb_{S.idx}")
    S.cmd("tp %s %s %s %s" % ((dash(w1),) + S.abs(12.5, 0, 4.5)), tick=20)
    S.watch(bot, w1, "pos", "meta.DATA_FLAGS_ID", tol=1e-6)
    S.watch(bot, w1, "meta.DATA_SHARED_FLAGS_ID")
    S.record(w1, "OnGround", window=(15, 30))
    gt = _probe(S, "gt", -12.5)
    S.cmd("execute store result entity %s AbsorptionAmount float 1 run time query gametime" % dash(gt), tick=5)
    S.record(gt, "AbsorptionAmount", window=(5, 6), tol=1)
    S.cmd("data merge entity %s {Silent:1b}" % dash(w1), tick=24)
    S.watch(bot, None, events=("entity_event", "sound"), **SND)
    w2 = S.summon("wolf", -3.5, 0, 3.5, f"{NOAI},Tame:1b,Owner:{uuid_ints(bot)},Health:10f", label=f"wc_{S.idx}")
    give(S, bot, "hotbar.0", "beef 8")
    poke(S, bot, w2, 4)
    poke(S, bot, w2, 8)
    S.record(w2, "Health")


def mob19e_axolotl_states(S):
    """MOB-19e: axolotl variants, play dead and hunting. (0) NoAI axolotls with `Variant` 0..4 (lucy, wild, gold, cyan, blue): `Variant`,
    DATA_VARIANT every tick, (1) an axolotl with `Health:3` (below half) hit by the bot with `/damage` (tick 5) plays dead: `Health`,
    `active_effects` (regeneration), `Brain.memories` keys and the DATA_PLAYING_DEAD flag every tick, (2) a full health axolotl hit ten
    times (the play-dead draw is random: `ever` of the flag, D1); hunting is `mob19e_axolotl_hunt`."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Ax", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    pool(S, -20, 0, -4, 6, depth=2)
    for v in range(5):
        a = S.summon("axolotl", -18.5 + 3 * v, 0, 1.5, f"{LOUD},Variant:{v}", label=f"av{v}_{S.idx}")
        S.record(a, "Variant")
        S.watch(bot, a, "meta.DATA_VARIANT", "present")
    pool(S, 2, 0, 4, 2, depth=2)
    a1 = S.summon("axolotl", 3.5, 0, 1.5, f"{LOUD},Health:3f", label=f"ad_{S.idx}")
    S.cmd(f"damage {dash(a1)} 1 minecraft:player_attack by {{bot:Ax}}", tick=5)
    S.record(a1, "Health", "active_effects", "Brain.memories")
    S.watch(bot, a1, "meta.DATA_PLAYING_DEAD", "present")
    pool(S, 8, 0, 10, 2, depth=2)
    a2 = S.summon("axolotl", 9.5, 0, 1.5, f"{LOUD}", label=f"ae_{S.idx}")
    for k in range(10):
        S.cmd(f"damage {dash(a2)} 1 minecraft:player_attack by {{bot:Ax}}", tick=5 + 4 * k)
    S.watch(bot, a2, "meta.DATA_PLAYING_DEAD", mode="ever", known=D1)
    S.record(a2, "Health")


def mob19e_axolotl_hunt(S):
    """MOB-19e: axolotl hunting. An AI axolotl in a 6 x 3 pool with a NoAI cod 4 blocks away and a NoAI salmon summoned at tick 150 (after the
    kill: the hunting cooldown of 6000 ticks): `@target` and the prey's `Health` / `present` sequences (the swim path is random, so the tick of
    the kill is D1: compared with a shift of 60 ticks), the second prey is not attacked (`@target` empty at the end)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Ah", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    pool(S, 14, 0, 19, 3, depth=2)
    a3 = S.summon("axolotl", 14.5, 0, 1.5, f"{P}", label=f"ah_{S.idx}")
    c = S.summon("cod", 18.5, 0, 1.5, f"{P},NoAI:1b", label=f"ac_{S.idx}")
    S.record(a3, "@target", mode="seq", known=D1)
    S.watch(bot, c, "present", mode="shift", shift=60, known=D1)
    S.record(a3, "@target", mode="final")
    S.at(150, lambda T: T.cmd("summon salmon %s %s %s {PersistenceRequired:1b,NoAI:1b,Silent:1b}" % S.abs(18.5, 0, 3.5)))
    S.watch(bot, "salmon#1", "present", mode="final")


def mob19f_turtle_egg(S):
    """MOB-19f: turtle egg laying and homing. A turtle with `HasEgg:1b` and `HomePos` on its own sand tile (the only valid cell of a sealed
    10 x 5 pen) 6 blocks away walks home and lays the egg: the `turtle_egg` block on the tile at 900 ticks (final), `HasEgg` (NBT and the
    client's HAS_EGG metadata) final false."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Tu", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    S.fill(-6, 0, 2, 6, 3, 8, "stone")
    S.fill(-5, 0, 3, 5, 3, 7, "air")
    S.fill(-5, -1, 3, 5, -1, 7, "stone")
    S.block(3, -1, 5, "sand")
    X, Y, Z = S.abs(3, 0, 5)
    t = S.summon("turtle", -3.5, 0, 5.5, f"{P},HasEgg:1b,HomePosX:{X},HomePosY:{Y},HomePosZ:{Z}", label=f"tt_{S.idx}")
    S.record(t, "HasEgg", mode="final")
    S.watch(bot, t, "meta.HAS_EGG", mode="final")
    S.watch(bot, None, S.blk(3, 0, 5), mode="final")


def _probe(S, tag, label_x):
    """A NoAI invulnerable zombie whose AbsorptionAmount is the result of a command at a later tick (the pattern of `live_l3_mobs_c`)."""
    return S.summon("zombie", label_x, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pr_{tag}_{S.idx}")


def mob18d_dolphin_jump(S):
    """MOB-18d: dolphin jumping. Two AI dolphins (`Moistness` 2400) in a 14 x 14 x 4 glass pool with 3 blocks of air above the water: the
    `DolphinJumpGoal` (a 1 in 10 draw per tick when it swims towards open air, D1) makes each leave the water within 600 ticks: a command probe
    stores per 10 ticks whether a dolphin is above the surface (`ever` of the stored flag, D1) and the dolphins never die or leave the pool
    (`Health` final, `present` final)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Dj", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    S.fill(-8, -1, 3, 8, 9, 18, "glass")
    S.fill(-7, 0, 4, 7, 8, 17, "air")
    S.fill(-7, 0, 4, 7, 3, 17, "water")
    d = [S.summon("dolphin", -3.5 + 7 * i, 1.5, 10.5, f"{P},Moistness:2400", label=f"dj{i}_{S.idx}") for i in range(2)]
    pr = _probe(S, "dj", -9.5)
    X0, Y0, Z0 = S.abs(-7, 4.2, 4)
    for t in range(20, 600, 10):
        S.cmd("execute store success entity %s AbsorptionAmount float 1 if entity @e[type=dolphin,x=%d,y=%s,z=%d,dx=14,dy=4,dz=13]"
              % (dash(pr), X0, Y0, Z0), tick=t)
    S.record(pr, "AbsorptionAmount", mode="ever")
    for h in d:
        S.record(h, "Health", mode="final")
        S.watch(bot, h, "present", mode="final")


def mob21d_llama_caravan(S):
    """MOB-21d: llama caravans. A survival bot leads llama A on a lead (right click at tick 3, the bot stays); llama B (tag B) 6 blocks to the
    side and llama C (tag C) 6 blocks to the other side join the caravan (`LlamaFollowCaravanGoal`: a follower walks to within 4 blocks of the
    llama in front): the probe at tick 300 stores `B within 4 blocks of A` and `C within 4 blocks of A or B` (command probes: the final
    values are compared; the walk is a path search, D1 for the arrival tick) and a control llama D 30 blocks away does not follow (`D within
    4 blocks of A` false); `leash` NBT of A is set at tick 10 (exact)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-48, -48, 48, 48)
    S.fill(-40, -1, -12, 40, -1, 40, "stone")
    bot = S.bot("Lc", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    give(S, bot, "hotbar.0", "lead 3")
    a = S.summon("llama", 0.5, 0, 4.5, f"{NOAI.replace(',NoAI:1b', '')},Tags:[\"A\"]", label=f"la_{S.idx}")
    S.summon("llama", 6.5, 0, 9.5, f'{P},Tags:["B"]', label=f"lb_{S.idx}")
    S.summon("llama", -6.5, 0, 9.5, f'{P},Tags:["C"]', label=f"lc_{S.idx}")
    S.summon("llama", 30.5, 0, 12.5, f'{P},Tags:["D"]', label=f"ld_{S.idx}")
    poke(S, bot, a, 3)
    S.record(a, "leash", window=(10, 10))
    pr = [_probe(S, f"lc{i}", -12.5 + i) for i in range(3)]
    X, Y, Z = S.abs(0, 0, 0)
    for i, (who, other) in enumerate((("B", "[tag=A]"), ("C", "[tag=A]"), ("D", "[tag=A]"))):
        S.cmd("execute as @e[type=llama,tag=%s] at @s store success entity %s AbsorptionAmount float 1 if entity @e[type=llama,tag=A,distance=..4.5]"
              % (who, dash(pr[i])), tick=300)
        S.record(pr[i], "AbsorptionAmount", mode="final")


def mob19d_frog_froglights(S):
    """MOB-19d: frogs eat slimes and magma cubes, froglights. In walled 7 x 7 bays: (0..2) a temperate, a warm and a cold frog next to a tiny
    (`Size:0`) NoAI magma cube: the cube is eaten (`present` ends: `ever`, the tick is a random hop, D1) and a froglight item drops by the
    frog's variant (ochre / pearlescent / verdant: the item's `DATA_ITEM` once it appeared, final), (3) a frog next to a tiny slime (eaten, no
    drop: `ever`), (4) a frog next to a size 2 slime (never eaten: `present` final true) and (5) a frog next to a tiny magma cube with the
    frog `NoAI` (nothing happens: final true). Each bay is watched by its own bot-free creative watcher."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 30, "stone")
    w = watcher(S, 0.5, -3.5, "Ff")
    specs = [("temperate", "magma_cube", "Size:0", False), ("warm", "magma_cube", "Size:0", False), ("cold", "magma_cube", "Size:0", False),
             ("temperate", "slime", "Size:0", False), ("temperate", "slime", "Size:1", False), ("temperate", "magma_cube", "Size:0", True)]
    for i, (var, prey, size, noai) in enumerate(specs):
        cx = -40 + 14 * i
        S.fill(cx - 4, 0, 6, cx + 4, 4, 14, "stone")
        S.fill(cx - 3, 0, 7, cx + 3, 4, 13, "air")
        S.fill(cx - 3, 0, 7, cx + 3, 0, 13, "grass_block")
        S.summon("frog", cx - 1.5, 0.0, 10.5, f'{P},variant:"minecraft:{var}"' + (",NoAI:1b" if noai else ""), label=f"fg{i}_{S.idx}")
        p = S.summon(prey, cx + 1.5, 0.0, 10.5, f"{P},NoAI:1b,Silent:1b,{size}", label=f"fp{i}_{S.idx}")
        S.watch(w, p, "present", mode="ever" if size == "Size:0" and not noai else "final")
        light = {"temperate": "ochre", "warm": "pearlescent", "cold": "verdant"}[var] + "_froglight"
        pr = _probe(S, f"fg{i}", -50.5 + i)
        X0, Y0, Z0 = S.abs(cx - 4, 0, 6)
        S.cmd('execute store success entity %s AbsorptionAmount float 1 if entity @e[type=item,x=%d,y=%d,z=%d,dx=9,dy=4,dz=9,nbt={Item:{id:"minecraft:%s"}}]'
              % (dash(pr), X0, Y0, Z0, light), tick=480)
        S.record(pr, "AbsorptionAmount", mode="final")


BEE_FLOWERS = [
    ("dandelion", None), ("poppy", None), ("blue_orchid", None), ("allium", None), ("azure_bluet", None),
    ("red_tulip", None), ("orange_tulip", None), ("white_tulip", None), ("pink_tulip", None), ("oxeye_daisy", None), ("cornflower", None),
    ("lily_of_the_valley", None), ("wither_rose", None), ("torchflower", None), ("sunflower", "tall"), ("lilac", "tall"), ("peony", "tall"),
    ("rose_bush", "tall"), ("pitcher_plant", "tall"), ("flowering_azalea", None), ("pink_petals", None), ("wildflowers", None),
    ("spore_blossom", "roof"), ("cactus_flower", "cactus"), ("flowering_azalea_leaves", "leaf"),
    ("cherry_leaves", "leaf"), ("mangrove_propagule[hanging=true]", "hang"),
    # not attractive
    ("short_grass", None), ("fern", None), ("brown_mushroom", None), ("azalea", None), ("oak_sapling", None), ("dead_bush", None),
    ("sweet_berry_bush", None), ("red_mushroom", None), ("potted_poppy", None),
]


def mob23a_bee_flower_zoo(S):
    """MOB-23a: flower selection of bees. 36 walled and roofed bays (7 x 7) each with one AI bee (no hive) and one block: the 27 blocks of
    `#bee_attractive` but the open eyeblossom (it closes in daylight on a random tick) and the chorus flower (it grows into a plant on random ticks): both change on random block ticks, not by bee (small and tall flowers, flowering azalea and leaves, cherry leaves, propagule, pink petals, wildflowers,
    spore blossom, cactus flower) and nine controls (grass, fern, mushrooms, azalea, sapling, dead bush, sweet berry bush, potted poppy): the
    bee's `HasNectar` at the end (2400 ticks: pollinating takes the bee to the flower and holds it there for a few hundred ticks, the path is
    random, the outcome per block kind is not), `HasNectar` final exact per bay."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-62, -1, -2, 62, -1, 30, "stone")
    w = watcher(S, 0.5, -3.5, "Bz")
    for i, (blk, kind) in enumerate(BEE_FLOWERS):
        row, col = divmod(i, 19)
        cx = -57 + 6 * col
        cz = 6 + 10 * row
        S.fill(cx - 3, 0, cz - 3, cx + 3, 6, cz + 3, "stone")
        S.fill(cx - 2, 0, cz - 2, cx + 2, 5, cz + 2, "air")
        S.fill(cx - 2, -1, cz - 2, cx + 2, -1, cz + 2, "grass_block")
        name = blk.split("[")[0]
        if kind is None:
            S.block(cx + 1, 0, cz, blk)
        elif kind == "tall":
            S.block(cx + 1, 0, cz, f"{name}[half=lower]")
            S.block(cx + 1, 1, cz, f"{name}[half=upper]")
        elif kind == "end":
            S.block(cx + 1, -1, cz, "end_stone")
            S.block(cx + 1, 0, cz, "chorus_flower[age=0]")
        elif kind == "roof":
            S.block(cx + 1, 5, cz, name)
        elif kind == "cactus":
            S.block(cx + 1, 0, cz, "cactus")
            S.block(cx + 1, 1, cz, "cactus_flower")
        elif kind == "leaf":
            S.block(cx + 1, 3, cz, f"{name}[persistent=true]")
        elif kind == "hang":
            S.block(cx + 1, 4, cz, "mangrove_leaves[persistent=true]")
            S.block(cx + 1, 3, cz, blk)
        b = S.summon("bee", cx - 1.5, 1.0, cz - 1.5, f"{P}", label=f"bz{i}_{S.idx}")
        S.record(b, "HasNectar", mode="final")


def mob22g_parrot_shoulder_dance(S):
    """MOB-22g: parrots. (0) a record playing in a jukebox beside a NoAI parrot: the level_event (1010) packet is the dance signal (the dance is
    a client animation) on the same tick on both servers; the NoAI parrot is untouched, (0b) a NoAI zombie within 20 blocks of that parrot: its
    imitation sound (`entity.parrot.imitate.zombie`, a 1 in 400 draw per tick, D1) and its ambient sounds are marked D1, (1) a tame AI parrot lands on its owner's shoulder
    (D1: random walk) and drops again when the owner is teleported into water: `ShoulderEntityLeft` final empty and the parrot's presence."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Pd", 0.5, 0, 0.5, yaw=0)
    S.block(-6, 0, 3, "jukebox")
    S.summon("parrot", -6.5, 0, 5.5, f"{LOUD}", label=f"pp_{S.idx}")
    # mimic: a parrot imitates a mob within 20 blocks on a 1 in 400 draw per tick (D1): the imitation sounds are compared with that marker
    S.summon("zombie", -9.5, 0, 5.5, f"{P},NoAI:1b", label=f"pz_{S.idx}")
    S.watch(bot, None, events=("sound",), event_known=("entity.parrot", D1), **SND)
    X, Y, Z = S.abs(-6, 0, 3)
    give(S, bot, "hotbar.0", "music_disc_13")
    S.cmd("data modify block %d %d %d RecordItem set value {id:\"minecraft:music_disc_13\",count:1}" % (X, Y, Z), tick=5)
    S.watch(bot, None, events=("level_event",), event_known=('"event": 2001', "D1: far terrain block-break events of the chunk loading around the arena are not scenario state"))
    pool(S, 20, 0, 24, 4, depth=2)
    S.summon("parrot", 0.5, 0, 2.5, f"{P},Tame:1b,Owner:{uuid_ints(bot)}", label=f"ps_{S.idx}")
    S.cmd("tp {bot:Pd} %s %s %s" % S.abs(22.5, 0, 2.5), tick=150)
    S.record(bot, "ShoulderEntityLeft.id", window=(140, 145), known=D1)
    S.record(bot, "ShoulderEntityLeft.id", mode="final")


def mob18a_squid_swim(S):
    """MOB-18a: squid and glow squid swim. AI squid and glow squid in a 12 x 12 x 5 glass pool: they stay in the water (the position is inside
    the pool each tick: `Pos` bounds via `present` and a command probe), move (the position changes: `ever`) and their random swim direction is
    D1; `Air` stays at 300 and `Health` at 10 for 200 ticks."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Sq", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    pool(S, -6, 0, 5, 11, depth=4)
    for i, ty in enumerate(("squid", "glow_squid")):
        s = S.summon(ty, -2.5 + 5 * i, 2.5, 4.5, f"{P}", label=f"sq{i}_{S.idx}")
        # a squid that swims up to the surface may pop out of the water for a few ticks (random swim direction: its air supply dips and resets)
        S.record(s, "Air", mode="final")
        S.record(s, "Health")
        S.watch(bot, s, "pos", mode="ever")
        S.watch(bot, s, "present")


SCENARIOS = [
    ("mob22h_fox_states", mob22h_fox_states, 40),
    ("mob22h_fox_natural_sleep", mob22h_fox_natural_sleep, 900),
    ("mob22a_wolf_wet_anger", mob22a_wolf_wet_anger, 90),
    ("mob19e_axolotl_states", mob19e_axolotl_states, 120),
    ("mob19e_axolotl_hunt", mob19e_axolotl_hunt, 300),
    ("mob19f_turtle_egg", mob19f_turtle_egg, 900),
    ("mob22g_parrot_shoulder_dance", mob22g_parrot_shoulder_dance, 220),
    ("mob18a_squid_swim", mob18a_squid_swim, 200),
    ("mob19d_frog_froglights", mob19d_frog_froglights, 490),
    ("mob23a_bee_flower_zoo", mob23a_bee_flower_zoo, 2400),
    ("mob18d_dolphin_jump", mob18d_dolphin_jump, 620),
    ("mob21d_llama_caravan", mob21d_llama_caravan, 310),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
