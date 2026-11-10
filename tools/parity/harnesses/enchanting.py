"""Enchanting table: level costs (bookshelves), offered enchantments per slot, clue, book handling (EnchantmentMenu flow)."""
import random as pyrandom
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "enchanting"
AREA = "pumpkin-inventory enchanting offers (EnchantmentHelper.getEnchantmentCost / selectEnchantment)"
ORACLE = "EnchantingOracle"
PROBE = "enchanting"


def corpus():
    p = lab.LOCAL / "corpus" / "enchanting_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    items = lab.run_oracle(ORACLE, p).strip().split(",")
    rng = pyrandom.Random(0xE9C4)
    for it in items:
        for _ in range(40):
            if it == "turtle_helmet":
                yield "avail %s %d %d %d" % (it, rng.randrange(-2**31, 2**31), rng.randrange(3), rng.choice([5, 9, 14, 20, 30]))
            yield "offer %s %d %d" % (it, rng.randrange(-2**31, 2**31), rng.choice([0, 1, 3, 7, 10, 14, 15, 16, 20, 30]))
