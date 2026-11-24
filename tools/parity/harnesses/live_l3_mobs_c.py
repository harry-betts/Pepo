"""Live L3 mob traces, round 6 set C (vanilla 26.3 server vs Pumpkin, bots): one multi-mob scenario per family with the whole catalog scope
of the rows it names. Machinery and conventions as `live_l2_mobs_a.py`; markers cite DEVIATIONS.md ids."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import uuid_ints  # noqa: E402,F401
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, eq, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_c"
AREA = "L3 mob traces set C (round 6): frogs, family scenarios (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
D124 = ("D124: the `leash` key of a mob whose holder entity was just removed disappears in the removal tick on Pumpkin (the holder is a weak "
        "reference), vanilla keeps the holder uuid until the mob's own next `tickLeash` (one tick later); the lead drop and the unleash "
        "(tick 111 vs 110) are compared exact in the knot scenario only by their item count")
SND = dict(event_ignore=("pitch", "seed", "pos", "dist", "options", "speed", "count"))


def probe(S, label, x=-14.5):
    return S.summon("zombie", x, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"{label}_{S.idx}")


def entity18_hanging_support(S):
    """ENTITY-18/MOB-28e: hanging entities' survival rules. Item frame, glow item frame, painting (1x1 variant) and a leash knot each on a stone
    column / fence post with `/summon` at tick 0: (1)-(3) the support block is replaced by air at tick 30, (4) the knot's fence post is
    removed at tick 30, (5) a frame placed on air from the start, (6) a frame whose wall becomes a flower (no solid face) at tick 30,
    (7) a frame whose wall turns into dirt (still a solid support: stays), (8) two frames in the same cell (the second overlaps the
    first and does not survive its check). `HangingEntity.tick` checks `survives` once per 101 ticks counted from the spawn, so the
    unsupported ones leave at tick 101 on both servers: `present` of every entity every tick and, at tick 110, the number of item
    entities dropped (stacks counted)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Hg")
    ents = []

    def column(x, block="stone"):
        S.fill(x, 0, 6, x, 3, 6, block)

    # facing south (Facing 3): the entity sits in front (south, z=7) of the wall at z=6 it hangs on
    xs = [-14, -11, -8, -5, -2, 1, 4, 7]
    for x in xs:
        column(x)
    S.fill(-5, 0, 6, -5, 3, 6, "oak_fence")           # (4) the knot's post replaces the stone wall at x=-5
    S.block(-2, 1, 6, "air")                          # (5) a frame on air: the cell behind it is empty
    S.block(-2, 0, 6, "air")
    f1 = S.summon("item_frame", -14 + 0.5, 1, 7.5, 'Facing:3b,Fixed:0b')
    f2 = S.summon("glow_item_frame", -11 + 0.5, 1, 7.5, 'Facing:3b,Fixed:0b')
    pt = S.summon("painting", -8 + 0.5, 1, 7.5, 'facing:3b,variant:"minecraft:kebab"')
    kn = S.summon("leash_knot", -5 + 0.5, 1, 6.5, "")
    f5 = S.summon("item_frame", -2 + 0.5, 1, 7.5, 'Facing:3b,Fixed:0b')
    f6 = S.summon("item_frame", 1 + 0.5, 1, 7.5, 'Facing:3b,Fixed:0b')
    f7 = S.summon("item_frame", 4 + 0.5, 1, 7.5, 'Facing:3b,Fixed:0b')
    f8a = S.summon("item_frame", 7 + 0.5, 1, 7.5, 'Facing:3b,Fixed:0b')
    f8b = S.summon("item_frame", 7 + 0.5, 1, 7.5, 'Facing:3b,Fixed:0b')
    for i, (x, z) in enumerate(((-14, 6), (-11, 6), (-8, 6))):
        S.cmd(f"setblock {S.abs(x, 1, z)[0]} {S.abs(x, 1, z)[1]} {S.abs(x, 1, z)[2]} air", tick=30)
        S.cmd(f"setblock {S.abs(x, 0, z)[0]} {S.abs(x, 0, z)[1]} {S.abs(x, 0, z)[2]} air", tick=30)
        S.cmd(f"setblock {S.abs(x, 2, z)[0]} {S.abs(x, 2, z)[1]} {S.abs(x, 2, z)[2]} air", tick=30)
    for y in (0, 1, 2, 3):
        X, Y, Z = S.abs(-5, y, 6)
        S.cmd(f"setblock {X} {Y} {Z} air", tick=30)
    X, Y, Z = S.abs(1, 1, 6)
    S.cmd(f"setblock {X} {Y} {Z} poppy", tick=30)
    X, Y, Z = S.abs(4, 1, 6)
    S.cmd(f"setblock {X} {Y} {Z} dirt", tick=30)
    for h in (f1, f2, pt, kn, f5, f6, f7, f8a, f8b):
        S.watch(w, h, "present")
    pr = probe(S, "hg")
    X0, Y0, Z0 = S.abs(-16, 0, 4)
    X1, Y1, Z1 = S.abs(9, 4, 9)
    S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,x={X0},y={Y0},z={Z0},dx={X1 - X0},dy=6,dz={Z1 - Z0}]", tick=110)
    S.record(pr, "AbsorptionAmount", window=(110, 110))


