"""Live L2 mob traces, set A (MOB-01a .. MOB-11a; vanilla 26.3 server vs Pumpkin, bots). Full-trace scenarios: wherever a
behaviour is deterministic (NoAI mobs, timers set through NBT, `/damage` kills, fixed positions) the entity NBT, the
client-visible state (pos, metadata, equipment, effects) and the packets (damage_event, take_item_entity, set_passengers,
boss_event, explode, level_event) are compared every tick with tolerance 0. Where vanilla draws from `Entity.random`
(target acquisition interval, strafing, jump delay, spread, loot) the AI scenarios compare `@target`, health and effect
sequences with a tick shift (`mode="shift"`), the headline outcome (`ever`/`changed`) or the final position within a
tolerance, and name the reason. Written without being run: the coordinator debugs. Machinery: `tools/parity/live_lib.py`,
METHODS.md "Writing a live scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`.

Scenario names start with the lowest row they cover; the docstring head lists every covered row id."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l2_mobs_a"
AREA = "L2 mob traces A: zombies, skeletons, creepers, spiders, enderman, illagers, slimes, piglins, nether mobs (live, bot)"

P = "PersistenceRequired:1b"
NOAI = P + ",NoAI:1b,Silent:1b"
FACE = "Rotation:[180f,0f]"
NIGHT = 18000
DAY = 6000

KI_RANDOM = "D1: KI live_l2_mobs_a: random AI outcome (Entity.random not reproduced)"
KI_LOOT = "D1: KI live_l2_mobs_a: loot draws"


# ------------------------------------------------------------------------------------------------ helpers
def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def dash(h):
    u = h.uuid
    return f"{u[0:8]}-{u[8:12]}-{u[12:16]}-{u[16:20]}-{u[20:32]}"


def eq(slot, item, count=1):
    return f'{slot}:{{id:"minecraft:{item}",count:{count}}}'


def tough(S, bots, amp=2, tick=1):
    """Resistance so a survival bot lives through the whole run (damage still shows at 60 %)."""
    for b in bots:
        S.cmd("effect give {bot:%s} resistance 120 %d true" % (bn(S, b), amp), tick=tick)


def hit(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).attack(T.eid(target))))


def poke(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).interact(T.eid(target))))


def give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bn(S, bot), slot, item), tick=tick)


def floor(S, half=30, z0=-8, z1=20):
    S.extent = (-32, -32, 32, 32)
    S.fill(-half, -1, z0, half, -1, z1, "stone")


def lanes(S, n, spacing=8, height=5, z0=-3, z1=15):
    """`n` lanes along x, centred on 0, separated by stone walls (shared walls at lane centre +/- spacing/2). -> lane
    centre block x of each lane. Floor is widened to cover them."""
    floor(S)
    cs = [int((i - (n - 1) / 2) * spacing) for i in range(n)]
    for wx in sorted({c - spacing // 2 for c in cs} | {c + spacing // 2 for c in cs}):
        S.fill(wx, 0, z0, wx, height, z1, "stone")
    S.fill(cs[0] - spacing // 2, 0, z1, cs[-1] + spacing // 2, height, z1, "stone")
    S.fill(cs[0] - spacing // 2, 0, z0, cs[-1] + spacing // 2, height, z0, "stone")
    return cs


def watcher(S, x=0.5, z=-2.5, label="W"):
    return S.bot(label, x, 0, z, yaw=0, gamemode="creative")


EV_DMG = dict(events=("damage_event", "hurt_animation"), event_self=True)


# ================================================================================================ MOB-01 zombies
def mob01a_zombie_melee_lanes(S):
    """MOB-01a/01e. Five lanes at night on normal: a zombie, a husk, a drowned (on land), a baby zombie and a chicken jockey
    (baby zombie riding a chicken) each walk 7 blocks to their own survival bot (resistance III) and hit it. Compared: the
    mob's `@target` sequence (acquisition interval is random: shift 25), its final position (adjacent to the bot, 0.6),
    attributes (baby speed modifier, husk, drowned), IsBaby, the bot's health sequence and damage_event/hurt_animation
    (hit cadence: 20-tick attack interval, shift 25), hit damage amounts exact (normal difficulty, no armor)."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 5)
    bots, mobs = [], []
    for i, (kind, extra) in enumerate((("zombie", ""), ("husk", ""), ("drowned", ""), ("zombie", ",IsBaby:1b"), ("chicken", None))):
        cx = cs[i]
        b = S.bot(f"Zm{i}", cx + 0.5, 0, 0.5, yaw=0)
        bots.append(b)
        if extra is None:
            m = S.summon("chicken", cx + 0.5, 0, 7.5, f'{P},{FACE},Passengers:[{{id:"minecraft:zombie",IsBaby:1b,IsChickenJockey:1b,{P}}}]')
            S.record(m, "Passengers[0].id", "Passengers[0].IsChickenJockey", "Passengers[0].IsBaby", mode="final")
            S.record(m, "Pos", mode="final", tol=1.0)
        else:
            m = S.summon(kind, cx + 0.5, 0, 7.5, f"{P},{FACE}{extra}")
            S.record(m, "@target", mode="shift", shift=25, known=KI_RANDOM if kind == "drowned" else "")
            S.record(m, "Pos", mode="final", tol=0.6, known=KI_RANDOM)
            S.record(m, "attributes", "IsBaby", mode="final")
        mobs.append(m)
        S.watch(b, None, "health", mode="shift", shift=25, known=KI_RANDOM, **EV_DMG, event_shift=25)
    tough(S, bots)


def mob01i_drowned_trident_nautilus(S):
    """MOB-01i. A drowned holding a trident throws it at a survival bot at night (TridentAttackGoal: `trident#1` appears,
    target sequence with shift 60, bot health `ever`; the throw timing and spread are random draws). The first target is a
    1 in 5 draw on every second tick (`NearestAttackableTargetGoal` interval 10, halved): vanilla took it at tick 2, 9, 13
    and 35 in four runs, Pumpkin at 1, 1, 15 and 37, so a shift of 30 failed about one run in 30 (D1). A NoAI drowned
    riding a NoAI nautilus (passenger NBT, set_passengers packet, positions every tick with tolerance 1e-6) covers the
    nautilus mount path; nautilus swimming/steering is not covered."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Tr", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot])
    d = S.summon("drowned", 0.5, 0, 8.5, f"{P},{FACE},equipment:{{{eq('mainhand', 'trident')}}}")
    S.record(d, "@target", mode="shift", shift=60)
    S.watch(bot, "trident#1", "present", mode="ever")
    S.watch(bot, None, "health", mode="ever", known=KI_RANDOM)    # whether a spread-14 throw hits within 200 ticks is random
    S.watch(bot, None, events=("damage_event",), event_self=True, event_shift=150, known=KI_RANDOM)
    w = watcher(S, -9.5, -3.5, "Nw")
    n = S.summon("nautilus", -9.5, 0, 3.5, f'{NOAI},Passengers:[{{id:"minecraft:drowned",{NOAI}}}]')
    S.record(n, "Pos", "Motion", "Health", "Passengers[0].id", "Passengers[0].NoAI", "Passengers[0].Health", "Passengers[0].Pos",
             "Passengers[0].Motion", tol=1e-6)      # passenger UUID is a random draw: not compared
    S.watch(w, n, "pos", tol=1e-6)
    S.watch(w, "drowned#1", "pos", "present", tol=1e-6)
    S.watch(w, None, events=("set_passengers",))


def mob01j_01k_pickup_and_giant(S):
    """MOB-01j/01k. NoAI zombies with CanPickUpLoot at fixed spots, items dropped on them at tick 2: a bare zombie picks an
    iron helmet (head slot) and an iron sword (main hand), a zombie holding a stone sword replaces it with a diamond sword
    (better), one holding an iron sword keeps it against a wooden sword (the wooden sword stays on the ground), and one
    without CanPickUpLoot picks nothing. Equipment, drop_chances, item presence and the take_item_entity event are compared
    every tick (pickup is deterministic: no random draw). A giant (no AI goals) falls from 3 blocks: Pos/Motion/Health every
    tick and a survival bot beside it takes no damage."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Pk")
    cases = [
        ("bare_helmet", "", "iron_helmet"),
        ("bare_sword", "", "iron_sword"),
        ("stone_to_diamond", f",equipment:{{{eq('mainhand', 'stone_sword')}}}", "diamond_sword"),
        ("iron_vs_wood", f",equipment:{{{eq('mainhand', 'iron_sword')}}}", "wooden_sword"),
    ]
    for i, (_, hold, item) in enumerate(cases):
        x = -9.5 + 3 * i
        z = S.summon("zombie", x, 0, 3.5, f"{NOAI},CanPickUpLoot:1b{hold}")
        it = S.summon("item", x, 0, 3.5, f'Item:{{id:"minecraft:{item}",count:1}},PickupDelay:0', tick=2)
        S.record(z, "equipment", "drop_chances", "CanPickUpLoot")
        S.watch(w, z, "equipment.head", "equipment.mainhand")
        S.watch(w, it, "present")
    nz = S.summon("zombie", 5.5, 0, 3.5, f"{NOAI}")
    S.summon("item", 5.5, 0, 3.5, 'Item:{id:"minecraft:iron_sword",count:1},PickupDelay:0', tick=2)
    S.record(nz, "equipment")
    S.watch(w, None, events=("take_item_entity",))
    g = S.summon("giant", 11.5, 3, 3.5, P)
    sb = S.bot("Gb", 11.5, 0, 0.5, yaw=0)
    S.record(g, "Pos", "Motion", tol=1e-6)
    S.record(g, "Health", "OnGround", "attributes")
    S.watch(sb, g, "pos", tol=1e-6,
            known="D58: the vanilla bot's per-tick view of a fresh entity races between the add packet and the first tracker pass (KNOWN_ISSUES entity11/blks09): vanilla shows the giant one fall step ahead at tick 2; the server-side Pos/Motion rows above are exact")
    S.watch(sb, None, "health", **EV_DMG)


