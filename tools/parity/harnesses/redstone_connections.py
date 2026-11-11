"""Direct redstone wire connection-shape parity against vanilla RedstoneWireBlock."""
import json
import shutil
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "redstone_connections"
AREA = "redstone wire connection rules (vanilla RedstoneWireBlock vs Pumpkin get_connection_state)"
ORACLE = "RedstoneConnectionsOracle"
PROBE = "wire_connections"


def block(name, **props):
    state = {"Name": f"minecraft:{name}"}
    if props:
        state["Properties"] = {k: str(v).lower() if isinstance(v, bool) else str(v) for k, v in props.items()}
    return state


def row(blocks):
    return json.dumps({"blocks": [{"pos": list(pos), "state": state} for pos, state in blocks]}, separators=(",", ":"))


def _base_corpus():
    # Repeaters accept the facing axis, observers accept their facing direction,
    # and comparators inherit the generic signal-source/non-null-direction rule.
    dirs = {"north": (0, 0, -1), "east": (1, 0, 0), "south": (0, 0, 1), "west": (-1, 0, 0)}
    for kind in ("repeater", "comparator"):
        for facing in dirs:
            for side in dirs:
                yield row([(dirs[side], block(kind, facing=facing, **({"powered": True} if kind == "repeater" else {"powered": True, "mode": "compare"})))])
    for facing in dirs:
        for side in dirs:
            yield row([(dirs[side], block("observer", facing=facing, powered=True))])
    for lit in (False, True):
        for side in dirs:
            yield row([(dirs[side], block("redstone_torch", lit=lit))])
            for facing in dirs:
                yield row([(dirs[side], block("redstone_wall_torch", facing=facing, lit=lit))])
    # Baseline sources and non-sources distinguish isSignalSource from getSignal directionality.
    for name, props in [
        ("redstone_block", {}), ("lever", {"face": "wall", "facing": "north", "powered": True}),
        ("stone_button", {"face": "wall", "facing": "north", "powered": True}),
        ("target", {"power": 15}), ("stone", {}), ("redstone_lamp", {"lit": True}),
        ("redstone_wire", {"north": "none", "east": "none", "south": "none", "west": "none", "power": 0}),
    ]:
        for side in dirs.values():
            yield row([(side, block(name, **props))])
    # Cover the vertical step-up/step-down tests around a side connection.
    for name, facing in [("repeater", "north"), ("comparator", "south"), ("observer", "east"), ("redstone_torch", None)]:
        state = block(name, **({"facing": facing, "powered": True} if name in ("repeater", "comparator", "observer") else {"lit": True}))
        yield row([((1, 0, 0), block("stone")), ((1, -1, 0), state)])
        yield row([((1, 0, 0), block("stone")), ((1, 1, 0), state), ((1, 0, 0), block("stone"))])

    # Fixed-seed mixed neighborhoods catch interactions among simultaneous side candidates.
    import random
    rng = random.Random(0x52454453544f4e45)
    candidates = [
        block("redstone_torch", lit=True), block("redstone_torch", lit=False),
        *[block("repeater", facing=f, powered=True, delay=1) for f in dirs],
        *[block("comparator", facing=f, powered=True, mode="subtract") for f in dirs],
        *[block("observer", facing=f, powered=True) for f in ("north", "east", "south", "west", "up", "down")],
        block("lever", face="wall", facing="south", powered=True), block("stone"), block("redstone_block"),
    ]
    offsets = list(dirs.values()) + [(0, 1, 0), (0, -1, 0)]
    for _ in range(160):
        positions = rng.sample(offsets, rng.randint(1, 5))
        yield row([(p, rng.choice(candidates)) for p in positions])


def corpus():
    # Preserve the original 284 cross-state cases, then exercise the dot-specific
    # early return against identical neighborhoods. Cross does not bypass queries.
    original = list(_base_corpus())
    yield from original
    for line in original:
        value = json.loads(line)
        value["initial"] = "dot"
        yield json.dumps(value, separators=(",", ":"))

    # Direct step-up and step-down wire paths exercise geometry as well as the
    # neighbor's signal-source rule. These were absent from the initial corpus.
    for initial in ("cross", "dot"):
        for above in ("air", "glass", "stone"):
            for support in ("stone", "glass", "hopper", "oak_trapdoor"):
                for height in (-1, 1):
                    states = [((0, 1, 0), block(above)), ((1, height, 0), block("redstone_wire"))]
                    if height > 0:
                        states.append(((1, 0, 0), block(support)))
                    value = json.loads(row(states))
                    value["initial"] = initial
                    yield json.dumps(value, separators=(",", ":"))


def run(lab_, fresh=False, show=8):
    lines = list(corpus())
    corpus_path = lab_.LOCAL / "corpus" / f"{NAME}.txt"
    corpus_path.parent.mkdir(parents=True, exist_ok=True)
    corpus_path.write_text("\n".join(lines) + "\n")
    vanilla = lab_.run_oracle(ORACLE, corpus_path, cache=not fresh)
    if len(vanilla.splitlines()) != len(lines):
        raise SystemExit(f"wire oracle result count mismatch: {len(vanilla.splitlines())} for {len(lines)} cases")

    candidates = sorted((lab_.LOCAL / "worlds").glob("vanilla-*/world"))
    source = next((p for p in candidates if (p / "level.dat").exists() and (p / "data").is_dir()), None)
    if source is None:
        sys.exit("redstone_connections requires a cached vanilla world with level.dat and data under .local/parity/worlds")
    root = lab_.LOCAL / "worlds" / "pumpkin-wire-connections"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(source / "level.dat", root / "level.dat")
    shutil.copytree(source / "data", root / "data")
    probe = lab_.run_probe(PROBE, corpus_path, root)
    if len(probe.splitlines()) != len(lines):
        raise SystemExit(f"wire probe result count mismatch: {len(probe.splitlines())} for {len(lines)} cases")
    n, bad = lab_.diff(vanilla, probe, lines)
    for i, case, expected, actual in bad[:show]:
        print(f"  case {i}: {case[:240]}\n    vanilla: {expected}\n    pumpkin: {actual}")
    if len(bad) > show:
        print(f"  ... {len(bad) - show} more")
    return {"cases": n, "mismatches": len(bad)}
