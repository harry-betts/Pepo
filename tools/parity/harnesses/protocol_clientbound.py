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
    bad = 0
    for (d, s, h, label), g in zip(rows, got):
        if g != "ok " + h:
            bad += 1
            if bad <= show * 4:
                print(f"  {s} {label}: pumpkin={h[:100]}\n      vanilla={g[:140]}")
    return {"cases": len(rows), "mismatches": bad}
