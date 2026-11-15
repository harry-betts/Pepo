"""Smithing table result for template/base/addition combinations (SmithingMenu.createResult: transform + trim recipes)."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import anvil  # noqa: E402

NAME = "smithing"
AREA = "pumpkin-inventory smithing table results (SmithingTransformRecipe / SmithingTrimRecipe)"
ORACLE = "SmithingOracle"
PROBE = "smithing"
stk = anvil.stk


def case(t, b, a):
    return json.dumps({"t": t, "b": b, "a": a}, separators=(",", ":"), sort_keys=True)


def corpus():
    p = lab.LOCAL / "corpus" / "smithing_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    u = json.loads(lab.run_oracle(ORACLE, p))
    rng = random.Random(0x5817)
    T, B, A = u["t"], u["b"], u["a"]
    allitems = anvil.universe()["items"]

    def base(it):
        r = rng.random()
        if r < .4:
            return stk(it)
        if r < .7:
            return stk(it, dmg=rng.randint(0, 5), ench=[("minecraft:unbreaking", 2)], rc=3, name="Keep")
        return stk(it, rc=7)

    # exhaustive over every item each recipe slot accepts
    for t in T:
        for b in B:
            for a in A:
                yield case(stk(t), base(b), stk(a, rng.choice([1, 1, 5])))
    # negatives: random items in each slot, plus empty slots (optional template/addition recipes)
    for _ in range(6000):
        t = rng.choice(T + allitems[:50]) if rng.random() < .8 else rng.choice(allitems)
        b = rng.choice(B) if rng.random() < .7 else rng.choice(allitems)
        a = rng.choice(A) if rng.random() < .7 else rng.choice(allitems)
        yield case(stk(t) if rng.random() < .9 else None, base(b) if rng.random() < .95 else None,
                   stk(a) if rng.random() < .9 else None)
    # already trimmed bases (same / other pattern and material)
    for t in T:
        for b in B[:40]:
            for a in A[:30]:
                b_stack = stk(b)
                b_stack.setdefault("components", {})["minecraft:trim"] = {
                    "material": "minecraft:copper", "pattern": "minecraft:sentry"}
                yield case(stk(t), b_stack, stk(a))
