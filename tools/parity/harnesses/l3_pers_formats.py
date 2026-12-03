"""PERS-01 (region file formats): compression types and external `.mcc` chunks, written and read across the two servers.

Origins (each a real server that writes a world): vanilla with the default compression and with `region-file-compression=lz4` / `none`;
Pumpkin with ZLib, GZip and LZ4. Each origin builds marker blocks and a named chest item in the chunks (0..3, 0) and puts 60 barrels of
random `custom_data` strings in chunk (4, 0), so that chunk is larger than 255 sectors and must be written to `c.4.0.mcc`.

Checks (`  <name>: ok | 1 mismatch(es)`):
  * `<origin>_written`   the origin wrote the expected compression byte in the region file and the big chunk to a `.mcc` stub;
  * `<loader>_reads_<origin>`  the other (and for the rewritten worlds both) server reads every marker, chest and the big barrels;
  * `<loader>_reads_rewritten_<kind>`  a copy of the vanilla world whose chunks were re-encoded as gzip / uncompressed / LZ4Block / external
    `.mcc` is read by both servers;
  * `<loader>_missing_mcc`  a stub whose `.mcc` file is gone: the server stays up and the other chunks are intact.
Run: `python3 tools/parity/parity.py l3_pers_formats`."""
import gzip
import os
import random
import shutil
import struct
import sys
import time
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import anvil  # noqa: E402
import e2e_import as E  # noqa: E402
import l2_pers as P  # noqa: E402
import server_ops as so  # noqa: E402

NAME = "l3_pers_formats"
AREA = "region compression types and external .mcc chunks across vanilla and Pumpkin (PERS-01)"
Y = 250
MARKS = ("gold_block", "diamond_block", "emerald_block", "lapis_block")
N_BIG = 60


def big_string(i):
    rng = random.Random(1000 + i)
    return "".join(rng.choice("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/") for _ in range(30000))


def big_pos(i):
    return 64 + i % 10, Y, i // 10


def build(s):
    s.cmd("gamerule spawn_mobs false")
    s.cmd("forceload add 0 0 79 15")
    if not P.wait_loaded(s, [(8, 64, 8), (72, 64, 8)], 180):
        raise SystemExit("build area did not load")
    for k, m in enumerate(MARKS):
        x = 16 * k + 4
        s.cmd(f"setblock {x} {Y} 4 minecraft:{m}")
        s.cmd(f'setblock {x + 1} {Y} 4 minecraft:chest{{Items:[{{Slot:0b,id:"minecraft:stick",count:{k + 1},components:{{"minecraft:custom_name":"m{k}"}}}}]}}')
    for i in range(N_BIG):
        x, y, z = big_pos(i)
        s.cmd(f'setblock {x} {y} {z} minecraft:barrel{{Items:[{{Slot:0b,id:"minecraft:stick",count:1,components:{{"minecraft:custom_data":{{s:"{big_string(i)}"}}}}}}]}}')
    time.sleep(3)
    s.drain()
    P.q(s, "save-all flush", 3.0)
    time.sleep(3)


def stop(s):
    s.drain()
    s.cmd("stop")
    s.p.wait(timeout=180)


def region_dir(world):
    return P.dim_dir(world, "region")


def records(world):
    """chunk x (z = 0) -> compression byte of its record in r.0.0.mca (None when absent)."""
    d = (region_dir(world) / "r.0.0.mca").read_bytes()
    out = {}
    for cx in range(5):
        loc = struct.unpack_from(">I", d, cx * 4)[0]
        out[cx] = d[(loc >> 8) * 4096 + 4] if loc >> 8 else None
    return out


