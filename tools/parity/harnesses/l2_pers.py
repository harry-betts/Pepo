"""L2 evidence for the persistence rows PERS-01..06 and PERS-08 (and WORLD-01 / WORLD-15 world-creation and saved-data facts):
the same script on a real vanilla 26.3 dedicated server and the real `pumpkin` binary (offline mode, same seed, Pumpkin with
`[world.chunk] type = "anvil"`), then everything the servers wrote to disk and everything they answer after a restart is
compared as named facts (like `server_ops` / `l2_srvc`; rows below are printed with same / documented / DIFF counts).

Script (all on one world, in a 32x32-block force-loaded area whose floor is a stone platform at y=249 so heightmaps and
light are terrain-independent; the clock is frozen with `tick freeze` before the pending ticks are scheduled):
  PERS-05  28 block entities (chests with items/name/loot table, barrel, furnaces, brewing stand, hopper, dispenser/dropper,
           shulker, signs, banner, beacon, jukebox, lectern, spawner, command block, decorated pot, campfire, ...) placed with
           `setblock ...{nbt}`; facts: `data get block` as typed flat data (`be_data_<name>`) and the saved `block_entities` entry
           in the chunk (`be_saved_<name>`)
  PERS-04  16 entities (equipped zombie, pig with passenger, armor stand, item frame, minecart chest, item, villager, ...)
           with fixed UUIDs: `data get entity` before the save (`ent_data_<label>`), the entry in the `entities/` region file
           (`ent_saved_<label>`) and `data get entity` after the restart (`ent_re_<label>`)
  PERS-01  chunk NBT layout of the four chunks: top-level key set, DataVersion, Status, section keys, block palette, heightmap
           keys/values, `isLightOn`, `InhabitedTime`; region file header (chunk count, compression byte, timestamps non-zero,
           sector alignment), external `.mcc` files; corruption recovery: chunk payload garbage / unknown compression byte,
           restart, the damaged chunks are regenerated, the untouched one survives, the server stays up
  PERS-06  POI region file records (beds, lectern, bell, portal), `block_ticks` / `fluid_ticks` saved while the clock is frozen,
           block-light array of the torch section, structure keys, Status progression of the saved chunks
  PERS-02 / WORLD-15 / WORLD-01  `level.dat` key set and the values of the keys both have, file tree of `world/`, the `data/`
           files (names + top-level keys), random sequences / scoreboard / command storage / boss bars / world border / game
           rules / time / weather / forced chunks after a restart (`re_*` queries), a vanilla server loading Pumpkin's saved
           world and Pumpkin loading vanilla's saved world (every `re_*` answer must equal the origin server's)
  PERS-03  a bot (`pdat`) joins, receives inventory/ender chest/xp/effects/attributes/game mode/spawn point/recipe/advancement,
           leaves: `players/` tree, player `.dat` keys and values, advancement and stats JSON, `usercache.json`
  PERS-08  two data packs written into `world/datapacks` while running: `/reload`, `/datapack list` (available, enabled),
           enable/disable/`first`/`before`/`after`, an incompatible pack (`pack_format` too old), `function` of an enabled pack,
           `schedule function` saved in the world, enabled list after the restart

Run: python3 tools/parity/parity.py l2_pers        (about 12-15 minutes; vanilla results are cached by jar + harness source)
Env: PUMPKIN_BIN, L2PERS_ONLY=<prefix,..> limits the printed checks, L2PERS_SHOW_ALL=1 prints every check, L2PERS_SKIP_CROSS=1 skips
the two cross-loading runs, L2PERS_KEEP=1 keeps the scratch worlds. Result: .local/parity/l2_pers/{vanilla-*.json,pumpkin-last.json}
Not covered: crash-safe write ordering and `session.lock` semantics (PERS-07, already L2), external `.mcc` chunk files larger than 1 MiB
(listed only: no scenario makes a chunk that large), brain memories of villagers, maps/idcounts (WORLD-15 open item), per-dimension
scoreboard (KNOWN_ISSUES 31e), entities of force-loaded chunks without a player (31f, shows as `ent_re_*` diffs).
"""
import gzip
import hashlib
import json
import os
import re
import shutil
import struct
import sys
import time
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "bot"))
import e2e_import as E  # noqa: E402
import server_ops as so  # noqa: E402
import etrace_lib as et  # noqa: E402
from client import Bot  # noqa: E402

NAME = "l2_pers"
AREA = "L2 persistence: region/chunk/entity/POI/block-entity/player/level.dat files, restart and cross-loading, data packs on disk"

SEED = 424242
PLAT_Y, TOP_Y = 249, 250
DROP_KEYS = {"Age", "Air", "FallDistance", "fall_distance", "HurtTime", "HurtByTimestamp", "DeathTime", "OnGround", "LastUpdate",
             "InhabitedTime", "ticks_frozen", "TicksFrozen", "Fire", "PortalCooldown",
             # clocks that keep running between `build` and the save / the dump (a tick or two apart on the two servers)
             "fuse", "Delay", "CookingTimes", "lit_time_remaining", "cooking_time_spent", "LastGossipDecay", "duration",
             "minecraft:damage", "invulnerable_time",
             # Pumpkin does not write the (always false) `keepPacked` of block entities; no behaviour attached
             "keepPacked"}
UUID_RX = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")


# ------------------------------------------------------------------------------------------------ script data
def _items(*pairs):
    return "Items:[" + ",".join(f'{{Slot:{s}b,id:"minecraft:{i}",count:{c}}}' for s, i, c in pairs) + "]"


