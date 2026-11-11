"""Clientbound packet layouts: Pumpkin encodes hand-built instances (tools/pumpkin-parity/src/clientbound.rs); the
vanilla StreamCodec must decode them without leftover bytes and re-encode to the identical bytes."""
import subprocess

NAME = "protocol_clientbound"
AREA = "clientbound packet encoders (pumpkin-protocol java/client)"


def run(lab, fresh, show):
    exe = lab.probe_binary()
    r = subprocess.run([str(exe), "clientbound"], capture_output=True, text=True)
    if r.returncode:
        raise SystemExit("clientbound probe failed:\n" + r.stderr[-3000:])
    rows = [l.split(" ") for l in r.stdout.splitlines() if l.strip()]
    corpus = lab.LOCAL / "corpus" / "protocol_clientbound.txt"
    corpus.parent.mkdir(parents=True, exist_ok=True)
    corpus.write_text("\n".join(f"{d} {s} {h}" for d, s, h, _ in rows) + "\n")
    got = lab.run_oracle("PacketSamplesOracle", corpus, "check", cache=False).splitlines()
    bad = semantic_reencodes = 0
    if len(got) != len(rows):
        bad += abs(len(rows) - len(got))
        print(f"  oracle result count mismatch: expected {len(rows)}, received {len(got)}")
        for extra in got[len(rows):len(rows) + show * 4]:
            print(f"  unexpected oracle result: {extra[:140]}")
    for index, (d, s, h, label) in enumerate(rows):
        if index >= len(got):
            if bad <= show * 4:
                print(f"  {s} {label}: missing oracle result")
            continue
        g = got[index]
        if g == "ok " + h:
            continue
        # `same` is emitted only when vanilla's decoded packet equals the packet
        # obtained by decoding its canonical re-encoding. This handles semantic
        # collection/compound ordering without accepting arbitrary byte shuffles.
        if g.startswith("same "):
            semantic_reencodes += 1
            continue
        else:
            bad += 1
            if bad <= show * 4:
                print(f"  {s} {label}: pumpkin={h[:100]}\n      vanilla={g[:140]}")
    if semantic_reencodes:
        print(f"  {semantic_reencodes} packets decode to the same vanilla packet after canonical re-encoding")
    return {"cases": len(rows), "mismatches": bad}
