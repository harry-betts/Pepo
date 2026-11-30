"""Live L3 traces for WORLD-10 / E2EX-04 (B19): `PortalForcer` destination creation in a Nether with obstacles (vanilla 26.3 server vs
Pumpkin, bots and NoAI mobs).

`live_l3_dimn.dimn01_destination_search` covers the search radius (old portal inside / outside 16 blocks) over a flat arena. Here the
arena is flat stone with *terrain in the way* so `PortalForcer.createPortal` has to pick another spot than the destination column: a lava
lake, a lowered roof, a floor hole (void), and a field of pillars. In each, a NoAI pig stands in an overworld portal whose 8x scaled
destination is the arena centre. Compared per scenario: the pig's final `Pos` (where the new portal put it) and a count (`fill ... glass replace`, which changes and so counts every match) of nether portal
and obsidian blocks in the 17x17x10 window around the destination (what was built and where, as four quadrant counts for each block)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
import l2_dimn as D  # noqa: E402
import live_l3_dimn as DM  # noqa: E402

NAME = "live_l3_world2"
AREA = "L3 world traces: PortalForcer destination creation with obstacles (live, bot)"

RULES = dict(difficulty="normal", time=18201, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
NETHER = D.NETHER
U = DM.U


def _setup(S, terrain):
    S.rules(**RULES)
    S.near_any = True
    S.extent = (-32, -32, 32, 32)
    S.bot("Wp", -7.5, 0, -7.5)
    nx, nz = int(round((S.ox + 0.5) / 8)), int(round((S.oz + 4.5) / 8))
    DM.wide_nether_arena(S, nx - 24, nz - 24, nx + 24, nz + 24)
    S.fill(-1, 0, 4, 2, 4, 4, "obsidian")
    S.fill(0, 1, 4, 1, 3, 4, "nether_portal[axis=x]")
    for c in terrain(nx, nz):
        S.cmd(NETHER + c, tick=10)
    pig = S.summon("pig", 0.5, 1.0, 4.5, NOAI, tick=12)
    S.record(pig, "Pos", mode="final", tol=0.05)
    DM.mask_init(S)
    # what was built: portal / obsidian counts per quadrant of the window around the destination
    for i, (dx0, dx1, dz0, dz1) in enumerate(((-8, -1, -8, -1), (0, 8, -8, -1), (-8, -1, 0, 8), (0, 8, 0, 8))):
        for j, blk in enumerate(("nether_portal", "obsidian")):
            p = DM.probe_(S, 2 * i + j)
            S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run execute in minecraft:the_nether run fill "
                  f"{nx + dx0} 61 {nz + dz0} {nx + dx1} 70 {nz + dz1} glass replace {blk}", tick=26)
            S.record(p, "AbsorptionAmount", mode="final")
    pre = "execute as %s at @s run " % U(pig)
    chk = [(pre, t) for t in ("if block ~ ~ ~ minecraft:nether_portal", "if block ~ ~1 ~ minecraft:nether_portal", "if block ~ ~-1 ~ minecraft:obsidian",
                              "if block ~1 ~ ~ minecraft:nether_portal", "if block ~-1 ~ ~ minecraft:nether_portal", "if block ~ ~ ~1 minecraft:nether_portal",
                              "if block ~ ~ ~-1 minecraft:nether_portal", "if block ~ ~-1 ~ minecraft:stone")]
    DM.mask_probe(S, DM.probe_(S, 8), 24, chk)


def world10_portal_create_lava(S):
    """A lava lake (y 61..63) fills the 9x9 area around the destination: the new portal must be built beside it."""
    _setup(S, lambda nx, nz: [f"fill {nx - 4} 61 {nz - 4} {nx + 4} 63 {nz + 4} lava"])


def world10_portal_create_low_roof(S):
    """The roof is lowered to y=64 in a 21x21 area around the destination (a portal needs 4 free blocks above the floor)."""
    _setup(S, lambda nx, nz: [f"fill {nx - 10} 64 {nz - 10} {nx + 10} 126 {nz + 10} stone"])


def world10_portal_create_floor_hole(S):
    """No floor in an 11x11 area (the stone floor is replaced by air): the new portal needs a platform or another spot."""
    _setup(S, lambda nx, nz: [f"fill {nx - 5} 60 {nz - 5} {nx + 5} 60 {nz + 5} air"])


def world10_portal_create_pillars(S):
    """Stone pillars 2x2 every 4 blocks (y 61..80) around the destination: little free room for a 4x5 portal frame."""
    def terrain(nx, nz):
        return [f"fill {nx - 8 + 4 * i} 61 {nz - 8 + 4 * j} {nx - 7 + 4 * i} 80 {nz - 7 + 4 * j} stone" for i in range(5) for j in range(5)]
    _setup(S, terrain)


SCENARIOS = [
    ("world10_portal_create_lava", world10_portal_create_lava, 30),
    ("world10_portal_create_low_roof", world10_portal_create_low_roof, 30),
    ("world10_portal_create_floor_hole", world10_portal_create_floor_hole, 30),
    ("world10_portal_create_pillars", world10_portal_create_pillars, 30),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
