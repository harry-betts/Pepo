#!/usr/bin/env python3
"""Capture the full registry data the official server of an older version sends to a client without its core pack.

  python3 tools/multiversion/registry_capture.py <version>

Starts the official server (offline, temporary world under .local/), connects a client of that protocol that answers
`select_known_packs` with no packs, and records every `registry_data` packet of the configuration phase: per registry, the
entries in order with their network NBT (the bytes vanilla's RegistrySynchronization writes). Writes
assets/multiversion/<version>.registry_data.json.gz: [["registry id", [["entry id", "nbt hex"], ...]], ...] in the order
vanilla sent them. Pumpkin sends
these to an older client that does not have the core pack (crates/pumpkin-core/src/net/java/login/known_packs.rs).
Also writes assets/multiversion/<version>.tags.bin.gz: the raw payload of that server's configuration `update_tags`
(the version's own vanilla tags, in its own ids), which Pumpkin sends to every client of that version.
Generated data, never edited by hand.
"""
import gzip
import importlib.util
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(ROOT / "tools" / "parity"))
sys.path.insert(0, str(ROOT / "tools" / "parity" / "bot"))
import bot  # noqa: E402
from proto import Buf  # noqa: E402


def harness():
    spec = importlib.util.spec_from_file_location("l3_scn_conn", ROOT / "tools" / "parity" / "harnesses" / "l3_scn_conn.py")
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def parse(payload):
    b = Buf(payload)
    rid = b.string()
    entries = []
    for _ in range(b.varint()):
        key, has = b.string(), b.bool()
        start = b.i
        if has:
            b.nbt()
        entries.append([key, payload[start:b.i].hex() if has else None])
    return rid, entries


def main():
    version = sys.argv[1]
    h = harness()
    data = h.mv_data(version)
    work = ROOT / ".local" / "multiversion" / version / "registry_capture"
    port = h.lab.free_port()
    srv = bot.vanilla_server(version, work, port)
    try:
        c = h.Client(port, data, core=False)
        end = time.time() + 120
        while time.time() < end and not any(n in ("finish_configuration", "_closed") for _, n, _ in c.log):
            time.sleep(0.2)
        c.close()
    finally:
        srv.stop()
    out = []
    for state, name, payload in c.log:
        if state == "configuration" and name == "registry_data":
            out.append(list(parse(payload)))
    if not out or any(e[1] is None for _, v in out for e in v):
        raise SystemExit(f"unexpected capture: {len(out)} registries, entries without data present")
    tags = [payload for state, name, payload in c.log if state == "configuration" and name == "update_tags"]
    if len(tags) != 1:
        raise SystemExit(f"expected one configuration update_tags, got {len(tags)}")
    tdest = ROOT / "assets" / "multiversion" / f"{version}.tags.bin.gz"
    tdest.write_bytes(gzip.compress(tags[0], 9, mtime=0))
    print(f"{version}: update_tags {len(tags[0])} bytes -> {tdest} ({tdest.stat().st_size} bytes)")
    dest = ROOT / "assets" / "multiversion" / f"{version}.registry_data.json.gz"
    dest.write_bytes(gzip.compress(json.dumps(out, separators=(",", ":"), sort_keys=False).encode(), 9, mtime=0))
    print(f"{version}: {len(out)} registries, {sum(len(v) for _, v in out)} entries -> {dest} ({dest.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
