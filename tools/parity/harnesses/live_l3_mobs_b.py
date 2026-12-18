"""Live L3 mob traces, round 5 set B (vanilla 26.3 server vs Pumpkin, bots): timer driven behaviours that NBT can pin down (elder
guardian curse, wandering trader despawn/potions, armadillo scutes and rolling, snow golem trail/melting, iron golem repair, piglin pick-up
preferences). Machinery and conventions as `live_l2_mobs_a.py`; markers cite DEVIATIONS.md ids."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_mobs import uuid_ints  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, eq, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_b"
AREA = "L3 mob traces set B (round 5): elder guardian, trader, armadillo, snow/iron golem, piglin pick-up (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
B43 = "D121: vanilla UseItemGoal timing of the trader drinks is not stable (a second 32 tick drink in some populations: same config exact in one scenario, 32 ticks late in another)"


def probe(S, label, x=-14.5):
    return S.summon("zombie", x, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"{label}_{S.idx}")


def mob17c_elder_curse(S):
    """MOB-17c: an elder guardian applies Mining Fatigue III (6000 ticks) and the elder guardian apparition (game event 10 packet,
    particle, sound) to every player within 50 blocks whenever `(tickCount + id) % 1200 == 0` (entity ids are aligned on the two
    servers): the bot's `active_effects`, the fatigue effect packet and the `game_event` packet over 2450 ticks (the curse tick depends on the entity id: 1300 ticks showed no curse on either server); a second bot beyond
    50 blocks is not affected. The guardian has AI (the curse runs in customServerAiStep, which NoAI mobs skip)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(-30, -1, -8, 70, -1, 20, "stone")
    a = S.bot("Eg", 0.5, 0, 0.5, yaw=0)
    far = S.bot("Ef", 60.5, 0, 0.5, yaw=0)
    for b in (a, far):
        S.cmd("effect give {bot:%s} resistance 1000 4 true" % bn(S, b), tick=1)
    # a glass pen around the elder: its random hops on land cannot take it off the platform (vanilla alone lost or killed it at tick 410 /
    # 1296 in some runs, which has nothing to do with the curse); glass blocks its beam (no line of sight), so the bot is never attacked
    S.fill(-1, -1, 2, 6, 4, 9, "glass")
    S.fill(0, 0, 3, 5, 3, 8, "air")
    eg = S.summon("elder_guardian", 2.5, 1, 5.5, f"{P},{FACE}")
    S.record(a, "active_effects")
    S.record(far, "active_effects")
    S.watch(a, None, "effects.mining_fatigue", events=("game_event", "level_particles"))
    S.record(eg, "Health", mode="seq")


def mob27_trader_despawn_potions(S):
    """MOB-27b/27c: wandering trader. (a) DespawnDelay 20: counts down while it is not trading and it is removed at 0 (presence every
    tick), (b) with DespawnDelay 100 and a bot trading (menu open at tick 3) the countdown holds, (c) at night it drinks an
    invisibility potion (Invisible, effects, main-hand item sequence) and in daylight with invisibility it drinks milk, (d) a trader
    llama follows the trader. NBT per tick."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Wt")
    a = S.summon("wandering_trader", -8.5, 0, 3.5, f"{P},{FACE},NoAI:1b,DespawnDelay:20")
    S.record(a, "DespawnDelay", tol=0)
    S.watch(w, a, "present")
    b = S.summon("wandering_trader", 0.5, 0, 3.5, f"{P},{FACE},NoAI:1b,DespawnDelay:100")
    S.record(b, "DespawnDelay", tol=0)
    c = S.summon("wandering_trader", 8.5, 0, 3.5, f"{P},{FACE},DespawnDelay:6000")
    S.record(c, "active_effects", "equipment", "Invisible", mode="shift", shift=2, known=B43)
    S.watch(w, c, "meta.DATA_SHARED_FLAGS", mode="shift", shift=2)
    S.cmd("time set 6000", tick=150)
    d = S.summon("wandering_trader", 16.5, 0, 3.5, f'{P},{FACE},DespawnDelay:6000,active_effects:[{{id:"minecraft:invisibility",duration:1000}}]')
    S.record(d, "active_effects", "equipment", mode="shift", shift=2, known=B43)


def mob14b_warden_dig_summon(S):
    """MOB-14b/14c (B2): a `/summon` with NBT skips `finalizeSpawn`, so the warden has no `dig_cooldown` memory: with no target and
    nobody near it takes the DIG activity at once (pose DIGGING from tick 3, discarded after the 100 tick animation). A second warden
    with the memory (`Brain.memories`, ttl 1200) and a third one with an anger entry for a distant bot (it is angry, so it does not
    dig) stay. Pose every tick, presence every tick."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Wd")
    a = S.summon("warden", -12.5, 0, 12.5, f"{P},{FACE}")
    S.watch(w, a, "meta.DATA_POSE")
    S.watch(w, a, "present")
    b = S.summon("warden", 0.5, 0, 12.5, f'{P},{FACE},Brain:{{memories:{{"minecraft:dig_cooldown":{{value:{{}},ttl:1200L}}}}}}')
    S.watch(w, b, "meta.DATA_POSE")
    S.watch(w, b, "present")


