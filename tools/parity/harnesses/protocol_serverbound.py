"""Serverbound packet layouts: vanilla generates valid encodings (decode of pseudo-random small bytes with the real
StreamCodecs, kept when the re-encoding is canonical); Pumpkin's ServerPacket::read must accept each one and consume
exactly all payload bytes."""
NAME = "protocol_serverbound"
AREA = "serverbound packet field layouts (pumpkin-protocol java/server)"


def run(lab, fresh, show):
    import subprocess
    subprocess.run(["python3", str(lab.PARITY / "gen_packet_readers.py")], check=True)
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    samples = lab.run_oracle("PacketSamplesOracle", dummy, "gen", "serverbound", cache=not fresh).splitlines()
    corpus = lab.LOCAL / "corpus" / "protocol_serverbound.txt"
    corpus.parent.mkdir(parents=True, exist_ok=True)
    corpus.write_text("\n".join(samples) + "\n")
    got = lab.run_probe("packets", corpus).splitlines()
    bad = 0
    noreader = {}
    byname = {}
    for line, r in zip(samples, got):
        d, s, i, n, hx = line.split(" ")
        if hx == "NONE":
            continue
        if r == "NOREADER":
            noreader[(s, n)] = noreader.get((s, n), 0) + 1
            continue
        if r != "ok":
            bad += 1
            byname.setdefault((s, n), []).append((hx, r))
    for (s, n), v in sorted(byname.items()):
        print(f"  {s} {n}: {len(v)} bad e.g. {v[0][0][:80]} -> {v[0][1][:120]}")
    for (s, n) in sorted(noreader):
        print(f"  NO PUMPKIN READER: {s} {n}")
    return {"cases": len(samples), "mismatches": bad + len(noreader)}