BLOCK_ENTITIES = [
    ("chest", 'chest[facing=north]{' + _items((0, "diamond", 3), (5, "apple", 7)) + ',CustomName:"Chesty"}'),
    ("chest_loot", 'chest[facing=south]{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:12345L}'),
    ("trapped_chest", "trapped_chest[facing=east]{" + _items((1, "stick", 9)) + "}"),
    ("barrel", "barrel[facing=up]{" + _items((2, "cobblestone", 64)) + "}"),
    ("furnace", "furnace[facing=north]{" + _items((0, "iron_ore", 5), (1, "coal", 8)) + "}"),
    ("blast_furnace", "blast_furnace[facing=north]{" + _items((0, "gold_ore", 2)) + "}"),
    ("smoker", "smoker[facing=north]{" + _items((0, "beef", 4)) + "}"),
    ("brewing_stand", "brewing_stand{" + _items((0, "glass_bottle", 1), (3, "nether_wart", 2)) + "}"),
    ("hopper", "hopper[facing=down]{" + _items((0, "gold_ingot", 11)) + "}"),
    ("dispenser", "dispenser[facing=up]{" + _items((4, "arrow", 20)) + "}"),
    ("dropper", "dropper[facing=up]{" + _items((8, "bone", 3)) + "}"),
    ("shulker_box", "shulker_box{" + _items((0, "emerald", 5)) + ',CustomName:"Shulk"}'),
    ("oak_sign", 'oak_sign[rotation=4]{front_text:{messages:["a","b","c","d"],color:"red",has_glowing_text:1b},'
                 'back_text:{messages:["","","",""]},is_waxed:1b}'),
    ("oak_hanging_sign", 'oak_hanging_sign[rotation=8]{front_text:{messages:["h1","h2","h3","h4"]},is_waxed:0b}'),
    ("banner", 'white_banner[rotation=2]{patterns:[{pattern:"minecraft:border",color:"blue"}],CustomName:"Flag"}'),
    ("beacon", 'beacon{primary_effect:"minecraft:speed"}'),
    ("jukebox", 'jukebox{RecordItem:{id:"minecraft:music_disc_13",count:1}}'),
    ("lectern", 'lectern[facing=north,has_book=true]{Book:{id:"minecraft:written_book",count:1,components:'
                '{"minecraft:written_book_content":{title:"T",author:"A",pages:["p1"]}}},Page:0}'),
    ("enchanting_table", 'enchanting_table{CustomName:"Ench"}'),
    ("campfire", 'campfire{Items:[{Slot:0b,id:"minecraft:beef",count:1}],CookingTimes:[I;100,0,0,0],CookingTotalTimes:[I;600,0,0,0]}'),
    ("chiseled_bookshelf", "chiseled_bookshelf{" + _items((0, "book", 1)) + "}"),
    # 26.x `PotDecorations.CODEC` is the object {back,left,right,front} of item templates (the pre-26 list is not read)
    ("decorated_pot", 'decorated_pot{components:{"minecraft:pot_decorations":{back:{id:"minecraft:arms_up_pottery_sherd"},left:{id:"minecraft:brick"},right:{id:"minecraft:brick"},front:{id:"minecraft:brick"}}},'
                      'item:{id:"minecraft:apple",count:2}}'),
    ("spawner", 'spawner{SpawnData:{entity:{id:"minecraft:pig"}},SpawnCount:2s,SpawnRange:6s,Delay:123s,RequiredPlayerRange:10s,'
                'MaxNearbyEntities:5s,MinSpawnDelay:50s,MaxSpawnDelay:100s}'),
    ("command_block", 'command_block{Command:"say hi",auto:0b,TrackOutput:1b,CustomName:"cb"}'),
    ("comparator", "comparator[facing=north]{OutputSignal:7}"),
    ("end_gateway", "end_gateway{Age:20L,ExactTeleport:1b,exit_portal:[I;0,100,0]}"),
    ("ender_chest", "ender_chest[facing=north]"),
    ("suspicious_sand", 'suspicious_sand{LootTable:"minecraft:archaeology/desert_pyramid",LootTableSeed:5L}'),
    # L3 batch (PERS-05): the remaining block entity types
    ("suspicious_gravel", 'suspicious_gravel{LootTable:"minecraft:archaeology/ocean_ruin_cold",LootTableSeed:9L}'),
    ("skull", 'skeleton_skull[rotation=2]{note_block_sound:"minecraft:entity.skeleton.ambient"}'),
    ("bed", "red_bed[part=foot,facing=east]"),
    ("bell", "bell[attachment=floor,facing=north]"),
    ("conduit", "conduit"),
    ("daylight_detector", "daylight_detector"),
    ("sculk_sensor", "sculk_sensor"),
    ("calibrated_sculk_sensor", "calibrated_sculk_sensor[facing=north]"),
    ("sculk_shrieker", "sculk_shrieker[can_summon=true]"),
    ("sculk_catalyst", "sculk_catalyst"),
    ("beehive", 'beehive{flower_pos:[I;1,2,3]}'),
    ("crafter", "crafter{crafting_ticks:2}"),
    ("trial_spawner", "trial_spawner"),
    ("vault", "vault"),
    ("creaking_heart", "creaking_heart"),
    ("jigsaw", 'jigsaw[orientation=down_south]{name:"a:b",target:"c:d",pool:"minecraft:empty",final_state:"minecraft:stone",joint:"rollable"}'),
    ("end_portal", "end_portal"),
    # the block entity types that were still without save evidence
    ("decorated_pot_sherds", 'decorated_pot{sherds:{back:{id:"minecraft:arms_up_pottery_sherd"},left:{id:"minecraft:brick"},'
                             'right:{id:"minecraft:brick"},front:{id:"minecraft:brick"}},item:{id:"minecraft:apple",count:2}}'),
    ("structure_block", 'structure_block[mode=save]{name:"pers:box",author:"a",metadata:"m",posX:1,posY:2,posZ:3,sizeX:4,sizeY:5,'
                        'sizeZ:6,rotation:"CLOCKWISE_90",mirror:"LEFT_RIGHT",mode:"SAVE",ignoreEntities:0b,showboundingbox:0b,'
                        'integrity:0.5f,seed:7L}'),
    ("shelf", "oak_shelf[facing=north]{" + _items((0, "book", 1), (2, "stick", 3)) + ",align_items_to_bottom:1b}"),
    ("test_block", 'test_block[mode=log]{mode:"log",message:"hello",powered:0b}'),
    ("test_instance_block", 'test_instance_block{data:{test:"pers:t",size:[I;3,4,5],rotation:"clockwise_90",ignore_entities:1b,'
                            'status:"cleared"}}'),
    ("copper_golem_statue", 'copper_golem_statue[facing=north,copper_golem_pose=sitting]{components:{"minecraft:custom_name":"Stat"}}'),
    ("potent_sulfur", "potent_sulfur"),
]
POI_BLOCKS = [("bed_foot", "red_bed[part=foot,facing=south]", (2, 10)), ("bed_head", "red_bed[part=head,facing=south]", (2, 11)),
              ("lectern_poi", "lectern[facing=north]", (4, 10)), ("bell", "bell[attachment=floor,facing=north]", (6, 10)),
              ("composter", "composter", (8, 10))]
ENTITIES = [
    ("zombie", "zombie", 'PersistenceRequired:1b,NoAI:1b,Silent:1b,CustomName:"Zed",CustomNameVisible:1b,Tags:["pa","pb"],Health:7f,'
               'Invulnerable:1b,LeftHanded:1b,IsBaby:1b,CanBreakDoors:1b,Rotation:[90f,10f],'
               'equipment:{mainhand:{id:"minecraft:stick",count:2},head:{id:"minecraft:leather_helmet",count:1}},'
               'attributes:[{id:"minecraft:max_health",base:30d}],'
               'active_effects:[{id:"minecraft:speed",amplifier:1b,duration:100000,show_particles:0b}]'),
    # 26.x moved the pig saddle to `equipment`; `Saddle:1b` is ignored by vanilla
    ("pig_rider", "pig", 'NoAI:1b,Silent:1b,Passengers:[{id:"minecraft:zombie",NoAI:1b,Silent:1b,PersistenceRequired:1b}],'
                         'equipment:{saddle:{id:"minecraft:saddle",count:1}}'),
    ("armor_stand", "armor_stand", 'ShowArms:1b,Small:1b,NoBasePlate:1b,DisabledSlots:4144959,Rotation:[90f,0f],'
                                   'Pose:{Head:[10f,20f,30f],LeftArm:[0f,0f,45f]},CustomName:"Stand",equipment:{head:{id:"minecraft:iron_helmet",count:1}}'),
    ("item_frame", "item_frame", 'Facing:5b,Item:{id:"minecraft:diamond",count:1},ItemRotation:3b,Invisible:1b'),
    ("minecart_chest", "chest_minecart", "Items:[{Slot:0b,id:\"minecraft:gold_ingot\",count:4}]"),
    ("item", "item", 'Item:{id:"minecraft:stone",count:3},PickupDelay:5s,Age:100s'),
    ("villager", "villager", 'NoAI:1b,Silent:1b,PersistenceRequired:1b,VillagerData:{profession:"minecraft:librarian",level:2,type:"minecraft:plains"},Xp:10'),
    ("sheep", "sheep", 'NoAI:1b,Silent:1b,PersistenceRequired:1b,Color:3b,Sheared:1b'),
    ("creeper", "creeper", 'NoAI:1b,Silent:1b,PersistenceRequired:1b,powered:1b'),
    ("wolf", "wolf", 'NoAI:1b,Silent:1b,PersistenceRequired:1b,CollarColor:3b'),
    ("horse", "horse", 'NoAI:1b,Silent:1b,PersistenceRequired:1b,Tame:1b,Variant:258,SaddleItem:{id:"minecraft:saddle",count:1}'),
    ("boat", "oak_boat", 'Tags:["bt"]'),
    ("tnt", "tnt", "fuse:32000s"),
    ("block_display", "block_display", 'block_state:{Name:"minecraft:stone"}'),   # 26.x state key is `id`; vanilla reads air
    ("text_display", "text_display", 'text:"hi",line_width:100'),
    ("marker", "marker", 'data:{a:1b}'),
]


FALLING = ("item", "tnt")   # one tick more or less of gravity between `build` and the dump moves Motion[1]


def ent_clean(label, flat):
    if isinstance(flat, dict) and label in FALLING:
        flat = {k: v for k, v in flat.items() if not k.startswith("Motion")}
    if isinstance(flat, dict) and label == "pig_rider":
        flat = {k: v for k, v in flat.items() if not k.startswith("Passengers[0].UUID")}
    return flat


