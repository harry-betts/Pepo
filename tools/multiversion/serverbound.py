#!/usr/bin/env python3
"""Serverbound layouts of an older version, read by Pumpkin in that version.

  python3 tools/multiversion/serverbound.py <version> [<samples>]

<samples> are "serverbound <state> <name> <hex payload>" lines generated with that version's own jar
(`wire.py <version> gen > <file>`; generated here when omitted, cached under .local/multiversion/<version>/). Each is
given to Pumpkin's `ServerPacket::read` for that version (the `pumpkin-parity packets` probe with
PARITY_MV_PROTOCOL set); every reader must consume the payload exactly. Build the probe first:
tools/parity/cargo_locked.sh build --profile parity -p pumpkin-parity
"""
import gzip
import json
import os
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import wire  # noqa: E402
from samples import PROBE  # noqa: E402


def varint(v):
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def main():
    version = sys.argv[1]
    data = json.loads(gzip.open(ROOT / "assets" / "multiversion" / f"{version}.json.gz").read())
    work = ROOT / ".local" / "multiversion" / version
    work.mkdir(parents=True, exist_ok=True)
    src = Path(sys.argv[2]) if len(sys.argv) > 2 else work / "gen.txt"
    if not src.exists():
        src.write_text(wire.run(version, "gen", capture=True))
    rows = []
    for line in src.read_text().splitlines():
        p = line.split(" ")
        if len(p) < 3 or p[0] != "serverbound":
            continue
        d, state, name = p[:3]
        payload = p[3] if len(p) > 3 else ""
        pid = data["packets"][d][state].index(name)
        rows.append((state, name, pid, varint(pid).hex() + payload))
    corpus = work / "serverbound_corpus.txt"
    corpus.write_text("".join(f"serverbound {s} {i} {n} {h}\n" for s, n, i, h in rows))
    out = subprocess.run([str(PROBE), "packets", str(corpus)], capture_output=True, text=True, check=True,
                         env=dict(os.environ, PARITY_MV_PROTOCOL=str(data["protocol"]))).stdout.splitlines()
    tally = Counter()
    bad = defaultdict(list)
    noreader = Counter()
    for (s, n, _, h), r in zip(rows, out):
        k = r.split(" ")[0]
        tally[k] += 1
        if r == "NOREADER":
            noreader[(s, n)] += 1
        elif r != "ok":
            bad[(s, n)].append((h, r))
    types = len({(s, n) for s, n, _, _ in rows})
    print(f"{version}: {len(rows)} vanilla serverbound samples of {types} packet types, {dict(tally)}")
    for (s, n), v in sorted(bad.items()):
        print(f"  {s} {n}: {len(v)} bad, e.g. {v[0][0][:80]} -> {v[0][1][:160]}")
    for (s, n), c in sorted(noreader.items()):
        print(f"  no Pumpkin reader: {s} {n} ({c})")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
