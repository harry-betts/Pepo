"""Active mob-effect state machine: add/update rules (amplifier/duration/hidden chain), tick-down, expiry, infinite."""
import random as pyrandom

NAME = "effects"
AREA = "pumpkin-core entity/effect + LivingEntity::add_effect/tick_effects (MobEffectInstance.update / tickServer)"
ORACLE = "EffectsOracle"
PROBE = "effects"


def corpus():
    rng = pyrandom.Random(0xEFFEC7)
    types = ["speed", "slowness", "strength", "jump_boost"]
    for _ in range(6000):
        ops = []
        for _ in range(rng.randrange(2, 14)):
            r = rng.random()
            if r < 0.45:
                ops.append("tick")
            else:
                dur = rng.choice([-1, 1, 2, 3, 5, 10, 20, 100, rng.randrange(1, 40)])
                ops.append("add %s %d %d %d %d %d" % (
                    rng.choice(types[:2] if rng.random() < 0.8 else types), dur, rng.choice([0, 0, 1, 2, 3, 255]),
                    rng.random() < 0.3, rng.random() < 0.7, rng.random() < 0.7))
        yield ";".join(ops)