def entity18_hanging_interact(S):
    """ENTITY-18/MOB-28e: interaction with hanging entities by a survival bot holding a diamond (reach 3 blocks, wall of stone behind them): (a) an
    empty item frame: right-click puts the diamond in (`Item`, item removed from the hand), right-click again rotates it (`ItemRotation`
    1, 2, ...), a hit takes the diamond out (drop), the next hit breaks the frame (drop); (b) a `Fixed` frame ignores both; (c) an
    `Invisible` frame holds an item the same way; (d) a painting: a hit breaks it (drop); (e) a glow frame behaves like (a). The frame
    and painting entities' NBT keys (`Item`, `ItemRotation`, `Fixed`, `Invisible`, `Facing`) and `present` every tick, the bot's hand
    (`slot.36` = hotbar 0), and the number of item entities dropped at the end."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    xs = [-12, -8, -4, 0, 4, 8]
    S.fill(-14, 0, 6, 10, 3, 6, "stone")
    kinds = [("item_frame", "Facing:3b"), ("item_frame", "Facing:3b,Fixed:1b"), ("item_frame", "Facing:3b,Invisible:1b"),
             ("painting", 'facing:3b,variant:"minecraft:kebab"'), ("glow_item_frame", "Facing:3b"), ("item_frame", "Facing:3b")]
    for i, (x, (kind, nbt)) in enumerate(zip(xs, kinds)):
        b = S.bot(f"I{i}", x + 0.5, 0, 4.5, yaw=180)
        S.cmd("item replace entity {bot:%s} hotbar.0 with diamond 3" % bn(S, b), tick=1)
        S.cmd("effect give {bot:%s} resistance 3000 4 true" % bn(S, b), tick=1)
        f = S.summon(kind, x + 0.5, 1, 7.5, nbt)
        fields = ["facing", "variant"] if kind == "painting" else ["Item", "ItemRotation", "Fixed", "Invisible", "Facing"]
        S.record(f, *fields)
        S.watch(b, None, "slot.36", mode="tick")
        for t, act in ((6, "poke"), (10, "poke"), (14, "poke"), (20, "hit"), (24, "hit"), (30, "hit")):
            if i == 5 and act == "poke":
                continue          # (f) a bot that only hits: the empty frame breaks on the first hit
            (poke if act == "poke" else hit)(S, b, f, t)
    pr = probe(S, "hi")
    X0, Y0, Z0 = S.abs(-16, 0, 4)
    X1, Y1, Z1 = S.abs(12, 4, 9)
    S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,x={X0},y={Y0},z={Z0},dx={X1 - X0},dy=6,dz={Z1 - Z0}]", tick=60)
    S.record(pr, "AbsorptionAmount", window=(60, 60))


def entity18_hanging_place(S):
    """ENTITY-18/MOB-28e: placing hanging entities with the item. A survival bot per case right-clicks with an item frame: (a) a stone wall
    (south face: frame faces south), (b) the floor (frame facing up), (c) a ceiling (facing down), (d) a poppy (not a solid support:
    nothing is placed), (e) the side of a repeater (placed), (f) a wall cell already holding a glow item frame (overlap: nothing is
    placed), a glow item frame item on a wall (g) and a painting item on a 4x4 stone wall (h; the variant is a random draw among
    the ones that fit, D1: only presence and facing are compared). `present`, `pos`, `yaw`, `pitch` of each placed entity from the
    spawn on, and the bot's hand (`slot.36`) every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Hp")
    S.fill(-16, 0, 6, 12, 3, 6, "stone")
    S.block(-6, 3, 3, "stone")           # (c) the ceiling cell above the click
    S.block(-3, 1, 6, "poppy")           # (d)
    S.block(0, 1, 6, "repeater[facing=north]")   # (e): a repeater in front of the wall at z=6 (sits at the wall cell itself)
    glow = S.summon("glow_item_frame", 4.5, 1, 7.5, "Facing:3b")      # (f)
    cases = [(-12, "item_frame", 1, 6, 3), (-9, "item_frame", -1, 3, 1), (-6, "item_frame", 3, 3, 0),
             (-3, "item_frame", 1, 6, 3), (0, "item_frame", 1, 6, 3), (4, "item_frame", 1, 6, 3),
             (8, "glow_item_frame", 1, 6, 3), (-14, "painting", 1, 6, 3)]
    for i, (x, item, y, z, face) in enumerate(cases):
        b = S.bot(f"P{i}", x + 0.5, 0, 4.5 if z == 6 else 1.5, yaw=0)
        S.cmd("item replace entity {bot:%s} hotbar.0 with %s 4" % (bn(S, b), item), tick=1)
        S.cmd("effect give {bot:%s} resistance 3000 4 true" % bn(S, b), tick=1)
        X, Y, Z = S.abs(x, y, z)
        S.at(5 + 4 * i, lambda T, X=X, Y=Y, Z=Z, face=face, b=b: (T.bot(b).look_at(X + 0.5, Y + 0.5, Z + 0.5),
                                                                  T.bot(b).use_item_on(X, Y, Z, face=face)))
        S.watch(b, None, "slot.36", mode="tick")
    for label in ("item_frame#1", "item_frame#2", "item_frame#3", "item_frame#4", "glow_item_frame#2"):
        S.watch(w, label, "present", "pos", "yaw", "pitch", tol=1e-6)
    S.watch(w, "painting#1", "present", "yaw", "pitch", tol=1e-6)
    S.watch(w, "painting#1", "pos", tol=1e-6, known="D1: the painting variant is a random pick among the ones that fit (`Painting.placeFromPaintingItem`), its size sets the centre position")
    S.watch(w, "glow_item_frame#1", "present")
    S.watch(w, "item_frame#5", "present")