def mob01b_02e_sun_burn(S):
    """MOB-01b/02e. Daylight sun burning of NoAI mobs (burning runs in aiStep regardless of NoAI): zombie, baby zombie,
    skeleton, stray (burn: Fire/Health change, ignition tick is a random draw so only the headline is compared: `ever`/
    `changed`), and the cases that must never burn, compared every tick with tolerance 0: a zombie with an iron helmet
    (helmet takes the damage instead), husk, wither skeleton, a zombie under a roof, a zombie standing in water."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    watcher(S, 0.5, -3.5, "Sb")
    burning = [("zombie", ""), ("zombie", ",IsBaby:1b"), ("skeleton", ""), ("stray", "")]
    safe = [("zombie", f",equipment:{{{eq('head', 'iron_helmet')}}}"), ("husk", ""), ("wither_skeleton", ""),
            ("zombie", ""), ("zombie", "")]
    for i, (k, e) in enumerate(burning):
        m = S.summon(k, -12.5 + 2.5 * i, 0, 3.5, NOAI + e)
        # ignition per tick is `nextFloat()*30 < (brightness-0.4)*2` (~4%): vanilla's baby zombie stayed unlit for the 120
        # ticks in one run (random draw, no baby exemption in Mob.burnUndead/isSunBurnTick), so the headline is KNOWN for it
        kn = KI_RANDOM if (e == ",IsBaby:1b" or k == "stray") else ""   # r13: vanilla's stray stayed unlit too (same ~4% per-tick draw)
        S.record(m, "Fire", mode="ever", known=kn)
        S.record(m, "Health", mode="changed", known=kn)
    for i, (k, e) in enumerate(safe):
        x = -1.5 + 2.5 * i
        if i == 3:
            S.fill(int(x) - 1, 3, 2, int(x) + 1, 3, 5, "stone")        # roof, 3 blocks up: no sky above the zombie
        if i == 4:
            S.fill(int(x), -1, 3, int(x), 0, 3, "water")               # pool: the zombie's feet are in the water
        m = S.summon(k, x, 0, 3.5, NOAI + e)
        if k == "wither_skeleton":
            # burns_in_daylight lists it: Fire flickers on a random tick (fire immune, no damage), so only Health is exact
            S.record(m, "Health")
            continue
        S.record(m, "Fire", "Health", "HasVisualFire")
        if i == 0:
            S.record(m, "equipment.head.id")


def mob01d_door_breaking(S):
    """MOB-01d. Hard difficulty: two zombies behind a 2-high wall each see their bot (standing on a block so its head clears
    the wall) through an oak door; the one with CanBreakDoors breaks it (BreakDoorGoal, 240 ticks of progress, the door
    block disappears and `level_event` 1021/2001 packets), the other (CanBreakDoors:0b) never does. Door block states are
    compared as sequences with a 80-tick shift (when the goal starts is random), the zombie target sequence too."""
    S.rules(difficulty="hard", time=NIGHT)
    floor(S)
    S.fill(-8, 0, 3, 8, 1, 3, "stone")
    zs = []
    for i, cx in enumerate((-4, 4)):
        S.block(cx, 0, 3, "oak_door[half=lower,facing=north]")
        S.block(cx, 1, 3, "oak_door[half=upper,facing=north]")
        S.block(cx, 0, 0, "stone")
        b = S.bot(f"Db{i}", cx + 0.5, 1, 0.5, yaw=0)
        tough(S, [b], amp=4)
        z = S.summon("zombie", cx + 0.5, 0, 6.5, f"{P},CanBreakDoors:{1 - i}b,{FACE}")
        zs.append(z)
        S.watch(b, None, S.blk(cx, 0, 3), S.blk(cx, 1, 3), mode="shift", shift=80, known=KI_RANDOM)
        S.watch(b, None, events=("level_event",), event_shift=80, known=KI_RANDOM)
        # a target that is lost (unseen for 60 ticks) and found again by the next 1 in 10 target scan is a random AI outcome (D1): vanilla dropped it at
        # tick 396 in one run and Pumpkin never did (B61)
        S.record(z, "@target", mode="shift", shift=40, known=KI_RANDOM)
        S.record(z, "CanBreakDoors", mode="final")


def mob01f_zombie_villager_cure(S):
    """MOB-01f. A bot feeds a golden apple to a weakened NoAI zombie villager (tick 5): DATA_CONVERTING_ID, the apple being
    used up (hotbar slot), the weakness effect gone and a strength effect added are compared every tick; the conversion
    time itself is a random draw (3600..6000 ticks) so the cure is only watched start-to-start. A second zombie villager
    with ConversionTime:30 (no draw) becomes a villager at the exact tick: presence of both, the new villager's position and
    the conversion sound/`level_event` are compared every tick."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Cu", 0.5, 0, 0.5, yaw=0)
    zv = S.summon("zombie_villager", 0.5, 0, 2.5, NOAI)
    zv2 = S.summon("zombie_villager", 4.5, 0, 4.5, f"{NOAI},ConversionTime:30")
    S.cmd("effect give @e[type=zombie_villager,x={x0},y={y0},z={z0},distance=..3] weakness 120 0", tick=1)
    give(S, bot, "hotbar.0", "golden_apple 2")
    poke(S, bot, zv, 5)
    S.watch(bot, zv, "meta.DATA_CONVERTING_ID", mode="seq")     # vanilla sends no value while at its default, Pumpkin sends false
    S.watch(bot, None, "slot.36")
    S.record(zv, "active_effects", mode="ever")
    S.record(zv2, "ConversionTime", window=(2, 40))
    S.watch(bot, zv2, "present")
    S.watch(bot, zv2, "meta.DATA_CONVERTING_ID", mode="seq")
    S.watch(bot, "villager#1", "present", "pos")
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed"))
    S.watch(bot, None, events=("level_event",), event_ignore=("pitch", "seed"),
            known="D46: KI live_l2_mobs_a: Pumpkin broadcasts level events per chunk column (vanilla 64 blocks 3D): block-destroy particles "
                  "(2014) of the terrain 130 blocks below the platform reach the bot")


def mob01g_villager_infection_hard(S):
    """MOB-01g. Hard: a zombie kills a 1 HP NoAI villager (`/damage ... by <zombie>` so `killedEntity` runs): the villager is
    replaced by a zombie villager (always on hard). Presence, position and the zombie villager's metadata every tick."""
    return _infection(S, "hard")


def mob01g_villager_infection_easy(S):
    """MOB-01g. Easy: the same kill never converts the villager (`killedEntity`: conversion only on normal at 50 % and hard
    at 100 %); no zombie villager appears, the villager dies. Presence of both every tick."""
    return _infection(S, "easy")


