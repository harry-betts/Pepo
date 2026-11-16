#!/usr/bin/env python3
"""Pumpkin-written packet samples in an older version, checked with that version's vanilla decoder.

  python3 tools/multiversion/samples.py <version>

Runs the `pumpkin-parity clientbound` probe (the hand-built packets of the protocol_clientbound harness) with
PARITY_MV_PROTOCOL set, names each packet by its id in that version's packet table and decodes it with
`wire.py <version> check`. Build the probe first: tools/parity/cargo_locked.sh build --profile parity -p pumpkin-parity
"""
import gzip
import json
import os
import subprocess
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import wire  # noqa: E402

PROBE = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "parity" / "pumpkin-parity"


def varint(b):
    v = shift = i = 0
    while True:
        x = b[i]
        v |= (x & 0x7F) << shift
        i += 1
        if not x & 0x80:
            return v, i
        shift += 7


def main():
    version = sys.argv[1]
    data = json.loads(gzip.open(ROOT / "assets" / "multiversion" / f"{version}.json.gz").read())
    out = subprocess.run([str(PROBE), "clientbound"], capture_output=True, text=True, check=True,
                         env=dict(os.environ, PARITY_MV_PROTOCOL=str(data["protocol"]))).stdout
    rows, skipped = [], []
    for line in out.splitlines():
        d, state, h, label = line.split(" ")[:4]
        if h == "-":
            skipped.append(label)
            continue
        raw = bytes.fromhex(h)
        pid, n = varint(raw)
        name = data["packets"][d][state][pid]
        rows.append((d, state, name, label, raw[n:].hex()))
    tmp = ROOT / ".local" / "multiversion" / version / "samples.txt"
    tmp.parent.mkdir(parents=True, exist_ok=True)
    tmp.write_text("".join(f"{d} {s} {n} {p}\n" for d, s, n, _, p in rows))
    res = wire.run(version, "check", str(tmp), capture=True).splitlines()
    tally = Counter(r.split(" ")[0] for r in res)
    print(f"{version}: {len(rows)} Pumpkin-written packets, {dict(tally)}; not sent to this version: {skipped}")
    bad = 0
    for (d, s, n, label, _), r in zip(rows, res):
        # The probe's chunk samples carry opaque synthetic section bytes (framing only), so the per-section
        # check of the oracle does not apply to them.
        if r.startswith("ERR chunk section") and n == "level_chunk_with_light":
            continue
        if r.split(" ")[0] not in ("ok", "same", "different"):
            bad += 1
            print(f"  {s} {n} ({label}): {r[:220]}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
