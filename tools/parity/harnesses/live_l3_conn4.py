"""Live L3 connection matrix, part 4 (vanilla 26.3 server vs Pepo, bots): CONN-07.

`conn07_tracking_ranges`: per-entity-type tracking ranges. View distance 12 on both servers. For each entity type of the registry's
`clientTrackingRange` classes (4 snowball, 5 bat, 6 item / experience orb, 8 creeper / enderman, 10 pig / armor stand / boat, 16 end crystal, 32 mannequin
which is capped by the view distance) one entity sits 8 blocks inside and one 8 blocks outside `range * 16` (horizontal distance from the bot, the tracker
ignores the height; the 16 and 32 classes are capped at 12 chunks). The bot's `present` flag of each entity is compared at the end (vanilla `ChunkMap.TrackedEntity.updatePlayer`:
`min(viewDistance, effectiveRange) * 16`, and the entity's chunk must have been sent)."""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402,F401
from l2_common import L  # noqa: E402,F401

NAME = "live_l3_conn4"
AREA = "L3 connection matrix 4 (live, bot): CONN-07 per-type tracking ranges"
RULES = dict(difficulty="normal", time=6000)
SERVER_PROPS = {"view-distance": "12", "simulation-distance": "4"}
PEPO_ENV = {"PARITY_VD": "12", "PARITY_NO_FAVICON": "1"}
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b"