def entity18_leash_knot(S):
    """ENTITY-18/MOB-28d: leash knots. A survival bot with leads right-clicks a NoAI cow (the cow is leashed to the bot: `leash` key), then right-clicks
    a fence post (`LeadItem.useOn`: a leash knot entity appears at the post and the cow is leashed to it), later the knot's fence is
    removed (the knot goes on its 101 tick check; the cow's leash breaks and drops a lead). `present` / `pos` of the knot from
    its spawn, the cow's `leash` and `Pos` every tick, the number of lead items dropped at the end."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Lk")
    b = S.bot("Ln", 0.5, 0, 2.5, yaw=0)
    S.cmd("item replace entity {bot:%s} hotbar.0 with lead 4" % bn(S, b), tick=1)
    S.cmd("effect give {bot:%s} resistance 3000 4 true" % bn(S, b), tick=1)
    S.block(3, 0, 5, "oak_fence")
    S.block(3, 1, 5, "oak_fence")
    cow = S.summon("cow", 1.5, 0, 3.5, f"{P},NoAI:1b,Silent:1b,Rotation:[0f,0f]")
    poke(S, b, cow, 5)
    X, Y, Z = S.abs(3, 0, 5)
    S.at(10, lambda T: (T.bot(b).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(b).use_item_on(X, Y, Z, face=1)))
    TX, TY, TZ = S.abs(0, 0, -4)
    S.cmd("tp {bot:%s} %d.5 %d %d.5" % (bn(S, b), TX, TY, TZ), tick=20)   # the bot leaves: it must not pick the dropped lead up
    S.record(cow, "Pos")
    S.record(cow, "leash", known=D124)
    S.watch(w, "leash_knot#1", "present", "pos", tol=1e-6)
    S.watch(b, None, "slot.36", mode="tick")
    S.cmd(f"setblock {X} {Y} {Z} air", tick=40)
    S.cmd(f"setblock {X} {Y + 1} {Z} air", tick=40)
    pr = probe(S, "lk")
    X0, Y0, Z0 = S.abs(-4, 0, 0)
    S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=item,x={X0},y={Y0},z={Z0},dx=10,dy=4,dz=8]", tick=125)
    S.record(pr, "AbsorptionAmount", window=(125, 125))


BREEDERS = ["cow", "sheep", "pig", "chicken", "horse", "donkey", "llama", "rabbit", "cat", "fox", "goat", "camel",
            "mooshroom", "armadillo", "sniffer", "ocelot", "mule", "trader_llama"]
D_BREED = "D1: the breed tick is random (goal delay / `AnimalMakeLove` `60 + nextInt(50)`), so the parents' breeding cooldown `Age` differs by up to 110"


def entity07_breeding_zoo(S):
    """ENTITY-07 / MOB-20..25 breeding: one 7x7 walled pen per breedable type, two adults in love (`InLove:600`, `Age:0`) 2 blocks apart.
    After 400 ticks (all pairs have met and bred on both servers): both parents' `InLove` (0), the parents' `Age` (the 6000 tick
    breeding cooldown minus the random breed time, tolerance 120, D1) and the number of living entities of the type inside the pen
    (3: the baby), counted by a command into a probe."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 40, "stone")
    w = watcher(S, 0.5, -6.5, "Bz")
    for i, t in enumerate(BREEDERS):
        cx = -54 + 9 * (i % 13)
        cz = 2 + 10 * (i // 13)
        S.fill(cx - 3, 0, cz - 3, cx + 3, 7, cz + 3, "stone")
        S.fill(cx - 2, 0, cz - 2, cx + 2, 6, cz + 2, "air")
        extra = ",Tame:1b" if t in ("horse", "donkey", "mule", "llama", "trader_llama", "camel") else ""
        a = S.summon(t, cx - 1 + 0.5, 0, cz + 0.5, f"{P},InLove:600,Age:0{extra}")
        b = S.summon(t, cx + 1 + 0.5, 0, cz + 0.5, f"{P},InLove:600,Age:0{extra}")
        for h in (a, b):
            S.record(h, "InLove", mode="final")
            S.record(h, "Age", mode="final", tol=120)
        pr = probe(S, f"bz{i}", x=-14.5 + (i % 8))
        X0, Y0, Z0 = S.abs(cx - 3, 0, cz - 3)
        S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=minecraft:{t},x={X0},y={Y0},z={Z0},dx=6,dy=2,dz=6]", tick=399)
        S.record(pr, "AbsorptionAmount", window=(399, 399))


