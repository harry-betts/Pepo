"""Live L3 data fixing of old-format entity NBT (ENTITY-16): entity chunk files (`dimensions/minecraft/overworld/entities/r.*.mca`) written by this harness with a `DataVersion`
of 1.20.1 (3465) and entities in the formats of that version (`HandItems` / `ArmorItems`, `Count:1b` + `tag`, JSON `CustomName`, `Attributes` with `generic.` ids, `ActiveEffects`
with numeric ids, `Saddle`, `Color`, `CollarColor`, villager `Offers.Recipes`, ...) are given to both servers before their first boot. Vanilla runs its DataFixers when the chunk
loads, so `data get entity` shows the current format; the top-level keys of each entity (the keys vanilla reports for the type) are compared after 5 ticks. Pumpkin upgrades the
same data while loading (`pumpkin-world/src/datafix/`)."""
import functools
import struct
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
import live_l3_zoo as Z  # noqa: E402

NAME = "live_l3_datafix"
AREA = "L3 data fixing of old-format entity NBT (entity chunk files with DataVersion 3465)"
OLD_VERSION = 3465
nbt, anvil = L.nbt, L.anvil

P = "PersistenceRequired:1b,Silent:1b,NoAI:1b"
OLD = {
    "zombie": P + ',HandItems:[{id:"minecraft:iron_sword",Count:1b,tag:{Damage:5,Enchantments:[{id:"minecraft:sharpness",lvl:3s}]}},{}],'
              'ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",Count:1b}],HandDropChances:[0.5f,0.085f],ArmorDropChances:[0.085f,0.085f,0.085f,0.085f],'
              'CustomName:\'{"text":"Old Zed"}\',Attributes:[{Name:"minecraft:generic.max_health",Base:30.0d}],'
              'ActiveEffects:[{Id:1b,Amplifier:1b,Duration:600,ShowParticles:1b,ShowIcon:1b,Ambient:0b}],Health:25.0f,Tags:["old"],CanBreakDoors:1b',
    "pig": P + ",Saddle:1b",
    "sheep": P + ",Color:5b,Sheared:1b",
    "armor_stand": 'NoGravity:1b,ShowArms:1b,NoBasePlate:1b,Pose:{Head:[10.0f,0.0f,0.0f]},HandItems:[{id:"minecraft:stick",Count:1b},{}],'
                   'ArmorItems:[{},{},{},{id:"minecraft:leather_helmet",Count:1b,tag:{display:{color:255}}}],DisabledSlots:0',
    "villager": P + ',VillagerData:{level:2,profession:"minecraft:farmer",type:"minecraft:plains"},Xp:5,Offers:{Recipes:[{buy:{id:"minecraft:wheat",Count:20b},'
                    'sell:{id:"minecraft:emerald",Count:1b},maxUses:16,uses:0,xp:2,priceMultiplier:0.05f,rewardExp:1b,demand:0,specialPrice:0}]}',
    "wolf": P + ",CollarColor:14b,Angry:0b",
    "item": 'Item:{id:"minecraft:stone",Count:5b},Age:100s,PickupDelay:10s',
    "cat": P + ",CatType:1,CollarColor:3b",
    "horse": P + ',Tame:1b,Variant:259,ArmorItem:{id:"minecraft:iron_horse_armor",Count:1b},SaddleItem:{id:"minecraft:saddle",Count:1b}',
    "donkey": P + ',Tame:1b,ChestedHorse:1b,Items:[{Slot:2b,id:"minecraft:chain",Count:2b},{Slot:16b,id:"minecraft:grass",Count:1b}]',
    "llama": P + ',DecorItem:{id:"minecraft:red_carpet",Count:1b}',
    "item_frame": 'Facing:1b,Invulnerable:1b,Item:{id:"minecraft:grass",Count:1b,tag:{display:{Name:\'{"text":"Framed"}\'}}}',
    "chest_minecart": 'Invulnerable:1b,NoGravity:1b,Items:[{Slot:0b,id:"minecraft:potion",Count:1b,tag:{Potion:"minecraft:swiftness"}},{Slot:1b,id:"minecraft:scute",Count:1b}]',
    "enderman": P + ',carriedBlockState:{Name:"minecraft:grass"}',
    "turtle": P + ',HomePosX:1,HomePosY:2,HomePosZ:3',
    "tnt_minecart": 'Invulnerable:1b,NoGravity:1b,TNTFuse:-1',
}
TYPES = list(OLD)
KNOWN = "load-tick phase: a chunk-loaded entity has ticked two more times in Pumpkin than in vanilla when the probe runs (Age, effect duration, gossip decay), and an armor stand loaded with Fire:-1s reads back 0, and the helmet of the zombie that burns in daylight loses a random amount of durability (none of these is a data fixer difference)"
# keys that still differ after the load-time upgrade (pumpkin-world `datafix`): only tick phase, see KNOWN
FIXED_KEYS = {"Fire", "active_effects", "LastGossipDecay", "Age", "equipment"}
# keys that only an entity with the old-format content has (the zoo keys are those of a fresh entity)
EXTRA_KEYS = {
    "zombie": ["equipment", "CustomName", "active_effects", "Tags", "drop_chances", "CanBreakDoors", "attributes", "Health"],
    "pig": ["equipment"], "sheep": ["Color", "Sheared"],
    "armor_stand": ["equipment", "Pose", "ShowArms", "NoBasePlate", "DisabledSlots"],
    "villager": ["Offers", "VillagerData", "Xp"], "wolf": ["CollarColor", "collar"], "cat": ["variant", "CollarColor", "collar"],
    "horse": ["equipment", "Tame", "Variant"], "item": ["Item", "Age", "PickupDelay"], "donkey": ["Items", "ChestedHorse", "Tame"],
    "llama": ["equipment"], "item_frame": ["Item", "Facing"], "chest_minecart": ["Items"], "enderman": ["carriedBlockState"],
    "turtle": ["home_pos"], "tnt_minecart": ["fuse"],
}