# (label, entity type, tracking range in chunks, extra NBT)
TYPES = [("snowball", "snowball", 4, "Motion:[0.0d,0.0d,0.0d],NoGravity:1b"),
         ("bat", "bat", 5, NOAI),
         ("item", "item", 6, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,Motion:[0.0d,0.0d,0.0d],NoGravity:1b'),
         ("orb", "experience_orb", 6, "Value:1s,Motion:[0.0d,0.0d,0.0d],NoGravity:1b"),
         ("creeper", "creeper", 8, NOAI),
         ("enderman", "enderman", 8, NOAI),
         ("pig", "pig", 10, NOAI),
         ("stand", "armor_stand", 10, NOAI),
         ("boat", "oak_boat", 10, "NoGravity:1b"),
         ("crystal", "end_crystal", 16, "ShowBottom:0b"),
         ("mannequin", "mannequin", 32, NOAI)]
VD_CHUNKS = 12


def conn07_tracking_ranges(S):
    """CONN-07: visibility of every entity type at 8 blocks inside and outside its tracking range (see the module docstring)."""
    S.rules(**RULES)
    S.extent = (-16, -80, 224, 80)
    bot = S.bot("Tr", 0.5, 0, 0.5)
    row = 0
    handles = []
    for label, etype, rng, nbt in TYPES:
        if rng >= VD_CHUNKS:      # capped by the view distance: scan the cap (150 .. 200 blocks)
            plan = [(f"{label}_{d}", float(d)) for d in (150, 160, 170, 176, 180, 190, 200)]
        else:
            edge = rng * 16
            plan = [(f"{label}_in", edge - 8.0), (f"{label}_out", edge + 8.0)]
        for name, dist in plan:
            z = (row % 9 - 4) * 7.0
            x = math.sqrt(max(dist * dist - z * z, 0.0))
            h = S.summon(etype, round(x, 1) + 0.5, 0, z + 0.5, nbt, tick=100, label=name)
            S.watch(bot, h, "present", mode="final")
            handles.append((name, h))
            S.record(h, "Pos[0]", mode="final")
            row += 1

    def report(T):   # diagnostic: which entities the bot sees (printed once per server)
        seen = T.bot(bot).entities
        lg = T.bot(bot).log
        print("    conn07 chunks:", sum(1 for e in lg if e[1] == "level_chunk_with_light"), "radius:", [e[2] for e in lg if e[1] == "set_chunk_cache_radius"], "adds:", sum(1 for e in lg if e[1] == "add_entity"), "eids:", [T.eid(h) for _, h in handles][:4])
        us = T.bot(bot).ctx.get("uuids", {})
        mine = sorted(u for u in us.values() if str(u).replace("-", "")[8:16] != "" and str(u).replace("-", "")[24:32] == "00005678" or str(u).replace("-", "").endswith("00001234" + "00005678"))
        print("    conn07 own uuids seen:", len(mine), "of", len(us), "bot pos:", T.bot(bot).pos)
        print("    conn07 visible:", " ".join(n for n, h in handles if T.eid(h) in seen), "| hidden:", " ".join(n for n, h in handles if T.eid(h) not in seen))
    from l2_common import W

    def view12(T):   # the bot's client information says view distance 2: raise it so the 12 chunk server limit is what the tracker sees
        T.bot(bot).send("client_information", W().string("en_us").u8(12).varint(0).bool(True).u8(0x7F).varint(1).bool(False).bool(True).varint(0).bytes())
    S.at(1, view12)
    S.at(190, report)


def _ints(uuid_hex):
    h = uuid_hex.replace("-", "")
    return ",".join(str(int(h[i:i + 8], 16) - (1 << 32) if int(h[i:i + 8], 16) >= 1 << 31 else int(h[i:i + 8], 16)) for i in range(0, 32, 8))


def conn07_leash_velocity(S):
    """CONN-07: leash and velocity packets of an entity tracker: a pig leashed to a second pig (`set_entity_link` on attach, the holder moving 6 blocks away, the holder
    teleported 1 block and detached by `data remove`), an item thrown up with a Motion (`set_entity_motion`, relative moves and position syncs while it falls), and the
    removal of the leash holder (`remove_entities`). Packets of the two spawn orders (leashed first / holder first) are compared per tick (cadence: D56)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Lv", 0.5, 0, 0.5)
    pig = S.summon("pig", 5.5, 0, 3.5, NOAI, label="lv_pig")
    holder = S.summon("pig", 9.5, 0, 3.5, NOAI, label="lv_holder")
    item = S.summon("item", 3.5, 1, -3.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,Motion:[0.0d,0.45d,0.0d]', tick=3, label="lv_item")
    u = L.hyphen(pig.uuid)
    hu = L.hyphen(holder.uuid)
    S.cmd(f"data merge entity {u} {{leash:{{UUID:[I;{_ints(holder.uuid)}]}}}}", tick=6)
    S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run tp {hu} ~15.5 ~ ~3.5", tick=12)       # holder 6 blocks further
    S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run tp {hu} ~16.5 ~ ~3.5", tick=18)       # 1 block: relative move
    S.cmd(f"data remove entity {u} leash", tick=24)
    S.cmd(f"data merge entity {u} {{leash:{{UUID:[I;{_ints(holder.uuid)}]}}}}", tick=28)
    S.cmd(f"kill {hu}", tick=34)
    K = "D56: KNOWN_ISSUES CONN-07 entity tracker packets"
    for h in (pig, holder, item):
        S.watch(bot, h, "present", mode="final")
    S.watch(bot, pig, "pos", tol=1e-3, known=K)
    S.watch(bot, None, events=("set_entity_link", "set_entity_motion", "move_entity_pos", "teleport_entity", "entity_position_sync", "remove_entities", "add_entity"),
            known=K)


def conn07_view_distance_raise(S):
    """CONN-07: entities that exist when a standing client raises its view distance (from the 2 chunks it joined with to the server's 12) are not paired by
    the chunks that arrive (vanilla pairs on a section change or a player move); the move at tick 150 pairs them."""
    S.rules(**RULES)
    S.extent = (-16, -16, 128, 16)
    bot = S.bot("Vr", 0.5, 0, 0.5)
    handles = [S.summon("armor_stand", x + 0.5, 0, 0.5, NOAI, tick=1, label=f"vr_{int(x)}") for x in (72.0, 104.0)]
    from l2_common import W

    def view12(T):
        T.bot(bot).send("client_information", W().string("en_us").u8(12).varint(0).bool(True).u8(0x7F).varint(1).bool(False).bool(True).varint(0).bytes())
    S.at(10, view12)
    S.at(150, lambda T: T.bot(bot).move(dx=0.0))
    for h in handles:
        S.watch(bot, h, "present")


SCENARIOS = [("conn07_tracking_ranges", conn07_tracking_ranges, 200), ("conn07_leash_velocity", conn07_leash_velocity, 60),
             ("conn07_view_distance_raise", conn07_view_distance_raise, 165)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