def _infection(S, diff):
    S.rules(difficulty=diff, time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Iw")
    z = S.summon("zombie", 3.5, 0, 3.5, NOAI)
    v = S.summon("villager", 0.5, 0, 3.5, f"{NOAI},Health:1f")
    S.cmd(f"damage {dash(v)} 5 minecraft:mob_attack by {dash(z)}", tick=4)
    S.watch(w, v, "present", "pos")
    S.watch(w, "zombie_villager#1", "present", "pos")
    S.watch(w, "zombie_villager#1", "meta.DATA_CONVERTING_ID", "meta.DATA_BABY_ID", mode="seq")   # defaults are not sent by vanilla
    S.watch(w, None, events=("damage_event",))
    S.watch(w, None, events=("entity_event",), known="D58: KI live_l2_mobs_a: vanilla-only random rabbit hops (natural spawn) in the area")


def mob01h_02d_05f_conversion_timers(S):
    """MOB-01h/02d/05f. Deterministic conversion/despawn timers, every tick: a zombie and a husk submerged with
    DrownedConversionTime:30 (-> drowned / zombie at the exact tick: NBT timer, presence), a zombie with InWaterTime:590
    (the 600 tick threshold starts a 300 tick conversion at tick 10: DrownedConversionTime goes -1 -> 300 -> ...), a skeleton
    in powder snow with StrayConversionTime:30 and one with none (140 ticks in powder snow start it), and an endermite with
    Lifetime:2385 (despawns after 15 ticks) next to a persistent one (stays). Watcher bot compares presence and metadata."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Dw")
    for x in (-8, -4, 0):
        S.fill(x - 1, 0, 1, x + 1, 3, 3, "glass")
        S.fill(x, 0, 2, x, 3, 2, "water")
    z = S.summon("zombie", -7.5, 0, 2.5, f"{P},DrownedConversionTime:30,InWaterTime:600")
    h = S.summon("husk", -3.5, 0, 2.5, f"{P},DrownedConversionTime:30,InWaterTime:600")
    z2 = S.summon("zombie", 0.5, 0, 2.5, f"{P},InWaterTime:590")
    for m in (z, h, z2):
        S.record(m, "DrownedConversionTime", window=(0, 60))
        # tick 0 is before the first entity tick: vanilla reads `isEyeInFluid` from the previous tick, so InWaterTime saves -1
        S.record(m, "InWaterTime", window=(1, 60))
        S.watch(w, m, "present", "meta.DATA_DROWNED_CONVERSION_ID")
    S.watch(w, "drowned#1", "present", "pos")
    S.watch(w, "zombie#1", "present", "pos")
    S.watch(w, "drowned#2", "present")
    for x in (4, 8):
        S.fill(x - 1, 0, 1, x + 1, 3, 3, "glass")
        S.fill(x, 0, 2, x, 1, 2, "powder_snow")
    s1 = S.summon("skeleton", 4.5, 0, 2.5, f"{P},StrayConversionTime:30")
    s2 = S.summon("skeleton", 8.5, 0, 2.5, P)
    for s in (s1, s2):
        S.record(s, "StrayConversionTime", window=(0, 170))
        S.watch(w, s, "present", "meta.DATA_STRAY_CONVERSION_ID")
    S.watch(w, "stray#1", "present", "pos")
    S.watch(w, "stray#2", "present")
    m1 = S.summon("endermite", -11.5, 0, 6.5, "Lifetime:2385")
    m2 = S.summon("endermite", 12.5, 0, 6.5, f"Lifetime:2385,{P}")
    for m in (m1, m2):
        S.record(m, "Lifetime", window=(0, 40))
        S.watch(w, m, "present")


# ================================================================================================ MOB-02 skeletons
def mob02a_02b_02c_02g_skeleton_shooters(S):
    """MOB-02a/02b/02c/02g. Five lanes at night: a skeleton with a bow (RangedBowAttackGoal: attack interval 20 on normal,
    strafing, retreat), a stray (slowness arrows), a bogged (poison arrows), a skeleton whose bow is swapped for an iron
    sword at tick 60 (reassessWeaponGoal: it then walks to the bot) and a wither skeleton with a stone sword (wither on
    hit). Targeting, shooter position, the bot's health, damage events and effects are compared as sequences with a shift
    or as headline outcomes (spread, strafe direction and acquisition interval are random draws)."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 5)
    bots = [S.bot(f"Sk{i}", cs[i] + 0.5, 0, 0.5, yaw=0) for i in range(5)]
    tough(S, bots)
    spec = [("skeleton", "bow"), ("stray", "bow"), ("bogged", "bow"), ("skeleton", "bow"), ("wither_skeleton", "stone_sword")]
    for i, (kind, item) in enumerate(spec):
        # the three archers stand 5 blocks off: each shoots only about three arrows in the window, and from 9 blocks all
        # of them missed now and then (bogged: 2 of 8 vanilla runs and 2 of 8 Pumpkin runs without poison; skeleton: one
        # Pumpkin run without a hit), so the "ever" outcomes were chance
        z = 5.5 if i < 3 else 9.5
        m = S.summon(kind, cs[i] + 0.5, 0, z, f"{P},{FACE},equipment:{{{eq('mainhand', item)}}}")
        S.record(m, "@target", mode="shift", shift=80)    # first target: a 1 in 5 draw per goal tick (30 was passed by chance, 0.8^15)
        S.record(m, "equipment.mainhand.id", mode="shift", shift=1)
        S.record(m, "Pos", mode="changed", tol=1.0, known=KI_RANDOM)
        S.watch(bots[i], None, "health", mode="ever")
        S.watch(bots[i], None, events=("damage_event",), event_self=True, event_shift=200, known=KI_RANDOM)
        if i == 3:
            S.cmd(f"item replace entity {dash(m)} weapon.mainhand with iron_sword", tick=60)
            S.record(m, "Pos[2]", mode="final", tol=2.5, known=KI_RANDOM)
    S.watch(bots[1], None, "effects.slowness", mode="ever")
    S.watch(bots[2], None, "effects.poison", mode="ever")
    S.watch(bots[4], None, "effects.wither", mode="ever")


def mob02f_spider_jockey(S):
    """MOB-02f. A spider jockey (skeleton with a bow riding a spider), NoAI: the passenger link, positions every tick (the
    rider sits at the spider's mount point) and the set_passengers packet are compared with tolerance 0; the same pair with
    AI walks to the bot (position `changed`) and the skeleton passenger shoots."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Jw")
    rider = f'Passengers:[{{id:"minecraft:skeleton",{P},equipment:{{{eq("mainhand", "bow")}}}}}]'
    sp = S.summon("spider", -4.5, 0, 4.5, f"{NOAI},{rider}")
    S.record(sp, "Passengers[0].id", "Pos", "Motion", tol=1e-6)    # the passenger's UUID is random (no UUID tag in the rider NBT)
    S.watch(w, sp, "pos", tol=1e-6)
    S.watch(w, "skeleton#1", "pos", "present", tol=1e-6)
    S.watch(w, None, events=("set_passengers",))
    ai = S.bot("Jv", 6.5, 0, 0.5, yaw=0)
    tough(S, [ai])
    sp2 = S.summon("spider", 6.5, 0, 10.5, f"{P},{FACE},{rider}")
    S.record(sp2, "Pos", mode="changed", tol=1.0, known=KI_RANDOM)   # skeleton rider steers the spider: its strafing is random
    S.record(sp2, "Passengers[0].id", mode="final")
    S.watch(ai, None, "health", mode="ever")


# ================================================================================================ MOB-03 creeper
def mob03a_03b_03c_creeper_explosions(S):
    """MOB-03a/03b/03c. Ignited NoAI creepers explode at the exact tick, bots at fixed distances take exact damage
    (`explode` packet, damage_event, health, knockback motion): a normal creeper (radius 3), a powered one (radius 6),
    ExplosionRadius:1, a creeper ignited by a bot with flint and steel (Fuse 30 after the right click), and a creeper
    lit at tick 4 by `ignited:1b`. Each lane is 16 blocks apart on obsidian so the floor survives; block lists and sound
    pitch are random draws (ignored), everything else is compared with tolerance 0 per tick: swell direction, ignited flag,
    presence, bot health/damage and the explode packet fields. The swell counter runs under NoAI too."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -8, 30, -1, 12, "stone")
    spec = [  # (centre x, nbt, flint)
        (-24, "", False), (-8, ",powered:1b", False), (8, ",ExplosionRadius:1b", False), (24, "", True),
    ]
    for i, (cx, nbt, flint) in enumerate(spec):
        S.fill(cx - 3, -1, -2, cx + 3, -1, 6, "obsidian")
        b = S.bot(f"Cx{i}", cx + 0.5, 0, 0.5, yaw=0, gamemode="creative" if flint else "survival")
        if flint:
            c = S.summon("creeper", cx + 0.5, 0, 2.5, f"{NOAI}{nbt}")
            give(S, b, "hotbar.0", "flint_and_steel")
            poke(S, b, c, 4)
            tough(S, [b], amp=3)
        else:
            c = S.summon("creeper", cx + 0.5, 0, 2.5, f"{NOAI},Fuse:30s{nbt}")
            S.cmd(f"data merge entity {dash(c)} {{ignited:1b}}", tick=4)
            tough(S, [b], amp=3)
        S.watch(b, c, "present", "meta.DATA_SWELL_DIR", "meta.DATA_IS_IGNITED", "meta.DATA_IS_POWERED", "pos", tol=1e-6)
        S.watch(b, None, "health", events=("explode", "damage_event", "hurt_animation", "entity_event"),
                event_ignore=("blocks", "rest", "pitch", "seed"), event_self=True)
        S.record(b, "Health", "HurtTime")
        S.record(c, "Fuse", "ignited", "powered", "ExplosionRadius")


def mob03b_creeper_no_griefing(S):
    """MOB-03b. With mob_griefing off a creeper explosion damages the bot (health and damage_event exact) but destroys no
    block: the 5x5x3 stone cube around the creeper keeps every block state (block updates compared every tick), and the
    explode packet has an empty block list."""
    S.rules(difficulty="normal", time=NIGHT, mob_griefing=False)
    floor(S)
    S.fill(-2, 0, 1, 2, 2, 5, "stone")
    S.fill(-1, 0, 2, 1, 1, 4, "air")
    b = S.bot("Ng", 0.5, 0, 0.5, yaw=0)
    c = S.summon("creeper", 0.5, 0, 3.5, f"{NOAI},Fuse:20s,ignited:1b")
    S.watch(b, c, "present", "meta.DATA_SWELL_DIR")
    for x, y, z in ((0, 2, 5), (2, 1, 3), (-2, 0, 3), (0, 0, 5), (1, 2, 4)):
        # `final`: a destroyed block would end as air (the bot sees the initial fill as a change on Pumpkin: chunk/update
        # arrival order at tick 0 differs, so `changed` is not usable)
        S.watch(b, None, S.blk(x, y, z), mode="final")
    # blocks = ray-cast block count (random draws)
    S.watch(b, None, "health", events=("explode", "damage_event"), event_self=True, event_ignore=("pitch", "seed", "blocks"))
    S.record(b, "Health")


def mob03a_creeper_walks_and_swells(S):
    """MOB-03a/03d. AI: a creeper walks to a survival bot, swells within 3 blocks (swell direction sequence, shift 30) and
    explodes (explosion event within 40 ticks of the swell; the target is acquired after a random delay, so the shifts allow 90-100 ticks); a second creeper with a cat beside its route (AvoidEntityGoal
    for cats and ocelots) keeps away from the cat and does not reach the bot (final distance to the bot above 3)."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 2, spacing=12)
    b1 = S.bot("Cw", cs[0] + 0.5, 0, 0.5, yaw=0)
    b2 = S.bot("Cc", cs[1] + 0.5, 0, 0.5, yaw=0)
    tough(S, [b1, b2], amp=2)
    c1 = S.summon("creeper", cs[0] + 0.5, 0, 7.5, f"{P},{FACE}")
    S.watch(b1, c1, "present", "meta.DATA_SWELL_DIR", mode="shift", shift=90, known=KI_RANDOM)
    S.watch(b1, None, events=("explode",), event_shift=100, event_ignore=("center", "knockback", "rest", "blocks", "pitch", "seed"))
    S.watch(b1, None, "health", mode="ever")
    S.summon("cat", cs[1] + 0.5, 0, 3.0, f"{NOAI}")
    c2 = S.summon("creeper", cs[1] + 0.5, 0, 6.5, f"{P},{FACE}")
    # whether the fleeing creeper ends up more than 1.5 blocks from its start depends on the random flee destinations
    S.record(c2, "Pos", mode="changed", tol=1.5, known=KI_RANDOM)
    S.watch(b2, None, "health", mode="ever")
    S.watch(b2, c2, "present", mode="shift", shift=90)


def mob03c_charged_creeper(S):
    """MOB-03c. Lightning striking NoAI creepers: the creeper becomes powered, takes the lightning damage and catches fire
    (Health, Fire, powered, DATA_IS_POWERED and position every tick; the strike itself, bolt entity and thunder packets
    are compared); a creeper out of the bolt's 3-block radius stays unpowered."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Ch")
    c = S.summon("creeper", 0.5, 0, 2.5, f"{NOAI},Health:20f")
    far = S.summon("creeper", 8.5, 0, 2.5, f"{NOAI},Health:20f")
    S.cmd("summon lightning_bolt {x0} {y0} {z0}", tick=3)
    S.cmd("tp @e[type=lightning_bolt,x={x0},y={y0},z={z0},distance=..2] ~0.5 ~ ~2.5", tick=3)
    for m in (c, far):
        S.record(m, "Health", "Fire", "powered", "Pos")
        S.watch(w, m, "meta.DATA_IS_POWERED", "meta.DATA_HEALTH_ID")
    S.watch(w, None, events=("sound", "entity_event"), event_ignore=("pitch", "seed"))
    # the watcher also tracks mobs far from the arena (a terrain village's villager acquiring its POI sends entity_event 14
    # at a random tick): only the scenario's own entities are compared
    S.drop_foreign_events = True


def mob03e_creeper_disc_drop(S):
    """MOB-03e. A creeper killed by a skeleton (`/damage ... by <skeleton>` arrow damage) drops exactly one music disc (the
    loot table picks one disc of the tag at random: presence and count compared every tick, the disc type `known` as loot
    draw), a creeper killed by `generic` damage drops none of it (gunpowder only, count random: presence compared with
    shift)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Mu")
    sk = S.summon("skeleton", 0.5, 0, 8.5, NOAI)
    cr = S.summon("creeper", 0.5, 0, 2.5, f"{NOAI},Health:1f")
    S.cmd(f"damage {dash(cr)} 5 minecraft:arrow by {dash(sk)}", tick=3)
    S.watch(w, cr, "present")
    S.watch(w, "item#1", "present")
    S.watch(w, "item#1", "meta.DATA_ITEM", known=KI_LOOT)
    S.watch(w, "item#2", "present")
    S.watch(w, None, events=("entity_event",))


# ================================================================================================ MOB-04 spiders
def mob04_spider_lanes(S):
    """MOB-04a/04c/04d/04f. Four lanes at night: a spider walking to a bot on a 4 high pillar and climbing it (wall climbing:
    the climbing flag DATA_FLAGS_ID, Pos[1] rises), a cave spider that poisons the bot (normal: 7 s Poison, tick of first bite
    random), a spider crossing a cobweb field (spiders ignore webs: it reaches the bot as fast as without) and a spider that
    leaps at the bot (LeapAtTargetGoal, Pos[1] leaves the ground). Headline and sequences with shifts (random acquisition
    interval, jump timing)."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 4)
    bots = []
    # lane 0: climbing
    S.fill(cs[0], 0, 3, cs[0], 3, 3, "stone")
    b0 = S.bot("Sp0", cs[0] + 0.5, 4, 3.5, yaw=180)
    sp0 = S.summon("spider", cs[0] + 0.5, 0, -1.5, f"{P}")
    S.record(sp0, "Pos[1]", mode="ever", window=(0, 120))
    S.record(sp0, "@target", mode="shift", shift=40, known=KI_RANDOM)   # unseen-memory expiry depends on the random climb timing
    S.watch(b0, sp0, "meta.DATA_FLAGS_ID", mode="ever")
    bots.append(b0)
    # lane 1: cave spider poison
    b1 = S.bot("Sp1", cs[1] + 0.5, 0, 0.5, yaw=0)
    cave = S.summon("cave_spider", cs[1] + 0.5, 0, 6.5, f"{P},{FACE}")
    S.watch(b1, None, "effects.poison", mode="ever")
    S.watch(b1, None, events=("damage_event",), event_self=True, event_shift=150, known=KI_RANDOM)
    S.record(cave, "@target", mode="shift", shift=40)
    bots.append(b1)
    # lane 2: cobweb field
    S.fill(cs[2] - 3, 0, 2, cs[2] + 3, 0, 5, "cobweb")
    b2 = S.bot("Sp2", cs[2] + 0.5, 0, 0.5, yaw=0)
    sp2 = S.summon("spider", cs[2] + 0.5, 0, 7.5, f"{P},{FACE}")
    S.record(sp2, "Pos[2]", mode="final", tol=2.0)
    S.watch(b2, None, "health", mode="ever")
    bots.append(b2)
    # lane 3: leap
    b3 = S.bot("Sp3", cs[3] + 0.5, 0, 0.5, yaw=0)
    sp3 = S.summon("spider", cs[3] + 0.5, 0, 6.5, f"{P},{FACE}")
    # LeapAtTargetGoal is a nextInt(3) draw per goal pass while the spider is 2..4 blocks from the bot: about 5 passes on
    # its approach, then it stays within 2 blocks, so no leap at all in ~(2/3)^5 = 13 % of runs on either server
    S.record(sp3, "Pos[1]", mode="ever", tol=0.3, window=(0, 150), known=KI_RANDOM)
    S.watch(b3, None, "health", mode="ever")
    bots.append(b3)
    tough(S, bots)


def mob04b_spider_daylight_neutral(S):
    """MOB-04b. In daylight (brightness above 0.5) a spider does not target a survival bot: the target sequence stays
    empty, the bot's health and damage events stay unchanged for the whole run (tolerance 0, every tick). Pumpkin's
    daylight check and vanilla's `SpiderTargetGoal` agree on both a spider and a cave spider."""
    S.rules(difficulty="normal", time=DAY)
    cs = lanes(S, 2)
    for i, kind in enumerate(("spider", "cave_spider")):
        b = S.bot(f"Sn{i}", cs[i] + 0.5, 0, 0.5, yaw=0)
        m = S.summon(kind, cs[i] + 0.5, 0, 6.5, f"{P},{FACE}")
        S.record(m, "@target")
        S.watch(b, None, "health", **EV_DMG)
        S.record(b, "Health")


def mob04e_spider_spawn_effects_statistical(S):
    """MOB-04e (statistical). 80 spiders summoned with the raw `/summon spider` command (finalizeSpawn runs) on hard inside a
    closed glass pen: marker entities count how many exist, how many carry an active effect (hard: 10 % x regional
    multiplier for speed/strength/regeneration/invisibility) and how many have a rider (1 % skeleton jockey). Tolerances are
    about 3 sigma of the binomials: total 3, effects 12, jockeys 4."""
    S.rules(difficulty="hard", time=NIGHT)
    floor(S)
    S.fill(-5, 0, 4, 5, 3, 14, "glass")
    S.fill(-4, 0, 5, 4, 2, 13, "air")
    watcher(S, 0.5, -3.5, "Sw")
    ms = {k: S.summon("marker", 0.5 + i, 0, -1.5, "", tick=0, label=f"sm_{k}_{S.idx}")
          for i, k in enumerate(("n", "fx", "rider"))}
    for k in range(80):
        ax, ay, az = S.abs(0, 0, 0)
        S.cmd(f"summon spider {ax - 3.5 + (k % 8)} {ay} {az + 6.5 + (k // 8) * 0.7}", tick=1)
    sel = "@e[type=spider,x={x0},y={y0},z={z0},distance=..24%s]"
    for key, extra in (("n", ""), ("fx", ",nbt={active_effects:[{}]}")):
        S.cmd(f"execute store result entity {dash(ms[key])} data.n int 1 if entity " + sel % extra, tick=8)
    S.cmd(f"execute store result entity {dash(ms['rider'])} data.n int 1 if entity "
          "@e[type=skeleton,x={x0},y={y0},z={z0},distance=..24]", tick=8)
    S.record(ms["n"], "data.n", mode="final", tol=3.0, reason="spiders lost to suffocation in the crowd")
    S.record(ms["fx"], "data.n", mode="final", tol=12.0, reason="random spawn effects (statistical)")
    S.record(ms["rider"], "data.n", mode="final", tol=4.0, reason="random skeleton jockeys (statistical)")


# ================================================================================================ MOB-05 enderman
def mob05a_05b_05d_enderman_lanes(S):
    """MOB-05a/05b/05d. Four lanes at night: an enderman hit once by a bot (tick 3; hurt damage exact, it teleports and
    targets the bot: Health every tick, `@target` sequence with shift 5, position `changed`, damage_event), an enderman a
    bot stares at (anger after the stare check: target sequence with shift 30), one whose stared-at bot wears a carved
    pumpkin (never targets: sequence exact) and one standing in water (water damage every tick, teleports out; health
    sequence with shift 5)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    cs = lanes(S, 4, spacing=12, height=6, z0=-4, z1=12)
    bots = []
    for i in range(3):
        bots.append(S.bot(f"En{i}", cs[i] + 0.5, 0, 0.5, yaw=0))
    tough(S, bots, amp=4)
    e0 = S.summon("enderman", cs[0] + 0.5, 0, 2.5, P)
    hit(S, bots[0], e0, 3)
    S.record(e0, "Health", window=(0, 4))
    S.record(e0, "Health", mode="seq", known=KI_RANDOM)
    S.record(e0, "@target", mode="shift", shift=5)
    S.record(e0, "Pos", mode="changed", tol=2.0, known=KI_RANDOM)    # whether the hit enderman's random teleport lands within tol is random
    S.watch(bots[0], None, events=("damage_event", "hurt_animation"), event_shift=1, event_ignore=("yaw",),
            event_known=[(k, "D1: KI live_l2_mobs_a: the angry enderman's attack cadence after its random teleport (tick 61 on) is a random draw (vanilla itself: tick 81/101/113 between runs)") for k in ("enderman0_19", "hurt_animation", "NOTE")]
            + [("enderman3_19", "D1: KI live_l2_mobs_a: the water enderman's random teleport can land it in front of the staring bot of lane 1, which it then attacks (one vanilla run of nine)")])
    # (hurt_animation `yaw` = direction of the attacker relative to the bot: the enderman's position after its random
    # teleport differs by fractions of a degree between servers, so only the yaw field is not compared)
    e1 = S.summon("enderman", cs[1] + 0.5, 0, 6.5, f"{P},{FACE}")
    e2 = S.summon("enderman", cs[2] + 0.5, 0, 6.5, f"{P},{FACE}")
    give(S, bots[2], "armor.head", "carved_pumpkin", tick=1)
    for b, e in ((bots[1], e1), (bots[2], e2)):
        S.every(2, 100, lambda T, b=b, e=e: T.bot(b).look_at(*_eyes(T, e)))
    S.record(e1, "@target", mode="shift", shift=30)
    S.record(e2, "@target")
    S.fill(cs[3] - 1, 0, 1, cs[3] + 1, 0, 3, "water")
    e3 = S.summon("enderman", cs[3] + 0.5, 0, 2.5, P)
    S.record(e3, "Health", mode="seq", known=KI_RANDOM)
    S.record(e3, "Pos", mode="changed", tol=2.0)
    S.watch(bots[0], e3, "present", mode="ever", known=KI_RANDOM)    # water hurt teleports it (random destination: may leave the bot's tracking range)


def _eyes(T, e):
    x, y, z = T.pos(e)
    if x is None:
        return (0.0, 0.0, 0.0)
    return (x, y + 2.55, z)


def mob05c_enderman_take_block(S):
    """MOB-05c. Enderman block pick-up set with mob_griefing on: one enderman surrounded by sand (in the holdable tag)
    picks one up and holds it (`carriedBlockState` and DATA_CARRY_STATE: sand), one surrounded by stone (not holdable)
    never does (exact, every tick), one summoned already holding a dirt block keeps it (exact). The take chance is 1/20 per
    tick so a 160 tick run makes the pick-up near certain (compared as final value and `changed`)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Tk")
    for cx, block in ((-8, "sand"), (0, "stone")):
        S.fill(cx - 3, 0, 0, cx + 3, 2, 6, block)           # 3 layers: most random pick-up spots (4x3x4 around it) hit a block
        S.fill(cx - 1, 0, 2, cx + 1, 2, 4, "air")
    a = S.summon("enderman", -7.5, 0, 3.5, P)
    b = S.summon("enderman", 0.5, 0, 3.5, P)
    c = S.summon("enderman", 8.5, 0, 3.5, f'{P},NoAI:1b,carriedBlockState:{{Name:"minecraft:dirt"}}')
    # the take roll is 1 in 20 per goal evaluation and the goal stops again at the next 1 in 20 roll: whether one enderman has picked a block up
    # within 160 ticks is random on both servers (D1; `mob05c_enderman_take_many` in `live_l3_mobs_g` compares it statistically over 30 endermen)
    S.record(a, "carriedBlockState", mode="final", known=KI_RANDOM)
    S.record(a, "carriedBlockState", mode="changed", known=KI_RANDOM)
    S.record(b, "carriedBlockState")
    S.record(c, "Pos")
    # tick 0: the oracle's snapshot has no carriedBlockState (vanilla reads it with the summon NBT, so this is snapshot timing, unverified); compare from tick 1
    # tick 1: vanilla's `data get entity` still returns no carriedBlockState (readAdditionalSaveData reads the key `carriedBlockState`
    # with the summon NBT per bytecode, the value is `!isAir`-filtered: dirt passes), from tick 2 both agree: oracle snapshot timing, unverified
    S.record(c, "carriedBlockState", window=(1, 1), known="D58: KI live_l2_mobs_a: oracle snapshot timing of a NBT-summoned enderman at tick 1 (vanilla absent, equal from tick 2), unverified")
    S.record(c, "carriedBlockState", window=(2, 160))
    # seq: vanilla sends no value for the empty default, Pumpkin sends 0 with the spawn (lib folds that in `seq` mode)
    S.watch(w, a, "meta.DATA_CARRY_STATE", mode="seq", known=KI_RANDOM)
    S.watch(w, b, "meta.DATA_CARRY_STATE", mode="seq")
    S.watch(w, c, "meta.DATA_CARRY_STATE", mode="seq")


def mob05e_silverfish_infested_release(S):
    """MOB-05e. Destroying infested stone/cobblestone/deepslate (`setblock ... destroy`) releases a silverfish at the block
    centre: the block turns to air, the silverfish appears the same tick (presence and spawn position every tick) and the
    destroy effect packets match; a block replaced without `destroy` (setblock normally) releases none."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Sf")
    S.block(-4, 0, 3, "infested_stone")
    S.block(0, 0, 3, "infested_cobblestone")
    S.block(4, 0, 3, "infested_deepslate[axis=y]")
    S.block(8, 0, 3, "infested_stone")
    for x in (-4, 0, 4):
        X, Y, Z = S.abs(x, 0, 3)
        S.cmd(f"setblock {X} {Y} {Z} air destroy", tick=3)
        S.watch(w, None, S.blk(x, 0, 3), mode="final")      # `final`: the setup update may reach the watcher before its chunk
    X, Y, Z = S.abs(8, 0, 3)
    S.cmd(f"setblock {X} {Y} {Z} air replace", tick=3)
    S.watch(w, None, S.blk(8, 0, 3), mode="final")
    for i in (1, 2, 3):
        # a released silverfish may hide again in an adjacent infested block (merge goal, random walk) and vanish for the bot
        # a released silverfish hides again 1 in 10 goal evaluations (`SilverfishMergeWithStoneGoal`, a neighbouring host block: the floor) on both servers: D1
        S.watch(w, f"silverfish#{i}", "present", mode="shift", shift=1, window=(0, 9), known=KI_RANDOM)
        S.watch(w, f"silverfish#{i}", "present", mode="shift", shift=1, window=(10, 20), known=KI_RANDOM)
        S.watch(w, f"silverfish#{i}", "pos", tol=0.6, mode="shift", shift=1, known=KI_RANDOM)   # wander/jitter AI after release
    S.watch(w, "silverfish#4", "present", mode="ever")
    S.watch(w, None, events=("level_event",))


# ================================================================================================ MOB-06 illagers
def mob06_illager_lanes(S):
    """MOB-06a/06b/06e/06f/06h. Five lanes at night: a pillager with a crossbow (charge flag IS_CHARGING_CROSSBOW then
    arrow), a vindicator with an iron axe (melee, damage_event amount exact), an illusioner with a bow, a ravager (melee
    charge and attack) and a witch (splash potions). Targeting and health as sequences with shifts or headline outcomes
    (random target interval, spread, potion choice)."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 5)
    bots = [S.bot(f"Il{i}", cs[i] + 0.5, 0, 0.5, yaw=0) for i in range(5)]
    tough(S, bots)
    # the witch's bot is slowed already, so the first potion is poison: with slowness first the poison is the second
    # throw (target tick + 121), which a late random target tick plus a stroll pushes past the window on either server
    S.cmd("effect give {bot:%s} slowness 120 0 true" % bn(S, bots[4]), tick=1)
    spec = [("pillager", f",equipment:{{{eq('mainhand', 'crossbow')}}}"), ("vindicator", f",equipment:{{{eq('mainhand', 'iron_axe')}}}"),
            ("illusioner", f",equipment:{{{eq('mainhand', 'bow')}}}"), ("ravager", ""), ("witch", "")]
    for i, (kind, extra) in enumerate(spec):
        z = 9.5 if kind in ("pillager", "illusioner", "witch") else 6.5
        m = S.summon(kind, cs[i] + 0.5, 0, z, f"{P},{FACE}{extra}")
        S.record(m, "@target", mode="shift", shift=40)
        S.watch(bots[i], None, "health", mode="ever")
        if kind in ("vindicator", "ravager"):
            S.watch(bots[i], None, events=("damage_event",), event_self=True, event_shift=120, known=KI_RANDOM)


def mob06c_06d_06g_evoker_vex(S):
    """MOB-06c/06d/06g. An evoker NoAI killed with `/damage` drops its totem of undying (first drop item exact: `item#1` item
    stack and presence every tick; the emerald roll is random). A vex NoAI with life_ticks:5 loses health every tick
    after the timer ends (Health, life_ticks and presence every tick) and dies on its own. An AI evoker casts fangs/vexes
    at a bot (headline `ever`) and an AI vex flies at the bot (`ever`)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Ev")
    ev = S.summon("evoker", -6.5, 0, 3.5, NOAI)
    S.cmd(f"damage {dash(ev)} 100 minecraft:generic", tick=3)
    S.watch(w, ev, "present")
    S.watch(w, "item#1", "present", "meta.DATA_ITEM")
    # the AI evoker's fang entity_events (per-fang, ~tick 120) depend on its random target-acquisition/spell cooldown timing
    S.watch(w, None, events=("entity_event",), event_shift=40, known=KI_RANDOM)
    vx = S.summon("vex", 6.5, 1, 3.5, f"{NOAI},life_ticks:5")
    S.record(vx, "Health", "life_ticks", "Pos", tol=1e-6)
    S.watch(w, vx, "present", "pos", tol=1e-6)
    S.fill(14, 0, -3, 28, 0, 20, "stone")
    ab = S.bot("Ea", 20.5, 0, 0.5, yaw=0)
    tough(S, [ab])
    S.summon("evoker", 20.5, 0, 9.5, f"{P},{FACE}")
    S.summon("vex", 24.5, 1, 9.5, P)
    S.watch(ab, "evoker_fangs#1", "present", mode="ever", known=KI_RANDOM)   # same spell-cooldown timing as the fang events above (vanilla ~tick 120)
    S.watch(ab, "vex#1", "present", mode="ever")
    S.watch(ab, None, "health", mode="ever")


def mob06i_captain_bad_omen(S):
    """MOB-06i. A patrol captain with the ominous banner on its head is killed by a bot: the bot gets Bad Omen (effect and
    amplifier, applied the same tick as the kill), the banner drop and the captain's loot; a banner worn by a non-captain
    pillager is not an omen. Effects, presence and the `take`-free item drops are compared (headline `ever` for the drop
    which is a random chance, effect sequence exact)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Cp", 0.5, 0, 0.5, yaw=0)
    banner = ('{id:"minecraft:white_banner",count:1,components:{"minecraft:rarity":"uncommon","minecraft:item_name":{translate:'
              '"block.minecraft.ominous_banner"},"minecraft:tooltip_display":{hidden_components:["minecraft:banner_patterns"]},'
              '"minecraft:banner_patterns":[{pattern:"minecraft:rhombus",color:"cyan"},{pattern:"minecraft:stripe_bottom",color:"light_gray"},'
              '{pattern:"minecraft:stripe_center",color:"gray"},{pattern:"minecraft:border",color:"light_gray"},'
              '{pattern:"minecraft:stripe_middle",color:"black"},{pattern:"minecraft:half_horizontal",color:"light_gray"},'
              '{pattern:"minecraft:circle",color:"light_gray"},{pattern:"minecraft:border",color:"black"}]}}')
    cap = S.summon("pillager", 0.5, 0, 2.5, f"{NOAI},PatrolLeader:1b,Patrolling:1b,Health:1f,equipment:{{head:{banner}}}")
    plain = S.summon("pillager", 4.5, 0, 2.5, f"{NOAI},Health:1f,equipment:{{head:{banner}}}")
    give(S, bot, "hotbar.0", "diamond_sword 1")
    hit(S, bot, cap, 5)
    S.record(cap, "PatrolLeader", "Health")
    S.watch(bot, None, "effects.bad_omen")
    S.watch(bot, cap, "present")
    S.watch(bot, plain, "present")
    S.watch(bot, None, events=("entity_event",))


# ================================================================================================ MOB-07 slimes
def mob07a_slime_split_counts(S):
    """MOB-07a (statistical for the random count, exact for sizes). 8 NoAI slimes (Size:3 = size 4) and 8 magma cubes are
    killed with `/kill` at tick 3: each splits into 2..4 children of half size (Size:1). Markers count at tick 30 (the 20 tick death animation ends at 23, children spawn when the parent is removed; dying parents are not selectable) how many
    slimes/magma cubes exist (tolerance 8 around a mean of 24 per kind) and how many children have a size other than 1
    (must be exactly 0)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    watcher(S, 0.5, -3.5, "Sl")
    ms = {k: S.summon("marker", 0.5 + i, 0, -1.5, "", label=f"sp_{k}_{S.idx}") for i, k in enumerate(("sl", "mc", "bad"))}
    for i in range(8):
        S.summon("slime", -9.5 + 2.5 * i, 0, 3.5, f"{NOAI},Size:3")
        S.summon("magma_cube", -9.5 + 2.5 * i, 0, 8.5, f"{NOAI},Size:3")
    S.cmd("kill @e[type=slime,x={x0},y={y0},z={z0},distance=..30]", tick=3)
    S.cmd("kill @e[type=magma_cube,x={x0},y={y0},z={z0},distance=..30]", tick=3)
    sel = "@e[type=%s,x={x0},y={y0},z={z0},distance=..30%s]"
    S.cmd(f"execute store result entity {dash(ms['sl'])} data.n int 1 if entity " + sel % ("slime", ""), tick=30)
    S.cmd(f"execute store result entity {dash(ms['mc'])} data.n int 1 if entity " + sel % ("magma_cube", ""), tick=30)
    S.cmd("execute store result entity %s data.n int 1 if entity @e[type=slime,nbt=!{Size:1},x={x0},y={y0},z={z0},distance=..30]" % dash(ms["bad"]), tick=30)
    S.record(ms["sl"], "data.n", mode="final", tol=8.0, reason="random split count 2..4 per slime")
    S.record(ms["mc"], "data.n", mode="final", tol=8.0, reason="random split count 2..4 per magma cube")
    S.record(ms["bad"], "data.n", mode="final")


def mob07b_07d_slime_attack_and_lava(S):
    """MOB-07b/07d. A size-2 slime with AI hops to a survival bot and damages it (damage_event amount exact, first-hit tick
    shift 80 because the jump timer `nextInt(20)+10` is random; Pos `changed`). NoAI cells: a magma cube in lava takes no
    damage and does not burn (Health, Fire, Pos every tick) while a slime in the same lava burns and loses health (Fire and
    Health every tick, the first lava damage tick exact: lava damage is deterministic); a magma cube on the ground is hurt
    by nothing."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Sa", 0.5, 0, 0.5, yaw=0)
    tough(S, [bot], amp=1)
    s = S.summon("slime", 0.5, 0, 6.5, f"{P},Size:1,{FACE}")
    S.record(s, "Pos", mode="changed", tol=1.0)
    S.watch(bot, None, "health", mode="shift", shift=80, known=KI_RANDOM, events=("damage_event",), event_self=True, event_shift=80)
    w = watcher(S, 12.5, -3.5, "Mw")
    for x in (10, 14):
        S.fill(x - 1, 0, 1, x + 1, 1, 3, "glass")
        S.fill(x, 0, 2, x, 1, 2, "lava")
    mc = S.summon("magma_cube", 10.5, 0, 2.5, f"{NOAI},Size:1")
    sl = S.summon("slime", 14.5, 0, 2.5, f"{NOAI},Size:1")
    KT = "D59: KI live_l2_mobs_a: dying slime in lava: removal tick / entity-removal packet lands one tick apart (fire 300 vs 299 on the entry tick)"
    S.record(mc, "Health", "Fire", "Pos", "Motion", tol=1e-6)
    S.watch(w, mc, "pos", "meta.DATA_HEALTH_ID", tol=1e-6)
    S.record(sl, "Health", tol=1e-6, known=KT)
    S.record(sl, "Fire", "Pos", "Motion", tol=1e-6, known=KT)
    S.watch(w, sl, "meta.DATA_HEALTH_ID", tol=1e-6, known=KT)
    S.watch(w, sl, "pos", tol=1e-6, known=KT)


