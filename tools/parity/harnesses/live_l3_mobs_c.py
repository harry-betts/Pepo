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
SND = dict(event_ignore=("pitch", "seed", "pos", "dist", "options", "speed"))


def probe(S, label, x=-14.5):
    return S.summon("zombie", x, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"{label}_{S.idx}")


def entity18_hanging_support(S):
    """ENTITY-18: hanging entities' survival rules. Item frame, glow item frame, painting (1x1 variant) and a leash knot each on a stone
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
    """ENTITY-18: interaction with hanging entities by a survival bot holding a diamond (reach 3 blocks, wall of stone behind them): (a) an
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


SCENARIOS = [
    ("entity18_hanging_support", entity18_hanging_support, 125),
    ("entity18_hanging_interact", entity18_hanging_interact, 65),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
