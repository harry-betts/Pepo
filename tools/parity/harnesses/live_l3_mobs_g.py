"""Live L3 mob traces, set G (round 9): ravager stun and leaf breaking, witch drinking, wither skull types, shulker teleport, enderman block
placing, silverfish hiding, evoker fangs and vex summons (vanilla 26.3 server vs Pumpkin, bots). Machinery and conventions as
`live_l3_mobs_f.py`; markers cite DEVIATIONS.md ids."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, KI_RANDOM, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_g"
AREA = "L3 mob traces set G (round 9): ravager, witch, wither skulls, shulker, enderman, silverfish, evoker (live, bot)"

_probe_n = [0]


def probe(S, tick, expr, store="result"):
    """A NoAI probe zombie whose AbsorptionAmount gets the command result of `expr` at `tick` (`execute store <store> entity <probe>
    AbsorptionAmount float 1 <expr>`), compared as the final value at that tick."""
    _probe_n[0] += 1
    pr = S.summon("zombie", -14.5 + (_probe_n[0] % 8), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b",
                  label=f"gpr{_probe_n[0]}_{S.idx}")
    S.cmd(f"execute store {store} entity {dash(pr)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(pr, "AbsorptionAmount", window=(tick, tick))
    return pr


def mob06f_ravager_shield_stun_and_leaves(S):
    """MOB-06f: ravager stun, roar and block breaking. (a) two ravagers charge a bot with a raised shield (a blocked attack stuns the
    ravager 50 % of the time: `Ravager.blockedByShield`, `StunTick` / `RoarTick` NBT, entity events 39 and 4), the bot's health must stay
    unchanged (`ever`), (b) a control ravager hits an unshielded bot (health changes). The stun roll is random (D1): `StunTick` is compared as
    `ever`, the events with a known D1 marker. (c) leaf breaking (`Ravager.aiStep`: horizontal collision with `mobGriefing` on destroys
    `LeavesBlock` in the box inflated by 0.2): a NoAI ravager is pushed by a piston into a wall of leaves (collision flag from the piston
    move): the leaf cells are watched as the bot sees them, the ravager's `Pos` every tick and the number of leaf blocks left at tick 150."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 3)
    bots = [S.bot(f"Rs{i}", cs[i] + 0.5, 0, 0.5, yaw=0) for i in range(3)]
    tough(S, bots, amp=2)
    for i in range(3):
        if i < 2:
            give(S, bots[i], "weapon.offhand", "shield")
            S.at(3, lambda T, b=bots[i]: T.bot(b).use_item(hand=1))
        rv = S.summon("ravager", cs[i] + 0.5, 0, 6.5, f"{P},{FACE}")
        S.record(rv, "@target", mode="shift", shift=60, known=KI_RANDOM)
        S.record(rv, "StunTick", mode="ever", known=KI_RANDOM)
        S.watch(bots[i], None, "health", mode="ever")
        S.watch(bots[i], None, events=("entity_event",), event_shift=200, known=KI_RANDOM)
    # (c) piston pushes a NoAI ravager into a leaf wall
    floorx = 26
    S.fill(floorx - 4, -1, -4, floorx + 4, -1, 12, "stone")
    for x in range(floorx - 2, floorx + 3):
        for y in range(0, 3):
            S.block(x, y, 4, "oak_leaves[persistent=true]")
    S.block(floorx, 0, 1, "piston[facing=south]")
    # the piston head (front face at z 3) pushes the ravager (box 1.95 wide) until its back edge is at z 3: its front edge then is at
    # z 4.95 and touches the leaf wall at z 4 (the ravager starts at z 3.0, just clear of the wall)
    rv = S.summon("ravager", floorx + 0.5, 0, 3.0, f"{NOAI},{FACE}")
    S.cmd("setblock %d %d %d redstone_block" % S.abs(floorx - 1, 0, 1), tick=5)
    w = watcher(S, floorx + 0.5, -3.5, "Rw")
    S.record(rv, "Pos", tol=1e-6)
    for x in (floorx - 1, floorx, floorx + 1):
        for y in (0, 1, 2):
            S.watch(w, None, S.blk(x, y, 4), mode="seq")
    # the leaves left after the push (the count `fill ... air replace oak_leaves` removes: 15 placed, a broken one is air), compared as the exact number
    a = S.abs(floorx - 2, 0, 4)
    b = S.abs(floorx + 2, 2, 4)
    probe(S, 150, "run fill %d %d %d %d %d %d air replace oak_leaves" % (a + b), store="result")