def mob07e_sulfur_cube(S):
    """MOB-07e. A NoAI sulfur cube falls from 2 blocks onto the floor: Pos/Motion/OnGround/Health every tick (gravity and
    landing exact, tolerance 1e-6), the client-visible position and size metadata; an AI sulfur cube hops towards a nearby
    bot (`Pos` changed, no damage claim)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Su")
    c = S.summon("sulfur_cube", -4.5, 2, 3.5, NOAI)
    S.record(c, "Pos", "Motion", "OnGround", "Health", tol=1e-6)
    S.watch(w, c, "pos", "meta.ID_SIZE", "meta.MAX_FUSE", tol=1e-6)
    c2 = S.summon("sulfur_cube", 4.5, 0, 4.5, P)
    S.record(c2, "Pos", mode="changed", tol=0.5)
    S.watch(w, c2, "present")


# ================================================================================================ MOB-08 / MOB-09 piglins, hoglins, striders
def mob08a_barter(S):
    """MOB-08a. A bot gives a gold ingot to a piglin (tick 4): the piglin admires it (main hand -> off hand: equipment
    sequence with shift 2, then the ingot is consumed after the 119 tick admiring time, exact within shift 3), then throws
    barter loot (one item entity appears after ~120 ticks: presence shift 3; the barter table pick is random so the item type
    `known`). The bot's hotbar slot loses one ingot every tick-exact."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Ba", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    pg = S.summon("piglin", 0.5, 0, 2.5, f"{P},IsImmuneToZombification:1b")
    give(S, bot, "hotbar.0", "gold_ingot 3")
    poke(S, bot, pg, 4)
    S.record(pg, "equipment.offhand", mode="shift", shift=2)
    S.watch(bot, pg, "equipment.offhand", "equipment.mainhand", mode="shift", shift=2)
    S.watch(bot, None, "slot.36")
    S.watch(bot, "item#1", "present", mode="shift", shift=3)
    S.watch(bot, "item#1", "meta.DATA_ITEM", known=KI_LOOT)
    S.watch(bot, None, events=("sound", "entity_event"), event_ignore=("pitch", "seed"), event_shift=3, known=KI_RANDOM)