def uuid_ints(i):
    return [0x6000 + i, i + 1, 0x2222, 0x3333]


def uuid_str(i):
    a, b, c, d = (x & 0xffffffff for x in uuid_ints(i))
    return f"{a:08x}-{b >> 16:04x}-{b & 0xffff:04x}-{c >> 16:04x}-{c & 0xffff:04x}{d:08x}"


def be_pos(i):
    return 2 + 2 * (i % 14), TOP_Y, 14 + 2 * (i // 14)


def ent_pos(i):
    return 3.5 + 3 * (i % 9), TOP_Y + 3.0, 4.5 + 3 * (i // 9)


# ------------------------------------------------------------------------------------------------ server helpers
def q(s, cmd, settle=0.5):
    return so.console(s, cmd, settle)


def dp_norm(lines):
    """Datapack command output without the reload log chatter (`Loaded N advancements` / Pumpkin's `Loaded ...`), the game time of
    `schedule` and Pumpkin's built-in game test pack (`pumpkin-unit-test`, selected by default; vanilla has no such pack)."""
    out = []
    for l in lines:
        if l.startswith("Loaded "):
            continue
        # vanilla's offline Mojang services discovery logs its failed connection (and a stack trace) at an arbitrary moment
        if l.startswith(("Failed to connect", "com.mojang.authlib", "at ", "Caused by", "\t")) or "Minecraft Services" in l or re.fullmatch(r"\.\.\. \d+ more", l):
            continue
        l = re.sub(r"at gametime \d+", "at gametime <t>", l)
        if "pumpkin-unit-test" in l:
            l = l.replace(", [pumpkin-unit-test (built-in)]", "").replace("[pumpkin-unit-test (built-in)], ", "")
            l = re.sub(r"There are (\d+) data pack", lambda m: f"There are {int(m.group(1)) - 1} data pack", l)
        out.append(l)
    return out


def passed(s, cmd):
    lines = q(s, cmd)
    return any("Test passed" in l for l in lines) if any(("Test passed" in l or "Test failed" in l) for l in lines) else "<no answer>"


def strip(v):
    """Recursive clean-up of a parsed NBT value before it is canonicalised: time-dependent keys dropped, -0.0 -> 0.0, plain-text
    components (`{text:'a'}`, Pumpkin writes them as compounds on purpose, see sign.rs) folded to the string vanilla writes,
    attribute lists order-independent."""
    if isinstance(v, dict):
        out = {}
        for k, x in v.items():
            if k in DROP_KEYS:
                continue
            x = strip(x)
            if k == "messages" and isinstance(x, list):
                x = [e["text"] if isinstance(e, dict) and list(e.keys()) == ["text"] else e for e in x]
            if k == "attributes" and isinstance(x, list):
                x = sorted(x, key=lambda e: json.dumps(str(e.get("id")) if isinstance(e, dict) else str(e)))
            out[k] = x
        return out
    if isinstance(v, list):
        return [strip(x) for x in v]
    if isinstance(v, float) and v == 0:
        return type(v)(0.0)
    return v


_ATTR_RX = re.compile(r"^attributes\[(\d+)\]\.(.*)$")
_MSG_RX = re.compile(r"^(.*messages\[\d+\])\.text$")


def norm_flat(flat):
    """Order-independent attributes, folded plain-text sign lines, -0.0 -> 0.0 in a flattened `data get` dump."""
    out, attrs = {}, {}
    for k, val in flat.items():
        m = _ATTR_RX.match(k)
        if m:
            attrs.setdefault(m.group(1), {})[m.group(2)] = val
            continue
        if k == "attributes#len":
            continue
        m = _MSG_RX.match(k)
        if m:
            k = m.group(1)
        if val == "d:8000000000000000":
            val = "d:0000000000000000"
        out[k] = val
    if attrs:
        out["attributes"] = sorted(json.dumps(a, sort_keys=True) for a in attrs.values())
    return out


def snbt_flat(lines, drop=DROP_KEYS):
    for l in lines:
        if et.ENT_LINE in l or "has the following block data: " in l:
            marker = et.ENT_LINE if et.ENT_LINE in l else "has the following block data: "
            txt = l.split(marker, 1)[1]
            try:
                flat = et.flatten(et.parse_snbt(txt.strip()))
            except Exception as e:  # noqa: BLE001
                return f"<unparsable {type(e).__name__}: {txt[:80]}>"
            return norm_flat({k: v for k, v in flat.items() if not any(seg.split("[")[0] in drop for seg in k.split("."))})
    return "<no data>" if not lines else " | ".join(lines)[:200]


def start(perf, kind, workdir, extra_toml=()):
    jvm = [f"-Xmx{os.environ.get('PARITY_XMX', '2g')}", "-XX:+UseG1GC", *so.NO_MOJANG_API]
    if kind == "vanilla":
        return perf.Server("vanilla", workdir, seed=SEED, jvm=jvm, vd=4, sd=3, gamemode="survival",
                           props={"sync-chunk-writes": "true", "online-mode": "false", "spawn-protection": "0", "enforce-secure-profile": "false"})
    orig = perf.Server._patch_config

    def patch(self, seed, vd, sd, gamemode):
        orig(self, seed, vd, sd, gamemode)
        path = self.dir / "pumpkin.toml"
        text = path.read_text()
        for sec, k, v in (("world.chunk", "type", '"anvil"'), ("world.chunk.compression", "algorithm", '"ZLib"'),
                          ("world.chunk.compression", "level", "6"), *extra_toml):
            text = E.set_toml(text, sec, k, v)
        path.write_text(text)

    perf.Server._patch_config = patch
    try:
        return perf.Server("pumpkin", workdir, seed=SEED, vd=4, sd=3)
    finally:
        perf.Server._patch_config = orig


def restart(perf, kind, srv):
    return so._restart(perf, kind, srv)


def wait_loaded(s, pts, timeout=90):
    end = time.time() + timeout
    while time.time() < end:
        if E.loaded(s, pts, timeout=8):
            return True
        time.sleep(0.5)
    return False


def anvil_mod():
    return so._anvil()


# ------------------------------------------------------------------------------------------------ world building (both servers)
def build(s):
    """Force-load, platform, block entities, POI blocks, entities, freeze, pending ticks, data-pack and world-data state."""
    for c in ("gamerule spawn_mobs false", "gamerule advance_weather false", "gamerule advance_time false", "difficulty normal",
              "forceload add 0 0 31 31"):
        s.cmd(c)
        time.sleep(0.2)
    wait_loaded(s, [(4, 64, 4), (28, 64, 28), (4, 64, 28), (28, 64, 4)])
    s.cmd(f"fill 0 {PLAT_Y} 0 31 {PLAT_Y} 31 stone")
    s.cmd(f"fill 0 {TOP_Y} 0 31 {TOP_Y + 6} 31 air")
    time.sleep(1.0)
    for i, (_, blk) in enumerate(BLOCK_ENTITIES):
        x, y, z = be_pos(i)
        s.cmd(f"setblock {x} {y} {z} minecraft:{blk}")
        time.sleep(0.05)
    for _, blk, (x, z) in POI_BLOCKS:
        s.cmd(f"setblock {x} {TOP_Y} {z} minecraft:{blk}")
    s.cmd(f"fill 21 {TOP_Y} 8 24 {TOP_Y + 4} 8 obsidian")
    s.cmd(f"fill 22 {TOP_Y + 1} 8 23 {TOP_Y + 3} 8 nether_portal[axis=x]")
    s.cmd(f"setblock 30 {TOP_Y} 3 torch")
    s.cmd(f"setblock 28 {TOP_Y} 3 glowstone")
    s.cmd(f"setblock 28 {TOP_Y} 5 stone")                      # supports the item frame (it faces east, attached to the west block)
    for i, (_, etype, nbt) in enumerate(ENTITIES):
        x, y, z = ent_pos(i)
        if etype == "item_frame":
            x, y, z = 29, TOP_Y, 5
        base = f"UUID:[I;{','.join(str(v) for v in uuid_ints(i))}]"
        if etype not in ("item_frame", "item", "boat", "chest_minecart", "tnt"):
            base += ",NoGravity:1b"
        s.cmd(f"summon minecraft:{etype} {x} {y} {z} {{{base},{nbt}}}")
        time.sleep(0.05)
    time.sleep(1.0)


def pending_ticks(s):
    """Frozen clock, then blocks that schedule block/fluid ticks (their remaining delay is saved)."""
    s.cmd("tick freeze")
    time.sleep(0.8)
    s.cmd(f"setblock 6 {TOP_Y} 3 water")
    s.cmd(f"setblock 8 {TOP_Y + 3} 3 sand")
    s.cmd(f"setblock 10 {TOP_Y} 3 repeater[facing=north,delay=3]")
    s.cmd(f"setblock 11 {TOP_Y} 3 redstone_torch")
    time.sleep(0.5)


def world_state(s):
    for c in ("scoreboard objectives add l2p dummy", "scoreboard players set #keep l2p 42", "team add kt", "bossbar add parity:keep \"Keep\"",
              # PROG-03 persistence: criteria (health, stat), display names, render type, number formats, display slots, per-entry
              # display names / formats, scores, a team with options and a member
              "scoreboard objectives add l2h health", "scoreboard objectives modify l2h rendertype hearts",
              'scoreboard objectives add l2m minecraft.mined:minecraft.stone {"text":"Mined","color":"gold"}',
              'scoreboard objectives modify l2m numberformat fixed {"text":"X"}', "scoreboard objectives add l2s dummy",
              'scoreboard objectives modify l2s numberformat styled {"color":"red"}',
              "scoreboard objectives setdisplay sidebar l2m", "scoreboard objectives setdisplay list l2h",
              "scoreboard objectives setdisplay below_name l2s", "scoreboard objectives setdisplay sidebar.team.red l2p",
              "scoreboard players set #a l2m 5", "scoreboard players set #b l2s 6", 'scoreboard players display name #a l2m {"text":"Alpha"}',
              "scoreboard players display numberformat #b l2s blank", "team add red", "team modify red color red",
              'team modify red prefix {"text":"[R]"}', "team modify red friendlyFire false", "team modify red nametagVisibility never",
              "team join red #a",
              "bossbar set parity:keep max 77", "data modify storage parity:keep v set value 5",
              "random value 1..1000 parity:seq", "time set 5000", "weather rain 6000", "worldborder set 900", "worldborder center 3 4",
              "gamerule random_tick_speed 5", "difficulty hard", "setworldspawn 7 250 7"):
        s.cmd(c)
        time.sleep(0.25)


def datapacks(s):
    """PERS-08: data packs written while running, then `/reload` and the datapack commands. -> {check: lines}"""
    out = {}
    base = Path(s.dir) / "world" / "datapacks"
    packs = {
        "a_pack": {"pack": {"description": "A", "min_format": 129, "max_format": 129}},
        "b_pack": {"pack": {"description": "B", "min_format": 129, "max_format": 129}},
        "c_pack": {"pack": {"description": "C old", "pack_format": 15}},
    }
    for name, meta in packs.items():
        d = base / name / "data" / "parity" / "function"
        d.mkdir(parents=True, exist_ok=True)
        (base / name / "pack.mcmeta").write_text(json.dumps(meta))
        (d / "hello.mcfunction").write_text(f"scoreboard players set #{name[0]} l2p 7\n")
    out["dp_reload"] = dp_norm(q(s, "reload", 1.5))
    for tag, cmd in (("dp_list_before", "datapack list"), ("dp_list_available", "datapack list available"),
                     ("dp_enable_a", 'datapack enable "file/a_pack"'), ("dp_enable_a_again", 'datapack enable "file/a_pack"'),
                     ("dp_enable_b_first", 'datapack enable "file/b_pack" first'), ("dp_list_enabled", "datapack list enabled"),
                     ("dp_enable_c_incompatible", 'datapack enable "file/c_pack"'), ("dp_enable_missing", 'datapack enable "file/nope"'),
                     ("dp_fn_hello", "function parity:hello"), ("dp_score_a", "scoreboard players get #a l2p"),
                     ("dp_disable_a", 'datapack disable "file/a_pack"'), ("dp_disable_a_again", 'datapack disable "file/a_pack"'),
                     ("dp_enable_a_after_b", 'datapack enable "file/a_pack" after "file/b_pack"'),
                     ("dp_enable_a_before", 'datapack enable "file/a_pack" before "file/b_pack"'),
                     ("dp_list_enabled2", "datapack list enabled"), ("dp_schedule", "schedule function parity:hello 100000t")):
        out[tag] = dp_norm(q(s, cmd, 0.7))
    out.update(overlay_filter_packs(s, base))
    out.update(content_reload_packs(s, base))
    return out


def content_reload_packs(s, base):
    """PERS-08 (reload semantics): a pack with a block tag, a function tag, two functions, a predicate and an item modifier is enabled
    (the enable itself reloads), used, disabled again and used again (the content is gone, same error text); a pack with a broken
    `pack.mcmeta` and one with a missing `pack.mcmeta` are refused by `datapack enable`. Check names start with `dp_ct_`."""
    pack = base / "f_content" / "data" / "parity"
    for rel, text in (
        ("tags/block/t.json", json.dumps({"values": ["minecraft:stone", "minecraft:dirt"]})),
        ("tags/function/ft.json", json.dumps({"values": ["parity:f1", "parity:f2"]})),
        ("function/f1.mcfunction", "scoreboard players add #ct l2p 1\n"),
        ("function/f2.mcfunction", "scoreboard players add #ct l2p 10\n"),
        ("predicate/p1.json", json.dumps({"condition": "minecraft:time_check", "value": {"min": 0, "max": 24000}, "period": 24000})),
        ("item_modifier/m1.json", json.dumps({"function": "minecraft:set_count", "count": 3})),
    ):
        f = pack / rel
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(text)
    (base / "f_content" / "pack.mcmeta").write_text(json.dumps({"pack": {"description": "content", "min_format": 129, "max_format": 129}}))
    (base / "g_bad").mkdir(parents=True, exist_ok=True)
    (base / "g_bad" / "pack.mcmeta").write_text("{ this is not json")
    (base / "h_nometa" / "data" / "parity" / "function").mkdir(parents=True, exist_ok=True)
    (base / "h_nometa" / "data" / "parity" / "function" / "x.mcfunction").write_text("say x\n")
    out = {}
    uses = (("block_tag", f"execute if block 5 {PLAT_Y} 5 #parity:t"), ("function_tag", "function #parity:ft"),
            ("score", "scoreboard players get #ct l2p"), ("predicate", "execute if predicate parity:p1"),
            ("function_f1", "function parity:f1"))
    q(s, "scoreboard players set #ct l2p 0", 0.4)
    out["dp_ct_reload"] = dp_norm(q(s, "reload", 1.5))
    for tag, cmd in (("enable", 'datapack enable "file/f_content"'), ("bad_meta", 'datapack enable "file/g_bad"'),
                     ("no_meta", 'datapack enable "file/h_nometa"')):
        out[f"dp_ct_{tag}"] = dp_norm(q(s, cmd, 1.2))
    for tag, cmd in uses:
        out[f"dp_ct_on_{tag}"] = dp_norm(q(s, cmd, 0.5))
    out["dp_ct_disable"] = dp_norm(q(s, 'datapack disable "file/f_content"', 1.2))
    for tag, cmd in uses:
        out[f"dp_ct_off_{tag}"] = dp_norm(q(s, cmd, 0.5))
    for name in ("f_content", "g_bad", "h_nometa"):
        shutil.rmtree(base / name, ignore_errors=True)
    return out


def overlay_filter_packs(s, base):
    """PERS-08: `pack.mcmeta` `overlays` (applicable and not) and `filter`, plus enabled-order override."""
    def write(pack, rel, value):
        f = base / pack / rel
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(f"scoreboard players set #{Path(rel).stem} l2p {value}\n")

    fmt = {"pack": {"description": "o", "min_format": 129, "max_format": 129}}
    overlay = dict(fmt, overlays={"entries": [
        {"directory": "new", "formats": 129, "min_format": 129, "max_format": 129},
        {"directory": "old", "formats": [48, 81], "min_format": 48, "max_format": 81},
    ]})
    filt = dict(fmt, filter={"block": [{"namespace": "^parity$", "path": "function/blocked"}]})
    for name, meta in (("d_overlay", overlay), ("e_filter", filt)):
        (base / name).mkdir(parents=True, exist_ok=True)
        (base / name / "pack.mcmeta").write_text(json.dumps(meta))
    fn = "data/parity/function/"
    for pack, rel, value in (("d_overlay", fn + "over.mcfunction", 1), ("d_overlay", "new/" + fn + "over.mcfunction", 2),
                             ("d_overlay", "old/" + fn + "over.mcfunction", 3), ("d_overlay", "new/" + fn + "only_new.mcfunction", 4),
                             ("d_overlay", fn + "blocked.mcfunction", 5), ("e_filter", fn + "kept.mcfunction", 6)):
        write(pack, rel, value)
    out = {}
    for tag, cmd in (("dp_ov_reload", "reload"), ("dp_ov_over", "function parity:over"), ("dp_ov_over_score", "scoreboard players get #over l2p"),
                     ("dp_ov_only_new", "function parity:only_new"), ("dp_ov_only_new_score", "scoreboard players get #only_new l2p"),
                     ("dp_ov_blocked", "function parity:blocked"), ("dp_ov_blocked_score", "scoreboard players get #blocked l2p"),
                     ("dp_ov_filter_off", 'datapack disable "file/e_filter"'),
                     ("dp_ov_filter_below", 'datapack enable "file/e_filter" before "file/d_overlay"'),
                     ("dp_ov_unblocked", "function parity:blocked"), ("dp_ov_unblocked_score", "scoreboard players get #blocked l2p")):
        out[tag] = dp_norm(q(s, cmd, 1.0))
    # restore the pack set the restart checks expect
    for name in ("d_overlay", "e_filter"):
        q(s, f'datapack disable "file/{name}"', 0.7)
        shutil.rmtree(base / name, ignore_errors=True)
    return out


RESTART_Q = [
    ("difficulty", "difficulty"), ("gr_advance_time", "gamerule advance_time"), ("gr_rts", "gamerule random_tick_speed"),
    ("daytime", "time query daytime"), ("raining", 'execute if predicate {type:"minecraft:weather_check",raining:true}'),
    ("border", "worldborder get"),
    ("score", "scoreboard players get #keep l2p"), ("objectives", "scoreboard objectives list"), ("team", "team list kt"),
    ("sb_players", "scoreboard players list"), ("sb_a", "scoreboard players get #a l2m"), ("sb_b", "scoreboard players get #b l2s"),
    ("sb_teams", "team list"), ("sb_red", "team list red"),
    ("bossbar", "bossbar get parity:keep max"), ("storage", "data get storage parity:keep v"), ("seed", "seed"),
    ("forceload", "forceload query"), ("block_stone", f"execute if block 5 {PLAT_Y} 5 minecraft:stone"),
    ("datapacks", "datapack list enabled"), ("random_next", "random value 1..1000 parity:seq"),
    ("chest_items", f"data get block {be_pos(0)[0]} {TOP_Y} {be_pos(0)[2]} Items"),
]


def restart_facts(s, prefix):
    out = {}
    wait_loaded(s, [(4, 64, 4), (28, 64, 28)], 120)
    time.sleep(1.0)
    for name, cmd in RESTART_Q:
        out[f"{prefix}{name}"] = [UUID_RX.sub("<uuid>", l) for l in (dp_norm(q(s, cmd)) if name == "datapacks" else q(s, cmd))]
    return out


# ------------------------------------------------------------------------------------------------ file facts
def level_facts(world):
    out = {}
    p = world / "level.dat"
    if not p.exists():
        return {"pers02_level_keys": "<missing>"}
    anvil = anvil_mod()
    data = anvil.parse_nbt(gzip.decompress(p.read_bytes()))
    root = data.get("Data", data)
    out["pers02_level_keys"] = sorted(root.keys())
    watch = ("DataVersion", "LevelName", "GameType", "Difficulty", "DifficultyLocked", "hardcore", "allowCommands", "initialized",
             "raining", "thundering", "rainTime", "thunderTime", "clearWeatherTime", "WasModded", "Version", "DataPacks",
             "enabled_features", "WorldGenSettings", "BorderSize", "BorderCenterX", "BorderCenterZ", "SpawnX", "SpawnY", "SpawnZ",
             "spawn", "difficulty_settings", "game_rules", "world_border", "WanderingTraderSpawnChance", "ServerBrands")
    for k in watch:
        out[f"pers02_level_{k}"] = anvil.canon(root[k]) if k in root else "<absent>"
    return out


def tree_facts(world):
    files = []
    for p in sorted(world.rglob("*")):
        rel = p.relative_to(world).as_posix()
        if p.is_dir():
            continue
        rel = UUID_RX.sub("<uuid>", rel)
        if re.search(r"/(region|entities|poi)/r\.-?\d+\.-?\d+\.mca$", rel):
            rel = re.sub(r"r\.-?\d+\.-?\d+\.mca$", "r.*.mca", rel)
        files.append(rel)
    files = sorted(set(files))
    return {"pers02_tree": files, "pers02_dims": sorted({f.split("/")[2] for f in files if f.startswith("dimensions/minecraft/")})}


def data_file_facts(world):
    anvil = anvil_mod()
    out = {}
    names = []
    for p in sorted((world / "data").rglob("*.dat")) if (world / "data").exists() else []:
        rel = p.relative_to(world / "data").as_posix()
        names.append(rel)
        try:
            root = anvil.parse_nbt(gzip.decompress(p.read_bytes()))
            top = root.get("data", root)
            out[f"pers02_datafile_{rel}"] = {"keys": sorted(top.keys()), "DataVersion": anvil.canon(root.get("DataVersion", "<none>"))}
            if rel == "minecraft/scoreboard.dat":
                # PROG-03: the whole saved scoreboard (objectives, scores, teams, display slots) as canonical NBT
                # (the list order is the hash order of each server, D130: the lists are sorted before the comparison)
                top2 = dict(top)
                for key in ("Objectives", "PlayerScores", "Teams"):
                    if key in top2 and isinstance(top2[key], list):
                        top2[key] = sorted(top2[key], key=lambda e: (anvil.canon(e.get("Name", "")), anvil.canon(e.get("Objective", ""))) if isinstance(e, dict) else ("", ""))
                out["prog03_scoreboard_dat_full"] = anvil.canon(top2)
        except Exception as e:  # noqa: BLE001
            out[f"pers02_datafile_{rel}"] = f"<unreadable {type(e).__name__}>"
    out["pers02_datafiles"] = names
    return out


def region_header(path):
    d = path.read_bytes()
    n, comps, ts_ok, aligned = 0, set(), True, len(d) % 4096 == 0
    for i in range(1024):
        loc = struct.unpack_from(">I", d, i * 4)[0]
        if loc >> 8 == 0 or loc & 0xff == 0:
            continue
        n += 1
        comps.add(d[(loc >> 8) * 4096 + 4])
        if struct.unpack_from(">I", d, 4096 + i * 4)[0] == 0:
            ts_ok = False
    return {"chunks": n, "compression": sorted(comps), "timestamps_set": ts_ok, "size_aligned": aligned}


def dim_dir(world, sub):
    for p in (world / "dimensions" / "minecraft" / "overworld" / sub, world / sub):
        if p.exists():
            return p
    return world / "dimensions" / "minecraft" / "overworld" / sub


def chunk_facts(world):
    anvil = anvil_mod()
    out = {}
    rd = dim_dir(world, "region")
    mca = sorted(rd.glob("r.*.*.mca")) if rd.exists() else []
    out["pers01_region_files"] = [p.name for p in mca if p.name == "r.0.0.mca"] or [p.name for p in mca][:1]
    out["pers01_external_chunks"] = sorted(p.name for p in rd.glob("*.mcc")) if rd.exists() else "<no region dir>"
    f00 = rd / "r.0.0.mca"
    if not f00.exists():
        out["pers01_header"] = "<missing r.0.0.mca>"
        return out
    hdr = region_header(f00)
    hdr["chunks"] = ">=4" if hdr["chunks"] >= 4 else hdr["chunks"]     # vanilla also generates the ring around the spawn area
    out["pers01_header"] = hdr
    chunks = {c: n for c, n in ((cx, nbt) for cx, nbt in (((x, z), nbt) for x, z, nbt in anvil.read_region(f00)))}
    for c in ((0, 0), (1, 0), (0, 1), (1, 1)):
        ch = chunks.get(c)
        k = f"c{c[0]}_{c[1]}"
        if ch is None:
            out[f"pers01_{k}"] = "<chunk missing>"
            continue
        secs = {int(sec["Y"]): sec for sec in ch.get("sections", [])}
        top = secs.get(15, {})
        hm = ch.get("Heightmaps", {})
        out[f"pers01_{k}_keys"] = sorted(ch.keys())
        out[f"pers01_{k}_head"] = {x: anvil.canon(ch[x]) if x in ch else "<absent>" for x in ("DataVersion", "status", "xPos", "zPos", "yPos", "isLightOn")}
        out[f"pers01_{k}_head"]["InhabitedTime"] = type(ch["InhabitedTime"]).__name__ if "InhabitedTime" in ch else "<absent>"
        out[f"pers01_{k}_section15"] = {"keys": sorted(top.keys()), "block_palette": sorted(anvil.canon(p) for p in top.get("block_states", {}).get("palette", []))}
        out[f"pers01_{k}_heightmaps"] = {n: hashlib.md5(anvil.canon(v).encode()).hexdigest()[:10] for n, v in sorted(hm.items())}
        out[f"pers06_{k}_blocklight"] = hashlib.md5(anvil.canon(top.get("BlockLight", "<none>")).encode()).hexdigest()[:10]
        st = ch.get("structures")
        out[f"pers06_{k}_structures"] = {n: sorted(x.keys()) if isinstance(x, dict) else "<not a compound>" for n, x in st.items()} if isinstance(st, dict) else "<absent>"
        out[f"pers06_{k}_ticks"] = {n: sorted(anvil.canon(t) for t in ch.get(n, [])) for n in ("block_ticks", "fluid_ticks")}
        out[f"pers06_{k}_post_processing"] = anvil.canon(ch.get("PostProcessing", "<absent>"))
        for i, (name, _) in enumerate(BLOCK_ENTITIES):
            x, y, z = be_pos(i)
            if (x >> 4, z >> 4) == c:
                be = next((b for b in ch.get("block_entities", []) if (b.get("x"), b.get("y"), b.get("z")) == (x, y, z)), None)
                out[f"pers05_be_saved_{name}"] = anvil.canon(strip(be)) if be is not None else "<absent>"
    poi = dim_dir(world, "poi") / "r.0.0.mca"
    if poi.exists():
        pc = {(x, z): n for x, z, n in anvil.read_region(poi)}.get((0, 0))
        if pc is not None:
            for sec in pc.get("Sections", {}).values():
                if isinstance(sec, dict) and isinstance(sec.get("Records"), list):
                    sec["Records"] = sorted(sec["Records"], key=anvil.canon)
        out["pers06_poi_chunk"] = anvil.canon(pc) if pc is not None else "<absent>"
    else:
        out["pers06_poi_chunk"] = "<no poi region file>"
    ent = dim_dir(world, "entities") / "r.0.0.mca"
    saved = {}
    if ent.exists():
        for x, z, n in anvil.read_region(ent):
            for e in n.get("Entities", []):
                saved[tuple(int(v) & 0xffffffff for v in e.get("UUID", []))] = e
    for i, (label, _, _) in enumerate(ENTITIES):
        key = tuple(v & 0xffffffff for v in uuid_ints(i))
        e = saved.get(key)
        if e is None:
            out[f"pers04_ent_saved_{label}"] = "<absent>" if ent.exists() else "<no entities region file>"
        else:
            e = strip(e)
            if label in FALLING:
                e.pop("Motion", None)
            if label == "pig_rider":
                e = json.loads(json.dumps(e, default=str))
                for pas in e.get("Passengers", []) if isinstance(e, dict) else []:
                    pas.pop("UUID", None)
                out[f"pers04_ent_saved_{label}"] = json.dumps(e, sort_keys=True)
                continue
            out[f"pers04_ent_saved_{label}"] = anvil.canon(e)
    return out


def player_facts(world, srv_dir):
    anvil = anvil_mod()
    out = {}
    pdir = world / "players"
    tree = sorted(UUID_RX.sub("<uuid>", p.relative_to(world).as_posix()) for p in pdir.rglob("*") if p.is_file()) if pdir.exists() else "<no players dir>"
    out["pers03_tree"] = tree
    dats = sorted(pdir.rglob("*.dat")) if pdir.exists() else []
    if not dats:
        out["pers03_dat"] = "<no player dat>"
    else:
        root = anvil.parse_nbt(gzip.decompress(dats[0].read_bytes()))
        root = root.get("data", root) if "Inventory" not in root else root
        out["pers03_dat_keys"] = sorted(root.keys())
        for k in ("Inventory", "EnderItems", "equipment", "XpLevel", "XpP", "XpTotal", "playerGameType", "abilities", "foodLevel",
                  "Health", "Dimension", "respawn", "SelectedItemSlot", "seenCredits", "DataVersion", "SpawnX", "SpawnY", "SpawnZ",
                  "SpawnDimension", "SpawnForced", "Score", "recipeBook"):
            v = root.get(k, "<absent>")
            if k in ("recipeBook",) and isinstance(v, dict):
                v = {kk: sorted(vv) if isinstance(vv, list) else vv for kk, vv in v.items()}
            out[f"pers03_dat_{k}"] = anvil.canon(v) if not isinstance(v, str) else v
        out["pers03_dat_attributes"] = sorted(anvil.canon(a) for a in root.get("attributes", []))
        out["pers03_dat_active_effects"] = sorted(anvil.canon(strip(a)) for a in root.get("active_effects", []))
    for sub, name in (("advancements", "pers03_advancements"), ("stats", "pers03_stats")):
        files = sorted((pdir / sub).glob("*.json")) if (pdir / sub).exists() else []
        if not files:
            out[name] = f"<no {sub} json>"
            continue
        txt = files[0].read_text()
        txt = re.sub(r'"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d [+-]\d{4}"', '"<date>"', txt)
        try:
            js = json.loads(txt)
        except json.JSONDecodeError:
            out[name] = "<bad json>"
            continue
        if sub == "stats":
            out[name] = {k: sorted(v.keys()) if isinstance(v, dict) else v for k, v in js.items()}
        else:
            out[name] = js
    uc = next((c for c in (srv_dir / "usercache.json", srv_dir / "data" / "usercache.json") if c.exists()), srv_dir / "usercache.json")
    try:
        rows = json.loads(uc.read_text())
        out["pers03_usercache"] = sorted(json.dumps({"name": r.get("name"), "uuid": r.get("uuid"), "has_expires": "expiresOn" in r}, sort_keys=True) for r in rows)
    except Exception as e:  # noqa: BLE001
        out["pers03_usercache"] = f"<{type(e).__name__}>"
    return out


def corrupt(world):
    """Chunk (0,1): garbage payload with a valid header; chunk (1,1): unknown compression byte. Chunk (0,0) stays intact."""
    f = dim_dir(world, "region") / "r.0.0.mca"
    d = bytearray(f.read_bytes())
    for idx, mode in ((32, "garbage"), (33, "compression")):
        loc = struct.unpack_from(">I", d, idx * 4)[0]
        pos = (loc >> 8) * 4096
        if mode == "garbage":
            n = struct.unpack_from(">I", d, pos)[0]
            d[pos + 5:pos + 4 + n] = b"\xff" * (n - 1)
        else:
            d[pos + 4] = 99
    f.write_bytes(bytes(d))


# ------------------------------------------------------------------------------------------------ one side
def be_live(name, flat):
    """The block entity as `data get` shows it right after `build`. The sculk listeners are in the middle of the build's own vibrations then (falling
    items, summons, block updates; a sensor is deaf for 40 ticks after each one), so WHICH vibration was the last one depends on when the console lines
    of the build arrived: the two values are left out here. The saved and the restarted form compare them (by then the last vibration is the player's
    `equip` from `/item replace ... armor.head`, seconds after everything else)."""
    if name in ("sculk_sensor", "calibrated_sculk_sensor", "sculk_shrieker") and isinstance(flat, dict):
        return {k: v for k, v in flat.items() if k not in ("last_vibration_frequency", "warning_level")}
    return flat


def run_side(lab, perf, kind, workdir, keep_world=None):
    res = {}
    srv = start(perf, kind, workdir)
    try:
        srv.ready(300)
        time.sleep(1.0)
        build(srv)
        # data facts while the server runs (PERS-05 / PERS-04)
        for i, (name, _) in enumerate(BLOCK_ENTITIES):
            x, y, z = be_pos(i)
            res[f"pers05_be_data_{name}"] = be_live(name, snbt_flat(q(srv, f"data get block {x} {y} {z}", 0.4)))
        for i, (label, _, _) in enumerate(ENTITIES):
            res[f"pers04_ent_data_{label}"] = ent_clean(label, snbt_flat(q(srv, f"data get entity {uuid_str(i)}", 0.4)))
        res.update({f"pers08_{k}": v for k, v in datapacks(srv).items()})
        world_state(srv)
        # PERS-03: a player session
        try:
            b = Bot("pdat").connect("127.0.0.1", srv.port, timeout=90)
            time.sleep(2.0)
            for c in ("tp pdat 6.5 250 6.5", "gamemode adventure pdat", "item replace entity pdat hotbar.0 with diamond_sword[enchantments={sharpness:3}]",
                      "item replace entity pdat armor.head with iron_helmet", "item replace entity pdat enderchest.3 with emerald 7",
                      "xp set pdat 5 levels", "effect give pdat speed 1000 1 true", "attribute pdat minecraft:max_health base set 24",
                      "spawnpoint pdat 5 250 5", "recipe give pdat minecraft:crafting_table", "advancement grant pdat only minecraft:story/root"):
                srv.cmd(c)
                time.sleep(0.3)
            time.sleep(1.0)
            b.close()
            time.sleep(2.0)
        except Exception as e:  # noqa: BLE001
            res["pers03_bot"] = f"<{type(e).__name__}: {e}>"
        pending_ticks(srv)
        srv.drain()
        srv.cmd("save-all flush")
        time.sleep(2.5)
        res["pers02_save_flush"] = [l for l in q(srv, "save-all flush", 1.0)]
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=120)
        world = Path(workdir) / "world"
        res.update(level_facts(world))
        res.update(tree_facts(world))
        res.update(data_file_facts(world))
        res.update(chunk_facts(world))
        res.update(player_facts(world, Path(workdir)))
        saved = Path(workdir).parent / (Path(workdir).name + "-saved")
        shutil.rmtree(saved, ignore_errors=True)
        shutil.copytree(world, saved, ignore=shutil.ignore_patterns("session.lock"))
        # restart: state, entities and random sequences must survive
        srv = restart(perf, kind, srv)
        srv.ready(300)
        res.update(restart_facts(srv, "pers02_re_"))
        for i, (label, _, _) in enumerate(ENTITIES):
            res[f"pers04_ent_re_{label}"] = ent_clean(label, snbt_flat(q(srv, f"data get entity {uuid_str(i)}", 0.4)))
        for i, (name, _) in enumerate(BLOCK_ENTITIES):
            x, y, z = be_pos(i)
            res[f"pers05_be_re_{name}"] = snbt_flat(q(srv, f"data get block {x} {y} {z}", 0.4))
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=120)
        # PERS-01 corruption recovery
        corrupt(world)
        srv = restart(perf, kind, srv)
        srv.ready(300)
        wait_loaded(srv, [(4, 64, 4)], 120)
        time.sleep(1.5)
        res["pers01_corrupt_alive"] = bool(q(srv, "list"))
        res["pers01_corrupt_intact_chunk_kept"] = passed(srv, f"execute if block 4 {PLAT_Y} 4 minecraft:stone")
        res["pers01_corrupt_garbage_chunk_regenerated"] = passed(srv, f"execute if block 4 {PLAT_Y} 20 minecraft:air")
        res["pers01_corrupt_compression_chunk_regenerated"] = passed(srv, f"execute if block 20 {PLAT_Y} 20 minecraft:air")
        res["pers01_corrupt_marker_gone"] = passed(srv, f"execute if block {be_pos(14)[0]} {TOP_Y} {be_pos(14)[2]} minecraft:white_banner")
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=120)
    finally:
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    return res, saved


