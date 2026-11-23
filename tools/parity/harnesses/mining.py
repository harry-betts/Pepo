"""Block breaking: tool speed / correct-tool-for-drops / hardness per block, and Player.getDestroySpeed composition (efficiency, haste, conduit, fatigue, block_break_speed, ground)."""
import random as pyrandom
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "mining"
AREA = "pumpkin-core entity/mining.rs + pumpkin-data ItemStack::get_speed/is_correct_for_drops + block hardness"
ORACLE = "MiningOracle"
PROBE = "mining"


def d(v):
    return "0x%016x" % struct.unpack("<Q", struct.pack("<d", v))[0]


def corpus():
    p = lab.LOCAL / "corpus" / "mining_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    tools, blocks = lab.run_oracle(ORACLE, p).strip().split(";")
    tools = tools.split(",") + ["air", "stick", "apple"]
    blocks = blocks.split(",")
    for t in tools:
        for b in blocks:
            yield f"tool {t} {b}"
    rng = pyrandom.Random(0xB10C)
    sample_blocks = ["stone", "dirt", "obsidian", "oak_log", "diamond_ore", "cobweb", "white_wool", "oak_leaves", "bedrock", "netherrack", "glass", "iron_block", "sand", "ice"]
    sample_tools = ["air", "wooden_pickaxe", "iron_pickaxe", "diamond_pickaxe", "netherite_axe", "golden_shovel", "shears", "iron_sword", "stone_hoe", "copper_pickaxe"]
    for _ in range(6000):
        eff = rng.choice([0.0, 0.0, 2.0, 5.0, 10.0, 17.0, 26.0, 37.0])
        yield "player %s %s %s %d %d %d %s %d" % (
            rng.choice(sample_tools), rng.choice(sample_blocks), d(eff),
            rng.choice([-1, -1, 0, 1, 2, 5, 255]), rng.choice([-1, -1, 0, 1]), rng.choice([-1, -1, 0, 1, 2, 3, 4, 5, 10, 255]),
            d(rng.choice([1.0, 1.0, 0.5, 2.0, 4.0, 0.0])), rng.randrange(2))
    # eyes in water / out of water with a `submerged_mining_speed` attribute (vanilla default 0.2, aqua-affinity style 1.0, 4.0, 0.0)
    for _ in range(3000):
        eff = rng.choice([0.0, 0.0, 2.0, 5.0, 10.0, 17.0, 26.0, 37.0])
        yield "player %s %s %s %d %d %d %s %d %d %s" % (
            rng.choice(sample_tools), rng.choice(sample_blocks), d(eff),
            rng.choice([-1, -1, 0, 1, 2, 5, 255]), rng.choice([-1, -1, 0, 1]), rng.choice([-1, -1, 0, 1, 2, 3, 4, 5, 10, 255]),
            d(rng.choice([1.0, 1.0, 0.5, 2.0, 4.0, 0.0])), rng.randrange(2), rng.randrange(2),
            d(rng.choice([0.2, 0.2, 1.0, 4.0, 0.0, 0.5, 20.0])))
