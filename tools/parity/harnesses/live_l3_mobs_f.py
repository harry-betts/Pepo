"""Live L3 mob traces, set F (round 8): golem building (vanilla 26.3 server vs Pumpkin, bots). Machinery and conventions as
`live_l2_mobs_a.py`; markers cite DEVIATIONS.md ids."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_f"
AREA = "L3 mob traces set F (round 8): golem building (live, bot)"

T_PLACE = 6


def _golem_probe(S, kind, sx, sy, sz, label, win=(T_PLACE, T_PLACE + 3)):
    """The golem built on the cell (sx, sy, sz) (relative block position of its spawn cell): spawn position, rotation, flags, health on
    the first ticks (a copper golem's rotation is not compared: its AI turns the head toward the chest one or two ticks later)."""
    X, Y, Z = S.abs(sx, sy, sz)
    h = S.select("@e[type=%s,x=%d.5,y=%d.0,z=%d.5,distance=..1.5,sort=nearest,limit=1]" % (kind, X, Y, Z), label)
    S.record(h, "Pos", "PlayerCreated", "Pumpkin", "Health", "weather_state", window=win)
    if kind != "copper_golem":
        S.record(h, "Rotation", window=win)
    return h


def mob26e_golem_build_zoo(S):
    """MOB-26e, MOB-24b, MOB-24c: golem building in 14 settings, 4 blocks apart along x (the golem shape is a vanilla `BlockPattern`: any
    orientation, 6 `forwards` x 4 `up` directions): (0) iron golem T with the arms along x and a carved pumpkin placed by a bot, (1) the
    arms along z, (2) a jack o'lantern head, (3) a golem lying on its side (body along x, pumpkin placed with `setblock`), (4) upside down,
    (5) only one arm (no golem), (6) snow golem (two snow blocks, carved pumpkin by a bot), (7) snow golem with a jack o'lantern, (8) one snow
    block (nothing), (9) a plain pumpkin on a complete iron T (nothing), (10) copper golem (copper block under a carved pumpkin: the block
    becomes a copper chest), (11) the same on a waxed weathered copper block with a jack o'lantern facing east, (12) a snow golem lying
    along x, (13) a dispenser holding a carved pumpkin facing the empty head cell of a complete body (the dispenser places it and the golem
    appears), (14) the same dispenser without a body (the pumpkin is dispensed as an item, nothing is built). Compared: every pattern cell
    as the watcher sees it each tick, the golem's `Pos`, `Rotation`, `PlayerCreated`, `Pumpkin`, `Health` and `weather_state` for the
    first ticks."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -10, 40, -1, 16, "stone")
    w = watcher(S, 0.5, -8.5, "Gb")
    xs = [-36 + 4 * i for i in range(15)]
    Z = 6
    watched = set()

    def watch_cells(cells):
        for c in cells:
            if c not in watched:
                watched.add(c)
                S.watch(w, None, S.blk(*c))

    def iron_t(x, axis="x", head=None, drop_arm=False):
        S.block(x, 0, Z, "iron_block")
        S.block(x, 1, Z, "iron_block")
        arms = [(x - 1, 1, Z), (x + 1, 1, Z)] if axis == "x" else [(x, 1, Z - 1), (x, 1, Z + 1)]
        if drop_arm:
            arms = arms[:1]
        for a in arms:
            S.block(*a, "iron_block")
        cells = [(x, 0, Z), (x, 1, Z), (x, 2, Z)] + [(x + dx, y, Z + dz) for dx in (-1, 0, 1) for dz in (-1, 0, 1) for y in (0, 1, 2)
                                                  if (dx, dz) != (0, 0) and (dx == 0 or dz == 0)]
        watch_cells(cells)

    bots = {}

    def bot_for(x, label):
        b = S.bot(label, x + 0.5, 0, Z - 2.5, yaw=0, gamemode="creative")
        bots[x] = b
        return b

    def place_by_bot(x, item, label, tick=T_PLACE):
        b = bot_for(x, label)
        give(S, b, "hotbar.0", item)
        X, Y, Zz = S.abs(x, 1, Z)
        S.at(tick, lambda T, b=b, X=X, Y=Y, Zz=Zz: (T.bot(b).look_at(X + 0.5, Y + 1.0, Zz + 0.5), T.bot(b).use_item_on(X, Y, Zz, face=1)))

    # (0) iron golem, arms along x, carved pumpkin by a bot
    x = xs[0]
    iron_t(x)
    place_by_bot(x, "carved_pumpkin", "G0")
    _golem_probe(S, "iron_golem", x, 0, Z, "ig0")
    # (1) arms along z
    x = xs[1]
    iron_t(x, axis="z")
    place_by_bot(x, "carved_pumpkin", "G1")
    _golem_probe(S, "iron_golem", x, 0, Z, "ig1")
    # (2) jack o'lantern head
    x = xs[2]
    iron_t(x)
    place_by_bot(x, "jack_o_lantern", "G2")
    _golem_probe(S, "iron_golem", x, 0, Z, "ig2")
    # (3) lying on its side: head at (x+1, 2, Z), body along -x, arms vertical at x
    x = xs[3]
    S.block(x, 2, Z, "iron_block")
    S.block(x - 1, 2, Z, "iron_block")
    S.block(x, 1, Z, "iron_block")
    S.block(x, 3, Z, "iron_block")
    S.cmd("setblock %d %d %d carved_pumpkin" % S.abs(x + 1, 2, Z), tick=T_PLACE)
    watch_cells([(x + dx, y, Z) for dx in (-1, 0, 1) for y in (1, 2, 3)])
    _golem_probe(S, "iron_golem", x - 1, 2, Z, "ig3")
    # (4) upside down: head at (x, 0, Z), body above
    x = xs[4]
    for a in [(x, 1, Z), (x, 2, Z), (x - 1, 1, Z), (x + 1, 1, Z)]:
        S.block(*a, "iron_block")
    S.cmd("setblock %d %d %d carved_pumpkin[facing=south]" % S.abs(x, 0, Z), tick=T_PLACE)
    watch_cells([(x + dx, y, Z) for dx in (-1, 0, 1) for y in (0, 1, 2)])
    _golem_probe(S, "iron_golem", x, 2, Z, "ig4")
    # (5) only one arm: nothing
    x = xs[5]
    iron_t(x, drop_arm=True)
    S.cmd("setblock %d %d %d carved_pumpkin" % S.abs(x, 2, Z), tick=T_PLACE)
    _golem_probe(S, "iron_golem", x, 0, Z, "ig5")
    # (6) snow golem by a bot
    x = xs[6]
    S.block(x, 0, Z, "snow_block")
    S.block(x, 1, Z, "snow_block")
    watch_cells([(x, 0, Z), (x, 1, Z), (x, 2, Z)])
    place_by_bot(x, "carved_pumpkin", "G6")
    _golem_probe(S, "snow_golem", x, 0, Z, "sg6")
    # (7) snow golem with a jack o'lantern
    x = xs[7]
    S.block(x, 0, Z, "snow_block")
    S.block(x, 1, Z, "snow_block")
    watch_cells([(x, 0, Z), (x, 1, Z), (x, 2, Z)])
    place_by_bot(x, "jack_o_lantern", "G7")
    _golem_probe(S, "snow_golem", x, 0, Z, "sg7")
    # (8) one snow block only: nothing
    x = xs[8]
    S.block(x, 0, Z, "snow_block")
    S.cmd("setblock %d %d %d carved_pumpkin" % S.abs(x, 1, Z), tick=T_PLACE)
    watch_cells([(x, 0, Z), (x, 1, Z)])
    _golem_probe(S, "snow_golem", x, 0, Z, "sg8")
    # (9) a plain pumpkin on a complete iron T: nothing
    x = xs[9]
    iron_t(x)
    S.cmd("setblock %d %d %d pumpkin" % S.abs(x, 2, Z), tick=T_PLACE)
    _golem_probe(S, "iron_golem", x, 0, Z, "ig9")
    # (10) copper golem
    x = xs[10]
    S.block(x, 0, Z, "copper_block")
    S.cmd("setblock %d %d %d carved_pumpkin[facing=west]" % S.abs(x, 1, Z), tick=T_PLACE)
    watch_cells([(x, 0, Z), (x, 1, Z)])
    _golem_probe(S, "copper_golem", x, 1, Z, "cg10")
    # (11) waxed weathered copper, jack o'lantern facing east
    x = xs[11]
    S.block(x, 0, Z, "waxed_weathered_copper")
    S.cmd("setblock %d %d %d jack_o_lantern[facing=east]" % S.abs(x, 1, Z), tick=T_PLACE)
    watch_cells([(x, 0, Z), (x, 1, Z)])
    _golem_probe(S, "copper_golem", x, 1, Z, "cg11")
    # (12) snow golem lying along x (head at x+1)
    x = xs[12]
    S.block(x - 1, 1, Z, "snow_block")
    S.block(x, 1, Z, "snow_block")
    S.cmd("setblock %d %d %d carved_pumpkin" % S.abs(x + 1, 1, Z), tick=T_PLACE)
    watch_cells([(x - 1, 1, Z), (x, 1, Z), (x + 1, 1, Z)])
    _golem_probe(S, "snow_golem", x - 1, 1, Z, "sg12")
    # (13) dispenser above the empty head cell of a complete body
    x = xs[13]
    iron_t(x)
    S.block(x, 3, Z, 'dispenser[facing=down]{Items:[{Slot:0b,id:"minecraft:carved_pumpkin",count:1}]}')
    S.block(x + 1, 3, Z, "air")
    S.cmd("setblock %d %d %d redstone_block" % S.abs(x + 1, 3, Z), tick=T_PLACE)
    watch_cells([(x, 2, Z), (x, 3, Z), (x + 1, 3, Z)])
    _golem_probe(S, "iron_golem", x, 0, Z, "ig13", win=(T_PLACE, T_PLACE + 8))
    # (14) the same dispenser with no body below
    x = xs[14]
    S.block(x, 3, Z, 'dispenser[facing=down]{Items:[{Slot:0b,id:"minecraft:carved_pumpkin",count:1}]}')
    S.cmd("setblock %d %d %d redstone_block" % S.abs(x + 1, 3, Z), tick=T_PLACE)
    watch_cells([(x, 2, Z), (x, 3, Z), (x + 1, 3, Z), (x, 0, Z), (x, 1, Z)])
    _golem_probe(S, "iron_golem", x, 0, Z, "ig14")


SCENARIOS = [
    ("mob26e_golem_build_zoo", mob26e_golem_build_zoo, 40),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