def lz4_block_stream(data):
    """lz4-java `LZ4BlockOutputStream` framing with stored (raw) blocks."""
    def xxh32(b, seed):
        M = 0xffffffff
        P1, P2, P3, P4, P5 = 2654435761, 2246822519, 3266489917, 668265263, 374761393
        rot = lambda v, r: ((v << r) | (v >> (32 - r))) & M
        n, i = len(b), 0
        if n >= 16:
            v = [(seed + P1 + P2) & M, (seed + P2) & M, seed & M, (seed - P1) & M]
            while i <= n - 16:
                for j in range(4):
                    v[j] = (rot((v[j] + struct.unpack_from("<I", b, i)[0] * P2) & M, 13) * P1) & M
                    i += 4
            h = (rot(v[0], 1) + rot(v[1], 7) + rot(v[2], 12) + rot(v[3], 18)) & M
        else:
            h = (seed + P5) & M
        h = (h + n) & M
        while i <= n - 4:
            h = (rot((h + struct.unpack_from("<I", b, i)[0] * P3) & M, 17) * P4) & M
            i += 4
        while i < n:
            h = (rot((h + b[i] * P5) & M, 11) * P1) & M
            i += 1
        h = ((h ^ (h >> 15)) * P2) & M
        h = ((h ^ (h >> 13)) * P3) & M
        return h ^ (h >> 16)

    out = bytearray()
    for off in range(0, len(data), 32768):
        blk = data[off:off + 32768]
        # token: raw method 0x10 | compression level (block size 1 << (10 + 5) = 32 KiB)
        out += b"LZ4Block" + bytes([0x10 | 5]) + struct.pack("<III", len(blk), len(blk), xxh32(blk, 0x9747b28c) & 0x0fffffff) + blk
    out += b"LZ4Block" + bytes([0x10 | 5]) + struct.pack("<III", 0, 0, 0)
    return bytes(out)