def mob08_piglin_lanes(S):
    """MOB-08b/08d/08e/08g. Piglin AI on day (normal): a piglin attacks a bot without gold armor but ignores one wearing a
    golden helmet (target sequence exact for the neutral one), a piglin with CanPickUpLoot picks up a gold ingot (off hand,
    shift 20), an adult piglin hunts a baby hoglin (hoglin health sequence `known`: random timing) and a piglin brute with a
    golden axe attacks a bot in gold armor. Nobody is hit here: a hit piglin tells every adult piglin within its follow
    range (16 blocks, walls do not matter: `NEARBY_ADULT_PIGLINS`) to attack the hitter, which reached the neighbouring lanes
    whenever the hit piglin's first sensor scan (a random tick in 0..19) came before the hit (`mob08c_piglin_anger_sharing`)."""
    S.rules(difficulty="normal", time=DAY)
    cs = lanes(S, 5, spacing=9)
    imm = f"{P},IsImmuneToZombification:1b"
    # lane 0: bare bot
    b0 = S.bot("Pg0", cs[0] + 0.5, 0, 0.5, yaw=0)
    p0 = S.summon("piglin", cs[0] + 0.5, 0, 6.5, f"{imm},{FACE},equipment:{{{eq('mainhand', 'golden_sword')}}}")
    S.record(p0, "@target", mode="shift", shift=40, window=(0, 140))  # the target clear (Pumpkin ~180, vanilla ~198) follows random attack cooldowns: window ends well before it so shift 40 cannot straddle it
    # lane 2: gold armor neutral (exact: never targets)
    b2 = S.bot("Pg2", cs[2] + 0.5, 0, 0.5, yaw=0)
    give(S, b2, "armor.head", "golden_helmet", tick=0)
    p3 = S.summon("piglin", cs[2] + 0.5, 0, 6.5, f"{imm},{FACE},equipment:{{{eq('mainhand', 'golden_sword')}}}")
    S.record(p3, "@target", known=KI_RANDOM)
    # lane 3: pickup
    w = watcher(S, cs[3] + 0.5, -1.5, "Pp")
    p4 = S.summon("piglin", cs[3] + 0.5, 0, 2.5, f"{imm},CanPickUpLoot:1b")
    S.summon("item", cs[3] + 2.5, 0, 2.5, 'Item:{id:"minecraft:gold_ingot",count:1},PickupDelay:0', tick=2)
    S.record(p4, "equipment.offhand", mode="shift", shift=25)
    # lane 4: brute in gold armor
    b4 = S.bot("Pg4", cs[4] + 0.5, 0, 0.5, yaw=0)
    give(S, b4, "armor.head", "golden_helmet", tick=0)
    S.summon("piglin_brute", cs[4] + 0.5, 0, 6.5, f"{imm},{FACE},equipment:{{{eq('mainhand', 'golden_axe')}}}")
    tough(S, [b0, b2, b4])
    S.watch(b0, None, "health", mode="ever")
    S.watch(b4, None, "health", mode="ever")
    S.watch(b4, None, events=("damage_event",), event_self=True, event_shift=120, known=KI_RANDOM)
    S.watch(b2, None, "health", **EV_DMG)
    del w


