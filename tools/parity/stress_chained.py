#!/usr/bin/env python3
"""Stress for the `block updates chained beyond N` give-up of `world::neighbor_updater` (D-open since the 26.3 -> 26.4
world loads): builds big redstone / fluid / leaf / falling-block / observer structures with commands in a Pumpkin world, runs it,
stops, boots the saved world again (twice) and greps the server output for the message.

Usage: python3 tools/parity/stress_chained.py [--keep] [--world SRC_WORLD_DIR ...]
  --world: boot the given (old-format) pump / anvil saves as they are (a copy) and grep, instead of building a stress world.
Environment: PARITY_PROBE_BIN (the pumpkin-parity binary), CARGO_TARGET_DIR.
Prints one line per boot: boot name, chained-update lines, the lines themselves (first 3)."""
import argparse
import os
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "harnesses"))
import lab  # noqa: E402
import live_lib as L  # noqa: E402

WORK = lab.LOCAL / "worlds"


def fresh_driver(root, seed_world, reuse):
    return L.PumpkinDriver(root, seed_world, lab.probe_binary(), reuse=reuse)


def build(d):
    """Commands of the stress world: every block family that can cascade."""
    c = d.cmd
    c("gamerule max_block_modifications 100000000")
    c("forceload add -64 -64 64 64")
    time.sleep(1)
    base = 80
    steps = [
        # a 128 x 128 sheet of redstone wire on stone with repeater lines and a lever: one power change reaches the whole sheet
        f"fill -64 {base - 1} -64 63 {base - 1} 63 stone",
        f"fill -64 {base} -64 63 {base} 63 redstone_wire",
        f"setblock -65 {base} -64 lever[face=floor,facing=north]",
        # leaves without logs (decay), persistent=false
        f"fill -64 {base + 3} -64 -1 {base + 40} -1 oak_leaves[persistent=false,distance=7]",
        # water pouring over a stone shelf: flows in every direction
        f"fill 8 {base + 2} 8 30 {base + 2} 30 stone",
        f"fill 8 {base + 3} 8 30 {base + 6} 30 water",
        # sand / gravel columns over air (falling blocks)
        f"fill 40 {base + 10} -60 60 {base + 30} -40 sand",
        # observers in rows facing each other (observer loops) and a pile of dispenser/hopper/dropper
        f"fill 8 {base + 1} -60 30 {base + 1} -40 observer[facing=east]",
        f"fill 8 {base + 1} -30 30 {base + 1} -10 redstone_lamp",
        f"fill 8 {base + 2} -30 30 {base + 2} -10 redstone_torch",
        # pistons and slime blocks
        f"fill -64 {base + 50} 8 -40 {base + 50} 30 sticky_piston[facing=up]",
        f"fill -64 {base + 51} 8 -40 {base + 51} 30 slime_block",
        # powered rails and tripwire
        f"fill 40 {base} 8 60 {base} 30 powered_rail",
        f"fill 40 {base + 1} 8 60 {base + 1} 30 tripwire",
        # lava next to water, cobweb, vines, chorus
        f"fill 8 {base + 20} 40 30 {base + 20} 60 lava",
        f"fill 8 {base + 21} 40 30 {base + 30} 60 water",
        f"fill -64 {base + 60} -64 -40 {base + 62} -40 vine[north=true,south=true,east=true,west=true]",
    ]
    for s in steps:
        c(s)
    # let it run: leaves decay, water flows, sand falls, observers fire
    c(f"setblock -65 {base} -64 lever[face=floor,facing=north,powered=true]")
    d.step(1200)


def lines_with(d_err, needle):
    try:
        return [l.rstrip() for l in open(d_err, errors="replace") if needle in l]
    except OSError:
        return []


def report(tag, err):
    hits = lines_with(err, "chained beyond")
    print(f"{tag}: {len(hits)} chained-update lines")
    for h in hits[:3]:
        print("   ", h[:600])
    return len(hits)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--world", nargs="*", default=[])
    ap.add_argument("--seed-world", default=None, help="a worlds/<dir> whose world/level.dat and data/ seed the new world")
    a = ap.parse_args()
    seed_root = Path(a.seed_world) if a.seed_world else None
    total = 0
    if a.world:
        for w in a.world:
            src = Path(w)
            root = WORK / f"stress-old-{src.name}"
            shutil.rmtree(root, ignore_errors=True)
            shutil.copytree(src, root)
            d = L.PumpkinDriver(root, seed_root or src, lab.probe_binary(), reuse=True)
            d.step(400)
            d.close()
            total += report(f"old world {src.name}", root.parent / (root.name + ".stderr"))
            if not a.keep:
                shutil.rmtree(root, ignore_errors=True)
        return 1 if total else 0
    root = WORK / "stress-chained"
    err = root.parent / (root.name + ".stderr")
    d = fresh_driver(root, seed_root, reuse=False)
    build(d)
    d.cmd("save-all flush")
    d.close()
    total += report("build", err)
    for boot in (1, 2):
        d = fresh_driver(root, seed_root, reuse=True)
        d.cmd("forceload add -64 -64 64 64")   # the saved chunks load again (the forced set is not kept)
        d.step(600)
        d.cmd("save-all flush")
        d.close()
        total += report(f"reload {boot}", err)
    if not a.keep:
        shutil.rmtree(root, ignore_errors=True)
        err.unlink(missing_ok=True)
    return 1 if total else 0


if __name__ == "__main__":
    sys.exit(main())