def rewrite(world):
    """Re-encode chunk 0 as gzip, 1 uncompressed, 2 LZ4Block, 3 external zlib `.mcc`; chunk 4 stays as the origin wrote it."""
    f = region_dir(world) / "r.0.0.mca"
    d = f.read_bytes()
    header, body, recs = bytearray(d[:8192]), bytearray(), {}
    for i in range(1024):
        loc = struct.unpack_from(">I", d, i * 4)[0]
        if not loc >> 8:
            continue
        pos = (loc >> 8) * 4096
        n = struct.unpack_from(">I", d, pos)[0]
        comp, raw = d[pos + 4], d[pos + 5:pos + 4 + n]
        if i < 4:
            nbt = anvil._decompress(comp, raw)
            if i == 0:
                comp, raw = 1, gzip.compress(nbt)
            elif i == 1:
                comp, raw = 3, nbt
            elif i == 2:
                comp, raw = 4, lz4_block_stream(nbt)
            else:
                (f.parent / "c.3.0.mcc").write_bytes(zlib.compress(nbt, 6))
                comp, raw = 130, b""
        recs[i] = struct.pack(">IB", len(raw) + 1, comp) + raw
    for i, rec in sorted(recs.items()):
        rec += b"\0" * (-len(rec) % 4096)
        struct.pack_into(">I", header, i * 4, ((2 + len(body) // 4096) << 8) | (len(rec) // 4096))
        body += rec
    f.write_bytes(bytes(header) + bytes(body))


def launch(lab, perf, kind, root, world=None, algo=None, vcomp=None):
    if kind == "vanilla":
        shutil.rmtree(root, ignore_errors=True)
        root.mkdir(parents=True)
        if world:
            shutil.copytree(world, root / "world", ignore=shutil.ignore_patterns("session.lock"))
        extra = {"region-file-compression": vcomp} if vcomp else {}
        port = lab.free_port()
        s = E.vanilla_world.Server(root, E.SEED, jvm_args=E.jvm(), extra_props={
            "pause-when-empty-seconds": "-1", "view-distance": "4", "simulation-distance": "4", "server-port": str(port),
            "online-mode": "false", "sync-chunk-writes": "true", **extra})
        s.port = port
        s.wait_for("Done (", 300)

        def drain(s=s):
            import queue
            try:
                while True:
                    s.q.get_nowait()
            except queue.Empty:
                pass
        if not hasattr(s, "drain"):
            s.drain = drain
        return s
    edits = [("world.chunk.compression", "algorithm", f'"{algo}"')] if algo else []
    s = E.launch_pumpkin(perf, lab, root, edits=edits, anvil_chunks=True, world_src=world, vd=4, sd=4)
    s.ready(300)
    return s


def read_back(s, skip=()):
    """-> list of failed facts."""
    s.cmd("forceload add 0 0 79 15")
    if not P.wait_loaded(s, [(8, 64, 8), (24, 64, 8), (72, 64, 8)], 180):
        return ["area not loaded"]
    time.sleep(1.0)
    bad = []
    for k, m in enumerate(MARKS):
        if k in skip:
            continue
        x = 16 * k + 4
        if P.passed(s, f"execute if block {x} {Y} 4 minecraft:{m}") is not True:
            bad.append(f"marker{k}")
        if P.passed(s, f'execute if data block {x + 1} {Y} 4 Items[{{id:"minecraft:stick",count:{k + 1}}}]') is not True:
            bad.append(f"chest{k}")
    for i in (0, N_BIG // 2, N_BIG - 1):
        x, y, z = big_pos(i)
        if P.passed(s, f'execute if data block {x} {y} {z} Items[{{components:{{"minecraft:custom_data":{{s:"{big_string(i)}"}}}}}}]') is not True:
            bad.append(f"big{i}")
    return bad


ORIGINS = {
    # name: (kind, pumpkin algorithm, vanilla region-file-compression, expected compression byte)
    "vanilla_deflate": ("vanilla", None, None, 2),
    "vanilla_lz4": ("vanilla", None, "lz4", 4),
    "vanilla_none": ("vanilla", None, "none", 3),
    "pumpkin_zlib": ("pumpkin", "ZLib", None, 2),
    "pumpkin_gzip": ("pumpkin", "GZip", None, 1),
    "pumpkin_lz4": ("pumpkin", "LZ4", None, 4),
    "pumpkin_none": ("pumpkin", "None", None, 3),
}


def run(lab, fresh=False, show=8):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    base = lab.LOCAL / "worlds" / "l3_pers_formats"
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir(parents=True)
    results = {}

    def check(name, bad):
        results[name] = bad
        print(f"  {name}: {'ok' if not bad else '1 mismatch(es) ' + ', '.join(bad[:10])}", flush=True)

    def load(name, kind, world, skip=()):
        s = launch(lab, perf, kind, base / "load", world=world)
        try:
            bad = read_back(s, skip)
            if name.endswith("missing_mcc") and not P.q(s, "list"):
                bad.append("server not answering")
            stop(s)
        finally:
            s.stop() if s.p.poll() is None else None
        check(name, bad)

    worlds = {}
    for origin, (kind, algo, vcomp, byte) in ORIGINS.items():
        root = base / origin
        s = launch(lab, perf, kind, root, algo=algo, vcomp=vcomp)
        try:
            build(s)
            stop(s)
        finally:
            s.stop() if s.p.poll() is None else None
        world = worlds[origin] = root / "world"
        rec = records(world)
        bad = [f"chunk{cx}={rec[cx]}" for cx in range(4) if rec[cx] != byte]
        if rec[4] != (byte | 128) or not (region_dir(world) / "c.4.0.mcc").exists():
            bad.append(f"big chunk not external (byte {rec[4]})")
        check(f"{origin}_written", bad)
        other = "pumpkin" if kind == "vanilla" else "vanilla"
        load(f"{other}_reads_{origin}", other, world)

    re_world = base / "rewritten" / "world"
    shutil.copytree(worlds["vanilla_deflate"], re_world, ignore=shutil.ignore_patterns("session.lock"))
    rewrite(re_world)
    for loader in ("vanilla", "pumpkin"):
        load(f"{loader}_reads_rewritten_gzip_none_lz4_external", loader, re_world)
    (region_dir(re_world) / "c.3.0.mcc").unlink()
    for loader in ("vanilla", "pumpkin"):
        load(f"{loader}_missing_mcc", loader, re_world, skip=(3,))
    if not os.environ.get("L3PERS_KEEP"):
        shutil.rmtree(base, ignore_errors=True)
    bad = sum(1 for v in results.values() if v)
    print(f"[{NAME}] {len(results)} cases, {bad} mismatches")
    return {"cases": len(results), "mismatches": bad}
