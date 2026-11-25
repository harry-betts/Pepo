"""Live L3 block scenarios 2 (vanilla 26.3 vs Pumpkin, bot): BLKS-02i player use of buttons and levers."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_blocks2 as B  # noqa: E402

NAME = "live_l3_blks2"
AREA = "L3 buttons and levers used by a player (live, bot)"

RULES = B.RULES
use_on, floor = B.use_on, B.floor


def blks02i_use_matrix(S):
    """BLKS-02i: a bot right-clicks, one after another (3 ticks apart): lever on the floor, on a wall and on a ceiling (each toggled on, then
    the floor lever again to toggle it off), stone / oak / polished blackstone / crimson / bamboo buttons (floor, wall, ceiling faces; the stone
    and blackstone buttons release after 20 ticks, wooden ones after 30), a button clicked again while pressed (no new schedule), and an
    adjacent redstone lamp on each lever. Block state of every block and the lamps every tick, the sounds (pitch ignored) as events."""
    S.rules(**RULES)
    floor(S)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Bu", 0.5, 0, 0.5)
    xs = {}
    cells = [
        ("lever_floor", "lever[face=floor,facing=north,powered=false]", (-4, 0, 3)),
        ("lever_wall", "lever[face=wall,facing=south,powered=false]", (-3, 0, 4)),
        ("lever_ceiling", "lever[face=ceiling,facing=east,powered=false]", (-2, 1, 3)),
        ("stone_button", "stone_button[face=floor,facing=north,powered=false]", (0, 0, 3)),
        ("oak_button", "oak_button[face=floor,facing=north,powered=false]", (1, 0, 3)),
        ("blackstone_button", "polished_blackstone_button[face=wall,facing=south,powered=false]", (2, 0, 4)),
        ("crimson_button", "crimson_button[face=ceiling,facing=north,powered=false]", (3, 1, 3)),
        ("bamboo_button", "bamboo_button[face=floor,facing=north,powered=false]", (4, 0, 3)),
    ]
    S.block(-2, 2, 3, "stone")
    S.block(2, 0, 3, "stone")
    S.block(3, 2, 3, "stone")
    S.block(-4, 0, 4, "redstone_lamp")
    S.block(-3, 0, 3, "redstone_lamp")
    S.block(-3, 1, 3, "redstone_lamp")
    for name, st, (x, y, z) in cells:
        S.block(x, y, z, st)
        S.watch(bot, None, S.blk(x, y, z))
    for p in ((-4, 0, 4), (-3, 0, 3), (-3, 1, 3)):
        S.watch(bot, None, S.blk(*p))
    t = 3
    order = [c for c in cells] + [cells[0], cells[3]]
    for name, st, (x, y, z) in order:
        face = 1 if "floor" in st else 3 if "wall" in st else 0
        X, Y, Z = S.abs(x, y, z)
        S.at(t, lambda T, X=X, Y=Y, Z=Z, f=face: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, f)))
        t += 3
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed", "pos"), event_shift=1)


SCENARIOS = [
    ("blks02i_use_matrix", blks02i_use_matrix, 80),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
