"""Item default components in assets/items.json vs vanilla Item.components() encoded with DataComponentMap.CODEC
(JSON). Numbers compared as float32-rounded doubles where they differ only by float width."""
import json
import struct

NAME = "registry_items"
AREA = "assets/items.json (item default data components)"


def f32(x):
    try:
        return struct.unpack(">f", struct.pack(">f", x))[0]
    except OverflowError:
        return x


def cmp(a, b, path, out):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a:
                out.append(f"{path}/{k}: missing in vanilla")
            elif k not in b:
                out.append(f"{path}/{k}: missing in pumpkin ({json.dumps(a[k])[:80]})")
            else:
                cmp(a[k], b[k], f"{path}/{k}", out)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append(f"{path}: len {len(a)} vs {len(b)}")
        else:
            for i, (x, y) in enumerate(zip(a, b)):
                cmp(x, y, f"{path}[{i}]", out)
    elif isinstance(a, bool) or isinstance(b, bool):
        if a != b:
            out.append(f"{path}: {a!r} vs {b!r}")
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)):
        if a != b and f32(a) != f32(b) and f32(float(a)) != f32(float(b)):
            out.append(f"{path}: {a!r} vs {b!r}")
    elif a != b:
        out.append(f"{path}: {json.dumps(a)[:80]} vs {json.dumps(b)[:80]}")


def run(lab, fresh, show):
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    items = json.loads((lab.ROOT / "assets/items.json").read_text())
    cases = bad = 0
    byfield = {}
    shown = 0
    seen = set()
    for line in lab.run_oracle("ItemComponentsOracle", dummy, cache=not fresh).splitlines():
        k, js = line.split("|", 1)
        seen.add(k)
        cases += 1
        if k not in items:
            bad += 1
            print("  missing item", k)
            continue
        out = []
        cmp(json.loads(js), items[k]["components"], "", out)
        if out:
            bad += 1
            for o in out:
                f = o.split(":")[0].split("/")[1] if "/" in o else o
                byfield[f] = byfield.get(f, 0) + 1
            shown += 1
            if shown <= show * 2:
                print(f"  {k}: {out[:3]}")
    for k in set(items) - seen:
        bad += 1
        print("  extra item", k)
    print("  differing component keys:", dict(sorted(byfield.items(), key=lambda x: -x[1])[:25]))
    return {"cases": cases, "mismatches": bad}
