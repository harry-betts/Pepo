"""Enchantment definition data: weight, max level, anvil cost, cost ranges per level, supported/primary items, exclusive sets."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "enchant_data"
AREA = "pumpkin-data enchantment.rs"
ORACLE = "EnchantDataOracle"
PROBE = "enchant_data"


def corpus():
    p = lab.LOCAL / "corpus" / "enchant_data_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    for n in lab.run_oracle(ORACLE, p).strip().split(","):
        yield f"ench {n}"
