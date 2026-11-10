"""Mob effect registry data (id/category/colour/attribute modifiers) and periodic-tick predicates for all vanilla effects."""
import random as pyrandom
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "effect_data"
AREA = "pumpkin-data effect.rs + pumpkin-core entity/effect should_apply_effect_tick"
ORACLE = "EffectDataOracle"
PROBE = "effect_data"


def vanilla_effects():
    p = lab.LOCAL / "corpus" / "effect_data_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    return lab.run_oracle(ORACLE, p).strip().split(",")


def corpus():
    rng = pyrandom.Random(0xEFDA7A)
    names = vanilla_effects()
    for n in names:
        yield f"data {n}"
    durs = list(range(0, 130)) + [rng.randrange(130, 100000) for _ in range(40)]
    # Instantaneous effects (`duration >= 1`) never run with a duration below 1 (they are removed first).
    instant = {"instant_health", "instant_damage", "saturation"}
    for n in names:
        if n.startswith("instant_"):
            continue  # applied directly, never stored (see LivingEntity::apply_instant_effect)
        for amp in [0, 1, 2, 3, 4, 5, 6, 7, 31, 32, 33, 100, 255]:
            for d in durs[::3] + [20, 40, 50, 25, 100, 200]:
                if n in instant and d < 1:
                    continue
                yield f"tick {n} {d} {amp}"
