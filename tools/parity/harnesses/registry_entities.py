"""Entity types in assets/entities.json vs vanilla EntityType: category, flags, tracking, default dimensions."""
import json

NAME = "registry_entities"
AREA = "assets/entities.json (entity type data)"


def run(lab, fresh, show):
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    ents = json.loads((lab.ROOT / "assets/entities.json").read_text())
    cases = bad = 0
    shown = {}
    seen = set()
    for line in lab.run_oracle("EntityTypesOracle", dummy, cache=not fresh).splitlines():
        f = line.split("|")
        e = ents.get(f[0])
        cases += 1
        seen.add(f[0])
        if e is None:
            bad += 1
            print("  missing entity", f[0])
            continue
        for field, v, p in (
            ("id", int(f[1]), e["id"]),
            ("category", f[2], e.get("category")),
            ("summonable", f[3] == "true", e.get("summonable")),
            ("saveable", f[4] == "true", e.get("saveable")),
            ("fire_immune", f[5] == "true", e.get("fire_immune")),
            ("can_spawn_far_from_player", f[6] == "true", e.get("can_spawn_far_from_player")),
            ("client_tracking_range", int(f[7]), e.get("client_tracking_range")),
            ("update_interval", int(f[8]), e.get("update_interval")),
            ("track_deltas", f[9] == "true", e.get("track_deltas")),
            ("width", float(f[10]), e["dimension"][0]),
            ("height", float(f[11]), e["dimension"][1]),
            ("eye_height", float(f[12]), e.get("eye_height")),
        ):
            if v != p:
                bad += 1
                shown[field] = shown.get(field, 0) + 1
                if shown[field] <= show:
                    print(f"  {f[0]} {field}: vanilla={v!r} pumpkin={p!r}")
    for k in set(ents) - seen:
        bad += 1
        print("  extra entity", k)
    return {"cases": cases, "mismatches": bad}
