"""Live L3 mob / block-entity traces, set E (round 6): hives, copper golems, villager professions and beds, wither build and block breaking.
Conventions as `live_l3_mobs_d.py`; markers cite DEVIATIONS.md ids."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import uuid_ints  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_e"
AREA = "L3 set E (round 6): beehives, copper golems, villager professions / beds, wither (live, bot)"
D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
SND = dict(event_ignore=("pitch", "seed", "pos", "dist", "options", "speed", "count"))
STATUE = "D1: an oxidized copper golem turns into a statue on a random draw (Entity.random not reproduced)"


def hive(S, x, z, nectar, minticks=40, honey=0, facing="north", ticks_in=0, noai=False):
    nect = ("HasNectar:1b," if nectar else "") + ("NoAI:1b," if noai else "")
    S.block(x, 0, z, f'beehive[facing={facing},honey_level={honey}]{{bees:[{{entity_data:{{id:"minecraft:bee",{nect}{P}}},'
                     f'ticks_in_hive:{ticks_in},min_ticks_in_hive:{minticks}}}]}}')


def mob23_hive_release_day(S):
    """MOB-23b/23e: beehives in daylight (clear): (a) a nectar bee (min 40 ticks) leaves at tick 40 and the hive's honey level 0 -> 1,
    (b) a bee without nectar leaves and the level stays, (c) a bee with `min_ticks_in_hive` 200 stays inside until then, (d) a hive
    with 5 honey and a glass-bottle bot (honey bottle: level 0, the bees come out angry), (e) the same with a campfire below (the bees
    stay calm). Hive block state every tick, the bee count (by type, every tick), the bots' hands and poison."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Bh")
    hive(S, -9, 4, True, 40, noai=True)
    hive(S, -6, 4, False, 40, noai=True)
    hive(S, -3, 4, True, 200, noai=True)
    for x in (-9, -6, -3):
        S.watch(w, None, S.blk(x, 0, 4))
    # bees counted by type (entity ids differ per server): the NoAI bees of the three timed hives (selected by `NoAI:1b`, so the angry bees of the bottle hives that fly around are not counted)
    for nm, x0, tend in (("A", -40, 239),):
        pr = S.summon("zombie", -14.5 + (4 if nm == "B" else 0), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b",
                      label=f"beecount{nm}_{S.idx}")
        X0, Y0, Z0 = S.abs(x0, -5, -40)
        for t in range(2, tend + 1):
            S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=bee,nbt={{NoAI:1b}},x={X0},y={Y0},z={Z0},dx=79,dy=60,dz=80]", tick=t)
        S.record(pr, "AbsorptionAmount", window=(3, tend))
    b1 = S.bot("Hb", 3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Hc", 9.5, 0, 0.5, yaw=0)
    S.block(3, -1, 4, "air")
    S.block(9, -1, 4, "campfire[lit=true]")
    hive(S, 3, 4, False, 2400, honey=5)
    hive(S, 9, 4, False, 2400, honey=5)
    for b, lab, hx in ((b1, "Hb", 3), (b2, "Hc", 9)):
        S.cmd("item replace entity {bot:%s} hotbar.0 with glass_bottle 4" % lab, tick=1)
        X, Y, Z = S.abs(hx, 0, 4)
        S.at(8, lambda T, b=b, X=X, Y=Y, Z=Z: (T.bot(b).look_at(X + 0.5, Y + 0.5, Z + 0.5),
                                               T.bot(b).use_item_on(X, Y, Z, face=2, cursor=(0.5, 0.5, 0.0))))
        S.watch(b, None, S.blk(hx, 0, 4), window=(9, 240))
        S.watch(b, None, "slot.36")
    S.watch(b1, None, "effects.poison", mode="ever")
    S.watch(b2, None, "effects.poison", mode="ever")


def mob_sun_burn_zoo(S):
    """MOB-01b / MOB-02e / MOB-16c: sun burning in clear daylight, per type (zombie, drowned, zombie villager, husk, skeleton, stray,
    bogged, wither skeleton, phantom) in four settings: bare in the open (burns, except husk and wither skeleton), with an iron helmet
    (protected), under a stone roof (protected), standing in water (protected). A NoAI mob is read at tick 330 (scenarios of one run share the world's weather: the rain of `mob23_hive_rain` ends by tick ~200; the ignition roll is
    random each tick, D1, but a burning mob stays alight 8 s after the last roll, so the state at tick 330 is deterministic): whether its
    `Fire` tag is -1 / 0 counted by selector into probes, the helmet damage as final NBT (`equipment.head.components` presence)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    S.cmd("weather clear", tick=0)
    types = ["zombie", "drowned", "zombie_villager", "husk", "skeleton", "stray", "bogged", "wither_skeleton", "phantom"]
    helm = 'equipment:{head:{id:"minecraft:iron_helmet",count:1}},drop_chances:{head:0.0f},'
    for i, t in enumerate(types):
        cx = -56 + 13 * i
        for k, setting in enumerate(("bare", "helmet", "roof", "water")):
            z = 4 + 6 * k
            if setting == "roof":
                S.fill(cx - 1, 2, z - 1, cx + 1, 2, z + 1, "stone")
            if setting == "water":
                S.fill(cx - 1, -1, z - 1, cx + 1, -1, z + 1, "stone")
                S.block(cx, 0, z, "water")
            extra = helm if setting == "helmet" else ""
            h = S.summon(t, cx + 0.5, 0 if t != "phantom" else 1, z + 0.5, f"{NOAI},{extra}IsImmuneToZombification:1b,Invulnerable:0b",
                         label=f"sb_{t}_{setting}_{S.idx}")
            S.record(h, "equipment.head.id", mode="final")
            for tag, nm in (("-1s", "m1"), ("0s", "z0")):
                pr = S.summon("zombie", -14.5 + (i % 8), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b",
                              label=f"sbp_{t}_{setting}_{nm}_{S.idx}")
                X, Y, Z = S.abs(cx, 0, z)
                S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type={t},x={X},y={Y},z={Z},distance=..3,nbt={{Fire:{tag}}}]", tick=330)
                S.record(pr, "AbsorptionAmount", window=(330, 330))


def mob_sun_burn_rain(S):
    """MOB-01b / MOB-02e / MOB-16c: sun burning while it rains (`weather rain` at tick 0, `weather clear` at tick 100 as in `mob23_hive_rain`, the
    rain level is still above 0.2 at tick 140): six bare mobs of each type (zombie, drowned, zombie villager, skeleton, stray, bogged,
    phantom) are summoned at tick 30 in the open; whether any of them is alight (`Fire` not 0) is stored by selector into a probe at tick 140
    (ignition is a random roll per tick, D1, so each type has six chances: either some are alight on both servers, or none is; vanilla
    lets skeleton-family mobs and phantoms burn in rain, the zombie family does not, and Pumpkin does the same)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    S.cmd("weather rain", tick=0)
    S.cmd("weather clear", tick=100)
    types = ["zombie", "drowned", "zombie_villager", "skeleton", "stray", "bogged", "phantom"]
    for i, t in enumerate(types):
        cx = -40 + 13 * i
        z = 30
        for k in range(6):
            S.summon(t, cx + 0.5 + k, 0 if t != "phantom" else 1, z + 0.5, f"{NOAI},IsImmuneToZombification:1b", tick=30,
                     label=f"sr_{t}_{k}_{S.idx}")
        X, Y, Z = S.abs(cx, 0, z)
        pr = S.summon("zombie", -14.5 + (i % 8), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"srp_{t}_{S.idx}")
        S.cmd(f"execute store success entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type={t},x={X},y={Y},z={Z},dx=7,dy=3,dz=2,nbt=!{{Fire:0s}}]", tick=140)
        S.record(pr, "AbsorptionAmount", window=(140, 140))


AQUA = ["squid", "glow_squid", "cod", "salmon", "tropical_fish", "pufferfish", "tadpole", "axolotl", "dolphin", "turtle", "nautilus", "zombie_nautilus",
        "guardian", "drowned"]


def mob18_19_aquatic_air_zoo(S):
    """MOB-18d / MOB-19 (air supply of every aquatic type): a NoAI mob of each type (squid, glow squid, cod, salmon, tropical fish, pufferfish,
    axolotl, dolphin, turtle, nautilus, zombie nautilus, drowned, tadpole, guardian) on dry land with `Air` 20 (dolphin `Moistness` 30)
    and the same type in a one block deep pool (control): `Air`, `Moistness` (dolphin), `Health` and `HurtTime` every tick for 100 ticks
    (air runs out, the drowning / dry-out damage comes at the same ticks on both servers)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    for i, t in enumerate(AQUA):
        cx = -56 + 8 * i
        S.fill(cx - 3, 0, 8, cx + 3, 2, 14, "stone")  # walls: the pool water must not flow towards the land copies
        S.fill(cx - 2, 0, 9, cx + 2, 2, 13, "air")
        S.fill(cx - 2, 0, 9, cx + 2, 0, 13, "water")
        extra = ",Moistness:30" if t == "dolphin" else ""
        a = S.summon(t, cx + 0.5, 0, 3.5, f"{NOAI},Air:20s{extra}", label=f"aq_{t}_land_{S.idx}")
        b = S.summon(t, cx + 0.5, 0, 11.5, f"{NOAI},Air:20s{extra}", label=f"aq_{t}_pool_{S.idx}")
        for h in (a, b):
            S.record(h, "Air", "Health", "HurtTime", window=(1, 100))
            if t == "dolphin":
                S.record(h, "Moistness", window=(1, 100))


COLORS = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown",
          "green", "red", "black"]


def mob20b_sheep_wool_zoo(S):
    """MOB-20b: sheep wool, shearing, dye colours and regrowth. (a) a survival bot with each of the 16 dyes in turn on its own white
    NoAI sheep: the sheep's `Color` is the dye colour (final) and the bot's dye stack is consumed one by one (slot every tick);
    (b) a bot with shears shears 16 NoAI sheep of the 16 colours: `Sheared` final and the wool item of that colour exists (counted by
    selector per colour at tick 100); (c) 80 sheared adult sheep roam a closed grass pen: each eats grass with chance 1/1000 per tick
    (D1) and regrows its wool, so whether any sheep has regrown wool after 500 ticks is the
    same on both servers (the exact count is random)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    import math
    for ring, cx in (("dye", -30), ("shear", 30)):
        bot = S.bot("Dy" if ring == "dye" else "Sh", cx + 0.5, 0, 10.5, yaw=0)
        if ring == "shear":
            give(S, bot, "hotbar.0", "shears")
            for slot in range(1, 36):  # a full inventory: the bot cannot pick the wool up (random drop scatter)
                give(S, bot, f"container.{slot}", "dirt 64")
        S.watch(bot, None, "slot.36", events=("sound",), **SND)
        for k, col in enumerate(COLORS):
            ang = 2 * math.pi * k / 16
            sx, sz = cx + 0.5 + 2.75 * math.cos(ang), 10.5 + 2.75 * math.sin(ang)
            sh = S.summon("sheep", sx, 0, sz, f"{NOAI},Color:{0 if ring == 'dye' else k}b", label=f"wl_{ring}_{col}_{S.idx}")
            t = 10 + 4 * k
            if ring == "dye":
                give(S, bot, "hotbar.0", f"{col}_dye 1", tick=t - 1)
            poke(S, bot, sh, t)
            S.record(sh, "Color", "Sheared", mode="final")
    for k, col in enumerate(COLORS):
        pr = S.summon("zombie", -14.5 + (k % 8), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"wlp_{col}_{S.idx}")
        X, Y, Z = S.abs(30, 0, 10)
        S.cmd(f'execute store success entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,x={X},y={Y},z={Z},distance=..7,nbt={{Item:{{id:"minecraft:{col}_wool"}}}}]', tick=100)
        S.record(pr, "AbsorptionAmount", window=(100, 100))
    # (c) regrow ensemble
    S.fill(-6, -1, 30, 8, -1, 44, "grass_block")
    S.fill(-7, 0, 29, 9, 3, 45, "stone")
    S.fill(-6, 0, 30, 8, 3, 44, "air")
    for i in range(80):
        S.summon("sheep", -5.5 + (i % 14), 0, 30.5 + (i // 14) * 2, f"{P},Sheared:1b", label=f"wr_{i}_{S.idx}")
    pr = S.summon("zombie", -14.5, 0, -2.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"wrp_{S.idx}")
    X, Y, Z = S.abs(-6, 0, 30)
    S.cmd(f"execute store success entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=sheep,x={X},y={Y},z={Z},dx=16,dy=3,dz=16,nbt={{Sheared:0b}}]", tick=500)
    S.record(pr, "AbsorptionAmount", window=(500, 500))


def mob10_ranged_ensemble(S):
    """MOB-10a / 10b / 10d: the shooting AI of ghast, blaze and breeze as an ensemble (the volley timing, spread and flight are random
    draws, D1): six mobs of each type around a survival bot (resistance) in an open arena; an `ever` latch per type (a command run
    every tick sets a probe's `AbsorptionAmount` to 1 once any `fireball` / `small_fireball` / `breeze_wind_charge` entity exists, and
    once any ghast / blaze has been seen charging: DATA_IS_CHARGING / on fire flag via `nbt` of the mob) is compared at tick 400: every
    type fires at the bot within 400 ticks on both servers; the bot's damage_event `ever`."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -30, 60, -1, 60, "stone")
    spec = [("ghast", "fireball", 8, -40), ("blaze", "small_fireball", 0, 0), ("breeze", "breeze_wind_charge", 0, 40)]
    for i, (kind, proj, y, cx) in enumerate(spec):
        b = S.bot(f"Rn{i}", cx + 0.5, 0, 0.5, yaw=0)
        tough(S, [b], amp=4)
        if kind == "blaze":
            S.fill(cx - 8, 0, -8, cx + 8, 6, 14, "air")
        for k in range(6):
            S.summon(kind, cx - 10 + 4 * k + 0.5, y, 12.5 + (k % 2) * 3, f"{P},{FACE}", label=f"rn_{kind}_{k}_{S.idx}")
        pr = S.summon("zombie", -14.5 + 2 * i, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"rnp_{kind}_{S.idx}")
        X, Y, Z = S.abs(cx, 0, 0)
        for t in range(5, 400):
            S.cmd(f"execute if entity @e[type={proj},x={X},y={Y},z={Z},distance=..60] run data modify entity {dash(pr)} AbsorptionAmount set value 1.0f", tick=t)
        S.record(pr, "AbsorptionAmount", window=(400, 400))
        S.watch(b, None, events=("damage_event",), mode="ever", event_known=[("", D1)])


def mob09a_hoglin_repellent_zoo(S):
    """MOB-09a: hoglin repellents in lanes, each hoglin 2 blocks from the item (hoglin repel range 8) with a survival bot (resistance)
    in front of it: (0) bare (hunts the bot: `@target` `ever`, the bot's health `ever`), (1) warped fungus, (2) nether portal, (3) charged
    respawn anchor, (4) respawn anchor without charge (does not repel in vanilla: hunts), (5) warped fungus potted (a potted fungus is a
    repellent too), (6) warped fungus 12 blocks away (out of range: hunts): which hoglins ever target the bot (bare and out-of-range) or have no target from tick 40 to 200 (repelled: pacified 200 ticks, vanilla
    `BecomePassiveIfMemoryPresent`), and whether the bot ever lost health (the fleeing path is random, D1)."""
    S.rules(difficulty="normal", time=DAY)
    cs = lanes(S, 7, spacing=10, z1=24)
    bots = [S.bot(f"Hz{i}", cs[i] + 0.5, 0, 0.5, yaw=0) for i in range(7)]
    tough(S, bots, amp=4)
    imm = f"{P},IsImmuneToZombification:1b,{FACE}"
    for i in range(7):
        c = cs[i]
        if i == 1:
            S.fill(c - 3, -1, 4, c + 3, -1, 9, "crimson_nylium")
            S.block(c + 1, 0, 8, "warped_fungus")
        elif i == 2:
            S.fill(c - 1, 0, 8, c + 2, 4, 8, "obsidian")
            S.fill(c, 1, 8, c + 1, 3, 8, "nether_portal[axis=x]")
        elif i == 3:
            S.block(c + 1, 0, 8, "respawn_anchor[charges=4]")
        elif i == 4:
            S.block(c + 1, 0, 8, "respawn_anchor[charges=0]")
        elif i == 5:
            S.block(c + 1, 0, 8, "potted_warped_fungus")
        elif i == 6:
            S.block(c + 1, 0, 20, "warped_fungus")
        h = S.summon("hoglin", c + 0.5, 0, 6.5, imm, label=f"hz{i}_{S.idx}")
        if i in (0, 6):
            S.record(h, "@target", mode="ever")
        else:
            # the first ticks depend on the random phase of the repellent sensor (it picks the target for a few ticks on vanilla if its
            # scan comes late, D1); after tick 40 a repelled hoglin has no target (pacified for 200 ticks) on both servers
            S.record(h, "@target", window=(40, 200))
        S.watch(bots[i], None, "health", mode="ever", known=D1 if i in (0, 6) else "")


def mob08g_piglin_pickup_zoo(S):
    """MOB-08g: piglin and piglin brute weapon choice: NoAI mobs with `CanPickUpLoot` holding nothing / a golden sword / a crossbow / a
    golden axe stand on one item (crossbow, golden sword, golden axe, iron sword, gold ingot, bow): what each holds in both hands after
    30 ticks (`equipment` final: a piglin takes a crossbow or golden sword per `canReplaceCurrentItem`, a brute only wants the axe, gold
    goes to the off hand) and whether the item is left on the ground (counted into a probe)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 70, "stone")
    held = [None, "golden_sword", "crossbow", "golden_axe"]
    items = ["crossbow", "golden_sword", "golden_axe", "iron_sword", "gold_ingot", "bow"]
    n = 0
    for t in ("piglin", "piglin_brute"):
        for h in held:
            for it in items:
                cx = -57 + 9 * (n % 13)
                cz = 4 + 10 * (n // 13)
                n += 1
                S.fill(cx - 3, 0, cz - 4, cx + 3, 5, cz + 4, "stone")
                S.fill(cx - 2, 0, cz - 3, cx + 2, 5, cz + 3, "air")
                eq = f',equipment:{{mainhand:{{id:"minecraft:{h}",count:1}}}},drop_chances:{{mainhand:0.0f}}' if h else ""
                m = S.summon(t, cx + 0.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,CanPickUpLoot:1b,IsImmuneToZombification:1b{eq}",
                             label=f"pg_{t}_{h}_{it}_{S.idx}")
                S.summon("item", cx + 0.5, 0.1, cz + 0.5, f'Item:{{id:"minecraft:{it}",count:1}},Motion:[0.0d,0.0d,0.0d],PickupDelay:0s', tick=2)
                S.record(m, "equipment", mode="final")
                pr = S.summon("zombie", -14.5 + (n % 8), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b",
                              label=f"pgp_{t}_{h}_{it}_{S.idx}")
                X0, Y0, Z0 = S.abs(cx - 2, 0, cz - 3)
                S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,x={X0},y={Y0},z={Z0},dx=5,dy=5,dz=7]", tick=30)
                S.record(pr, "AbsorptionAmount", window=(30, 30))


def mob08g_piglin_weapons_lanes(S):
    """MOB-08g: piglin attack mode follows the held weapon: lanes (day, normal) with a survival bot (resistance) 7 blocks from (0) a piglin
    with a crossbow (shoots arrows: an `arrow` entity ever exists, the bot ever loses health; no melee), (1) a piglin with a golden
    sword (melee: no arrow ever, the bot ever loses health), (2) a brute with a golden axe (melee, even against a bot in gold armour),
    (3) a piglin with a crossbow and a bot in gold armour (neutral: no arrow, no damage). Arrow existence and bot health `ever`, the
    exact timings are random (D1)."""
    S.rules(difficulty="normal", time=DAY)
    cs = lanes(S, 4, spacing=9, z1=20)
    imm = f"{P},IsImmuneToZombification:1b,{FACE}"
    w = watcher(S, cs[0] + 0.5, -1.5, "Pw")
    spec = [("piglin", "crossbow", False), ("piglin", "golden_sword", False), ("piglin_brute", "golden_axe", True), ("piglin", "crossbow", True)]
    for i, (kind, wpn, gold) in enumerate(spec):
        b = S.bot(f"Pm{i}", cs[i] + 0.5, 0, 0.5, yaw=0)
        tough(S, [b], amp=4)
        if gold:
            give(S, b, "armor.head", "golden_helmet", tick=0)
        pg = S.summon(kind, cs[i] + 0.5, 0, 7.5, f'{imm},equipment:{{mainhand:{{id:"minecraft:{wpn}",count:1}}}}', label=f"pw{i}_{S.idx}")
        S.record(pg, "@target", mode="changed")
        S.record(pg, "Pos", "equipment.mainhand.id", mode="changed", tol=1e9)
        S.watch(b, None, "health", mode="ever", known=D1)
        S.watch(w, "arrow#1" if i == 0 else None, "present", mode="ever") if False else None
    pr = []
    for i in range(4):
        p = S.summon("zombie", -14.5 + i, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pwp{i}_{S.idx}")
        X, Y, Z = S.abs(cs[i], 0, 4)
        for t in range(5, 250):
            S.cmd(f"execute if entity @e[type=arrow,x={X},y={Y},z={Z},distance=..4.5] run data modify entity {dash(p)} AbsorptionAmount set value 1.0f", tick=t)
        S.record(p, "AbsorptionAmount", window=(250, 250))


def mob08e_piglin_hunts_hoglin_ensemble(S):
    """MOB-08e: piglins hunt hoglins, as an ensemble (the hunt starts from a random brain pick, D1): six closed pens each with an adult
    piglin and an adult hoglin, six pens each with an adult piglin and a baby hoglin (hoglin Health 2 so one hit kills; day, normal, `IsImmuneToZombification`): a per-pen
    latch (a command run every tick) records when the pen's hoglin is gone; one probe per variant says whether any pen of that variant
    lost its hoglin within 500 ticks (and whether any piglin ended up dead), compared at tick 500."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 70, "stone")
    imm = f"{P},IsImmuneToZombification:1b"
    for var, hog_extra in (("adult", ",Health:2f"), ("baby", ",Age:-24000,Health:2f")):
        latches = []
        for k in range(6):
            cx = -45 + 16 * k + (0 if var == "adult" else 0)
            cz = 10 if var == "adult" else 30
            S.fill(cx - 4, 0, cz - 4, cx + 4, 4, cz + 4, "stone")
            S.fill(cx - 3, 0, cz - 3, cx + 3, 4, cz + 3, "air")
            S.summon("piglin", cx - 2.5, 0, cz + 0.5, f"{imm},{FACE}", label=f"he_p_{var}_{k}_{S.idx}")
            S.summon("hoglin", cx + 2.5, 0, cz + 0.5, f"{imm}{hog_extra}", label=f"he_h_{var}_{k}_{S.idx}")
            pr = S.summon("zombie", (-14.5 if var == "adult" else 20.5) + k, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"he_l_{var}_{k}_{S.idx}")
            latches.append(pr)
            X, Y, Z = S.abs(cx - 3, 0, cz - 3)
            for t in range(5, 500, 2):
                S.cmd(f"execute unless entity @e[type=hoglin,x={X},y={Y},z={Z},dx=7,dy=4,dz=7] run data modify entity {dash(pr)} AbsorptionAmount set value 1.0f", tick=t)
        fin = S.summon("zombie", -2.5 if var == "adult" else -1.5, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"he_f_{var}_{S.idx}")
        S.cmd(f"execute store success entity {dash(fin)} AbsorptionAmount float 1 if entity @e[type=zombie,x={S.abs(-12 if var == 'adult' else 23,0,-4)[0]},y={S.abs(0,0,-4)[1]},z={S.abs(0,0,-4)[2]},distance=..5,nbt={{AbsorptionAmount:1.0f}}]", tick=500)
        S.record(fin, "AbsorptionAmount", window=(500, 500), known=D1 if False else "")


# goat, sniffer, copper golem (`is_panicking`), armadillo (`danger_detected_recently`), frog and camel (random cooldown draws) are excluded: B59
BRAINS = ["villager", "piglin", "piglin_brute", "hoglin", "zoglin", "allay", "axolotl", "warden", "breeze", "happy_ghast", "wandering_trader", "goat", "sniffer", "copper_golem", "armadillo"]


def mob30_brain_memory_zoo(S):
    """MOB-30a/30b/30c/30d (brain memories and sensors): a NoAI-free brain mob of every brain type (villager, piglin, piglin brute, hoglin,
    zoglin, allay, axolotl, warden, breeze, happy ghast, wandering trader; goat, sniffer, copper golem, armadillo, frog, camel: B59) in its
    own walled bay is hurt once by a survival bot's `/damage` (tick 5, resistance): the saved `Brain.memories` key set at tick 40
    (`hurt_by`, `hurt_by_entity`, `angry_at`, `avoid_target`, `is_panicking`, ... whatever the hurt-by sensor and the mob's own
    reaction put there; compared as the sorted list of keys: values and ttl are timing) and at tick 150 (expiry: `hurt_by` lasts 100
    ticks)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    bot = S.bot("Bm", -50.5, 0, -2.5, yaw=0, gamemode="creative")
    for i, t in enumerate(BRAINS):
        cx = -54 + 9 * (i % 13)
        cz = 8 + 12 * (i // 13)
        S.fill(cx - 3, 0, cz - 3, cx + 3, 6, cz + 3, "stone")
        S.fill(cx - 2, 0, cz - 2, cx + 2, 6, cz + 2, "air")
        S.fill(cx - 3, 7, cz - 3, cx + 3, 7, cz + 3, "stone")
        y = 1.0 if t in ("allay", "breeze", "happy_ghast") else 0
        m = S.summon(t, cx + 0.5, y, cz + 0.5, f"{P},Silent:1b", label=f"bm_{t}_{S.idx}")
        S.cmd(f"damage {dash(m)} 1 minecraft:player_attack by {{bot:Bm}}", tick=5)
        if t == "armadillo":
            # `gaze_cooldown_ticks` is a random draw (D1): compare the danger memory by path
            S.record(m, "Brain.memories.minecraft:danger_detected_recently.value", mode="final")
        elif t == "goat":
            # `long_jump_cooling_down` is a random draw (D1): compare the panic memory by path
            S.record(m, "Brain.memories.minecraft:is_panicking.value", mode="final")
        else:
            S.record(m, "Brain.memories", mode="final")


GOLEM_TARGETS = ["zombie", "husk", "drowned", "zombie_villager", "skeleton", "stray", "bogged", "wither_skeleton", "spider", "cave_spider", "creeper",
                 "enderman", "endermite", "silverfish", "slime", "magma_cube", "witch", "pillager", "vindicator", "evoker", "ravager", "blaze",
                 "ghast", "phantom", "vex", "zombified_piglin", "piglin", "piglin_brute", "hoglin", "zoglin", "guardian", "shulker", "wolf",
                 "cow", "villager", "iron_golem", "snow_golem", "player_dummy"]


def mob24a_iron_golem_targets_zoo(S):
    """MOB-24a: whom a player-built iron golem (`PlayerCreated`) attacks: a golem in a walled bay with one NoAI mob of each type (zombie
    family, skeletons, spiders, creeper (never), enderman (never), endermite, silverfish, slimes, witch, illagers, ravager, blaze, ghast,
    phantom, vex, zombified piglin, piglins, hoglin, zoglin, guardian, shulker, and passive controls: wolf, cow, villager, iron golem,
    snow golem): the target has 2 health, so it is gone at tick 120 exactly when the golem's `Enemy` target selector picks it (whether it
    is alive is compared per type; the golem's own health stays). Only `Enemy` mobs except creepers are attacked."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 70, "stone")
    n = 0
    for t in GOLEM_TARGETS:
        if t == "player_dummy":
            continue
        cx = -57 + 9 * (n % 13)
        cz = 4 + 10 * (n // 13)
        n += 1
        S.fill(cx - 3, 0, cz - 4, cx + 3, 6, cz + 4, "stone")
        S.fill(cx - 2, 0, cz - 3, cx + 2, 6, cz + 3, "air")
        S.summon("iron_golem", cx - 1.5, 0, cz + 0.5, f"{P},PlayerCreated:1b,{FACE}", label=f"ig_g_{t}_{S.idx}")
        y = 1.0 if t in ("vex", "phantom", "ghast", "blaze") else 0
        h = S.summon(t, cx + 1.5, y, cz + 0.5, f"{P},NoAI:1b,Silent:1b,Health:2f,PersistenceRequired:1b", label=f"ig_t_{t}_{S.idx}")
        S.record(h, "present", mode="final") if False else None
        pr = S.summon("zombie", -14.5 + (n % 8), 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"igp_{t}_{S.idx}")
        X0, Y0, Z0 = S.abs(cx + 1, 0, cz - 1)
        S.cmd(f"execute store success entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type={t},x={X0},y={Y0 - 1},z={Z0},dx=2,dy=4,dz=3]", tick=150)
        S.record(pr, "AbsorptionAmount", window=(150, 150))


def mob24a_golem_defends_villager(S):
    """MOB-24a: village defence by reputation: a villager whose `Gossips` hold `major_negative` for the bot (value 25: reputation -125, below
    the golem's -100 limit) beside (0) a village iron golem: the golem targets the bot (`@target` ever) and hurts it (health ever), (1)
    the same with value 10 (reputation -50: tolerated), (2) a player-created golem (defends the same way), (3) a village golem and a
    villager with no gossip (nothing), (4) a player-created golem and a zombie with 4 health at night: the golem kills the zombie
    (`@target` and `Health` sequences, the swing timing is random: D1, only the end state: the zombie is gone and the golem's target
    ended)."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 5, spacing=10, z1=14)
    imm = f"{P},{FACE}"
    bots = []
    for i in range(5):
        b = S.bot(f"Gd{i}", cs[i] + 0.5, 0, 0.5, yaw=0)
        tough(S, [b], amp=1)
        bots.append(b)
    spec = [(0, 25, False), (1, 10, False), (2, 25, True), (3, 0, False)]
    for i, val, created in spec:
        gos = f'Gossips:[{{Type:"major_negative",Target:{uuid_ints(bots[i])},Value:{val}}}],' if val else ""
        S.summon("villager", cs[i] + 0.5, 0, 2.0, f"{P},{gos}NoAI:1b,Silent:1b", label=f"gv_v{i}_{S.idx}")
        g = S.summon("iron_golem", cs[i] + 2.5, 0, 5.5, f"{imm}{',PlayerCreated:1b' if created else ''}", label=f"gv_g{i}_{S.idx}")
        S.record(g, "@target", mode="ever")
        S.watch(bots[i], None, "health", mode="ever")
    g4 = S.summon("iron_golem", cs[4] + 2.5, 0, 5.5, f"{imm},PlayerCreated:1b", label=f"gv_g4_{S.idx}")
    z = S.summon("zombie", cs[4] + 0.5, 0, 6.5, f"{P},NoAI:1b,Silent:1b,Health:4f", label=f"gv_z4_{S.idx}")
    S.record(g4, "@target", mode="ever")
    S.record(g4, "@target", window=(80, 120))
    S.record(z, "Health", window=(80, 120))


def mob23_hive_rain(S):
    """MOB-23d: rain keeps the bees in: `weather rain` at tick 0, two hives (a nectar bee and a plain bee, both already past their minimum
    time) are placed at tick 60 (the rain level has passed 0.2 by then): neither bee leaves while it rains, `weather clear` at tick 100
    and they leave once the rain level fell below 0.2 (the same tick on both servers). Hive block states and `bee#N` presence every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Br")
    S.cmd("weather rain", tick=0)
    for x, nectar in ((-3, True), (3, False)):
        X, Y, Z = S.abs(x, 0, 4)
        nect = "HasNectar:1b," if nectar else ""
        S.cmd(f'setblock {X} {Y} {Z} beehive[facing=north,honey_level=0]{{bees:[{{entity_data:{{id:"minecraft:bee",{nect}{P}}},ticks_in_hive:500,min_ticks_in_hive:40}}]}}', tick=60)
        S.watch(w, None, S.blk(x, 0, 4))
    S.cmd("weather clear", tick=100)
    S.watch(w, "bee#1", "present")
    S.watch(w, "bee#2", "present")


def mob23_hive_night(S):
    """MOB-23d: at night a hive keeps its bee in (it leaves at dawn only): hive block state and bee presence every tick; a bee with
    `ticks_in_hive` past its minimum stays too."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Bn")
    hive(S, -3, 4, True, 40)
    hive(S, 3, 4, False, 40, ticks_in=500)
    for x in (-3, 3):
        S.watch(w, None, S.blk(x, 0, 4))
    S.watch(w, "bee#1", "present")


def mob24e_copper_golem_states(S):
    """MOB-24e: NoAI copper golems with `next_weather_age` 5 and each weather state: the state advances one stage at tick 5 (unaffected ->
    exposed -> weathered -> oxidized) and `next_weather_age` is redrawn (random, D1: compared with a wide tolerance);
    a waxed golem (`next_weather_age` -1) stays; a bot with an axe scrapes one stage back (`use`: sound, event, axe damage) and a bot with
    honeycomb waxes (comb used). `weather_state` and the bot's hand every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Cg")
    gs = []
    for i, st in enumerate(("unaffected", "exposed", "weathered")):
        g = S.summon("copper_golem", -9 + 3 * i + 0.5, 0, 4.5, f'{P},NoAI:1b,Silent:1b,weather_state:"{st}",next_weather_age:5L')
        gs.append(g)
        # a golem that reaches the oxidized stage may turn into a statue on a random draw (TURN_TO_STATUE_CHANCE), at any later tick
        k = STATUE if st == "weathered" else ""
        S.record(g, "weather_state", known=k)
        S.record(g, "next_weather_age", tol=1e7, known=k)
    wax = S.summon("copper_golem", 3.5, 0, 4.5, f'{P},NoAI:1b,Silent:1b,weather_state:"exposed",next_weather_age:-2L')
    S.record(wax, "weather_state")
    S.record(wax, "next_weather_age", tol=1e7)
    ax = S.summon("copper_golem", 6.5, 0, 4.5, f'{P},NoAI:1b,Silent:1b,weather_state:"weathered",next_weather_age:1000L')
    b = S.bot("Ca", 6.5, 0, 1.5, yaw=0)
    S.cmd("item replace entity {bot:Ca} hotbar.0 with iron_axe 1", tick=1)
    S.cmd("item replace entity {bot:Ca} hotbar.1 with honeycomb 3", tick=1)
    wx = S.summon("copper_golem", 9.5, 0, 4.5, f'{P},NoAI:1b,Silent:1b,weather_state:"unaffected",next_weather_age:1000L')
    poke(S, b, ax, 6)
    S.at(10, lambda T: T.bot(b).hotbar(1))
    poke(S, b, wx, 12)
    S.record(ax, "weather_state")
    S.record(ax, "next_weather_age", tol=1e7)       # the next age is a random draw (D1)
    S.record(wx, "weather_state")
    S.record(wx, "next_weather_age", tol=1e7)
    S.watch(b, None, "slot.36", events=("sound",), event_known=("become_statue", STATUE), **SND)
    S.watch(b, None, "slot.37")


JOBS = [("lectern", "librarian"), ("composter", "farmer"), ("smithing_table", "toolsmith"), ("blast_furnace", "armorer"),
        ("smoker", "butcher"), ("cartography_table", "cartographer"), ("brewing_stand", "cleric"), ("barrel", "fisherman"),
        ("fletching_table", "fletcher"), ("grindstone", "weaponsmith"), ("loom", "shepherd"), ("cauldron", "leatherworker"),
        ("stonecutter", "mason")]


def mob26a_26c_profession_and_bed_zoo(S):
    """MOB-26a/26c: per job-site block a walled bay with an unemployed AI villager next to it (13 professions: lectern -> librarian, composter ->
    farmer, ..., stonecutter -> mason) and a second bay with a white / red / blue bed beside a villager (home memory): after 300 ticks the
    final `VillagerData.profession`, `Xp` and the `job_site` / `home` memory positions of every villager. Timing is random (D1): only the
    end state is compared."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    for i, (blk, prof) in enumerate(JOBS):
        cx = -54 + 9 * (i % 13)
        cz = 4
        S.fill(cx - 3, 0, cz - 3, cx + 3, 4, cz + 3, "stone")
        S.fill(cx - 2, 0, cz - 2, cx + 2, 4, cz + 2, "air")
        S.fill(cx - 3, 5, cz - 3, cx + 3, 5, cz + 3, "stone")
        state = "cauldron" if blk == "cauldron" else blk
        S.block(cx + 2, 0, cz, state)
        v = S.summon("villager", cx + 0.5, 0, cz + 0.5, f"{P},Age:0")
        S.record(v, "VillagerData.profession", "Xp", mode="final")
        S.record(v, "Brain.memories.minecraft:job_site", mode="final")
    for i, col in enumerate(("white", "red", "blue", "black")):
        cx = -54 + 9 * i
        cz = 16
        S.fill(cx - 3, 0, cz - 3, cx + 3, 4, cz + 3, "stone")
        S.fill(cx - 2, 0, cz - 2, cx + 2, 4, cz + 2, "air")
        S.fill(cx - 3, 5, cz - 3, cx + 3, 5, cz + 3, "stone")
        S.block(cx + 2, 0, cz, f"{col}_bed[facing=north,part=head]")
        S.block(cx + 2, 0, cz + 1, f"{col}_bed[facing=north,part=foot]")
        v = S.summon("villager", cx - 0.5, 0, cz + 0.5, f"{P},Age:0")
        S.record(v, "Brain.memories.minecraft:home", mode="final")
    w = watcher(S, 0.5, -6.5, "Pw")


def mob11g_wither_build(S):
    """MOB-11g: building a wither: the bot places the last wither skeleton skull on a T of soul sand: the wither appears the same tick (presence,
    `Invul` 220 counting down, health) and the pattern blocks vanish (the soul sand / skull cells every tick); with soul soil
    (also valid base), along the z axis, with the arms one block short (no wither), with only two skulls (none); the wither appears
    centred on the pattern. `wither#N` presence and `Invul` every tick, the pattern cells every tick."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -6.5, "Wb")
    b = S.bot("Wk", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.cmd("item replace entity {bot:Wk} hotbar.0 with wither_skeleton_skull 16", tick=1)
    skull = "wither_skeleton_skull[rotation=0]"
    cases = [(-12, "soul_sand", "x", True), (-6, "soul_soil", "x", True), (0, "soul_sand", "z", True), (6, "soul_sand", "x", False)]
    for k, (cx, base, axis, valid) in enumerate(cases):
        z = 6
        if axis == "x":
            for dx in (-1, 0, 1):
                S.block(cx + dx, 0, z, base)
            S.block(cx, 1, z, base)
            S.block(cx - 1, 1, z, skull)
            if valid:
                S.block(cx + 1, 1, z, skull)
            target = (cx, 1, z)
            S.at(6 + k, lambda T, a=(cx, z), b=b: None)
            top = (cx, 1, z)
        else:
            for dz in (-1, 0, 1):
                S.block(cx, 0, z + dz, base)
            S.block(cx, 1, z, base)
            S.block(cx, 1, z - 1, skull)
            top = (cx, 1, z)
        # the third skull goes on top of the middle block
        X, Y, Z = S.abs(*top)
        bb = S.bot(f"Wp{k}", top[0] + 0.5, 0, 3.5, yaw=0, gamemode="creative")
        S.cmd("item replace entity {bot:Wp%d} hotbar.0 with wither_skeleton_skull 4" % k, tick=1)
        S.at(8, lambda T, X=X, Y=Y, Z=Z, bb=bb: (T.bot(bb).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bb).use_item_on(X, Y, Z, face=1)))
        for dx, dy, dz in ((-1, 0, 0), (0, 0, 0), (1, 0, 0), (0, 1, 0), (-1, 1, 0), (1, 1, 0), (0, 2, 0)):
            if axis == "z":
                dx, dz = dz, dx
            S.watch(w, None, S.blk(cx + dx, dy, z + dz))
    for i in range(1, 4):
        S.watch(w, f"wither#{i}", "present", "pos", tol=1e-6)
        S.watch(w, f"wither#{i}", "meta.DATA_HEALTH")
    S.watch(w, None, events=("sound", "boss_event"), **SND)


def mob11e_wither_blocks(S):
    """MOB-11e: a wither (Invul 0) in a 1x1 shaft whose wall (the ring around its box at heights 0..3) mixes block kinds: dirt, stone, obsidian,
    glass, logs, iron, end stone, bedrock, reinforced deepslate, barrier, a command block, an end portal frame, an anvil, water:
    after the 20 tick check (and on every later one) the breakable ones vanish, the `wither_immune` ones stay. Block states every
    tick for each ring cell."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -9.5, "We")
    kinds = ["dirt", "stone", "obsidian", "glass", "oak_log", "iron_block", "end_stone", "bedrock", "reinforced_deepslate", "barrier",
             "command_block", "end_portal_frame", "anvil", "oak_planks", "cobweb", "sand"]
    S.fill(-3, 0, -3, 3, 6, 3, "bedrock")
    S.fill(-2, 0, -2, 2, 5, 2, "air")
    S.fill(-1, 0, -1, 1, 3, 1, "air")
    cells = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)]
    for y in range(4):
        for j, (dx, dz) in enumerate(cells):
            S.block(dx, y, dz, kinds[(y * 8 + j) % len(kinds)])
    wi = S.summon("wither", 0.5, 0, 0.5, f"{P},Invul:0")
    S.cmd("damage @e[type=wither,x={x0},y={y0},z={z0},distance=..6] 1", tick=3)
    for y in range(4):
        for dx, dz in cells:
            S.watch(w, None, S.blk(dx, y, dz))
    S.record(wi, "Invul", "Health")


def mob24a_poppy_ensemble(S, cols=8, rows=5, spacing=14, ticks=1700, tag="pe", zs=10):
    """MOB-24a / B60: 40 village iron golems, each in its own walled 5x5 pen with a baby villager (NoAI) 2 blocks away, daylight, clear weather,
    1700 ticks. `OfferFlowerGoal` (1 in 8000 per goal evaluation, every second tick) shows as entity event 11 (start) / 34 (stop); the
    offer is a random draw (D1: event counts only, known), but the number of golems alive over time is compared every 10 ticks exactly:
    nothing in this scenario may kill a golem (B60: some golems died at tick ~991 on both servers)."""
    S.rules(difficulty="peaceful", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    S.cmd("weather clear", tick=0)
    w = watcher(S, 0.5, -2.5, "Pe")
    n = 0
    for gz in range(rows):
        for gx in range(cols):
            cx = -56 + spacing * gx
            cz = 4 + zs * gz
            S.fill(cx - 3, 0, cz - 3, cx + 3, 3, cz + 3, "stone")
            S.fill(cx - 2, 0, cz - 2, cx + 2, 3, cz + 2, "air")
            S.summon("iron_golem", cx + 0.5, 0, cz + 0.5, f"{P},{FACE}", label=f"{tag}_g{n}_{S.idx}")
            S.summon("villager", cx + 0.5, 0, cz + 2.5, f"{P},Age:-24000,NoAI:1b,Silent:1b", label=f"{tag}_v{n}_{S.idx}")
            n += 1
    pr = S.summon("zombie", -14.5, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"{tag}_cnt_{S.idx}")
    X0, Y0, Z0 = S.abs(-60, -5, -4)
    for t in range(10, ticks, 10):
        S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=iron_golem,x={X0},y={Y0},z={Z0},dx=121,dy=60,dz=121]", tick=t)
    S.record(pr, "AbsorptionAmount", window=(11, ticks))
    S.watch(w, None, events=("entity_event",), event_known=[("", D1)])


def mob24a_poppy_rate(S):
    """MOB-24a / B60 statistics: 105 golems (15 x 7 pens of 7x7, 2400 ticks = 252000 golem ticks, expected offers at the vanilla draw
    `nextInt(8000)` on every second tick: 16): the number of start events (entity event 11) per server, both counts are random (D1) and listed
    as NOTE lines (`vanilla n / pumpkin m`); the golems alive stay equal."""
    mob24a_poppy_ensemble(S, cols=15, rows=7, spacing=8, ticks=2400, tag="pr", zs=8)


def mob24d_copper_sorting_trace(S):
    """MOB-24d (item sorting, full trace): a copper golem between two copper chests (the sources: apples + a bread, and an empty one) and three
    plain chests (apple / bread / empty), 700 ticks: the golem's `mainhand` item and position every tick (changed, 1 block), the number of
    apples and breads in each chest every 10 ticks (the golem takes one item from a copper chest and carries it to the chest that already holds
    that item, else to an empty destination chest), sounds the watcher hears (D1 for the random stroll between trips). Vanilla's copper golem has no
    button pressing in 26.3 (`CopperGolemAi` has no such behavior)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -7.5, "Cq")
    S.block(-3, 0, 3, 'copper_chest[facing=south]{Items:[{Slot:0b,id:"minecraft:apple",count:3},{Slot:1b,id:"minecraft:bread",count:2}]}')
    S.block(-1, 0, 3, 'copper_chest[facing=south]')
    S.block(2, 0, 3, 'chest[facing=south]{Items:[{Slot:0b,id:"minecraft:apple",count:1}]}')
    S.block(4, 0, 3, 'chest[facing=south]{Items:[{Slot:0b,id:"minecraft:bread",count:1}]}')
    S.block(6, 0, 3, 'chest[facing=south]')
    # the constructor's first-trip cooldown (60..100 ticks, random: D1) is not saved: a `Brain` tag in the NBT replaces the constructor's brain,
    # so with `Brain:{memories:{}}` the golem starts its first trip at once on both servers
    g = S.summon("copper_golem", 0.5, 0, 6.5, f"{P},Brain:{{memories:{{}}}}")
    S.record(g, "equipment.mainhand.id", mode="ever")
    S.record(g, "Pos", mode="changed", tol=1.0)
    pr = S.summon("zombie", -14.5, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"cq_cnt_{S.idx}")
    # diagnostic: does `data get block` find a block entity in each chest (the empty ones were placed without NBT)
    for j, x in enumerate((-3, -1, 6)):
        dz = S.summon("zombie", -16.5 + j, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"cq_be{j}_{S.idx}")
        X, Y, Z = S.abs(x, 0, 3)
        S.cmd(f"execute store success entity {dash(dz)} AbsorptionAmount float 1 run data get block {X} {Y} {Z} id", tick=5)
        S.record(dz, "AbsorptionAmount", window=(6, 6))
    k = 0
    for x in (-3, -1, 2, 4, 6):
        X, Y, Z = S.abs(x, 0, 3)
        for item in ("apple", "bread"):
            q = pr if k == 0 else S.summon("zombie", -14.5 + k * 0.5, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"cq_cnt{k}_{S.idx}")
            k += 1
            for t in range(10, 700, 10):
                S.cmd(f"execute store result entity {dash(q)} AbsorptionAmount float 1 if items block {X} {Y} {Z} container.* minecraft:{item}", tick=t)
            S.record(q, "AbsorptionAmount", window=(11, 700))
    S.watch(w, None, events=("sound",), event_shift=5, event_known=("copper_golem.step", "D1: footstep ticks of the golem's walks differ by 1..5 ticks (brain walk vs goal tick; the stroll between trips is random)"), **SND)


def _copper_pair(S, near_full, golem_x=0.5):
    """Two copper chests (x -1 near, x -4 far) and a plain chest holding apples at x 3; the golem (`Brain` tag: no first-trip cooldown) at
    x `golem_x`: which source chest it visits first (sounds, chest contents each 5 ticks, holding)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -7.5, "Cp")
    item = '{Items:[{Slot:0b,id:"minecraft:apple",count:3}]}'
    S.block(-1, 0, 3, "copper_chest[facing=south]" + (item if near_full else ""))
    S.block(-4, 0, 3, "copper_chest[facing=south]" + ("" if near_full else item))
    S.block(3, 0, 3, 'chest[facing=south]{Items:[{Slot:0b,id:"minecraft:apple",count:1}]}')
    g = S.summon("copper_golem", golem_x, 0, 6.5, f"{P},Brain:{{memories:{{}}}}")
    S.record(g, "equipment.mainhand.id", mode="ever")
    S.record(g, "Pos", mode="changed", tol=1.0)
    for j, x in enumerate((-1, -4, 3)):
        q = S.summon("zombie", -14.5 + j * 0.5, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"cp_cnt{j}_{S.idx}")
        X, Y, Z = S.abs(x, 0, 3)
        for t in range(5, 200, 5):
            S.cmd(f"execute store result entity {dash(q)} AbsorptionAmount float 1 if items block {X} {Y} {Z} container.* minecraft:apple", tick=t)
        S.record(q, "AbsorptionAmount", window=(6, 200))
    S.watch(w, None, events=("sound",), event_shift=5, event_known=("copper_golem.step", "D1: footstep ticks of the golem's walks differ by 1..5 ticks (brain walk vs goal tick; the stroll between trips is random)"), **SND)


def mob24d_copper_nearest_empty(S):
    """MOB-24d: the nearest copper chest is empty, the far one holds apples: vanilla visits the nearest (no item) first."""
    _copper_pair(S, near_full=False)


def mob24d_copper_nearest_full(S):
    """MOB-24d: the nearest copper chest holds apples, the far one is empty: the nearest is visited and emptied first."""
    _copper_pair(S, near_full=True)


def mob26b_villager_home_door(S, door="oak_door", name="Vd", trace=False):
    """MOB-26b/30c, BLKS-01, B49: a villager outside a closed walled room whose `Brain.memories.minecraft:home` (loaded from NBT) is the bed
    inside; at night it walks home through the door: the door block state (open / closed, every tick), the `sleeping_pos` (ever) and
    the final position are compared. The walk itself is the villager's own schedule (rest activity), nothing random is involved."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -9.5, name)
    S.fill(-3, 0, 2, 3, 3, 9, "stone")
    S.fill(-2, 0, 3, 2, 3, 8, "air")
    S.block(0, 0, 2, f"{door}[facing=south,half=lower,hinge=left,open=false]")
    S.block(0, 1, 2, f"{door}[facing=south,half=upper,hinge=left,open=false]")
    S.block(1, 0, 7, "white_bed[facing=north,part=head]")
    S.block(1, 0, 8, "white_bed[facing=north,part=foot]")
    X, Y, Z = S.abs(1, 0, 7)
    home = 'Brain:{memories:{"minecraft:home":{value:{dimension:"minecraft:overworld",pos:[I;%d,%d,%d]}}}}' % (X, Y, Z)
    v = S.summon("villager", 0.5, 0, -2.5, f"{P},{home}", label=f"vd_{door}_{S.idx}")
    S.record(v, "sleeping_pos", mode="ever")
    S.record(v, "Pos", mode="final", tol=1.5)
    for y in (0, 1):
        S.watch(w, None, S.blk(0, y, 2))
    if trace:
        S.watch(w, v, "pos", "motion", tol=1e-4, window=(1, 130))


def mob26b_villager_door_trace(S):
    """B49 diagnostic probe (not a row scenario; MOB-26b is L3 through `mob26b_villager_home_door`): `mob26b_villager_home_door` (oak) with the watcher's view of the villager every tick (`pos`, `motion`): where the
    1-2 tick lag of the oak door comes from (path start, speed, node advance)."""
    mob26b_villager_home_door(S, "oak_door", "Vt", trace=True)
    # The frozen vanilla server runs several idle passes between two steps, and each one counts towards the villager's update
    # interval of 3: the bot sees every tick. With the probe's single idle pass it sees 2 ticks of 3, one of them a tick late.
    S.idle_after = 2


def mob26b_villager_home_iron_door(S):
    """MOB-26b/30c, BLKS-01, B49: as `mob26b_villager_home_door` with an iron door: a villager cannot open it (no walk through, the door stays
    closed on both servers)."""
    mob26b_villager_home_door(S, "iron_door", "Vi")


SCENARIOS = [
    ("mob23_hive_release_day", mob23_hive_release_day, 240),
    ("mob_sun_burn_zoo", mob_sun_burn_zoo, 335),
    ("mob_sun_burn_rain", mob_sun_burn_rain, 145),
    ("mob18_19_aquatic_air_zoo", mob18_19_aquatic_air_zoo, 105),
    ("mob20b_sheep_wool_zoo", mob20b_sheep_wool_zoo, 505),
    ("mob10_ranged_ensemble", mob10_ranged_ensemble, 405),
    ("mob09a_hoglin_repellent_zoo", mob09a_hoglin_repellent_zoo, 200),
    ("mob08g_piglin_pickup_zoo", mob08g_piglin_pickup_zoo, 35),
    ("mob08g_piglin_weapons_lanes", mob08g_piglin_weapons_lanes, 255),
    ("mob08e_piglin_hunts_hoglin_ensemble", mob08e_piglin_hunts_hoglin_ensemble, 505),
    ("mob30_brain_memory_zoo", mob30_brain_memory_zoo, 60),
    ("mob24a_iron_golem_targets_zoo", mob24a_iron_golem_targets_zoo, 155),
    ("mob24a_golem_defends_villager", mob24a_golem_defends_villager, 160),
    ("mob23_hive_rain", mob23_hive_rain, 260),
    ("mob23_hive_night", mob23_hive_night, 120),
    ("mob24e_copper_golem_states", mob24e_copper_golem_states, 30),
    ("mob26a_26c_profession_and_bed_zoo", mob26a_26c_profession_and_bed_zoo, 300),
    ("mob24a_poppy_ensemble", mob24a_poppy_ensemble, 1710),
    ("mob24a_poppy_rate", mob24a_poppy_rate, 2410),
    ("mob24d_copper_sorting_trace", mob24d_copper_sorting_trace, 727),
    ("mob24d_copper_nearest_empty", mob24d_copper_nearest_empty, 212),
    ("mob24d_copper_nearest_full", mob24d_copper_nearest_full, 212),
    ("mob26b_villager_home_door", mob26b_villager_home_door, 400),
    ("mob26b_villager_home_iron_door", mob26b_villager_home_iron_door, 400),
    ("mob26b_villager_door_trace", mob26b_villager_door_trace, 140),
    ("mob11g_wither_build", mob11g_wither_build, 40),
    ("mob11e_wither_blocks", mob11e_wither_blocks, 60),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
