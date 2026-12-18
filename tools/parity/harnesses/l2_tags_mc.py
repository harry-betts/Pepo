"""DATA-15b. A data pack that extends or replaces `minecraft:` tags must change the behaviour that reads them, not only
the `#tag` command arguments: vanilla 26.4 server vs Pumpkin, one bot.

The pack `l2_tags_mc`:
  * `tags/block/wooden_fences.json` adds `nether_brick_fence` and `stone` (extends the built-in tag): an oak fence then
    connects to a nether brick fence (fence connection reads `wooden_fences`), and `stone` is a member of
    `#minecraft:fences`, which only includes `#minecraft:wooden_fences` (the parent has to be re-flattened),
  * `tags/block/snow.json` with `replace: true` and `[stone]`: grass under stone is snowy, grass under a snow block is not
    (the snowy property reads `snow`).
After `/datapack disable file/l2_tags_mc` (a reload) a second set of the same blocks must behave as without the pack.
Results are stored in probes (`AbsorptionAmount`), the update_tags digest of the reload is compared too."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, RawBot, rejoin, probe, store  # noqa: E402

NAME = "l2_tags_mc"
AREA = "data pack overrides of minecraft: tags reach compiled-in behaviour (live, bot)"

RULES = dict(difficulty="normal", time=6001)
DATAPACKS = {
    "l2_tags_mc": {
        "pack.mcmeta": json.dumps({"pack": {"description": "l2_tags_mc", "min_format": 121, "max_format": 121}}),
        "data/minecraft/tags/block/wooden_fences.json": json.dumps(
            {"values": ["minecraft:nether_brick_fence", "minecraft:stone"]}),
        "data/minecraft/tags/block/snow.json": json.dumps({"replace": True, "values": ["minecraft:stone"]}),
    },
}


def data15b_minecraft_tag_overrides(S):
    """DATA-15b. See the module docstring."""
    S.rules(**RULES)
    bot = S.bot("Dm", 0.5, 0, 0.5)
    S.cmd('datapack enable "file/l2_tags_mc"', tick=0)
    S.at(1, lambda T: rejoin(T, bot, RawBot, raw={"update_tags": ("tags", 0)}))
    ps = [probe(S, i, x=-6.5 - 14 * (i // 14), z=8.5 + i // 14) for i in range(8)]

    def build(row, tick):
        z = 3 + row * 3
        X, Y, Z = S.abs(2, 0, z)
        S.cmd(f"setblock {X} {Y} {Z} oak_fence", tick=tick)
        S.cmd(f"setblock {X + 1} {Y} {Z} nether_brick_fence", tick=tick + 1)
        S.cmd(f"setblock {X + 4} {Y} {Z} grass_block", tick=tick)
        S.cmd(f"setblock {X + 4} {Y + 1} {Z} stone", tick=tick + 1)
        S.cmd(f"setblock {X + 6} {Y} {Z} grass_block", tick=tick)
        S.cmd(f"setblock {X + 6} {Y + 1} {Z} snow_block", tick=tick + 1)
        S.cmd(f"setblock {X + 8} {Y} {Z} stone", tick=tick)

    def check(row, tick, first):
        z = 3 + row * 3
        X, Y, Z = S.abs(2, 0, z)
        qs = [(f"if block {X} {Y} {Z} oak_fence[east=true]", "success"),
              (f"if block {X + 4} {Y} {Z} grass_block[snowy=true]", "success"),
              (f"if block {X + 6} {Y} {Z} grass_block[snowy=true]", "success"),
              (f"if block {X + 8} {Y} {Z} #minecraft:fences", "success")]
        for i, (q, how) in enumerate(qs):
            store(S, ps[first + i], tick + i, q, how=how)

    build(0, 2)
    check(0, 8, 0)
    S.cmd('datapack disable "file/l2_tags_mc"', tick=14)
    build(1, 18)
    check(1, 24, 4)
    S.watch(bot, None, events=("raw:update_tags",), event_shift=2)


SCENARIOS = [
    ("data15b_minecraft_tag_overrides", data15b_minecraft_tag_overrides, 32),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