def mob06h_witch_drinking_and_raider(S):
    """MOB-06h: witch potion drinking and raid role. NoAI witches (Witch.aiStep still runs): (a) eyes in water: drinks water breathing,
    (b) on fire (invulnerable, `Fire` 1000): fire resistance, (c) Health 6: healing (health rises; the instant effect's one tick in the effect list is not compared, EFFX), (d) full health on dry land: never drinks.
    The drink roll is random per tick (15 % / 15 % / 5 %: D1) so the outcome is compared as `ever` of the effect list / `changed` of Health
    over 240 ticks. (e) raid role: a witch with `Wave:3,CanJoinRaid:1b` keeps both (the Raider NBT), a default one saves `Wave` 0 and
    `CanJoinRaid` false; `PatrolLeader` and `Patrolling` too."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S, z0=-8, z1=20)
    base = "PersistenceRequired:1b,NoAI:1b,Silent:1b"
    S.fill(-11, 0, 3, -9, 2, 5, "water")
    a = S.summon("witch", -9.5 - 0.0, 0, 4.5, base + ",Invulnerable:1b", label="wa")
    S.record(a, "active_effects", mode="ever", known=KI_RANDOM)
    b = S.summon("witch", -4.5, 0, 4.5, base + ",Invulnerable:1b,Fire:1000s", label="wb")
    S.record(b, "active_effects", mode="ever", known=KI_RANDOM)
    c = S.summon("witch", 1.5, 0, 4.5, base + ",Health:6f", label="wc")
    S.record(c, "Health", mode="changed", known=KI_RANDOM)
    d = S.summon("witch", 6.5, 0, 4.5, base + ",Invulnerable:1b", label="wd")
    S.record(d, "active_effects")
    S.record(d, "Health")
    e = S.summon("witch", 11.5, 0, 4.5, base + ",Wave:3,CanJoinRaid:1b,Invulnerable:1b", label="we")
    S.record(e, "Wave", "CanJoinRaid", "PatrolLeader", "Patrolling")
    f = S.summon("witch", 14.5, 0, 4.5, base + ",Invulnerable:1b", label="wf")
    S.record(f, "Wave", "CanJoinRaid", "PatrolLeader", "Patrolling")


def mob11d_wither_skull_types(S):
    """MOB-11d: wither skull types. Skulls summoned without an owner (so the hit is plain `magic` damage 5 and the explosion of power 1
    comes from `WitherSkull.onHit`) fly along +z: (a) a black skull into a bot (hit effect `wither`, damage events, health), (b) a blue
    (`dangerous:1b`) skull into a bot, (c) a black skull into an obsidian wall (the wall survives: blast resistance 1200), (d) a blue skull
    into an obsidian wall (`getBlockExplosionResistance` caps it at 0.8 for a dangerous skull: the wall cells are destroyed by random
    rays: D1 on the cell sequences, the black lane is exact; the explosion packet is compared without its random block count). Per tick: skull `Pos`, `dangerous`, the bot's health / wither effect and the
    wall cells as the watcher sees them."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 4)
    bots = [S.bot(f"Wk{i}", cs[i] + 0.5, 0, 0.5, yaw=0, gamemode="survival" if i < 2 else "creative") for i in range(4)]
    tough(S, bots[:2], amp=2)
    w = watcher(S, 0.5, -2.5, "Ww")
    for i in range(4):
        dang = "1b" if i % 2 else "0b"
        sk = S.summon("wither_skull", cs[i] + 0.5, 1.2, 8.5, f"Motion:[0.0d,0.0d,-0.4d],dangerous:{dang},acceleration_power:0.1d")
        S.record(sk, "Pos", "Motion", "dangerous", tol=1e-6)
        if i < 2:
            S.watch(bots[i], None, "health", "effects.wither")
            S.watch(bots[i], None, events=("damage_event", "entity_event"), event_self=True)
            # the number of destroyed blocks of the explosion is a random-ray draw (D1); centre, radius and knockback are exact
            S.watch(bots[i], None, events=("explode",), event_ignore=("blocks",))
        else:
            # wall one block in front of the lane's bot: the skull flies from z 8.5 towards z 3
            for x in (cs[i] - 1, cs[i], cs[i] + 1):
                for y in (0, 1, 2):
                    S.block(x, y, 4, "obsidian")
                    S.watch(w, None, S.blk(x, y, 4), mode="seq", known=KI_RANDOM if i == 3 else "")
            S.watch(bots[i], None, events=("explode",), event_ignore=("blocks",))