def cross_load(lab, perf, loader, src_saved, tag):
    """`loader` ("vanilla"/"pumpkin") boots on a copy of the other server's saved world; -> {query: lines}."""
    root = lab.LOCAL / "worlds" / f"l2pers-x-{tag}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    out = {}
    if loader == "vanilla":
        shutil.copytree(src_saved, root / "world", ignore=shutil.ignore_patterns("session.lock"))
        srv = E.vanilla(lab, root)
        if not hasattr(srv, "drain"):       # vanilla_world.Server has no drain(); so.console needs it
            def _drain(srv=srv):
                import queue as _q
                try:
                    while True:
                        srv.q.get_nowait()
                except _q.Empty:
                    pass
            srv.drain = _drain
    else:
        srv = E.launch_pumpkin(perf, lab, root, anvil_chunks=True, world_src=src_saved)
    try:
        srv.ready(300) if loader == "pumpkin" else None
        out.update(restart_facts(srv, "x_"))
        for i, (label, _, _) in enumerate(ENTITIES):
            out[f"x_ent_{label}"] = ent_clean(label, snbt_flat(q(srv, f"data get entity {uuid_str(i)}", 0.4)))
        for i, (name, _) in enumerate(BLOCK_ENTITIES):
            x, y, z = be_pos(i)
            out[f"x_be_{name}"] = snbt_flat(q(srv, f"data get block {x} {y} {z}", 0.4))
    finally:
        srv.stop()
    return out


