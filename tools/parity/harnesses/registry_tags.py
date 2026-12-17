"""Network-synced tags (update_tags payload): vanilla TagLoader + TagNetworkSerialization vs pumpkin-data tag tables.
Compared as sets of protocol ids per tag; the id list order is reported separately."""
import re
import subprocess
import sys

NAME = "registry_tags"
AREA = "tags (pumpkin-data generated/tag.rs)"


def snake(s):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", s).lower()


def run(lab, fresh, show):
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")

    def parse(text, pumpkin):
        d = {}
        for line in text.splitlines():
            r, t, ids = line.split("|")
            if pumpkin:
                r = snake(r).replace("worldgen_biome", "worldgen/biome")
            t = t.removeprefix("minecraft:")
            if t == "-":
                continue
            d[(r, t)] = [int(x) for x in ids.split(",") if x]
        return d

    v = parse(lab.run_oracle("TagsOracle", dummy, cache=not fresh), False)
    r = subprocess.run([str(lab.probe_binary()), "tags"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(r.stderr[-2000:])
    p = parse(r.stdout, True)
    for k, ids in p.items():       # fluid tags go out with 26.4 ids: still and flowing share one (`current_tag_ids`)
        if k[0] == "fluid":
            p[k] = list(dict.fromkeys((i + 1) // 2 for i in ids))
    bad = order = conventional = 0
    shown = 0
    for k in sorted(set(v) | set(p)):
        a, b = v.get(k), p.get(k)
        if a is None and k[1].startswith("c:"):
            conventional += 1          # Pumpkin ships the community `c:` convention tags (deliberate, harmless)
        elif a is None or b is None:
            bad += 1
            shown += 1
            if shown <= show * 3:
                print(f"  {k}: {'missing in pumpkin' if b is None else 'extra in pumpkin'} ({len(a or b)} ids)")
        elif sorted(a) != sorted(b):
            bad += 1
            shown += 1
            if shown <= show * 3:
                print(f"  {k}: vanilla-only ids {sorted(set(a) - set(b))[:8]} pumpkin-only {sorted(set(b) - set(a))[:8]}")
        elif a != b:
            order += 1
    if order:
        print(f"  {order} tags have the same members but a different id order (harmless)")
    if conventional:
        print(f"  {conventional} extra c: (conventional) tags in Pumpkin, ignored (DEVIATIONS)")
    return {"cases": len(set(v) | set(p)), "mismatches": bad}