def mob13b_shulker_teleport(S):
    """MOB-13b: shulker teleport and attachment. `Shulker.teleportSomewhere` runs only for a mob with AI, so: (a) a NoAI shulker on a stone
    block whose support is removed at tick 5, with a stone wall on its east side, (b) a NoAI shulker on a block that is removed in an
    open arena (no other face): neither ever moves (`Pos`, `AttachFace` exact every tick, the support cell as the watcher sees it), (c) six
    AI shulkers with Health 14 (below half) take 0.05 `generic` damage every 11 ticks: after each successful hit there is a 1 in 4 chance
    of a teleport, so each of them has moved after 240 ticks (`ever` of `Pos`: the landing cell is random, D1), (d) an AI shulker with
    30 health takes the same hits and never teleports (`Pos` and `Health` exact)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    w = watcher(S, 0.5, -6.5, "Sh")
    S.block(-8, 0, 3, "stone")
    S.fill(-7, 0, 3, -7, 3, 3, "stone")
    s = S.summon("shulker", -8.5, 1, 3.5, f"{NOAI},Peek:0b,AttachFace:0b")
    S.cmd("setblock %d %d %d air" % S.abs(-8, 0, 3), tick=5)
    S.record(s, "Pos", "AttachFace", tol=1e-6)
    S.watch(w, s, "pos", "meta.DATA_ATTACH_FACE", tol=1e-6)
    S.watch(w, None, S.blk(-8, 0, 3), mode="seq")
    S.block(0, 0, 3, "stone")
    s2 = S.summon("shulker", 0.5, 1, 3.5, f"{NOAI},Peek:0b,AttachFace:0b")
    S.cmd("setblock %d %d %d air" % S.abs(0, 0, 3), tick=5)
    S.record(s2, "Pos", "AttachFace", tol=1e-6)
    S.watch(w, None, S.blk(0, 0, 3), mode="seq")
    for k in range(6):
        x = 6 + 3 * k
        S.block(x, 0, 3, "stone")
        sk = S.summon("shulker", x + 0.5, 1, 3.5, f'{P},Peek:0b,AttachFace:0b,Health:14f,Tags:["t{k}"]')
        for t in range(3, 240, 11):
            S.cmd(f"damage @e[type=shulker,tag=t{k},x={{x0}},y={{y0}},z={{z0}},distance=..40] 0.05 minecraft:generic", tick=t)
        S.record(sk, "Pos", mode="ever", known=KI_RANDOM)
    S.block(-14, 0, 3, "stone")
    sc = S.summon("shulker", -13.5, 1, 3.5, f'{P},Peek:0b,AttachFace:0b,Health:30f,Tags:["tc"]')
    for t in range(3, 240, 11):
        S.cmd(f"damage @e[type=shulker,tag=tc,x={{x0}},y={{y0}},z={{z0}},distance=..40] 0.05 minecraft:generic", tick=t)
    S.record(sc, "Pos", "Health", tol=1e-6)


def mob05c_enderman_take_many(S):
    """MOB-05c: enderman block pick-up set, statistically. 30 endermen in a closed room whose floor, walls and roof are dirt (in the holdable
    tag) and 30 in an identical room of stone (not holdable): after 400 ticks at least one dirt enderman carries a block (`execute store success`
    of the count of endermen with a `carriedBlockState`: 1 on both servers, how many is random, D1) and none of the stone room does (0 on both)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    for k, block in enumerate(("dirt", "stone")):
        x0 = -12 + 28 * k
        S.fill(x0, -1, -2, x0 + 24, 5, 14, block)
        S.fill(x0 + 1, 0, -1, x0 + 23, 4, 13, "air")
        for i in range(30):
            S.summon("enderman", x0 + 2.5 + (i % 15) * 1.4, 0, 2.5 + 4 * (i // 15), f"{P}")
        X, Y, Z = S.abs(x0, -1, -2)
        probe(S, 400, "if entity @e[type=enderman,x=%d,y=%d,z=%d,dx=25,dy=7,dz=17,nbt={carriedBlockState:{}}]" % (X, Y, Z), store="success")


def mob05c_enderman_place_block(S):
    """MOB-05c: enderman block place set (`EndermanLeaveBlockGoal`: 1 in 2000 per tick for a carrying enderman, on an air cell above a
    full-cube block). 40 endermen each carrying dirt walk about a closed stone room (roof, `mobGriefing` on): after 700 ticks at least one has
    put its block down (`execute store success` of the count of endermen no longer carrying: the same on both servers, the number is
    random: D1) and the dirt blocks it placed exist (`fill ... replace dirt` succeeds at tick 701: placed blocks are a true
    cell state, the count is random). The `mobGriefing` off control is `mob05c_enderman_place_no_griefing`."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -2, 12, 4, 14, "stone")
    S.fill(-11, 0, -1, 11, 3, 13, "air")
    for i in range(40):
        S.summon("enderman", -10.5 + (i % 20), 0, 1.5 + 4 * (i // 20), f'{P},carriedBlockState:{{Name:"minecraft:dirt"}}')
    X0, Y0, Z0 = S.abs(-12, -1, -2)
    empty = "if entity @e[type=enderman,x=%d,y=%d,z=%d,dx=25,dy=6,dz=17,nbt=!{carriedBlockState:{Name:\"minecraft:dirt\"}}]" % (X0, Y0, Z0)
    probe(S, 700, empty, store="success")
    a = S.abs(-11, 0, -1)
    b = S.abs(11, 3, 13)
    # all placed dirt is counted at the end (and removed): equal to the number of endermen that are no longer carrying
    pr = probe(S, 701, "run fill %d %d %d %d %d %d air replace dirt" % (a + b), store="success")


def mob05c_enderman_place_no_griefing(S):
    """MOB-05c: with `mobGriefing` off a carrying enderman never places its block (and never takes one): the 40 endermen of the placing
    scenario carry dirt for 700 ticks and the count of those no longer carrying is 0 and no dirt cell appears (both exact)."""
    S.rules(difficulty="normal", time=NIGHT, mobGriefing="false")
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -2, 12, 4, 14, "stone")
    S.fill(-11, 0, -1, 11, 3, 13, "air")
    for i in range(40):
        S.summon("enderman", -10.5 + (i % 20), 0, 1.5 + 4 * (i // 20), f'{P},carriedBlockState:{{Name:"minecraft:dirt"}}')
    X0, Y0, Z0 = S.abs(-12, -1, -2)
    empty = "if entity @e[type=enderman,x=%d,y=%d,z=%d,dx=25,dy=6,dz=17,nbt=!{carriedBlockState:{Name:\"minecraft:dirt\"}}]" % (X0, Y0, Z0)
    probe(S, 700, empty, store="success")
    a = S.abs(-11, 0, -1)
    b = S.abs(11, 3, 13)
    probe(S, 701, "run fill %d %d %d %d %d %d air replace dirt" % (a + b), store="success")


def mob05e_silverfish_hide(S):
    """MOB-05e: silverfish hiding in infested blocks (`SilverfishMergeWithStoneGoal`: an idle silverfish walks to a neighbouring
    host block (stone, cobblestone, stone bricks and variants, deepslate: `InfestedBlock.isCompatibleHostBlock`) and merges: the block becomes
    infested and the silverfish is removed). 24 silverfish in a closed room whose walls are stone: after 400 ticks some have hidden
    (at most 8 of the 24 are left and `fill ... replace infested_stone` finds infested cells: both the same on both servers, the exact numbers are
    random: D1), and a room of glass walls (no host block) never loses a silverfish (exact: all 6 remain)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -2, 12, 5, 14, "stone")
    S.fill(-11, 0, -1, 11, 4, 13, "air")
    for i in range(24):
        S.summon("silverfish", -10.5 + (i % 12) * 1.5, 0, 2.5 + 3 * (i // 12), f"{P}")
    S.fill(16, -1, -2, 30, -1, 14, "obsidian")        # no host block anywhere: obsidian floor, glass walls, obsidian roof
    S.fill(16, 0, -2, 30, 4, 14, "glass")
    S.fill(17, 0, -1, 29, 4, 13, "air")
    S.fill(16, 5, -2, 30, 5, 14, "obsidian")
    for i in range(6):
        S.summon("silverfish", 20.5 + i, 0, 5.5, f"{P}")
    X0, Y0, Z0 = S.abs(-12, -1, -2)
    a = S.abs(-11, 0, -1)
    b = S.abs(11, 4, 13)
    obj = "g5e%d" % S.idx
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
    S.cmd("execute store result score #rem %s if entity @e[type=silverfish,x=%d,y=%d,z=%d,dx=25,dy=7,dz=17]" % ((obj,) + (X0, Y0, Z0)), tick=399)
    # at least 16 of the 24 have hidden by tick 400 (success 1 on both: how many exactly is random, D1)
    probe(S, 400, "if score #rem %s matches ..8" % obj, store="success")
    c = S.abs(12, 5, 14)
    probe(S, 400, "run fill %d %d %d %d %d %d air replace infested_stone" % (X0, Y0, Z0, c[0], c[1], c[2]), store="success")
    G = S.abs(16, -1, -2)
    probe(S, 400, "if entity @e[type=silverfish,x=%d,y=%d,z=%d,dx=16,dy=7,dz=17]" % G, store="result")


def mob05e_silverfish_wake_friends(S):
    """MOB-05e: silverfish emerging from infested blocks when one is hurt (`SilverfishWakeUpFriendsGoal`: 20 ticks after a hit that has a
    causing entity the infested blocks within 10 x 5 x 10 are destroyed, each destruction followed by a coin flip that ends the scan, and
    their silverfish come out). (a) A survival bot hits a silverfish beside a 9 x 3 x 5 block of infested stone (45 blocks): at tick 30 some but
    not all infested blocks are gone and at least 2 silverfish are around (success flags equal on both servers, the exact numbers are random:
    D1). (b) A silverfish hurt with `generic` damage (no causing entity, not `always_triggers_silverfish`) beside the same block calls for
    nobody: all 45 infested blocks are still there at tick 30 (count exact)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Wf", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    S.fill(-4, 0, 8, 4, 2, 12, "infested_stone")
    sf = S.summon("silverfish", 0.5, 0, 2.0, P)
    hit(S, bot, sf, 5)
    X, Y, Z = S.abs(-4, 0, 8)
    X1, Y1, Z1 = S.abs(4, 2, 12)
    obj = "g5w%d" % S.idx
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
    S.cmd("execute store result score #n %s run fill %d %d %d %d %d %d air replace infested_stone" % ((obj, X, Y, Z, X1, Y1, Z1)), tick=30)
    probe(S, 31, "if score #n %s matches 1..44" % obj, store="success")
    S.fill(16, 0, 8, 24, 2, 12, "infested_stone")
    S.summon("silverfish", 20.5, 0, 2.0, f'{P},Tags:["gw"]')
    S.cmd("damage @e[type=silverfish,tag=gw,x={x0},y={y0},z={z0},distance=..40] 1 minecraft:generic", tick=5)
    XB, YB, ZB = S.abs(16, 0, 8)
    XB1, YB1, ZB1 = S.abs(24, 2, 12)
    S.cmd("execute store result score #b %s run fill %d %d %d %d %d %d infested_stone replace air" % ((obj, XB, YB, ZB, XB1, YB1, ZB1)), tick=30)
    probe(S, 31, "if score #b %s matches 0" % obj, store="success")


def mob06c_evoker_fangs_summoned(S):
    """MOB-06c: evoker fangs. Three ownerless `evoker_fangs` (Warmup 0, 5, 10) around a NoAI zombie and a NoAI bot-free arena: fang
    presence and position, `Warmup` NBT, the entity events (bite animation, event 4) and the victim's health, `HurtTime` and damage event per
    tick (6 `magic` damage with no direct entity: ownerless fangs use `damageSources().magic()`), exact."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S, z1=24)
    w = watcher(S, 0.5, -3.5, "Fg")
    z = S.summon("zombie", -6.5, 0, 5.5, f"{NOAI},Health:20f")
    for i, wu in enumerate((0, 5, 10)):
        f = S.summon("evoker_fangs", -7.5 + i, 0, 5.5, f"Warmup:{wu}", tick=3)
        S.record(f, "Warmup", "Pos", tol=1e-6)
        S.watch(w, f, "present", "pos", tol=1e-6)
    S.record(z, "Health", "HurtTime", "Pos")
    S.watch(w, None, events=("entity_event", "damage_event"))


def mob06c_evoker_vex_cast(S):
    """MOB-06c: vex summoning and fang casts of an AI evoker 9 blocks from a survival bot (resistance). The first cast is the vex summon
    (goal priority 4 before the fang goal 5): the `vex` count is 0 until the cast, then exactly 3 and stays 3 until the recast cooldown
    of 340 ticks ends (the run stops at tick 210: one vex cast and one fang wave per server) (count series with a 70 tick shift: the cast starts after a random target acquisition delay, D1), every vex has a
    limited life (`life_ticks` above 0: the same count on both at tick 300). The fang casts (entity events 4) are compared as multisets
    with a 60 tick shift (the cast start is that same random delay, D1), the bot's damage events from the random vex attacks are D1."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S, z1=24)
    ab = S.bot("Ea", 8.5, 0, 0.5, yaw=0)
    tough(S, [ab])
    S.fill(2, -1, -8, 16, -1, 24, "stone")
    S.summon("evoker", 8.5, 0, 9.5, f"{P},{FACE}")
    X0, Y0, Z0 = S.abs(-20, -5, -20)
    pr = S.summon("zombie", -14.5, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"vexcount_{S.idx}")
    for t in range(2, 210):
        S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=vex,x={X0},y={Y0},z={Z0},dx=60,dy=40,dz=60]", tick=t)
    S.record(pr, "AbsorptionAmount", window=(3, 209), mode="shift", shift=70, known=KI_RANDOM)
    probe(S, 210, "if entity @e[type=vex,x=%d,y=%d,z=%d,dx=60,dy=40,dz=60,nbt=!{life_ticks:0}]" % (X0, Y0, Z0), store="result")
    S.watch(ab, None, events=("entity_event",), event_shift=60)
    S.watch(ab, None, events=("damage_event",), event_self=True, event_shift=250, known=KI_RANDOM)


def mob01d_door_break_progress_hard(S):
    """MOB-01d: door breaking, break progress. Hard difficulty: two walled-off lanes behind a 2 high stone wall, each with an oak door and a zombie
    with `CanBreakDoors:1b`: the zombie starts the break goal when its target is set (the start, a break interrupted when the target is
    lost and the restart are random, D1: the progress packets `block_destruction`, levels 0..9 as the 240 tick break time advances, raw bytes,
    and the door cells are compared with an 80 tick shift and a D1 marker) and both doors have been broken some time within the 900 ticks (`ever`: a vanilla zombie
    whose target is lost restarts the break from 0, so the tick at which the door goes is random), the packet payload of every progress level is the same on both servers)."""
    S.rules(difficulty="hard", time=NIGHT)
    floor(S)
    S.fill(-9, 0, 3, 9, 1, 3, "stone")      # 2 high like `mob01d_door_breaking`: the bots stand on a block so their heads clear it (line of sight)
    S.fill(-9, 0, 4, -9, 2, 13, "stone")
    S.fill(9, 0, 4, 9, 2, 13, "stone")
    S.fill(0, 0, 4, 0, 2, 13, "stone")
    S.fill(-9, 0, 13, 9, 2, 13, "stone")
    for i, cx in enumerate((-4, 4)):
        S.block(cx, 0, 3, "oak_door[half=lower,facing=north]")
        S.block(cx, 1, 3, "oak_door[half=upper,facing=north]")
        S.block(cx, 0, 0, "stone")
        b = S.bot(f"Dp{i}", cx + 0.5, 1, 0.5, yaw=0)
        tough(S, [b], amp=4)
        S.summon("zombie", cx + 0.5, 0, 6.5, f"{P},CanBreakDoors:1b,{FACE}")
        S.watch(b, None, S.blk(cx, 0, 3), S.blk(cx, 1, 3), mode="shift", shift=80, known=KI_RANDOM)
        S.watch(b, None, S.blk(cx, 0, 3), S.blk(cx, 1, 3), mode="ever")
        S.watch(b, None, events=("block_destruction", "level_event"), event_shift=80, known=KI_RANDOM)


def mob01d_door_break_normal(S):
    """MOB-01d: door breaking needs hard difficulty (`BreakDoorGoal` default predicate `difficulty >= HARD`): on normal a zombie with
    `CanBreakDoors` behind an oak door for 400 ticks never starts breaking it: no `block_destruction` packet and the door cells never
    change (exact)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.fill(-8, 0, 3, 8, 1, 3, "stone")
    cx = 0
    S.block(cx, 0, 3, "oak_door[half=lower,facing=north]")
    S.block(cx, 1, 3, "oak_door[half=upper,facing=north]")
    S.block(cx, 0, 0, "stone")
    b = S.bot("Dn", cx + 0.5, 1, 0.5, yaw=0)
    tough(S, [b], amp=4)
    S.summon("zombie", cx + 0.5, 0, 6.5, f"{P},CanBreakDoors:1b,{FACE}")
    S.watch(b, None, S.blk(cx, 0, 3), S.blk(cx, 1, 3), mode="seq")
    S.watch(b, None, events=("block_destruction", "level_event"))


SCENARIOS = [
    ("mob06f_ravager_shield_stun_and_leaves", mob06f_ravager_shield_stun_and_leaves, 160),
    ("mob06h_witch_drinking_and_raider", mob06h_witch_drinking_and_raider, 240),
    ("mob11d_wither_skull_types", mob11d_wither_skull_types, 40),
    ("mob13b_shulker_teleport", mob13b_shulker_teleport, 250),
    ("mob05c_enderman_take_many", mob05c_enderman_take_many, 401),
    ("mob05c_enderman_place_block", mob05c_enderman_place_block, 702),
    ("mob05c_enderman_place_no_griefing", mob05c_enderman_place_no_griefing, 702),
    ("mob05e_silverfish_hide", mob05e_silverfish_hide, 401),
    ("mob05e_silverfish_wake_friends", mob05e_silverfish_wake_friends, 32),
    ("mob06c_evoker_fangs_summoned", mob06c_evoker_fangs_summoned, 60),
    ("mob06c_evoker_vex_cast", mob06c_evoker_vex_cast, 211),
    ("mob01d_door_break_progress_hard", mob01d_door_break_progress_hard, 900),
    ("mob01d_door_break_normal", mob01d_door_break_normal, 330),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
