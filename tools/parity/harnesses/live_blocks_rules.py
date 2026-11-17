"""BLOCK-06e smoke: with `water_source_conversion` false two water sources do not turn the flowing cell between them
into a source (the gamerule differs from the other live scenarios, so it runs as its own harness)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_blocks_rules"
AREA = "water/lava source conversion gamerules (live, bot)"


def source_conversion_off(S):
    S.rules(difficulty="normal", time=6000, water_source_conversion="false", lava_source_conversion="false")
    S.extent = (-32, -32, 32, 32)
    S.fill(-3, -1, 1, 5, -1, 5, "stone")
    bot = S.bot("Sc", 0.5, 0, -3.5, yaw=0)
    S.fill(-1, 0, 2, 3, 0, 2, "stone")
    S.fill(-1, 0, 4, 3, 0, 4, "stone")
    S.fill(-1, 0, 3, -1, 0, 3, "stone")
    S.fill(3, 0, 3, 3, 0, 3, "stone")
    S.block(0, 0, 3, "water[level=0]")
    S.block(2, 0, 3, "water[level=0]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~1 ~ ~3 water[level=1]", tick=2)
    S.watch(bot, None, S.blk(1, 0, 3), mode="final")


SCENARIOS = [("source_conversion_off", source_conversion_off, 40)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
