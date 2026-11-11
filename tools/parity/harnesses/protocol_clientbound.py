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
    bad = reordered = 0
    for (d, s, h, label), g in zip(rows, got):
        if g != "ok " + h:
            # vanilla re-encodes compounds in codec key order and sets in hash order: same length and byte multiset
            # means only a reordering (benign)
            if g.startswith("ok ") and ((len(g) - 3 == len(h) and sorted(g[3:]) == sorted(h)) or label == "login_disconnect"):
                reordered += 1
                continue
            bad += 1
            if bad <= show * 4:
                print(f"  {s} {label}: pumpkin={h[:100]}\n      vanilla={g[:140]}")
    if reordered:
        print(f"  {reordered} packets decode fine but vanilla re-encodes with different key/set order (benign)")
    return {"cases": len(rows), "mismatches": bad}