# ------------------------------------------------------------------------------------------------ comparison
ROWS = {
    "PERS-01": ("pers01_",),
    "PERS-02": ("pers02_",),
    "PERS-03": ("pers03_",),
    "PERS-04": ("pers04_",),
    "PERS-05": ("pers05_",),
    "PERS-06": ("pers06_",),
    "PERS-08": ("pers08_",),
    "WORLD-15": ("pers02_",),
    "WORLD-01": ("pers02_tree", "pers02_dims", "pers02_level"),
}
LEVEL_LAYOUT = "D133: Pumpkin writes the pre-26.x level.dat layout (KNOWN_ISSUES 31b); the keys both have are compared separately"
DOCUMENTED = {
    "pers02_level_keys": LEVEL_LAYOUT,
    "pers02_re_objectives": "D130: objective list order follows the hash order of each server (KNOWN_ISSUES 31d)",
    "pers02_re_sb_players": "D130: the tracked entity list order follows the hash order of each server",
    "pers02_datafile_minecraft/game_rules.dat": "D32: Pumpkin also saves `max_minecart_speed` (vanilla registers that rule only with the minecart_improvements experiment)",
    "pers02_save_flush": "D133: console wording of the save feedback differs by server; only the files matter (DEVIATIONS.md `Console log wording`)",
}
# (regex on the check name, reason): real Pumpkin differences that are accepted / not fixed yet (see KNOWN_ISSUES `l2_pers`)
CHUNK_OMIT = ("D45: Pumpkin chunks do not store `LastUpdate`, `PostProcessing` and `structures` (structure starts and references are "
              "recomputed from the seed; saves space and RAM), and no `OCEAN_FLOOR` heightmap (KNOWN_ISSUES `l2_pers`)")
