#!/usr/bin/env python3
"""Generated terrain of an old version, opened by vanilla 26.4 and by Pumpkin.

A real old server generates and saves a normal (non flat) world. One position of every distinct block state and biome
found in its region files (and many more positions taken at random) is then asked on both servers with
`execute if block` / `execute if biome`, using the block's current name.

    python3 tools/parity/datafix_terrain.py 1.18.2
"""
import math
import random
import shutil
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import anvil  # noqa: E402
import datafix_world as W  # noqa: E402

RENAMES = {"minecraft:grass": "minecraft:short_grass", "minecraft:chain": "minecraft:iron_chain"}


def index(longs, palette, i, least):
    bits = max(least, math.ceil(math.log2(len(palette))))
    per = 64 // bits
    return ((longs[i // per] & 0xFFFFFFFFFFFFFFFF) >> (i % per * bits)) & ((1 << bits) - 1)


def samples(region_dir):
    """-> (block checks, biome checks, number of states, number of biomes)."""
    rng = random.Random(1)
    states, biomes, extra = {}, {}, []
    for path in sorted(region_dir.glob("*.mca")):
        for cx, cz, chunk in anvil.read_region(path):
            status = chunk.get("Status", "")
            # only the chunks both servers keep loaded (the forced area)
            if not status.endswith("full") or not (0 <= cx < 16 and 0 <= cz < 16):
                continue
            for section in chunk["sections"]:
                sy = int(section["Y"])
                container = section.get("block_states")
                if container:
                    palette = container["palette"]
                    data = container.get("data")
                    for i in range(4096):
                        entry = palette[index(data, palette, i, 4) if data else 0]
                        key = (entry["Name"], tuple(sorted(entry.get("Properties", {}).items())))
                        x, y, z = cx * 16 + (i & 15), sy * 16 + (i >> 8), cz * 16 + ((i >> 4) & 15)
                        if key not in states:
                            states[key] = (x, y, z)
                        elif key[0] != "minecraft:air" and rng.random() < 0.00002:
                            extra.append((key, (x, y, z)))
                container = section.get("biomes")
                if container:
                    palette = container["palette"]
                    data = container.get("data")
                    for i in range(64):
                        name = palette[index(data, palette, i, 1) if data else 0]
                        biomes.setdefault(name, (cx * 16 + (i & 3) * 4, sy * 16 + (i >> 4) * 4, cz * 16 + ((i >> 2) & 3) * 4))

    def block(key, pos):
        name, properties = key
        state = RENAMES.get(name, name)
        if properties:
            state += "[" + ",".join(f"{k}={v}" for k, v in properties) + "]"
        return f"execute if block {pos[0]} {pos[1]} {pos[2]} {state}"

    blocks = [block(k, p) for k, p in states.items()] + [block(k, p) for k, p in extra[:300]]
    return blocks, [f"execute if biome {p[0]} {p[1]} {p[2]} {b}" for b, p in biomes.items()], len(states), len(biomes)


def ask_all(server, commands):
    """Answers of many `execute if` commands, one by one."""
    out = []
    for command in commands:
        while not server.q.empty():
            server.q.get()
        server.send(command)
        while True:
            line = server.q.get(timeout=60)
            if any(w in line for w in ("Test passed", "Test failed", "loaded", "Unknown", "Incorrect", "Invalid")):
                out.append(line.split("]: ", 1)[-1].removeprefix("System chat: "))
                break
    return out


# region files in vanilla's format, so the saved light can be read back
ANVIL = '[world.chunk]\ntype = "anvil"\n'


def open_world(root, side, version, commands):
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copytree(W.WORK / f"{version}-terrain/old/world", root / "world")
    server = W.vanilla(root, W.CURRENT_JAR) if side == "vanilla" else W.pumpkin(root, ANVIL)
    try:
        server.ask("tick freeze")
        time.sleep(60)  # the forced chunks load
        answers = ask_all(server, commands)
        server.ask("save-all flush", 10)
        return answers
    finally:
        server.stop()
        (W.WORK / f"{version}-terrain/{side}.log").write_text("\n".join(server.log))


def light_of(root):
    """{(cx, cz, section, kind): 2048 bytes} of the chunks in the middle of the forced area (all neighbours loaded)."""
    region = root / "world/dimensions/minecraft/overworld/region"
    if not region.exists():
        region = root / "dimensions/minecraft/overworld/region"
    out, lit = {}, set()
    for (cx, cz), chunk in anvil.read_dimension_chunks(region).items():
        if not (2 <= cx < 14 and 2 <= cz < 14):
            continue
        if chunk.get("isLightOn"):
            lit.add((cx, cz))
        for section in chunk["sections"]:
            for kind in ("BlockLight", "SkyLight"):
                if kind in section:
                    out[(cx, cz, int(section["Y"]), kind)] = bytes(v & 255 for v in section[kind])
    return out, lit


def compare_light(vroot, proot):
    """Both servers light the upgraded chunks again. A section one side does not store is compared as dark."""
    (a, lit_a), (b, lit_b) = light_of(vroot), light_of(proot)
    cells = differ = 0
    for key in set(a) | set(b):
        x, y = a.get(key), b.get(key)
        if x is None or y is None:  # not stored: only a difference when the other side has light that is neither 0 nor 15
            other = x or y
            if set(other) <= {0, 255}:
                continue
            x, y = x or bytes(2048), y or bytes(2048)
        cells += 4096
        differ += sum((p & 15 != q & 15) + (p >> 4 != q >> 4) for p, q in zip(x, y))
    print(f"datafix_terrain light: lit chunks vanilla {len(lit_a)} pumpkin {len(lit_b)}, {cells} stored cells, "
          f"{differ} differ")
    return differ


def refusal(version):
    """One chunk of the old world claims to be from before 1.18: the server must stop cleanly and leave it alone."""
    base = W.WORK / f"{version}-terrain"
    root = base / "refusal"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copytree(base / "old/world", root / "world")
    anvil.patch_chunks(root / "world/region", {(1, 1): lambda chunk: chunk[1].__setitem__("DataVersion", (3, 2730))})
    before = anvil.read_region_payloads(root / "world/region/r.0.0.mca")[(1, 1)][1]
    # anvil storage, so the untouched chunk can be read back (the default converts regions at start)
    server = W.pumpkin(root, '[world.chunk]\ntype = "anvil"\n')
    try:
        code = server.p.wait(timeout=240)
    except Exception:  # noqa: BLE001 - still running: not stopped
        code = None
        server.stop()
    log = "\n".join(server.log)
    after = anvil.read_region_payloads(root / "world/dimensions/minecraft/overworld/region/r.0.0.mca")[(1, 1)][1]
    ok = code == 0 and "Refusing to load" in log and after == before
    print(f"datafix_terrain refusal: exit {code}, message {'Refusing to load' in log}, chunk unchanged {after == before}")
    if ok:
        shutil.rmtree(root)
    return 0 if ok else 1


def main():
    version = sys.argv[1]
    if "--refusal" in sys.argv:
        return refusal(version)
    base = W.WORK / f"{version}-terrain"
    if not (base / "old/world/level.dat").exists():
        server = W.vanilla(base / "old", W.CACHE / f"old/{version}.jar", flat=False)
        try:
            server.ask("forceload add 0 0 255 255")
            time.sleep(90)
            server.ask("save-all flush", 5)
        finally:
            server.stop()
    blocks, biomes, n_states, n_biomes = samples(base / "old/world/region")
    commands = blocks + biomes
    a = open_world(base / "vanilla", "vanilla", version, commands)
    b = open_world(base / "pumpkin", "pumpkin", version, commands)
    bad = [(c, x, y) for c, x, y in zip(commands, a, b) if x != y]
    for c, x, y in bad[:40]:
        print(f"DIFF {c}: vanilla `{x}` pumpkin `{y}`")
    unknown = sorted({line.split("]: ")[-1][:120] for line in (base / "pumpkin.log").read_text().splitlines()
                      if "Unknown block" in line})
    for line in unknown[:10]:
        print(line)
    passed = sum("passed" in y for y in b)
    print(f"datafix_terrain {version}: {len(commands)} checks ({n_states} block states, {n_biomes} biomes), "
          f"{passed} passed on pumpkin, {len(bad)} differences, {len(unknown)} unknown block names")
    light = compare_light(base / "vanilla", base / "pumpkin")
    if "--keep" not in sys.argv:
        for side in ("vanilla", "pumpkin"):
            shutil.rmtree(base / side, ignore_errors=True)
    return 1 if bad or unknown or light else 0


if __name__ == "__main__":
    sys.exit(main())