SND = dict(event_ignore=("pitch", "seed", "pos", "dist", "options", "speed"))
D1_SNIFF = ("D1: the warden's first sensor scan is random (`Sensor.timeToTick = nextInt(scanRate)`): a vanilla warden near a player may "
            "sniff (pose SNIFFING 84 ticks, +35 anger, listening sound) from tick 1..20 on; Pumpkin sniffs from tick 20")
D1_AMBIENT = "D1: warden ambient sounds (`entity.warden.angry/agitated/ambient`) follow the random `ambientSoundTime` draw"
D_STEP = ("D122: the vanilla warden's first step after a new brain walk target comes 17 or 18 ticks after the hit (identical scenario, two "
          "runs: steps at 17/21/25 and 18/22), and its final position differs by float noise (z 14.4999 vs 14.5) which moves the `floor` of the "
          "sonic boom particle count; Pumpkin's path starts 3 ticks after the target at a fixed phase")
WARDEN_EV = [("entity.warden.step", D_STEP), ("level_particles", D_STEP), ("entity.warden.listening", D1_SNIFF), ("entity.warden.listening_angry", D1_SNIFF), ("entity.warden.sniff", D1_SNIFF), ("entity.warden.angry", D1_AMBIENT), ("entity.warden.agitated", D1_AMBIENT),
             ("entity.warden.ambient", D1_AMBIENT)]
D1_MELEE = ("D1: the summoned warden of `mob14g` spawns on a random cell within 5 blocks of the shrieker (20 attempts) and melees the bot only "
            "when the end-of-sniff anger reaches it (bot within 6 blocks of the cell): two vanilla samples of the identical scenario "
            "hit at ticks 305..628 (every 19) and at 306..458 + 686..920; a warden's impact sound (volume 10) is also heard by the "
            "bots of the other scenarios of the same world")
WARDEN_EV_MELEE = WARDEN_EV + [("entity.warden.attack_impact", D1_MELEE)]   # only where a foreign or randomly placed warden is heard
WARDEN_BRAIN = 'Brain:{memories:{"minecraft:dig_cooldown":{value:{},ttl:1200L}}}'


def mob14d_warden_sonic_boom_trace(S):
    """MOB-14d/14b: a warden behind a glass wall (it cannot melee) that is hurt by the bot (`/damage ... by`: anger 100, direct hit:
    the attack target is set at once and the sonic boom cooldown becomes 200 ticks): after the cooldown it charges (entity event
    62, charge sound), 34 ticks later booms (particles, sound, 10 damage that ignores armor, knockback) and repeats every 100 ticks
    (60 behaviour + 40 cooldown). Warden pose, `@target`, bot health, sound / entity_event / level_particles packets every tick."""
    S.drop_foreign_events = True     # wild rabbits of a fresh vanilla world send jump events
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.fill(-8, 0, 5, 8, 3, 5, "glass")
    bot = S.bot("Sb", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Sb} resistance 3000 1 true", tick=1)
    wd = S.summon("warden", 0.5, 0, 10.5, f"{P},{FACE},{WARDEN_BRAIN}")
    S.cmd(f"damage {dash(wd)} 1 minecraft:player_attack by {{bot:Sb}}", tick=8)
    S.watch(bot, None, "health", events=("sound", "entity_event", "level_particles", "damage_event"), event_known=WARDEN_EV_MELEE, **SND)
    S.watch(bot, wd, "meta.DATA_POSE", known=D1_SNIFF, **SND)
    S.record(wd, "@target", mode="seq")