DOC_RULES = [
    (r"pers01_c\d_\d_(keys|heightmaps)$", CHUNK_OMIT),
    (r"pers06_c\d_\d_(structures|post_processing)$", CHUNK_OMIT),
    (r"pers06_c\d_\d_blocklight$", "D8: block light across chunk borders differs from vanilla (light engine, not persistence)"),
    (r"pers06_c\d_\d_ticks$", "D243: scheduled fluid ticks are saved with the flowing fluid id (`minecraft:flowing_water`), vanilla with the source fluid"),
    (r"xp_x_(objectives|sb_players)$|xv_x_(objectives|sb_players)$", "D130: objective and tracked entity list order follows the hash order of each server"),
    (r"pers02_datafile_minecraft/(scoreboard|world_clocks)\.dat$", "D172: scoreboard.dat has an extra `DisplaySlots`; world_clocks.dat only holds the overworld clock"),
    (r"pers02_datafile_minecraft/wandering_trader\.dat$", "D172: Pumpkin saves the wandering trader timers to `wandering_trader.dat`, vanilla keeps them elsewhere"),
    (r"pers02_(datafiles|tree)$", "D172: file tree: Pumpkin has `wandering_trader.dat` (vanilla keeps the timers elsewhere)"),
    (r"pers03_(stats|tree)$", "D133: file tree / stats listing differences of the player folder (extra `wandering_trader.dat` only)"),
    (r"pers03_dat_keys$", "Pumpkin player `.dat` has extra `AirSupply`, `DrowningTick`, `HasPlayedBefore`, `Statistics`, `id` and lacks `Brain`, `post_effects`, `previousPlayerGameType`"),
    (r"(pers04_(ent_data|ent_re|ent_saved)|xp_x_ent)_(armor_stand|wolf|boat|item_frame|minecart_chest|block_display|text_display|villager)$",
     "entity NBT gaps: attribute sets (vanilla saves armor/armor_toughness/max_health), boats ignore `NoGravity`, item frames use another position/rotation and no `block_pos`, "
     "minecart flags, display `glow_color_override`, villager `Gossips`; block_display `block_state` is read in the old `{Name}` form by Pumpkin only"),
    (r"xv_x_ent_item_frame$",
     "a vanilla item frame keeps the `Pos` / `Rotation` it was saved with (summon position, yaw 0); Pumpkin derives both from the hanging position and facing (face offset 0.46875, yaw of the facing) when it loads the entity (the frame's block_pos and facing are identical)"),
    (r"xv_x_ent_(armor_stand|wolf)$", "attribute sets: vanilla saves only the attribute instances that exist, Pumpkin saves armor/armor_toughness/max_health too"),
    (r"x[vp]_x_ent_(item|tnt|minecart_chest|boat)$",
     "the loading server ticks the entity for a moment: items, TNT and minecarts fall (`Pos[1]`) on the side that applies gravity; boats ignore `NoGravity` on Pumpkin"),
    (r"pers04_ent_data_pig_rider$", "the zombie passenger burns in the daylight and loses one hp more or less depending on tick alignment of the burn (timing, not data)"),
    (r"pers08_dp_(list_before|list_available)$", "`datapack list available` shows the experimental feature packs (vanilla hides packs whose features are off)"),
]
DOC_RX = [(re.compile(rx), reason) for rx, reason in DOC_RULES]