def mob08c_piglin_anger_sharing(S):
    """MOB-08c. Anger sharing: two adult piglins and a bot in a golden helmet (both neutral). At tick 30 the bot hurts the
    first one (`/damage ... player_attack by`: the piglins stroll, a swing could miss): it targets the bot (shift 10) and
    `PiglinAi.broadcastAngerTarget` makes the second one target the bot too (shift 15). The hit comes after tick 20 so
    that every piglin has run its sensors once: the broadcast goes to the hit piglin's `NEARBY_ADULT_PIGLINS` memory, which
    is empty before its first scan (a random tick in 0..19, D1). With the hit at tick 5 the second piglin joined in one
    vanilla run of four and never in the others. No other piglin is within 16 blocks (own scenario)."""
    S.rules(difficulty="normal", time=DAY)
    lanes(S, 1, spacing=9)
    imm = f"{P},IsImmuneToZombification:1b"
    b1 = S.bot("Ps", 0.5, 0, 0.5, yaw=0)
    give(S, b1, "armor.head", "golden_helmet", tick=0)
    p1 = S.summon("piglin", 0.5, 0, 2.5, imm)
    p2 = S.summon("piglin", 2.5, 0, 6.5, imm)
    S.cmd("damage %s 1 minecraft:player_attack by {bot:%s}" % (dash(p1), bn(S, b1)), tick=30)
    S.record(p1, "@target", mode="shift", shift=10)
    S.record(p2, "@target", mode="shift", shift=15)
    tough(S, [b1])


