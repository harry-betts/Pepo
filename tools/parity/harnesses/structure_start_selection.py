"""Structure identity, start coordinates and piece counts, excluding bounding-box extents."""
import structure_starts

NAME = "structure_start_selection"
AREA = "pumpkin-world structure selection per chunk and generated piece counts"


def project(line):
    fields = line.split()
    if len(fields) != 8:
        raise ValueError(f"unexpected structure start record: {line!r}")
    # Keep selected structure identities and generated piece counts; geometric bounds are a separate area.
    return fields[0], fields[7]


def run(lab, fresh=False, show=8):
    structure_starts.run(lab, fresh, show)
    total = mismatches = 0
    for seed, dim, (x0, z0, x1, z1) in structure_starts.CASES:
        cs = [(x, z) for x in range(x0, x1 + 1) for z in range(z0, z1 + 1)]
        key = lab.sha(seed, dim, cs, lab.file_sha(lab.PARITY / "oracle" / "StructuresOracle.java"))[:12]
        work = lab.LOCAL / "worlds" / f"vstruct-{seed}-{dim}-{key}"
        vanilla = structure_starts.parse((work / "starts.out").read_text())
        pumpkin = structure_starts.parse((work / "pumpkin.out").read_text())
        for chunk in cs:
            total += 1
            a = sorted(project(line) for line in vanilla.get(chunk, []))
            b = sorted(project(line) for line in pumpkin.get(chunk, []))
            if a != b:
                mismatches += 1
                if mismatches <= show:
                    print(f"  projected start mismatch at {dim} seed={seed} chunk={chunk}: vanilla={a} pumpkin={b}")
    return {"cases": total, "mismatches": mismatches}
