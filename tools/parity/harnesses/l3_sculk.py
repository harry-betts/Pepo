"""L3 evidence for the sculk listener ordering (PERS-05 saves, B70): a sculk sensor, a calibrated sculk sensor and a sculk shrieker in the air at y=100
(no occluders), the clock frozen and stepped with `tick step`, blocks placed with `/setblock` at distances 2..6 in a fixed order. After every step the
saved listener state of the three block entities is read (`data get block`: last vibration frequency, warning level, the listener event / delay),
so the first accepted vibration, the delay and the cooldown ordering of vanilla `VibrationSystem` are compared tick by tick.

The stage is built first (STAGE: the hillside at the origin cleared to air over a stone floor, block drops off), so the run does not depend on the
pale-garden vegetation of the seed: each placement target is a grass block with short grass on top, and replacing it with a block that cannot hold
the grass destroys the grass through its shape update (`Block.updateOrDestroy` -> `Level.destroyBlock` -> BLOCK_DESTROY); the sand falls two
blocks through a hole in the floor (HIT_GROUND when it lands).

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
# cleared box, stone floor at y=99, a two-block hole under the sand, grass blocks with short grass at every placement target
STAGE = ["gamerule block_drops false", "fill 0 97 0 15 125 20 air", "fill 0 99 0 15 99 20 stone", "setblock 9 97 10 stone",
         "fill 9 98 10 9 99 10 air",
         *[c for _, _, (x, y, z) in PLACEMENTS for c in (f"setblock {x} {y} {z} grass_block", f"setblock {x} {y + 1} {z} short_grass")]]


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


def read_block(s, x, y, z):
    """`data get block` of one sensor. A reply that arrives late (a slow tick) can fall into the next read's window, so
    the read is retried until the reply names this block's own coordinates."""
    text = ""
    for _ in range(6):
        text = " ".join(so.console(s, f"data get block {x} {y} {z}", settle=0.15))
        if f"x: {x}, y: {y}, z: {z}" in text:
            return text
        time.sleep(0.3)
    return text


def run_side(lab, perf, kind, base):
    r = {}
    if kind == "vanilla":
        s = perf.Server("vanilla", base / "w", seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2)
    else:
        s = perf.Server("pumpkin", base / "w", seed=SEED, vd=2, sd=2)
    try:
        s.ready(300)
        s.cmd("forceload add 0 0 31 31")
        until = time.time() + 120  # the whole stage box (chunks 0..1) must be loaded before the fills
        while not s.loaded([(0, 100, 0), (15, 100, 20), (5, 100, 13)], timeout=10) and time.time() < until:
            time.sleep(1)
        for c in STAGE:
            if c.startswith("fill"):
                reply = " ".join(so.console(s, c, settle=0.3))
                if "successfully filled" not in reply.lower():
                    raise RuntimeError(f"stage {c!r}: {reply[-120:]}")
            else:
                s.cmd(c)
        time.sleep(2)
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
                snap[name] = snbt_keys(read_block(s, x, y, z))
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
