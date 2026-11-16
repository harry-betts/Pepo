"""Packet ids per (direction, state): vanilla ProtocolInfo details vs assets/packets.json and the generated
pumpkin-data packet.rs constants."""
import json
import re

NAME = "protocol_ids"
AREA = "packet ids (assets/packets.json, pumpkin-data generated/packet.rs)"


def run(lab, fresh, show):
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    van = {}
    for line in lab.run_oracle("ProtocolIdsOracle", dummy, cache=not fresh).splitlines():
        d, s, i, n = line.split()
        van[(d, s, n.removeprefix("minecraft:").replace("/", "_"))] = int(i)
    pj = json.loads((lab.ROOT / "assets" / "packets.json").read_text())
    got_json = {}
    for d in ("serverbound", "clientbound"):
        for s, pk in pj.get(d, {}).items():
            s = "configuration" if s == "config" else s
            for n, i in pk.items():
                n = n.replace("/", "_")
                got_json[(d, s, n)] = i
    rs = (lab.ROOT / "crates/pumpkin-data/src/generated/packet.rs").read_text()
    got_rs = {}
    d = s = None
    rs = re.sub(r"=\s*\n\s*", "= ", rs)
    for line in rs.splitlines():
        m = re.match(r"\s*pub mod (\w+) \{", line)
        if m:
            if m.group(1) in ("serverbound", "clientbound"):
                d = m.group(1)
            else:
                s = "configuration" if m.group(1) == "config" else m.group(1)
            continue
        m = re.match(r"\s*pub const (\w+): [\w:]+ = [\w:]+PacketId\((-?\d+)i32(?:, [\w:]+)?\);", line)
        if m and d and s:
            got_rs[(d, s, m.group(1).lower())] = int(m.group(2))
    bad = 0
    for label, got in (("packets.json", got_json), ("packet.rs", got_rs)):
        for k, v in sorted(van.items()):
            if got.get(k) != v:
                bad += 1
                if bad <= show * 4:
                    print(f"  {label}: {k} vanilla={v} pumpkin={got.get(k)}")
        for k in sorted(set(got) - set(van)):
            if label == "packets.json":
                bad += 1
                print(f"  {label}: extra {k}={got[k]}")
    # coverage: every vanilla packet should have a #[java_packet(..)] struct in pumpkin-protocol
    consts = {}
    d = s = None
    for line in rs.splitlines():
        m = re.match(r"\s*pub mod (\w+) \{", line)
        if m:
            if m.group(1) in ("serverbound", "clientbound"):
                d = m.group(1)
            else:
                s = "configuration" if m.group(1) == "config" else m.group(1)
            continue
        m = re.match(r"\s*pub const (\w+): [\w:]+ = (.*);", line)
        if m and d and s:
            consts[(d, s, m.group(1))] = m.group(2)

    def res(k):
        mm = re.search(r"PacketId\((-?\d+)i32(?:, [\w:]+)?\)", consts[k])
        return int(mm.group(1)) if mm else res((k[0], k[1], consts[k]))

    covered = set()
    for f in (lab.ROOT / "crates").rglob("*.rs"):
        t = f.read_text()
        for m in re.finditer(r"#\[java_packet\((\w+)\)\]", t):
            n = m.group(1)
            pm = re.search(r"java/(client|server)/(\w+)/", str(f))
            if pm:
                dd = "clientbound" if pm.group(1) == "client" else "serverbound"
                ss = "configuration" if pm.group(2) == "config" else pm.group(2)
                cands = [(dd, ss)]
            else:
                cands = [(dd, ss) for (dd, ss, nn) in consts if nn == n
                         and re.search(r"packet::%s::%s\b" % (dd, "config" if ss == "configuration" else ss), t)]
            for dd, ss in cands:
                if (dd, ss, n) in consts:
                    covered.add((dd, ss, res((dd, ss, n))))
    # structs with a manual MultiVersionJavaPacket impl reference the id constant through a `use` instead
    for f in (lab.ROOT / "crates/pumpkin-protocol/src/java").rglob("*.rs"):
        t = f.read_text()
        for m in re.finditer(r"packet::(clientbound|serverbound)::(\w+)::(\{[^}]*\}|\w+)", t):
            dd, ss = m.group(1), "configuration" if m.group(2) == "config" else m.group(2)
            for n in re.findall(r"[A-Z0-9_]+", m.group(3)):
                if (dd, ss, n) in consts:
                    covered.add((dd, ss, res((dd, ss, n))))
    missing = [(k, v) for k, v in sorted(van.items()) if (k[0], k[1], v) not in covered]
    print(f"  vanilla packets without a #[java_packet] struct: {len(missing)}")
    for k, v in missing:
        print(f"    {k[0]} {k[1]} {v} {k[2]}")
    return {"cases": 2 * len(van), "mismatches": bad}
