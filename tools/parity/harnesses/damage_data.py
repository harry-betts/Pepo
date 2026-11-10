"""Damage type registry data (message id, exhaustion, scaling, effects, death message type)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "damage_data"
AREA = "pumpkin-data damage_type.rs"
ORACLE = "DamageDataOracle"
PROBE = "damage_data"


def corpus():
    p = lab.LOCAL / "corpus" / "damage_data_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    for n in lab.run_oracle(ORACLE, p).strip().split(","):
        yield f"dt {n}"
