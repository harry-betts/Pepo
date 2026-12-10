"""L3 evidence for the sculk listener ordering (PERS-05 saves, B70): a sculk sensor, a calibrated sculk sensor and a sculk shrieker in the air at y=100
(no occluders), the clock frozen and stepped with `tick step`, blocks placed with `/setblock` at distances 2..6 in a fixed order. After every step the
saved listener state of the three block entities is read (`data get block`: last vibration frequency, warning level, the listener event / delay),
so the first accepted vibration, the delay and the cooldown ordering of vanilla `VibrationSystem` are compared tick by tick.

Run: python3 tools/parity/parity.py l3_sculk"""
import json
import os
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import server_ops as so  # noqa: E402

NAME = "l3_sculk"
AREA = "sculk sensor / calibrated sensor / shrieker listener ordering (PERS-05, B70)"
SEED = so.SEED
ORIGIN = (5, 100, 5)
SENSORS = {"sensor": ("sculk_sensor", (5, 100, 5)), "calibrated": ("calibrated_sculk_sensor[facing=north]", (5, 100, 9)),
           "shrieker": ("sculk_shrieker[can_summon=true]", (5, 100, 13))}
PLACEMENTS = [(1, "stone", (7, 100, 5)), (1, "dirt", (7, 100, 9)), (1, "oak_planks", (7, 100, 13)), (6, "glass", (8, 100, 6)),
              (12, "sand", (9, 100, 10)), (30, "stone", (2, 100, 11)), (60, "dirt", (4, 100, 7))]
STEPS = 120


def snbt_keys(text):
    out = {}
    for k in ("last_vibration_frequency", "warning_level"):
        m = re.search(rf"{k}: (-?\d+)", text)
        out[k] = int(m.group(1)) if m else None
    m = re.search(r"event_delay: (-?\d+)", text)
    out["event_delay"] = int(m.group(1)) if m else None
    m = re.search(r'game_event: "?minecraft:(\w+)', text)
    out["event"] = m.group(1) if m else None
    return out


def run_side(lab, perf, kind, base):
    r = {}
    if kind == "vanilla":
        s = perf.Server("vanilla", base / "w", seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2)
    else:
        s = perf.Server("pumpkin", base / "w", seed=SEED, vd=2, sd=2)
    try:
        s.ready(300)
        s.cmd("forceload add 0 0 31 31")
        s.loaded([(5, 100, 5), (5, 100, 13)], timeout=60)
        s.cmd("tick freeze")
        time.sleep(1)
        for name, (blk, (x, y, z)) in SENSORS.items():
            s.cmd(f"setblock {x} {y} {z} {blk}")
        time.sleep(1)
        by_step = {}
        for step in range(1, STEPS + 1):
            for at, blk, (x, y, z) in PLACEMENTS:
                if at == step:
                    s.cmd(f"setblock {x} {y} {z} {blk}")
            s.cmd("tick step 1")
            time.sleep(0.25)
            snap = {}
            for name, (_, (x, y, z)) in SENSORS.items():
                lines = so.console(s, f"data get block {x} {y} {z}", settle=0.15)
                snap[name] = snbt_keys(" ".join(lines))
            by_step[step] = snap
        # report only the steps where something changed
        last = None
        for step in range(1, STEPS + 1):
            if by_step[step] != last:
                r[f"step_{step:03d}"] = by_step[step]
                last = by_step[step]
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        try:
            s.stop()
        except Exception:  # noqa: BLE001
            pass
    return r


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l3_sculk"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = run_side(lab, perf, "vanilla", out / "vanilla")
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p = run_side(lab, perf, "pumpkin", out / "pumpkin")
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    keys = sorted(k for k in set(v) | set(p) if not k.startswith("_"))
    bad = []
    for k in keys:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a != b:
            bad.append(k)
            print(f"  != {k}\n      vanilla: {json.dumps(a)[:400]}\n      pumpkin: {json.dumps(b)[:400]}")
    if "_failure" in v or "_failure" in p:
        bad.append("_failure")
        print(f"  failure: vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
    print(f"[l3_sculk] {len(keys)} checks, {len(bad)} mismatches" + (f": {', '.join(bad[:12])}" if bad else ""))
    return {"cases": len(keys), "mismatches": len(bad)}