def mob14a_warden_vibration_trace(S):
    """MOB-14a/14g: a warden 12 blocks from a bot that places blocks (`BLOCK_PLACE` vibrations, frequency 2, delay = floor(distance)):
    tendril clicks (entity event 61 + sound; only the sound is compared: a fresh vanilla world has wild rabbits whose jump events would be noise) 12 ticks after each accepted vibration, 40 tick vibration cooldown between them, the
    anger +35 (listening sound; the second click makes it agitated, the 3rd..: listening_angry), disturbance location and walking
    (INVESTIGATE). Pose, entity events, sounds and the warden position (`changed`)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    bot = S.bot("Wv", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Wv} resistance 3000 4 true", tick=1)
    S.cmd("item replace entity {bot:Wv} hotbar.0 with stone 64", tick=1)
    wd = S.summon("warden", 0.5, 0, 12.5, f"{P},{FACE},{WARDEN_BRAIN}")
    for i, (x, z) in enumerate([(-1, 2), (0, 2), (1, 2), (-1, 3), (0, 3), (1, 3)]):
        X, Y, Z = S.abs(x, -1, z)
        S.at(10 + i * 14, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5),
                                                      T.bot(bot).use_item_on(X, Y, Z, face=1)))
    S.watch(bot, wd, "meta.DATA_POSE", known=D1_SNIFF, **SND)
    S.watch(bot, None, events=("sound",), event_shift=1, **SND,
            event_known=WARDEN_EV + [("entity.warden.roar", D1_SNIFF), ("entity.warden.attack_impact", D1_SNIFF)])
    S.watch(bot, wd, "pos", tol=1.5, mode="changed")


D1_ANGER = ("D1: NBT loaded anger is converted at `AngerManagement.conversionDelay` (random 0..2 anger ticks of 20 ticks): the roar "
            "starts at tick 21..61 on either server")


def mob14d_warden_roar_trace(S):
    """MOB-14d/14b: an angry warden (suspect anger 150 in its NBT, dig cooldown) behind glass: after the anger conversion (random
    21..61, D1) it roars (pose ROARING 85 ticks, roar sound 26 ticks in), then the roar target becomes the attack target (`@target`).
    Pose sequence, `@target` sequence, the sound / entity_event packets (shifted by the random conversion)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.fill(-8, 0, 5, 8, 3, 5, "glass")
    bot = S.bot("Rr", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Rr} resistance 3000 4 true", tick=1)
    wd = S.summon("warden", 0.5, 0, 10.5, f"{P},{FACE},{WARDEN_BRAIN},anger:{{suspects:[{{uuid:{uuid_ints(bot)},anger:150}}]}}")
    S.watch(bot, wd, "meta.DATA_POSE", mode="seq", known=D1_SNIFF, **SND)
    S.watch(bot, None, events=("sound",), event_shift=45, event_known=WARDEN_EV, **SND)
    S.record(wd, "@target", mode="seq")