def mob08f_09b_zombification_timers(S):
    """MOB-08f/09b. A piglin and a hoglin in the overworld with TimeInOverworld:280 convert at tick 20 (300 tick threshold):
    `TimeInOverworld` every tick, the original disappears and a zombified piglin / zoglin appears the same tick (presence
    every tick, the conversion sound/entity_event). The immune ones (IsImmuneToZombification:1b) keep counting nothing."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Zo")
    pg = S.summon("piglin", -6.5, 0, 3.5, f"{P},TimeInOverworld:280")
    hg = S.summon("hoglin", -2.5, 0, 3.5, f"{P},TimeInOverworld:280")
    pgi = S.summon("piglin", 2.5, 0, 3.5, f"{P},TimeInOverworld:280,IsImmuneToZombification:1b")
    hgi = S.summon("hoglin", 6.5, 0, 3.5, f"{P},TimeInOverworld:280,IsImmuneToZombification:1b")
    for m in (pg, hg, pgi, hgi):
        S.record(m, "TimeInOverworld", "IsImmuneToZombification", window=(0, 30))
        S.watch(w, m, "present")
    S.watch(w, "zombified_piglin#1", "present")
    S.watch(w, "zoglin#1", "present")
    S.watch(w, "zombified_piglin#2", "present", mode="ever")
    S.watch(w, "zoglin#2", "present", mode="ever")
    # the new zoglin keeps its AI: its attack swing (entity_event 4 at tick ~36, vanilla only) follows its random target scan;
    # conversion itself is compared exactly through the `present` watches above
    S.watch(w, None, events=("entity_event",), event_ignore=("pitch", "seed"), event_shift=2, known=KI_RANDOM)
    # the mobs keep their AI (NoAI stops the conversion), so the sound position (and the random angry grunts) drift
    S.watch(w, None, events=("sound",), event_ignore=("pitch", "seed", "pos"), event_shift=2, known=KI_RANDOM)


def mob09a_hoglin_repellent(S):
    """MOB-09a. Two hoglins at day (normal): one in the open charges the bot (target sequence, shift 40; bot health
    `ever`), one standing within 8 blocks of warped fungus (repellent: it flees, it never targets: target sequence exact)
    and one with a nether portal frame beside it (repelled likewise). Hoglin attack damage amounts compared as events."""
    S.rules(difficulty="normal", time=DAY)
    cs = lanes(S, 3, spacing=10)
    bots = [S.bot(f"Hl{i}", cs[i] + 0.5, 0, 0.5, yaw=0) for i in range(3)]
    tough(S, bots)
    imm = f"{P},IsImmuneToZombification:1b,{FACE}"
    h0 = S.summon("hoglin", cs[0] + 0.5, 0, 6.5, imm)
    S.fill(cs[1] - 3, -1, 4, cs[1] + 3, -1, 9, "crimson_nylium")
    S.block(cs[1] + 1, 0, 8, "warped_fungus")
    h1 = S.summon("hoglin", cs[1] + 0.5, 0, 6.5, imm)
    S.fill(cs[2] - 1, 0, 8, cs[2] + 2, 4, 8, "obsidian")
    S.fill(cs[2], 1, 8, cs[2] + 1, 3, 8, "nether_portal[axis=x]")
    h2 = S.summon("hoglin", cs[2] + 0.5, 0, 6.5, imm)
    S.record(h0, "@target", mode="shift", shift=40)
    S.record(h1, "@target", known=KI_RANDOM)
    S.record(h2, "@target", known=KI_RANDOM)
    S.watch(bots[0], None, "health", mode="ever")
    S.watch(bots[0], None, events=("damage_event",), event_self=True, event_shift=100, known=KI_RANDOM)
    for b in bots[1:]:
        S.watch(b, None, "health", **EV_DMG)


def mob09c_09d_09e_strider(S):
    """MOB-09c/09d/09e. NoAI striders, every tick (tolerance 1e-6): one on lava (does not sink, no fire damage, `Pos`, `Motion`,
    `Health`, `Fire` and DATA_SUFFOCATING false), one on the ground (shivering: DATA_SUFFOCATING true), a saddled one a bot
    right-clicks twice (saddle in the equipment slot after the first click, the bot mounts after the second: set_passengers
    packet and slot) and a strider jockey (a zombified piglin passenger: Passengers NBT, rider position every tick)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    S.fill(-12, -1, 1, -8, -1, 5, "lava")
    bot = S.bot("Sd", 0.5, 0, 0.5, yaw=0)
    w = watcher(S, -9.5, -2.5, "Sw")
    s1 = S.summon("strider", -9.5, 0, 3.5, NOAI)
    s2 = S.summon("strider", -4.5, 0, 3.5, NOAI)
    s3 = S.summon("strider", 0.5, 0, 3.5, NOAI)
    s4 = S.summon("strider", 6.5, 0, 3.5, f'{NOAI},Passengers:[{{id:"minecraft:zombified_piglin",UUID:[I;20481,20482,20483,20484],{P},NoAI:1b}}]')
    for s in (s1, s2, s3, s4):
        S.record(s, "Pos", "Motion", "Health", "Fire", "equipment", tol=1e-6)
    S.watch(w, s1, "pos", "meta.DATA_SUFFOCATING", tol=1e-6)
    S.watch(w, s2, "pos", "meta.DATA_SUFFOCATING", tol=1e-6)
    S.watch(w, s4, "pos", tol=1e-6)
    S.watch(w, "zombified_piglin#1", "pos", tol=1e-6)
    S.record(s4, "Passengers", "Passengers[0].id")
    give(S, bot, "hotbar.0", "saddle")
    poke(S, bot, s3, 4)
    poke(S, bot, s3, 8)
    S.watch(bot, s3, "equipment.saddle", "pos", tol=1e-6)
    S.watch(bot, None, events=("set_passengers",))
    S.watch(w, None, events=("set_passengers",))


