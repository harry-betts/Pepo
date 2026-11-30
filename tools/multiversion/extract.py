#!/usr/bin/env python3
"""Extract the per-version id tables multi-version support needs from an official server jar.

  python3 tools/multiversion/extract.py <version> [<version> ...]

Downloads the official server jar for <version> from Mojang's version manifest into a cache outside the repository
(~/.cache/pumpkin-mv/jars/<version>, override with PUMPKIN_MV_CACHE), runs the vanilla data generator on it
(`--reports --server`) and writes the compact names-and-ids file assets/multiversion/<version>.json. Only names, ids
and property layouts are written: no Mojang code, assets or full data files end up in the repository.
Then run `cargo run --locked -p pumpkin-codegen -- multiversion` to regenerate the tables.
"""
import gzip
import hashlib
import itertools
import json
import os
import subprocess
import sys
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "assets" / "multiversion"
CACHE = Path(os.environ.get("PUMPKIN_MV_CACHE", Path.home() / ".cache" / "pumpkin-mv" / "jars"))
MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"

# Data-driven registries whose entry order (sorted by id, the order vanilla loads them in) defines network ids.
DATA_REGISTRIES = [
    "banner_pattern", "cat_sound_variant", "cat_variant", "chat_type", "chicken_sound_variant", "chicken_variant",
    "cow_sound_variant", "cow_variant", "damage_type", "decorated_pot_pattern", "dialog", "dimension_type",
    "enchantment", "frog_variant", "instrument", "jukebox_song", "painting_variant", "pig_sound_variant",
    "pig_variant", "sulfur_cube_archetype", "test_environment", "test_instance", "timeline", "trim_material",
    "trim_pattern", "wolf_sound_variant", "wolf_variant", "world_clock", "worldgen/biome", "zombie_nautilus_variant",
]


def fetch_jar(version):
    d = CACHE / version
    jar = d / "server.jar"
    if jar.exists():
        return jar
    d.mkdir(parents=True, exist_ok=True)
    manifest = json.load(urllib.request.urlopen(MANIFEST))
    entry = next((v for v in manifest["versions"] if v["id"] == version), None)
    if entry is None:
        sys.exit(f"unknown version {version}")
    meta = json.load(urllib.request.urlopen(entry["url"]))
    server = meta["downloads"]["server"]
    data = urllib.request.urlopen(server["url"]).read()
    if hashlib.sha1(data).hexdigest() != server["sha1"]:
        sys.exit(f"sha1 mismatch for {version} server jar")
    jar.write_bytes(data)
    return jar


def generate(version, jar):
    d = jar.parent
    for flag, out in (("--reports", "gen"), ("--server", "gensrv")):
        if (d / out).exists():
            continue
        subprocess.run(["java", "-Xmx2G", "-DbundlerMainClass=net.minecraft.data.Main", "-jar", str(jar), flag,
                        "--output", out], cwd=d, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def protocol_of(jar):
    with zipfile.ZipFile(jar) as z:
        for name in z.namelist():
            if name.startswith("META-INF/versions/") and name.endswith(".jar"):
                inner = zipfile.ZipFile(z.open(name))
                return json.loads(inner.read("version.json"))["protocol_version"]
    sys.exit("no inner server jar")


def blocks_of(path):
    """Blocks in state-id order: [name, default state offset, [[property, [values in enumeration order]], ...]]."""
    raw = json.loads(path.read_text())
    blocks = sorted(raw.items(), key=lambda kv: min(s["id"] for s in kv[1]["states"]))
    out, next_id = [], 0
    for name, block in blocks:
        states = sorted(block["states"], key=lambda s: s["id"])
        assert states[0]["id"] == next_id, name
        next_id += len(states)
        # Vanilla enumerates states over the properties sorted by name, the last one varying fastest.
        keys = sorted(block.get("properties", {}))
        values = {k: [] for k in keys}
        for s in states:
            for k in keys:
                if s["properties"][k] not in values[k]:
                    values[k].append(s["properties"][k])
        combos = list(itertools.product(*[values[k] for k in keys]))
        assert len(combos) == len(states), name
        for c, s in zip(combos, states):
            assert all(s["properties"][k] == c[i] for i, k in enumerate(keys)), name
        default = next(i for i, s in enumerate(states) if s.get("default"))
        out.append([name.removeprefix("minecraft:"), default, [[k, values[k]] for k in keys]])
    return out


def strip(name):
    return name.removeprefix("minecraft:")


def extract(version):
    jar = fetch_jar(version)
    generate(version, jar)
    rep = jar.parent / "gen" / "reports"
    packets = json.loads((rep / "packets.json").read_text())
    compact_packets = {}
    for phase, dirs in packets.items():
        for direction, entries in dirs.items():
            ordered = sorted(entries.items(), key=lambda kv: kv[1]["protocol_id"])
            assert [e[1]["protocol_id"] for e in ordered] == list(range(len(ordered)))
            compact_packets.setdefault(direction, {})[phase] = [strip(n) for n, _ in ordered]
    registries = {}
    for reg, body in json.loads((rep / "registries.json").read_text()).items():
        ordered = sorted(body["entries"].items(), key=lambda kv: kv[1]["protocol_id"])
        registries[strip(reg)] = [strip(n) for n, _ in ordered]
    data_root = jar.parent / "gensrv" / "data" / "minecraft"
    data_registries = {}
    for reg in DATA_REGISTRIES:
        d = data_root / reg
        if not d.is_dir():
            continue
        names = sorted(str(p.relative_to(d))[:-5] for p in d.rglob("*.json"))
        data_registries[reg] = names
    # Ids that live in code, not in a report: entity data serializers, from the wire oracle run on this jar.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import wire  # noqa: PLC0415 (wire imports this module)
    wire.classpath(version)
    inner = wire.server_jar(version)
    serializers = {}
    for line in wire.run(version, "tables", str(inner), capture=True).splitlines():
        parts = line.split(" ")
        if parts[0] == "serializer":
            serializers[int(parts[1])] = parts[2].lower()
    assert sorted(serializers) == list(range(len(serializers)))
    registries["entity_data_serializer"] = [serializers[i] for i in range(len(serializers))]
    # Synched entity data per entity type (read with javap): [declaring class.field, id, serializer] along the class chain.
    import entity_data  # noqa: PLC0415

    entity_rows = entity_data.entity_data(
        wire.classpath(version), registries["entity_data_serializer"], set(registries["entity_type"])
    )
    doc = {
        "version": version,
        "protocol": protocol_of(jar),
        "packets": compact_packets,
        "blocks": blocks_of(rep / "blocks.json"),
        "registries": registries,
        "data_registries": data_registries,
        "entity_data": entity_rows,
    }
    OUT.mkdir(parents=True, exist_ok=True)
    target = OUT / f"{version}.json.gz"
    payload = json.dumps(doc, separators=(",", ":"), sort_keys=True).encode()
    # mtime=0 keeps the archive byte-identical across runs.
    target.write_bytes(gzip.compress(payload, mtime=0))
    print(f"{version}: protocol {doc['protocol']}, {len(doc['blocks'])} blocks, {target.stat().st_size} bytes")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    for v in sys.argv[1:]:
        extract(v)