FEED = [("cow", "wheat"), ("sheep", "wheat"), ("pig", "carrot"), ("chicken", "wheat_seeds"), ("rabbit", "carrot"), 
        ("fox", "sweet_berries"), ("goat", "wheat"), ("camel", "cactus"), ("mooshroom", "wheat"), ("armadillo", "spider_eye"),
        ("llama", "hay_block"), ("donkey", "golden_carrot"), ("sniffer", "torchflower_seeds")]


def entity07_feeding_zoo(S):
    """ENTITY-07 feeding: per type a survival bot with the type's breeding food right-clicks a NoAI adult (love mode: `InLove` 600
    counting down, one item used: hand count, hearts / sound events) and a NoAI baby (`Age` -24000 grows by 10 percent of the
    remaining time, one item used, particles) 4 ticks later; a second click on the adult in love does nothing. `InLove`, `Age`,
    `ForcedAge`, the bot's hand and the entity events / sounds (position and pitch ignored) every tick."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 40, "stone")
    for i, (t, food) in enumerate(FEED):
        cx = -54 + 9 * (i % 13)
        cz = 2 + 10 * (i // 13)
        b = S.bot(f"F{i}", cx + 0.5, 0, cz - 2.5, yaw=0, gamemode="survival")
        S.cmd("item replace entity {bot:%s} hotbar.0 with %s 8" % (bn(S, b), food), tick=1)
        S.cmd("effect give {bot:%s} resistance 3000 4 true" % bn(S, b), tick=1)
        ex = ",Tame:1b" if t in ("donkey", "llama", "camel") else ""
        a = S.summon(t, cx + 0.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,Age:0{ex}")
        c = S.summon(t, cx + 1.5, 0, cz + 0.5, f"{P},NoAI:1b,Silent:1b,Age:-24000{ex}")
        for t0, h in ((5, a), (9, c), (13, a)):
            poke(S, b, h, t0)
        S.record(a, "InLove", "Age")
        S.record(c, "InLove", "Age", "ForcedAge")
        S.watch(b, None, "slot.36", mode="tick", events=("entity_event", "sound"), event_ignore=("pitch", "seed", "pos", "dist", "options", "speed", "count"))


PASSIVE = [("cow", "wheat"), ("sheep", "wheat"), ("pig", "carrot"), ("chicken", "wheat_seeds"), ("rabbit", "carrot"), ("mooshroom", "wheat"), ("llama", "hay_block"), ("camel", "cactus"), ("armadillo", "spider_eye")]


def entity07_passive_ai(S):
    """ENTITY-07 passive behaviour (panic, tempt, follow parent), headline outcomes of random walks: per type in an open pen (no roof, 15x15):
    (a) an adult hurt by 1 damage (`damage ... generic`) runs away: its position `changed` by more than 3 blocks within 60 ticks, (b) an adult 6 blocks from a creative bot holding the breeding food walks towards it (position changed
    by more than 1.5), (c) a baby whose (NoAI) adult is teleported 8 blocks
    away walks towards it (position changed by more than 1.5)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -4, 60, -1, 60, "stone")
    for i, (t, food) in enumerate(PASSIVE):
        cx = -54 + 12 * (i % 10)
        cz = 6
        S.fill(cx - 6, 0, cz - 6, cx - 6, 3, cz + 6, "stone")
        S.fill(cx + 6, 0, cz - 6, cx + 6, 3, cz + 6, "stone")
        S.fill(cx - 6, 0, cz - 6, cx + 6, 3, cz - 6, "stone")
        S.fill(cx - 6, 0, cz + 6, cx + 6, 3, cz + 6, "stone")
        ex = ",Tame:1b,Temper:100" if t in ("llama", "camel") else ""
        b = S.bot(f"T{i}", cx + 0.5, 0, cz - 4.5, yaw=0, gamemode="creative")
        S.cmd("item replace entity {bot:%s} hotbar.0 with %s 8" % (bn(S, b), food), tick=1)
        panic = S.summon(t, cx - 3.5, 0, cz + 3.5, f"{P},Age:0{ex}")
        tempt = S.summon(t, cx + 3.5, 0, cz + 1.5, f"{P},Age:0{ex}")
        S.cmd(f"damage {dash(panic)} 1 minecraft:generic", tick=5)
        S.record(panic, "Pos", mode="changed", tol=3.0)
        S.record(tempt, "Pos", mode="changed", tol=1.5)
        adult = S.summon(t, cx - 3.5, 0, cz - 0.5, f"{P},Age:0,NoAI:1b{ex}")
        baby = S.summon(t, cx - 3.5, 0, cz - 1.5, f"{P},Age:-24000{ex}")
        TX, TY, TZ = S.abs(cx + 4, 0, cz - 0.5)
        S.cmd(f"tp {dash(adult)} {TX}.5 {TY} {TZ}.5", tick=5)
        S.record(baby, "Pos", mode="changed", tol=1.5)
        pr = probe(S, f"ps{i}", x=-14.5 + (i % 8))
        X0, Y0, Z0 = S.abs(cx - 6, 0, cz - 6)
        S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 if entity @e[type=minecraft:{t},x={X0},y={Y0},z={Z0},dx=12,dy=3,dz=12,distance=..40]", tick=79)
        S.record(pr, "AbsorptionAmount", window=(79, 79))


SCENARIOS = [
    ("entity18_hanging_support", entity18_hanging_support, 125),
    ("entity18_hanging_interact", entity18_hanging_interact, 65),
    ("entity18_hanging_place", entity18_hanging_place, 60),
    ("entity18_leash_knot", entity18_leash_knot, 130),
    ("entity07_breeding_zoo", entity07_breeding_zoo, 400),
    ("entity07_feeding_zoo", entity07_feeding_zoo, 40),
    ("entity07_passive_ai", entity07_passive_ai, 80),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
