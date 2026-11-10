"""Gameplay item components: stack size, durability, food, consumables, enchantability, tool rules, attribute modifiers (armor, damage, speed), equippable slot, cooldown."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "item_data"
AREA = "pumpkin-data item.rs component data (extracted from the vanilla jar)"
ORACLE = "ItemDataOracle"
PROBE = "item_data"


def corpus():
    p = lab.LOCAL / "corpus" / "item_data_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    for n in lab.run_oracle(ORACLE, p).strip().split(","):
        yield f"item {n}"
