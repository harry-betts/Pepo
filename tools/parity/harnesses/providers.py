"""IntProvider / FloatProvider / HeightProvider / VerticalAnchor: vanilla codecs+samplers vs Pumpkin."""
import json
import random as pyrandom

NAME = "providers"
AREA = "pumpkin-util math/int_provider, float_provider, y_offset; pumpkin-world generation/height_provider"
ORACLE = "ProvidersOracle"
PROBE = "providers"


def J(o):
    return json.dumps(o, separators=(",", ":"))


def corpus():
    rng = pyrandom.Random(0x50524f56)

    def rint(lo=-70, hi=70):
        return rng.randint(lo, hi)

    def int_provider(depth=0):
        k = rng.randrange(8 if depth < 2 else 6)
        a = rint(-100, 100)
        b = a + rng.choice([0, 1, 2, 3, 7, 16, 100, rng.randint(0, 5000)])
        if k == 0:
            return a if rng.random() < 0.5 else {"type": "minecraft:constant", "value": a}
        if k == 1:
            return {"type": "minecraft:uniform", "min_inclusive": a, "max_inclusive": b}
        if k == 2:
            return {"type": "minecraft:biased_to_bottom", "min_inclusive": a, "max_inclusive": b}
        if k == 3:
            return {"type": "minecraft:very_biased_to_bottom", "min_inclusive": a, "max_inclusive": b,
                    **({"inner": rng.randint(1, 8)} if rng.random() < 0.5 else {})}
        if k == 4:
            mn = rint(-30, 30)
            mx = mn + rng.randint(0, 40)
            d = rng.choice([0.5, 1.0, 2.5, 5.0, 10.0])
            return {"type": "minecraft:clamped_normal", "mean": rng.choice([0.0, 3.0, 10.0, -4.5, rng.uniform(-20, 20)]),
                    "deviation": d, "min_inclusive": mn, "max_inclusive": mx}
        if k == 5:
            mn = rint(-30, 30)
            mx = mn + rng.randint(0, 60)
            plateau = rng.randint(0, mx - mn)
            return {"type": "minecraft:trapezoid", "min": mn, "max": mx, "plateau": plateau}
        if k == 6:
            return {"type": "minecraft:clamped", "min_inclusive": a, "max_inclusive": b, "source": int_provider(depth + 1)}
        n = rng.randint(1, 4)
        return {"type": "minecraft:weighted_list",
                "distribution": [{"data": int_provider(depth + 1), "weight": rng.randint(1, 6)} for _ in range(n)]}

    def float_provider():
        k = rng.randrange(4)
        a = round(rng.uniform(-10, 10), rng.choice([1, 2, 4]))
        a = a if a != 0 else 1.0   # vanilla ConstantFloat.of normalises -0.0 to +0.0 (irrelevant for data)
        if k == 0:
            return a if rng.random() < 0.5 else {"type": "minecraft:constant", "value": a}
        if k == 1:
            return {"type": "minecraft:uniform", "min_inclusive": a, "max_exclusive": a + round(rng.uniform(0.01, 20), 3)}
        if k == 2:
            mn = round(rng.uniform(-5, 5), 2)
            mx = mn + round(rng.uniform(0.1, 10), 2)
            return {"type": "minecraft:clamped_normal", "mean": round(rng.uniform(mn, mx), 3), "deviation": round(rng.uniform(0.05, 4), 3),
                    "min": mn, "max": mx}
        mn = round(rng.uniform(-5, 5), 2)
        mx = mn + round(rng.uniform(0.1, 10), 2)
        return {"type": "minecraft:trapezoid", "min": mn, "max": mx, "plateau": round(rng.uniform(0, mx - mn), 3)}

    def anchor():
        k = rng.randrange(4)
        v = rng.randint(-64, 128)
        return [{"absolute": v}, {"above_bottom": rng.randint(-5, 100)}, {"below_top": rng.randint(-5, 100)},
                {"relative_to_sea_level": rng.randint(-60, 60)}][k]

    for _ in range(700):
        yield f"int {rng.choice(['xoro', 'legacy'])} {rng.randint(-2**63, 2**63 - 1)} 40 {J(int_provider())}"
    for _ in range(500):
        yield f"float {rng.choice(['xoro', 'legacy'])} {rng.randint(-2**63, 2**63 - 1)} 40 {J(float_provider())}"
    dims = [(-64, 384, 63), (0, 128, 32), (0, 256, 0), (-64, 320, 63), (-32, 256, 10)]
    for _ in range(400):
        mn, h, sea = rng.choice(dims)
        yield f"anchor {mn} {h} {sea} {J(anchor())}"
    for _ in range(600):
        # NOTE: Pumpkin's HeightProvider::get has no sea-level parameter (always 63; KNOWN_ISSUES), so heights use sea 63.
        mn, h, _sea = rng.choice(dims)
        sea = 63
        a, b = anchor(), anchor()
        t = rng.randrange(4)
        if t == 0:
            p = {"type": "minecraft:uniform", "min_inclusive": a, "max_inclusive": b}
        elif t == 1:
            p = {"type": "minecraft:trapezoid", "min_inclusive": a, "max_inclusive": b}
            if rng.random() < 0.6:
                p["plateau"] = rng.randint(0, 40)
        elif t == 2:
            p = {"type": "minecraft:very_biased_to_bottom", "min_inclusive": a, "max_inclusive": b}
            if rng.random() < 0.6:
                p["inner"] = rng.randint(1, 10)
        else:
            p = a
        yield f"height {rng.choice(['xoro', 'legacy'])} {rng.randint(-2**63, 2**63 - 1)} 30 {mn} {h} {sea} {J(p)}"
