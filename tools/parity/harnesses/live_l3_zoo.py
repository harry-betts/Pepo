"""Live L3 entity NBT zoo (ENTITY-16, ENTITY-01, MOB-28/29 save formats): every summonable entity type of 26.3 is summoned NoAI/silent/no gravity
at a fixed place on both servers and the top-level NBT keys the vanilla server reports for that type (`zoo_keys.json`, harvested once from
the vanilla server with `data get entity`) are compared after 6 ticks. A key that Pumpkin does not save (or saves with another value
or type) is a mismatch of that type's `<key>`. Types that cannot be summoned from a command without extra data (player, item,
fishing_bobber, firework_rocket, evoker_fangs) and the ones that act at once (lightning_bolt, tnt, end_crystal) are covered elsewhere."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_zoo"
AREA = "L3 entity NBT zoo: every entity type's saved keys (live, bot)"

KEYS = json.load(open(Path(__file__).with_name("zoo_keys.json")))
SKIP = {"player", "item", "fishing_bobber", "firework_rocket", "evoker_fangs", "lightning_bolt", "tnt", "end_crystal", "ender_dragon",
        "wither", "falling_block", "area_effect_cloud", "marker", "interaction"}
TYPES = [t for t in sorted(KEYS) if KEYS[t] is not None and t not in SKIP]
IGNORE = {"UUID"}
EXTRA = {"area_effect_cloud": "", "falling_block": 'BlockState:{Name:"minecraft:stone"}'}
CHUNK = 34


def build_chunk(i):
    def build(S):
        S.rules(difficulty="normal", time=6000)
        S.extent = (-32, -32, 32, 32)
        S.fill(-30, -1, -10, 30, -1, 12, "stone")
        S.bot("Zw", 0.5, 0, -8.5, yaw=0, gamemode="creative")
        for j, t in enumerate(TYPES[i * CHUNK:(i + 1) * CHUNK]):
            x = -26.5 + 6.0 * (j % 9)
            z = -2.5 + 4.5 * (j // 9)
            extra = EXTRA.get(t)
            nbt = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b" if extra is None else extra
            h = S.summon(t, x, 0, z, nbt, label=f"{t}_{S.idx}")
            S.record(h, *[k for k in KEYS[t] if k not in IGNORE], mode="final")
    build.__doc__ = f"ENTITY-16: NBT zoo part {i}: types " + ", ".join(TYPES[i * CHUNK:(i + 1) * CHUNK])
    return build


NCH = (len(TYPES) + CHUNK - 1) // CHUNK
SCENARIOS = [(f"entity16_nbt_zoo_{i}", build_chunk(i), 6) for i in range(NCH)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
