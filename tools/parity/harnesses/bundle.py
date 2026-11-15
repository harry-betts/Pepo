"""Bundle arithmetic (BundleContents.Mutable tryInsert / removeOne / toggleSelectedItem, weight, bar)."""
import itertools
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import clicks  # noqa: E402

NAME = "bundle"
AREA = "pumpkin-data BundleContentsImpl (BundleContents.Mutable weight / insert / remove / selection)"
ORACLE = "BundleOracle"
PROBE = "bundle"
stk, bundle = clicks.stk, clicks.bundle

ITEMS = [
    ("dirt", 64), ("cobblestone", 64), ("ender_pearl", 16), ("egg", 16), ("snowball", 16), ("diamond_sword", 1),
    ("shield", 1), ("potion", 1), ("white_shulker_box", 1), ("honey_bottle", 64), ("cake", 1), ("oak_sign", 16),
    ("bucket", 16), ("white_bundle", 1), ("bundle", 1), ("enchanted_golden_apple", 64), ("water_bucket", 1),
]


DAMAGEABLE = ("diamond_sword", "shield")


def one(rng, allow_bundle=True):
    name, mx = rng.choice(ITEMS)
    if name.endswith("bundle"):
        if not allow_bundle:
            name, mx = "dirt", 64
        else:
            inner = [stk("dirt", rng.randint(1, 20))] if rng.random() < .6 else []
            return bundle(*inner, item=name)
    cnt = rng.choice([1, 1, 2, 3, 7, 16, 17, 32, 63, 64, mx, rng.randint(1, max(mx, 1))])
    comps = {}
    r = rng.random()
    if r < .12 and name not in DAMAGEABLE:  # vanilla rejects (empties) a damageable item with a stack size above 1
        comps["max_stack_size"] = rng.choice([1, 2, 16, 32, 64, 99])
        cnt = min(cnt, comps["max_stack_size"])
    elif r < .2:
        comps["custom_name"] = {"text": rng.choice(["A", "B"])}
    cnt = min(cnt, comps.get("max_stack_size", mx))
    return stk(name, max(cnt, 1), **comps)


def case(start, ops, sel=-1):
    return json.dumps({"start": start, "sel": sel, "ops": ops}, separators=(",", ":"), sort_keys=True)


def corpus():
    rng = random.Random(0xB0D1E)
    out = []
    # every item x count: insert into empty bundle, then again
    for name, mx in ITEMS:
        for cnt in sorted({1, 2, 3, 4, 8, 15, 16, 17, 31, 32, 33, 63, 64, mx}):
            if cnt <= mx:
                s = stk(name, cnt)
                out.append(case([], [["ins", s]]))
                out.append(case([], [["ins", s], ["ins", s]]))
                out.append(case([], [["ins", s], ["ins", s], ["rem"]]))
                out.append(case([stk("dirt", 40)], [["ins", s]]))
                out.append(case([stk("ender_pearl", 8)], [["ins", s]]))
    # every pair of items inserted in sequence
    for (a, am), (b, bm) in itertools.product(ITEMS, ITEMS):
        out.append(case([], [["ins", stk(a, am)], ["ins", stk(b, bm)], ["ins", stk(a, 1)], ["rem"], ["rem"]]))
    # custom max sizes
    for mx in (1, 2, 3, 5, 16, 32, 64, 99):
        for cnt in (1, mx, 99):
            if cnt <= mx:
                out.append(case([], [["ins", stk("dirt", cnt, max_stack_size=mx)], ["ins", stk("dirt", cnt, max_stack_size=mx)]]))
    # random sequences, random starting contents (kept under capacity by inserting through the same logic)
    for _ in range(6000):
        ops = [["ins", one(rng)] for _ in range(rng.randint(0, 3))]
        for _ in range(rng.randint(1, 8)):
            r = rng.random()
            if r < .5:
                ops.append(["ins", one(rng)])
            elif r < .75:
                ops.append(["rem"])
            else:
                ops.append(["tog", rng.randint(-1, 5)])
        out.append(case([], ops))
    return out
