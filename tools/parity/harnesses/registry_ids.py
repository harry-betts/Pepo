"""Numeric registry ids (the protocol ids) of the built-in registries in assets/*.json vs vanilla BuiltInRegistries:
items, entity types, fluids, sounds, particles, game events, attributes, mob effects, potions, data components,
menus, POI types, block entity types, custom stats, map decorations, stat types, game rules."""
import json

NAME = "registry_ids"
AREA = "built-in registry ids/order (assets/*.json)"


def run(lab, fresh, show):
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    van = {}
    for line in lab.run_oracle("RegistryIdsOracle", dummy, cache=not fresh).splitlines():
        r, i, k = line.split("|")
        van.setdefault(r, {})[int(i)] = k.removeprefix("minecraft:")
    A = lab.ROOT / "assets"

    def load(n):
        return json.loads((A / f"{n}.json").read_text())

    def by_id_dict(d):   # {name: {"id": n}}
        return {v["id"]: k.removeprefix("minecraft:") for k, v in d.items()}

    def by_list(l, key=None):
        return {i: (x[key] if key else x) for i, x in enumerate(l)}

    pum = {
        "item": by_id_dict(load("items")),
        "entity_type": by_id_dict(load("entities")),
        # Pumpkin keeps still and flowing fluids apart; 26.4 has only the still ones on the wire (`current_tag_ids`)
        "fluid": {(f["id"] + 1) // 2: f["name"] for f in load("fluids") if not f["name"].startswith("flowing_")},
        "sound_event": by_list(load("sounds")),
        "particle_type": by_list(load("particles")),
        "game_event": by_list(load("game_event"), "name"),
        "attribute": by_id_dict(load("attributes")),
        "mob_effect": by_id_dict(load("effect")),
        "potion": by_id_dict(load("potion")),
        "data_component_type": by_id_dict(load("data_component")),
        "menu": by_list(load("screens")),
        "point_of_interest_type": by_id_dict(load("poi_types")),
        "block_entity_type": by_list(load("blocks")["block_entity_types"]),
        "custom_stat": by_list(load("custom_stats")),
        "map_decoration_type": by_list(load("map_decorations"), "name"),
        "stat_type": by_id_dict(load("stats")),
        "game_rule": {i: k for i, k in enumerate(load("game_rules"))},
    }
    cases = bad = 0
    for reg, p in pum.items():
        v = van.get(reg)
        if v is None:
            print(f"  no vanilla registry {reg}")
            bad += 1
            continue
        shown = 0
        for i in sorted(set(v) | set(p)):
            cases += 1
            if v.get(i) != p.get(i):
                bad += 1
                shown += 1
                if shown <= show:
                    print(f"  {reg} id {i}: vanilla={v.get(i)} pumpkin={p.get(i)}")
        if shown > show:
            print(f"  {reg}: ... {shown - show} more")
    return {"cases": cases, "mismatches": bad}