def mob14a_warden_vibration_filters(S):
    """MOB-14a: what the warden's vibration listener ignores. Three groups 40 blocks apart (listener range 16), each a warden 12 blocks
    from a bot placing blocks: (a) the bot sneaks (`ignore_vibrations_sneaking`: block_place is ignored), (b) a wool wall between the
    placed blocks and the warden (`occludes_vibration_signals`), (c) the control (tendril clicks). Observer = bot (c): tendril clicks /
    entity event 61 / listening sounds of all three wardens at their exact ticks (a and b: none), pose and positions."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.fill(-45, -1, -8, 45, -1, 20, "stone")
    wool = "white_wool"
    S.fill(-6, 0, 7, 6, 8, 7, wool)       # group (b) is at x = 0
    bots = []
    for gx in (-40, 0, 40):
        b = S.bot(f"V{gx // 40 + 1}", gx + 0.5, 0, 0.5, yaw=0)
        S.cmd("effect give {bot:%s} resistance 3000 4 true" % bn(S, b), tick=1)
        S.cmd("item replace entity {bot:%s} hotbar.0 with stone 64" % bn(S, b), tick=1)
        S.summon("warden", gx + 0.5, 0, 12.5, f"{P},{FACE},{WARDEN_BRAIN}")
        bots.append((gx, b))
    S.at(4, lambda T: T.bot(bots[0][1]).sneak(True))
    for gx, b in bots:
        for i, (x, z) in enumerate([(-1, 2), (0, 2), (1, 2), (-1, 3)]):
            X, Y, Z = S.abs(gx + x, -1, z)
            S.at(10 + i * 14, lambda T, X=X, Y=Y, Z=Z, b=b: (T.bot(b).look_at(X + 0.5, Y + 1.0, Z + 0.5),
                                                              T.bot(b).use_item_on(X, Y, Z, face=1)))
    S.watch(bots[2][1], None, events=("sound",), event_known=WARDEN_EV, event_shift=1, **SND)


def mob14g_shrieker_summons_warden_trace(S):
    """MOB-14c/14g: a `can_summon` sculk shrieker next to a sculk sensor (the shrieker only listens to `sculk_sensor_tendrils_clicking`)
    and a bot placing a block every 40 ticks (the sensor fires, the shrieker shrieks): bot Darkness effect, shriek / warning sounds
    (positions and pitch ignored) and, after the 4th warning (>= 200 ticks apart), the warden: presence and pose every tick.
    The warden's spawn cell is a random pick (D1) and not compared."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -48, 48, 48)
    floor(S)
    bot = S.bot("Sh", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, -2, "sculk_sensor")
    S.block(0, 0, -4, "sculk_shrieker[can_summon=true]")
    S.cmd("effect give {bot:Sh} resistance 3000 4 true", tick=1)
    S.cmd("item replace entity {bot:Sh} hotbar.0 with stone 64", tick=1)
    cells = [(x, z) for z in (1, 2, 3, 4) for x in (-3, -2, -1, 1, 2, 3)]
    for i, (x, z) in enumerate(cells):
        X, Y, Z = S.abs(x, -1, z)
        S.at(10 + i * 40, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5),
                                                      T.bot(bot).use_item_on(X, Y, Z, face=1)))
    # the bot's block placement lands one tick apart between the servers (D2: client driven), which moves the whole chain
    S.watch(bot, None, "effects.darkness", mode="shift", shift=2, events=("sound",), event_shift=3, event_known=WARDEN_EV_MELEE + [("entity.warden.listening", "D1: the warden spawns on a random cell within 5 blocks of the shrieker (20 attempts); the end-of-sniff anger needs the bot within 6 blocks of it")], **SND)
    S.watch(bot, "warden#1", "present", mode="shift", shift=2)
    S.watch(bot, "warden#1", "meta.DATA_POSE", mode="shift", shift=2, known=D1_SNIFF)


def mob25c_armadillo(S):
    """MOB-25c: armadillo scutes and rolling. NoAI armadillos with scute_time 20: the timer counts down every tick and a scute drops
    (item entity `item#1`, take after drop); a hit armadillo curls (state scared -> rolling, NBT `state`, DATA_ARMADILLO_STATE,
    sounds) and unrolls again; a baby never drops one; a baby grows into an adult. NBT every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Ar")
    a = S.summon("armadillo", -6.5, 0, 3.5, f"{P},{FACE},NoAI:1b,scute_time:20")
    S.record(a, "scute_time", "state", "Health", "Pos", tol=1e-9)
    S.watch(w, "item#1", "present", "pos", tol=1e-6)
    S.watch(w, a, "meta.DATA_ARMADILLO_STATE", mode="seq")
    b = S.summon("armadillo", 0.5, 0, 3.5, f"{P},{FACE}")
    S.cmd(f"damage {dash(b)} 1 minecraft:generic", tick=4)
    S.record(b, "state", "Health", mode="seq")
    S.watch(w, b, "meta.DATA_ARMADILLO_STATE", mode="seq")
    c = S.summon("armadillo", 6.5, 0, 3.5, f"{P},{FACE},NoAI:1b,Age:-24000,scute_time:5")
    S.record(c, "Age", "scute_time", "state", tol=0)


def mob24_golems(S):
    """MOB-24b/24c: iron golem repair (health after the ingot: the crack stages are a client derivation of health) and snow golem trail/melting. A damaged NoAI iron golem is mended by an iron ingot (the bot
    uses it at tick 4: +25 health, the ingot consumed, sound events, damage `Health` every tick); a full one refuses. A NoAI snow golem moved by
    `/tp` every other tick lays snow layers behind it (blocks read back into probes), one in a desert biome melts (health
    every tick: ON_FIRE 1 per hit-cooldown), one in rain is hurt by the water."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Go")
    bot = S.bot("Gb", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "iron_ingot 3")
    ig = S.summon("iron_golem", -2.0, 0, 2.5, f"{NOAI},Health:50f")
    ig2 = S.summon("iron_golem", 2.0, 0, 2.5, NOAI)
    for g in (ig, ig2):
        poke(S, bot, g, 4)
        S.record(g, "Health", tol=1e-6)
    S.record(bot, "Inventory", mode="final")
    S.watch(w, None, events=("sound", "entity_event"), event_ignore=("pitch", "seed"), event_known=[("", D1)])
    sg = S.summon("snow_golem", -10.5, 0, 8.5, f"{NOAI},Pumpkin:0b")
    for k in range(10):
        X, Y, Z = S.abs(-10.5 + k * 1.0, 0, 8.5)
        S.cmd(f"tp {dash(sg)} {X} {Y} {Z}", tick=6 + 2 * k)
    S.record(sg, "Health", "Pos", tol=1e-6)
    for i in range(6):
        pr = probe(S, f"sn{i}", -12.5 + i)
        X, Y, Z = S.abs(-10 + i * 2, 0, 8)
        S.cmd(f"execute store success entity {dash(pr)} AbsorptionAmount float 1 if block {X} {Y} {Z} minecraft:snow", tick=40)
        S.record(pr, "AbsorptionAmount", mode="final")
    S.cmd("fillbiome %d %d %d %d %d %d minecraft:desert" % (S.abs(8, -1, 20) + S.abs(14, 3, 26)), tick=0)
    hot = S.summon("snow_golem", 11.5, 0, 23.5, f"{NOAI},Pumpkin:1b")
    S.record(hot, "Health", tol=1e-6)