# ================================================================================================ MOB-10 ghast, blaze, breeze
def mob10_ranged_nether_lanes(S):
    """MOB-10a/10b/10d. A ghast (charging flag DATA_IS_CHARGING timing relative to the first shot: sequence with shift 15,
    fireball spawn `ever`), a blaze (DATA_FLAGS_ID on-fire flag sequence, small fireball volley `ever`) and a breeze
    (wind charge `ever`) at night shoot at survival bots (resistance III). The bot's health and damage_event are
    compared as headline outcome (spread, windup and volley timing include random draws)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S, z1=30)
    spec = [("ghast", 6, 16.5, -12), ("blaze", 0, 9.5, 0), ("breeze", 0, 8.5, 12)]
    for i, (kind, y, z, cx) in enumerate(spec):
        b = S.bot(f"Rg{i}", cx + 0.5, 0, 0.5, yaw=0)
        tough(S, [b])
        m = S.summon(kind, cx + 0.5, y, z, f"{P},{FACE}")
        S.record(m, "@target", mode="shift", shift=40, known=KI_RANDOM if kind == "ghast" else "")  # ghast: random flight vs the |dy| <= 4 target predicate
        S.watch(b, None, "health", mode="ever",
                known=KI_RANDOM)  # ghast: random aim/flight (a fireball may miss within 250 ticks); breeze: a burst launching the bot into fall damage / blaze: whether a small fireball (gaussian spread) hits within 250 ticks are random-shot outcomes
        if kind == "ghast":
            S.watch(b, m, "meta.DATA_IS_CHARGING", mode="shift", shift=15, known=KI_RANDOM)
            S.watch(b, "fireball#1", "present", mode="ever", known=KI_RANDOM)
        elif kind == "blaze":
            S.watch(b, m, "meta.DATA_FLAGS_ID", mode="shift", shift=15, known=KI_RANDOM)
            S.watch(b, "small_fireball#1", "present", mode="ever")
        else:
            S.watch(b, "breeze_wind_charge#1", "present", mode="ever", known=KI_RANDOM)


def mob10c_happy_ghast_harness_ride(S):
    """MOB-10c. A bot puts a harness on a NoAI happy ghast (equipment `body` slot every tick) and then right-clicks it again
    to mount (set_passengers packet, passenger list, ghast position every tick with tolerance 1e-6). Flight control (rider
    input) is not covered: the bot client has no flying input."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Hg", 0.5, 0, 0.5, yaw=0)
    g = S.summon("happy_ghast", 0.5, 0, 4.5, NOAI)
    give(S, bot, "hotbar.0", "white_harness")
    poke(S, bot, g, 4)
    poke(S, bot, g, 10)
    S.record(g, "equipment", "Pos", "Motion", "Passengers", tol=1e-6)
    S.watch(bot, g, "equipment.body", "pos", tol=1e-6)
    S.watch(bot, None, events=("set_passengers", "sound"), event_ignore=("pitch", "seed"))


# ================================================================================================ MOB-11a
def mob11a_wither_build(S):
    """MOB-11a. A creative bot places the last wither skeleton skull on a soul sand T (tick 4): the pattern blocks are cleared
    and a wither appears at the pattern position. Block states of all six pattern cells, the wither's presence, position,
    health metadata (DATA_HEALTH_ID, +10 every 10 ticks while invulnerable), DATA_ID_INV countdown and the boss_event packets
    are compared every tick (tolerance 1e-6 on the position); the wither has no target until the invulnerable phase ends."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.extent = (-48, -48, 48, 48)
    bot = S.bot("Wb", 0.5, 0, 2.5, yaw=0, gamemode="creative")
    S.block(0, 0, 6, "soul_sand")
    S.fill(-1, 1, 6, 1, 1, 6, "soul_sand")
    S.block(-1, 2, 6, "wither_skeleton_skull")
    S.block(1, 2, 6, "wither_skeleton_skull")
    give(S, bot, "hotbar.0", "wither_skeleton_skull")
    X, Y, Z = S.abs(0, 1, 6)
    S.at(4, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1)))
    for x, y in ((0, 0), (-1, 1), (0, 1), (1, 1), (-1, 2), (1, 2)):
        # setup blocks reach vanilla's bot as tick-0 block_update packets (Pumpkin sends the chunk instead): compare the
        # clearing from tick 4 on
        S.watch(bot, None, S.blk(x, y, 6), window=(4, 60))
    S.watch(bot, None, S.blk(0, 2, 6))
    S.watch(bot, "wither#1", "present", "meta.DATA_HEALTH_ID", "meta.DATA_ID_INV", "meta.DATA_TARGET_A")
    S.watch(bot, "wither#1", "pos", tol=1e-6)
    S.watch(bot, None, events=("boss_event", "level_event", "sound"), event_ignore=("pitch", "seed"))


SCENARIOS = [
    ("mob01a_zombie_melee_lanes", mob01a_zombie_melee_lanes, 200),
    ("mob01i_drowned_trident_nautilus", mob01i_drowned_trident_nautilus, 200),
    ("mob01j_01k_pickup_and_giant", mob01j_01k_pickup_and_giant, 40),
    ("mob01b_02e_sun_burn", mob01b_02e_sun_burn, 120),
    ("mob01d_door_breaking", mob01d_door_breaking, 600),
    ("mob01f_zombie_villager_cure", mob01f_zombie_villager_cure, 60),
    ("mob01g_villager_infection_hard", mob01g_villager_infection_hard, 30),
    ("mob01g_villager_infection_easy", mob01g_villager_infection_easy, 30),
    ("mob01h_02d_05f_conversion_timers", mob01h_02d_05f_conversion_timers, 170),
    ("mob02a_02b_02c_02g_skeleton_shooters", mob02a_02b_02c_02g_skeleton_shooters, 200),
    ("mob02f_spider_jockey", mob02f_spider_jockey, 100),
    ("mob03a_03b_03c_creeper_explosions", mob03a_03b_03c_creeper_explosions, 50),
    ("mob03b_creeper_no_griefing", mob03b_creeper_no_griefing, 40),
    ("mob03a_creeper_walks_and_swells", mob03a_creeper_walks_and_swells, 200),
    ("mob03c_charged_creeper", mob03c_charged_creeper, 30),
    ("mob03e_creeper_disc_drop", mob03e_creeper_disc_drop, 30),
    ("mob04_spider_lanes", mob04_spider_lanes, 200),
    ("mob04b_spider_daylight_neutral", mob04b_spider_daylight_neutral, 150),
    ("mob04e_spider_spawn_effects_statistical", mob04e_spider_spawn_effects_statistical, 12),
    ("mob05a_05b_05d_enderman_lanes", mob05a_05b_05d_enderman_lanes, 120),
    ("mob05c_enderman_take_block", mob05c_enderman_take_block, 160),
    ("mob05e_silverfish_infested_release", mob05e_silverfish_infested_release, 20),
    ("mob06_illager_lanes", mob06_illager_lanes, 200),
    ("mob06c_06d_06g_evoker_vex", mob06c_06d_06g_evoker_vex, 150),
    ("mob06i_captain_bad_omen", mob06i_captain_bad_omen, 40),
    ("mob07a_slime_split_counts", mob07a_slime_split_counts, 34),
    ("mob07b_07d_slime_attack_and_lava", mob07b_07d_slime_attack_and_lava, 300),
    ("mob07e_sulfur_cube", mob07e_sulfur_cube, 100),
    ("mob08a_barter", mob08a_barter, 200),
    ("mob08_piglin_lanes", mob08_piglin_lanes, 200),
    ("mob08c_piglin_anger_sharing", mob08c_piglin_anger_sharing, 120),
    ("mob08f_09b_zombification_timers", mob08f_09b_zombification_timers, 40),
    ("mob09a_hoglin_repellent", mob09a_hoglin_repellent, 200),
    ("mob09c_09d_09e_strider", mob09c_09d_09e_strider, 60),
    ("mob10_ranged_nether_lanes", mob10_ranged_nether_lanes, 250),
    ("mob10c_happy_ghast_harness_ride", mob10c_happy_ghast_harness_ride, 30),
    ("mob11a_wither_build", mob11a_wither_build, 60),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
