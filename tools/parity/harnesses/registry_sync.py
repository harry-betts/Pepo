"""Registry sync data (registry_data packets): vanilla RegistryDataLoader + RegistrySynchronization.packRegistries
on the 26.3 datapack vs pumpkin-data `Registry::get_synced`. Registry order, entry order, entry presence and the
NBT payload (tag types, values; compound key order ignored) are compared."""
import subprocess
import sys

NAME = "registry_sync"
AREA = "registry sync data (pumpkin-data generated/registry.rs)"


def parse(text):
    regs = {}
    order = []
    for line in text.splitlines():
        r, e, h = line.split("|")
        if r not in regs:
            regs[r] = []
            order.append(r)
        regs[r].append((e, h))
    return order, regs


def run(lab, fresh, show):
    import nbt
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    vo, vr = parse(lab.run_oracle("RegistrySyncOracle", dummy, cache=not fresh))
    r = subprocess.run([str(lab.probe_binary()), "registry_sync"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(r.stderr[-2000:])
    po, pr = parse(r.stdout)
    bad = cases = 0
    extra_keys = {}
    shown = 0

    def note(msg):
        nonlocal bad, shown
        bad += 1
        shown += 1
        if shown <= show * 6:
            print("  " + msg)

    for reg in sorted(set(vo) | set(po)):
        if reg not in vr:
            note(f"registry {reg}: only in pumpkin ({len(pr[reg])} entries)")
            continue
        if reg not in pr:
            note(f"registry {reg}: missing in pumpkin ({len(vr[reg])} entries)")
            continue
        ve, pe = [x[0] for x in vr[reg]], [x[0] for x in pr[reg]]
        if ve != pe:
            miss = [x for x in ve if x not in pe]
            extra = [x for x in pe if x not in ve]
            note(f"{reg}: entry list differs: missing {miss[:5]} extra {extra[:5]} order_only={not miss and not extra}")
        pd = dict(pr[reg])
        for e, h in vr[reg]:
            cases += 1
            if e not in pd:
                continue
            if h == pd[e]:
                continue
            try:
                d = nbt.diff(nbt.read(bytes.fromhex(h)), nbt.read(bytes.fromhex(pd[e])))
            except Exception as ex:  # noqa
                d = [f"nbt parse error {ex}"]
            real = [x for x in d if "missing in vanilla" not in x]
            for x in d:
                if "missing in vanilla" in x:
                    extra_keys[(reg, x.split(":")[0].rsplit("/", 1)[-1])] = extra_keys.get((reg, x.split(":")[0].rsplit("/", 1)[-1]), 0) + 1
            if real:
                note(f"{reg} {e}: {len(real)} diffs, e.g. {real[:3]}")
    if extra_keys:
        print("  benign: keys Pumpkin sends that vanilla's network codec omits (registry, key): count", extra_keys)
    if vo != po:
        note(f"registry order differs:\n    vanilla {vo}\n    pumpkin {po}")
    return {"cases": cases, "mismatches": bad}