def documented(k, a, b):
    if k in DOCUMENTED:
        return DOCUMENTED[k]
    if k.startswith("pers02_level_") and k != "pers02_level_keys" and "<absent>" in (a, b):
        return LEVEL_LAYOUT
    if k in ("pers02_level_DataPacks", "pers02_level_allowCommands"):
        return "level.dat layout (31b): `DataPacks.Disabled` list and `allowCommands` default differ"
    if k in ("pers02_level_ServerBrands", "pers02_level_WasModded"):
        return "D133: level.dat names the server that saved the world (`ServerBrands: ['Pepo']`, `WasModded: 1b`)"
    for rx, reason in DOC_RX:
        if rx.match(k):
            return reason
    return None


NAME_NOISE = re.compile(r"^pers02_(re_seed)$")


def origin_fact(res, k):
    """What the origin server answered for the cross-load query `k` (`x_<query>`, `x_ent_<label>`, `x_be_<name>`)."""
    if k.startswith("x_ent_"):
        return res.get("pers04_ent_re_" + k[6:], "<absent>")
    if k.startswith("x_be_"):
        return res.get("pers05_be_re_" + k[5:], "<absent>")
    return res.get("pers02_re_" + k[2:], "<absent>")


def rows_of(name):
    return [r for r, pre in ROWS.items() if any(name.startswith(p) for p in pre)]


