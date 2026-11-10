"""Attributes (default), mob effects (category/color/instant), game events (notification radius) and potions
(effect instances) in assets/*.json vs the vanilla registries."""
import json

NAME = "registry_misc"
AREA = "assets attributes/effect/game_event/potion json"


def run(lab, fresh, show):
    dummy = lab.LOCAL / "dummy.txt"
    dummy.parent.mkdir(parents=True, exist_ok=True)
    dummy.write_text("x\n")
    A = lab.ROOT / "assets"
    L = lambda n: json.loads((A / f"{n}.json").read_text())  # noqa: E731
    attrs, effects, events, potions = L("attributes"), L("effect"), {e["name"]: e for e in L("game_event")}, L("potion")
    cases = bad = 0

    def chk(kind, k, field, v, p):
        nonlocal bad
        if v != p:
            bad += 1
            if bad <= show * 4:
                print(f"  {kind} {k} {field}: vanilla={v!r} pumpkin={p!r}")

    for line in lab.run_oracle("MiscRegistriesOracle", dummy, cache=not fresh).splitlines():
        f = line.split("|")
        cases += 1
        if f[0] == "attribute":
            chk("attribute", f[1], "default", float(f[2]), attrs[f[1]]["default_value"])
        elif f[0] == "effect":
            e = effects[f[1]]
            chk("effect", f[1], "category", f[2], e["category"])
            chk("effect", f[1], "color", int(f[3]), e["color"])
            chk("effect", f[1], "instantaneous", f[4] == "true", e["instantaneous"])
        elif f[0] == "game_event":
            chk("game_event", f[1], "radius", int(f[2]), events[f[1]]["notification_radius"])
        else:
            want = [x.split(",") for x in f[2].split(";") if x]
            have = [[e["effect_type"].removeprefix("minecraft:"), str(e["duration"]), str(e["amplifier"]),
                     str(e["ambient"]).lower(), str(e["show_particles"]).lower(), str(e["show_icon"]).lower()]
                    for e in potions[f[1]]["effects"]]
            chk("potion", f[1], "effects", want, have)
    return {"cases": cases, "mismatches": bad}
