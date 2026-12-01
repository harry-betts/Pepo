"""Live L3 entity traces, round 9 (vanilla 26.3 server vs Pumpkin): primed TNT motion (CMB-10h).
Machinery and conventions as `live_l3_ent4.py`; markers cite DEVIATIONS.md ids."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_ent9"
AREA = "L3 entity traces round 9: primed TNT motion (CMB-10h)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)


def cmb10h_primed_tnt_motion(S):
    """CMB-10h: primed TNT entity motion. Primed TNTs (fuse 70, no explosion inside the 60 tick window) are summoned with explicit Motion and fall
    onto a stone floor (ground friction, bounce-less landing), against a stone wall, onto an ice floor, into a water pool, onto a slime block (bounce) and
    drop 6 blocks from a standstill; a control with Motion 0 stands on the floor. `Pos`, `Motion`, `fuse` and `OnGround` every tick."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-20, -20, 20, 20)
    S.fill(-16, -1, -16, 16, -1, 16, "stone")
    S.fill(-16, 0, -16, 16, 12, 16, "air")
    S.fill(6, 0, -16, 6, 6, 16, "stone")                    # wall at x = 6
    S.fill(-16, -1, 8, -9, -1, 11, "ice")                   # ice lane
    S.fill(-6, -3, -12, -2, -1, -8, "water")                # pool (the floor is replaced)
    S.block(-12, -1, 0, "slime_block")
    cases = [
        ("free", 0.5, 4.0, -4.5, "Motion:[0.0d,0.2d,0.0d]"),
        ("diag", 0.5, 1.0, -2.5, "Motion:[0.15d,0.1d,0.12d]"),
        ("wall", 2.5, 1.0, 0.5, "Motion:[0.5d,0.1d,0.0d]"),
        ("ice", -12.5, 0.5, 9.5, "Motion:[0.4d,0.1d,0.0d]"),
        ("water", -3.5, 3.0, -9.5, "Motion:[0.1d,0.0d,0.05d]"),
        ("slime", -11.5, 5.0, 0.5, "Motion:[0.0d,0.0d,0.0d]"),
        ("drop", 0.5, 7.0, 4.5, "Motion:[0.0d,0.0d,0.0d]"),
        ("still", -0.5, 0.0, 8.5, "Motion:[0.0d,0.0d,0.0d]"),
    ]
    for name, x, y, z, nbt in cases:
        h = S.summon("tnt", x, y, z, "fuse:70s," + nbt, label=f"tn_{name}_{S.idx}")
        S.record(h, "Pos", "Motion", "fuse", "OnGround", tol=1e-9)


SCENARIOS = [("cmb10h_primed_tnt_motion", cmb10h_primed_tnt_motion, 60)]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