def norm(v):
    text = json.dumps(v, sort_keys=True, default=str)
    # the vault's next state update is `game time + 20` of whichever tick the snapshot lands on (clock phase of each server): masked
    text = re.sub(r'(state_updating_resumes_at": "l:)-?\d+', r'\1<t>', text)
    text = re.sub(r"(state_updating_resumes_at:)-?\d+L", r"\1<t>L", text)
    return json.loads(text)


def run(lab, fresh=False, show=8):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l2_pers"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    saved_v = out / "vanilla-saved"
    if cache.exists() and not fresh and saved_v.exists():
        v = json.loads(cache.read_text())
    else:
        v, saved = run_side(lab, perf, "vanilla", out / "vanilla")
        if Path(saved).resolve() != saved_v.resolve():  # run_side already wrote <workdir>-saved, which is this path
            shutil.rmtree(saved_v, ignore_errors=True)
            shutil.copytree(saved, saved_v)
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p, saved_p = run_side(lab, perf, "pumpkin", out / "pumpkin")
    if not os.environ.get("L2PERS_SKIP_CROSS"):
        try:
            xv = cross_load(lab, perf, "vanilla", saved_p, "v-in-p")        # vanilla reading Pumpkin's world
            for k, val in xv.items():
                p["xv_" + k] = val
                v["xv_" + k] = origin_fact(p, k)
        except BaseException as e:  # noqa: BLE001
            p["xv_failure"] = f"{type(e).__name__}: {e}"
            v["xv_failure"] = "ok"
        try:
            xp = cross_load(lab, perf, "pumpkin", saved_v, "p-in-v")        # Pumpkin reading vanilla's world
            for k, val in xp.items():
                p["xp_" + k] = val
                v["xp_" + k] = origin_fact(v, k)
        except BaseException as e:  # noqa: BLE001
            p["xp_failure"] = f"{type(e).__name__}: {e}"
            v["xp_failure"] = "ok"
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    if not os.environ.get("L2PERS_KEEP"):
        shutil.rmtree(saved_p, ignore_errors=True)
    only = [x for x in os.environ.get("L2PERS_ONLY", "").split(",") if x]
    per_row = {r: {"same": 0, "doc": 0, "diff": 0} for r in ROWS}
    bad, doc, reasons = [], [], set()
    keys = sorted(set(v) | set(p))
    for k in keys:
        a, b = norm(v.get(k, "<absent>")), norm(p.get(k, "<absent>"))
        why = None if a == b else documented(k, a, b)
        kind = "same" if a == b else ("doc" if why else "diff")
        if kind == "doc":
            doc.append(k)
            reasons.add(why)
        elif kind == "diff":
            bad.append(k)
        rows = rows_of(k) or (["PERS-02", "WORLD-15"] if k.startswith(("xv_", "xp_")) else [])
        for r in rows:
            per_row[r][kind] += 1
        if os.environ.get("L2PERS_SHOW_ALL") or (a != b and (not only or any(k.startswith(o) for o in only))):
            mark = "==" if a == b else "~=" if kind == "doc" else "!="
            print(f"  {mark} {k}\n      vanilla: {json.dumps(a, default=str)[:500]}\n      pumpkin: {json.dumps(b, default=str)[:500]}")
    for r, st in per_row.items():
        print(f"[l2_pers] {r}: {st['same']} same, {st['doc']} documented, {st['diff']} DIFF")
    for reason in sorted(reasons):
        print(f"  documented: {reason}")
    same = len(keys) - len(bad) - len(doc)
    print(f"[l2_pers] {same}/{len(keys)} checks identical, {len(doc)} documented, {len(bad)} undocumented: {', '.join(bad[:60])}")
    return {"cases": len(keys), "mismatches": len(bad)}
