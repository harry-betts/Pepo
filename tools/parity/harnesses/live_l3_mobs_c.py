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


def mob19d_frogspawn(S):
    """MOB-19d: two adult frogs in love beside a 9x9 pool (water 1 deep, stone below). Both servers breed them after the random
    `AnimalMakeLove` delay (`spawnChildAtTime = time + 60 + nextInt(50)`, D1: the first run breeds at tick 68 on Pumpkin and later on
    vanilla, the second the other way round), one frog becomes pregnant, walks to the water and lays frogspawn on the water surface
    next to land. Compared at the end only: both frogs' `InLove` (0 after breeding) and the number of frogspawn blocks in the pool
    (exactly one) at tick 899; the breed / lay tick itself is the random part."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    S.fill(-4, -2, -4, 4, -2, 4, "stone")
    S.fill(-4, -1, -4, 4, -1, 4, "water")
    w = watcher(S, 0.5, -6.5, "Fs")
    a = S.summon("frog", -6.5, 0, 0.5, f"{P},{FACE},InLove:600,Age:0")
    b = S.summon("frog", -6.5, 0, 1.5, f"{P},{FACE},InLove:600,Age:0")
    S.record(a, "InLove", mode="final")
    S.record(b, "InLove", mode="final")
    pr = probe(S, "fs")
    S.cmd(f"execute store result entity {dash(pr)} AbsorptionAmount float 1 run fill -4 0 -4 4 0 4 minecraft:frogspawn replace minecraft:frogspawn", tick=899)
    S.record(pr, "AbsorptionAmount", mode="final")


SCENARIOS = [
    ("mob19d_frogspawn", mob19d_frogspawn, 900),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
