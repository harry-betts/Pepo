"""Live L3 entity NBT zoo (ENTITY-16, ENTITY-01, MOB-28/29 save formats): every summonable entity type of 26.3 is summoned NoAI/silent/no gravity
at a fixed place on both servers and the top-level NBT keys the vanilla server reports for that type (`zoo_keys.json`, harvested once from
the vanilla server with `data get entity`) are compared after 6 ticks. A key that Pumpkin does not save (or saves with another value
or type) is a mismatch of that type's `<key>`. Types that cannot be summoned from a command without extra data (player, item,
fishing_bobber, firework_rocket, evoker_fangs) and the ones that act at once (lightning_bolt, tnt, end_crystal) are covered elsewhere."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_zoo"
AREA = "L3 entity NBT zoo: every entity type's saved keys (live, bot)"

KEYS = json.load(open(Path(__file__).with_name("zoo_keys.json")))
SKIP = {"player", "item", "fishing_bobber", "firework_rocket", "evoker_fangs", "lightning_bolt", "tnt", "end_crystal", "ender_dragon",
        "wither", "falling_block", "area_effect_cloud", "marker", "interaction"}
TYPES = [t for t in sorted(KEYS) if KEYS[t] is not None and t not in SKIP]
IGNORE = {"UUID"}
EXTRA = {"area_effect_cloud": "", "falling_block": 'BlockState:{Name:"minecraft:stone"}'}
CHUNK = 34
D119 = "D119: random draw at creation or clock phase of the first tick (entity NBT zoo)"
D118 = "D118: inert minecart spawner / command block, magma cube attack attribute holds size + 2"
KNOWN = {
    ("armadillo", "scute_time"): D119, ("axolotl", "Variant"): D119, ("chicken", "EggLayTime"): D119,
    ("copper_golem", "next_weather_age"): D119, ("turtle", "home_pos"): D119, ("villager", "LastGossipDecay"): D119,
    ("zombie_villager", "VillagerData"): D119, ("panda", "MainGene"): D119, ("panda", "HiddenGene"): D119, ("magma_cube", "attributes"): D118,
    **{(t, k): D119 for t in ("drowned", "zombie", "zombie_nautilus", "husk", "zombie_villager", "skeleton", "stray", "parched", "bogged", "wither_skeleton", "phantom")
       for k in ("Fire", "HurtTime", "Health", "AbsorptionAmount")},
    **{(t, k): D119 for t in ("zombie_horse", "skeleton_horse") for k in ("Fire", "HurtTime", "AbsorptionAmount")},
    **{(t, k): D119 for t in ("horse", "zombie_horse", "skeleton_horse", "donkey", "mule", "nautilus", "zombie_nautilus", "camel", "llama", "trader_llama")
       for k in ("Health", "attributes")},
}


def build_chunk(i):
    def build(S):
        S.rules(difficulty="normal", time=6000)
        S.extent = (-32, -32, 32, 32)
        S.fill(-30, -1, -10, 30, -1, 12, "stone")
        S.bot("Zw", 0.5, 0, -8.5, yaw=0, gamemode="creative")
        for j, t in enumerate(TYPES[i * CHUNK:(i + 1) * CHUNK]):
            x = -26.5 + 6.0 * (j % 9)
            z = -2.5 + 4.5 * (j // 9)
            extra = EXTRA.get(t)
            nbt = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b" if extra is None else extra
            h = S.summon(t, x, 0, z, nbt, label=f"{t}_{S.idx}")
            keys = [k for k in KEYS[t] if k not in IGNORE]
            S.record(h, *[k for k in keys if (t, k) not in KNOWN], mode="final")
            for k in keys:
                if (t, k) in KNOWN:
                    S.record(h, k, mode="final", known=KNOWN[(t, k)])
    build.__doc__ = f"ENTITY-16: NBT zoo part {i}: types " + ", ".join(TYPES[i * CHUNK:(i + 1) * CHUNK])
    return build


D123 = ("D123: round trip of entity classes without a living base tick (projectiles, minecarts, boats, hanging entities, armor stand, "
        "mannequin): `PortalCooldown` and the projectile / minecart `Rotation` follow Pumpkin's own tick, armor stand and mannequin do not "
        "regain air")
PROJ = {"breeze_wind_charge", "dragon_fireball", "egg", "ender_pearl", "experience_bottle", "fireball", "lingering_potion", "llama_spit",
        "shulker_bullet", "small_fireball", "snowball", "splash_potion", "wind_charge", "wither_skull", "arrow", "spectral_arrow", "trident",
        "eye_of_ender", "potion", "thrown_trident"}
RT_KNOWN = {}
for _t in TYPES:
    if _t in PROJ or "minecart" in _t or _t.endswith("boat") or _t.endswith("raft") or _t in ("item_frame", "glow_item_frame", "painting"):
        RT_KNOWN[(_t, "PortalCooldown")] = D123
        RT_KNOWN[(_t, "Rotation")] = D123
    if _t in ("armor_stand", "mannequin"):
        RT_KNOWN[(_t, "Air")] = D123
NO_COPY = {"UUID", "Pos", "id"}
RICH = ("CustomName:'\"rt\"',CustomNameVisible:1b,Glowing:1b,Tags:[\"a\",\"b\"],Air:100s,PortalCooldown:7,AbsorptionAmount:2f,"
        "Health:5f,CanPickUpLoot:1b,LeftHanded:1b,Rotation:[40f,10f]")
RT_CHUNK = 17


def build_roundtrip(i):
    def build(S):
        S.rules(difficulty="normal", time=6000)
        S.extent = (-32, -32, 32, 32)
        S.fill(-30, -1, -10, 30, -1, 12, "stone")
        S.bot("Zr", 0.5, 0, -8.5, yaw=0, gamemode="creative")
        for j, t in enumerate(TYPES[i * RT_CHUNK:(i + 1) * RT_CHUNK]):
            x = -26.5 + 6.0 * (j % 9)
            z = -2.5 + 9.0 * (j // 9)
            extra = EXTRA.get(t)
            base = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b" if extra is None else extra
            orig = S.summon(t, x, 0, z, base + "," + RICH if extra is None else extra, label=f"{t}_o{S.idx}")
            copy = S.summon(t, x, 0, z + 4.0, base, label=f"{t}_c{S.idx}")
            keys = [k for k in KEYS[t] if k not in NO_COPY]
            for k in keys:
                S.cmd(f"data modify entity {dash(copy)} {k} set from entity {dash(orig)} {k}", tick=2)
            recorded = [k for k in KEYS[t] if k not in IGNORE and k != "Pos"]
            known = {**KNOWN, **RT_KNOWN}
            S.record(copy, *[k for k in recorded if (t, k) not in known], mode="final")
            for k in recorded:
                if (t, k) in known:
                    S.record(copy, k, mode="final", known=known[(t, k)])
    build.__doc__ = ("ENTITY-16: save/load round trip part %d: a rich entity (custom name, tags, health, ...) and a bare copy of the same type; "
                     "every saved key of the first is copied to the second with `data modify entity ... set from entity ...` (a full load of "
                     "the merged NBT per key), then the copy's saved keys are compared. Types: " % i) + ", ".join(TYPES[i * RT_CHUNK:(i + 1) * RT_CHUNK])
    return build


def dash(h):
    u = h.uuid
    return f"{u[0:8]}-{u[8:12]}-{u[12:16]}-{u[16:20]}-{u[20:32]}"


NCH = (len(TYPES) + CHUNK - 1) // CHUNK
NRT = (len(TYPES) + RT_CHUNK - 1) // RT_CHUNK
SCENARIOS = [(f"entity16_nbt_zoo_{i}", build_chunk(i), 6) for i in range(NCH)] + \
    [(f"entity16_roundtrip_{i}", build_roundtrip(i), 8) for i in range(NRT)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
