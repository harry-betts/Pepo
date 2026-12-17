"""Blocks / block states in assets/blocks.json (source of the generated pumpkin-data block tables) vs vanilla
BuiltInRegistries.BLOCK: id, name, translation key, friction/speed/jump factor, blast resistance, default state,
state count, light emission/dampening, piston reaction, destroy speed, collision/outline shapes, instrument, sound."""
import json

NAME = "registry_blocks"
AREA = "assets/blocks.json (blocks, block states, shapes)"


def run(lab, fresh, show):
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    out = lab.run_oracle("BlocksOracle", dummy, cache=not fresh).splitlines()
    data = json.loads((lab.ROOT / "assets/blocks.json").read_text())
    items = json.loads((lab.ROOT / "assets/items.json").read_text())
    item_by_id = {v["id"]: k for k, v in items.items()}
    shapes = data["shapes"]
    sounds = data["sound_types"]

    def box(i):
        s = shapes[i]
        return ",".join(repr(float(x)) for x in (*s["min"], *s["max"]))

    def shp(idx):
        return ";".join(sorted(box(i) for i in idx))

    def canon(v):  # compare box lists numerically, not textually
        return [tuple(float(x) for x in b.split(",")) for b in v.split(";")] if v else []

    props = {}
    for pr in json.loads((lab.ROOT / "assets/properties.json").read_text()):
        if pr["type"] == "boolean":
            vals = ["true", "false"]
        elif pr["type"] == "int":
            vals = [str(i) for i in range(pr["min"], pr["max"] + 1)]
        else:
            vals = pr["values"]
        props[pr["hash_key"]] = (pr["serialized_name"], vals)
    blocks = {b["id"]: b for b in data["blocks"]}
    states = {}
    for b in data["blocks"]:
        for s in b["states"]:
            states[s["id"]] = (b, s)
    cases = bad = 0
    shown = {}

    def fail(kind, key, field, v, p):
        nonlocal bad
        bad += 1
        shown.setdefault(field, 0)
        shown[field] += 1
        if shown[field] <= show:
            print(f"  {kind} {key} {field}: vanilla={v!r} pumpkin={p!r}")

    cur = None
    seen_blocks = set()
    seen_states = set()
    for line in out:
        f = line.split("|")
        if f[0] == "B":
            cases += 1
            bid = int(f[1])
            seen_blocks.add(bid)
            b = blocks.get(bid)
            if b is None:
                fail("block", f[2], "missing", f[1], None)
                cur = None
                continue
            cur = b
            for field, v, p in (
                ("name", f[2], b["name"]),
                ("translation_key", f[3], b["translation_key"]),
                ("slipperiness", float(f[4]), b["slipperiness"]),
                ("velocity_multiplier", float(f[5]), b["velocity_multiplier"]),
                ("jump_velocity_multiplier", float(f[6]), b["jump_velocity_multiplier"]),
                ("blast_resistance", float(f[7]), b["blast_resistance"]),
                ("default_state_id", int(f[8]), b["default_state_id"]),
                ("state_count", int(f[9]), len(b["states"])),
                ("properties", f[10], "".join(props[h][0] + "=" + "".join(v + "/" for v in props[h][1]) + "," for h in b["properties"])),
                ("item", f[11], item_by_id.get(b["item_id"], "air")),
                ("loot_table", f[12], b.get("loot_table", "-")),
            ):
                if v != p:
                    fail("block", f[2], field, v, p)
        else:
            cases += 1
            sid = int(f[1])
            seen_states.add(sid)
            if sid not in states:
                fail("state", sid, "missing", sid, None)
                continue
            b, s = states[sid]
            snd = sounds[s["sound_type"]]["break_sound"] if "sound_type" in s else "intentionally_empty"
            for field, v, p in (
                ("luminance", int(f[2]), s["luminance"]),
                ("opacity", int(f[3]), s["opacity"]),
                ("piston_behavior", f[4], s["piston_behavior"]),
                ("hardness", float(f[5]), s["hardness"]),
                ("collision_shapes", canon(f[6]), canon(shp(s["collision_shapes"]))),
                ("outline_shapes", canon(f[7]), canon(shp(s["outline_shapes"]))),
                ("instrument", f[8].lower(), s["instrument"].lower()),
                ("break_sound", f[9].removeprefix("minecraft:"), snd),
            ):
                if v != p:
                    fail("state", f"{sid}({b['name']})", field, v, p)
    for bid in set(blocks) - seen_blocks:
        fail("block", blocks[bid]["name"], "extra", None, bid)
    for sid in set(states) - seen_states:
        fail("state", sid, "extra", None, sid)
    print("  mismatches by field:", shown)
    return {"cases": cases, "mismatches": bad}
