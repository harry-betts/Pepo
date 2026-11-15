"""Stonecutter: recipes offered for every input item, in vanilla order (recipe registry id order), result item and count."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "stonecutter"
AREA = "pumpkin-inventory stonecutter recipe list per input item (StonecutterMenu / SelectableRecipe.SingleInputSet)"
ORACLE = "StonecutterOracle"
PROBE = "stonecutter"


def corpus():
    p = lab.LOCAL / "corpus" / "stonecutter_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    items = json.loads(lab.run_oracle(ORACLE, p))
    for it in items:
        yield it
