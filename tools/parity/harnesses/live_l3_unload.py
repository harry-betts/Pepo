"""Live L3 chunk unload / reload cycle of every entity type (PERS-04, ENTITY-16 / B47): the entity NBT zoo of `live_l3_zoo` (every summonable type,
NoAI / silent / persistent) is summoned in the area around the bot, the bot is teleported 4000 blocks away for 330 ticks (the area's chunks and
entities unload and are written to disk on both servers), then teleported back; the saved keys the vanilla server reports for each type are
compared after the reload (the same keys and the same known-difference markers as the zoo, so a key lost or changed by the unload / reload cycle
shows as a mismatch of that type's `<key>`). Run with `python3 tools/parity/parity.py live_l3_unload`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402,F401
import live_l3_zoo as Z  # noqa: E402

NAME = "live_l3_unload"
AREA = "L3 entity chunk unload / reload cycle of every entity type (live, bot)"
# undead that burn in daylight after the reload dies at a different tick (sun-burn clock phase, as the zoo `Health` / `Fire` known entries)
for _t in Z.TYPES:
    Z.KNOWN[(_t, "DeathTime")] = Z.D119
AWAY_TICK, BACK_TICK, END = 8, 340, 352


def build_unload(i):
    inner = Z.build_chunk(i)

    def build(S):
        inner(S)
        S.rules(difficulty="normal", time=18000)   # night: the undead of the zoo do not burn while the area reloads
        S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Zw} ~4000 ~ ~4000", tick=AWAY_TICK)
        S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Zw} ~0.5 ~ ~-8.5", tick=BACK_TICK)
    build.__doc__ = "PERS-04 / ENTITY-16: unload-reload cycle of " + inner.__doc__.split("types: ", 1)[-1]
    return build


SCENARIOS = [(f"pers04_unload_zoo_{i}", build_unload(i), END) for i in range(Z.NCH)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