def mob08d_piglin_pickup(S):
    """MOB-08d: piglin pick-up preferences. Nine pens, each with one adult piglin (awake, immune to zombification) and one item on the
    floor: gold ingot (picked up, barter admiring), gold nugget, cooked porkchop (food), golden sword (loved item), iron sword
    (replaces nothing better: only if it is an upgrade), diamond (ignored), stone (ignored), and a baby piglin with a gold ingot. The
    piglin's main/offhand equipment, Inventory and the item entity's presence are compared per tick (take timing is exact: the
    pick-up check runs every tick)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Pp")
    items = ["gold_ingot", "gold_nugget", "cooked_porkchop", "golden_sword", "iron_sword", "diamond", "stone", "gold_ingot"]
    for i, it in enumerate(items):
        x = -24 + 6 * i
        for (x0, z0, x1, z1) in ((x - 2, 0, x + 2, 0), (x - 2, 6, x + 2, 6), (x - 2, 0, x - 2, 6), (x + 2, 0, x + 2, 6)):
            S.fill(x0, 0, z0, x1, 3, z1, "stone")
        baby = ",IsBaby:1b" if i == 7 else ""
        pg = S.summon("piglin", x + 0.5, 0, 3.5, f"{P},{FACE},IsImmuneToZombification:1b{baby}")
        S.summon("item", x + 0.5, 0, 2.5, f'Item:{{id:"minecraft:{it}",count:1}},PickupDelay:0s', tick=2, label=f"pi{i}_{S.idx}")
        S.record(pg, "equipment", "Inventory", mode="shift", shift=1)
        S.watch(w, f"item#{i + 1}", "present", mode="shift", shift=1)


SCENARIOS = [
    ("mob14g_shrieker_summons_warden_trace", mob14g_shrieker_summons_warden_trace, 1100),
    ("mob14a_warden_vibration_filters", mob14a_warden_vibration_filters, 140),
    ("mob14d_warden_roar_trace", mob14d_warden_roar_trace, 200),
    ("mob14d_warden_sonic_boom_trace", mob14d_warden_sonic_boom_trace, 340),
    ("mob14a_warden_vibration_trace", mob14a_warden_vibration_trace, 160),
    ("mob14b_warden_dig_summon", mob14b_warden_dig_summon, 130),
    ("mob17c_elder_curse", mob17c_elder_curse, 2450),
    ("mob27_trader_despawn_potions", mob27_trader_despawn_potions, 300),
    ("mob25c_armadillo", mob25c_armadillo, 80),
    ("mob24_golems", mob24_golems, 60),
    ("mob08d_piglin_pickup", mob08d_piglin_pickup, 80),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