def _entity(idx, n, t, x, z):
    ints = [0x5000 + idx, n, 0x1234, 0x5678]
    snbt = ('{id:"minecraft:%s",UUID:[I;%s],Pos:[%.1fd,%.1fd,%.1fd],Motion:[0.0d,0.0d,0.0d],Rotation:[0.0f,0.0f],OnGround:1b,Air:300s,Fire:-1s,FallDistance:0.0f,%s}'
            % (t, ",".join(str(i) for i in ints), x, L.Y0, z, OLD[t]))
    return ints, snbt


def entity16_datafix_1_20(S):
    """ENTITY-16: data fixing of old-format NBT: entities of DataVersion 3465 (zombie, pig, sheep, armor_stand, villager, wolf, item, cat, horse, donkey, llama, item frame, chest minecart, enderman, turtle, TNT minecart) from an entity chunk file; the saved keys are compared after the fix-up on load."""
    S.rules(difficulty="normal", time=6000)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    S.bot("Zd", 0.5, 0, -10.5, gamemode="creative")
    for j, t in enumerate(TYPES):
        ints = [0x5000 + S.idx, S.n, 0x1234, 0x5678]
        S.n += 1
        h = L.Handle(f"{t}_{S.idx}", "".join(f"{i & 0xffffffff:08x}" for i in ints), "entity", t)
        keys = sorted({k for k in (Z.KEYS.get(t) or []) if k != "UUID"} | set(EXTRA_KEYS.get(t, [])))
        for k in keys:
            S.record(h, k, mode="final", known=KNOWN if k in FIXED_KEYS else "")
        S.old_entities.append((t, ints))


def world_files(scens):
    """Entity chunk files: {relative path: bytes} with every scenario's entities, in the format of DataVersion 3465."""
    by_chunk = {}
    for s in scens:
        for j, (t, ints) in enumerate(s.old_entities):
            x = s.ox - 9 + 2.5 * (j % 8) + 0.5
            z = s.oz - 4 + 4.0 * (j // 8) + 0.5
            snbt = _entity(s.idx, ints[1], t, x, z)[1]
            cx, cz = int(x) >> 4, int(z) >> 4
            by_chunk.setdefault((cx, cz), []).append(nbt.parse_snbt(snbt))
    regions = {}
    for (cx, cz), ents in by_chunk.items():
        root = (10, {"DataVersion": (3, OLD_VERSION), "Position": (11, [cx, cz]), "Entities": (9, (10, ents))})
        regions.setdefault((cx >> 5, cz >> 5), {})[(cx, cz)] = (0, nbt.write(root, ""))
    files = {}
    for (rx, rz), chunks in regions.items():
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / f"r.{rx}.{rz}.mca"
            anvil.write_region(f, chunks)
            files[f"dimensions/minecraft/overworld/entities/r.{rx}.{rz}.mca"] = f.read_bytes()
    return files


SCENARIOS = [("entity16_datafix_1_20", entity16_datafix_1_20, 8)]


def _wide(b):
    @functools.wraps(b)
    def f(S):
        S.drop_foreign_events = True
        S.old_entities = []
        return b(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
