"""CombatRules armor/toughness/enchantment-protection absorb functions."""
import random as pyrandom
import struct

NAME = "combat"
AREA = "pumpkin-core entity/combat.rs CombatRules (get_damage_after_absorb / get_damage_after_magic_absorb)"
ORACLE = "CombatOracle"
PROBE = "combat"


def fx(v):
    return "0x%08x" % struct.unpack("<I", struct.pack("<f", v))[0]


def corpus():
    rng = pyrandom.Random(0xC0DB47)
    damages = [0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 12.0, 20.0, 40.0, 100.0, 1024.0, 1e-3, 3.4028235e38, 0.1, 0.3]
    armors = [0.0, 1.0, 2.0, 3.0, 5.0, 6.0, 7.0, 8.0, 10.0, 15.0, 19.0, 20.0, 25.0, 30.0, 100.0]
    tough = [0.0, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 20.0]
    for d in damages:
        for ar in armors:
            for t in tough:
                yield f"abs {fx(d)} {fx(ar)} {fx(t)}"
    for _ in range(4000):
        yield f"abs {fx(rng.uniform(0, 60))} {fx(float(rng.randrange(0, 31)))} {fx(rng.choice([0.0, rng.uniform(0, 20)]))}"
    for d in damages:
        for ar in [-5.0, 0.0, 1.0, 4.0, 8.0, 12.0, 16.0, 20.0, 25.0, 40.0, 0.5]:
            yield f"magic {fx(d)} {fx(ar)}"
    for _ in range(2000):
        yield f"magic {fx(rng.uniform(0, 60))} {fx(rng.uniform(-3, 30))}"
