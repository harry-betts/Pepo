"""Live L2 persistence traces for SAVE-02 (entity and block entity NBT round trips through chunk save/unload/reload) and SAVE-04
(light data after a chunk reload). Vanilla 26.3 vs Pumpkin, bots. Written without being run: the coordinator debugs.

Idiom (as live_conn `pers_*`): the subject is created 100 blocks away in a force-loaded chunk, `save-all flush`, the forceload is
removed (the chunk and its entities unload), `save-all flush`, the forceload is added again (the chunk is read back from the saved
NBT). Entities: the NBT paths of each entity are compared at the first two ticks (after creation) and at the end (after the
reload). Block entities: `execute if data block ... {snippet}` probes (the same snippet the block was created from, so the saved
and re-read tag has to contain it) and light levels by `light_level` predicates.

SAVE-01 (region files, chunk NBT layout) is compared offline by `l2_save_region.py`. Player data round trips: `live_conn`
`pers_player_roundtrip`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, probe, store, U  # noqa: E402

NAME = "l2_save"
AREA = "L2 persistence: entity/block-entity NBT and light after chunk save, unload and reload (live)"

RULES = dict(difficulty="normal", time=6000)
M = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b,Invulnerable:1b"

ZOO = [
    ("item_frame", 'Facing:3b,Item:{id:"minecraft:diamond",count:2},ItemRotation:3b,Invulnerable:1b,Fixed:1b,Invisible:1b',
     ("Facing", "Item", "ItemRotation", "Fixed", "Invisible")),
    ("glow_item_frame", 'Facing:2b,Item:{id:"minecraft:stick",count:1},ItemRotation:1b', ("Facing", "Item", "ItemRotation")),
    ("painting", 'variant:"minecraft:kebab",facing:2b', ("variant", "facing")),
    ("horse", M + ',Tame:1b,Variant:258,Temper:50,equipment:{saddle:{id:"minecraft:saddle",count:1}}',
     ("Tame", "Variant", "Temper", "equipment")),
    ("wolf", M + ',Owner:[I;1,2,3,4],CollarColor:3b,variant:"minecraft:ashen",Sitting:1b', ("Owner", "CollarColor", "variant", "Sitting")),
    ("villager", M + ',VillagerData:{level:3,profession:"minecraft:librarian",type:"minecraft:desert"},Xp:20,FoodLevel:2b,'
                 'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:5},sell:{id:"minecraft:book",count:1},maxUses:7,uses:2,xp:3,'
                 'priceMultiplier:0.05f,demand:1,specialPrice:-1}]}', ("VillagerData", "Xp", "FoodLevel", "Offers")),
    ("chest_minecart", 'NoGravity:1b,Items:[{Slot:0b,id:"minecraft:stick",count:5}],CustomName:\'"Cart"\'', ("Items", "CustomName")),
    ("parrot", M + ',Variant:3', ("Variant",)),
    ("tropical_fish", M + ',Variant:65536', ("Variant",)),
    ("allay", M + ',Inventory:[{id:"minecraft:diamond",count:3}],DuplicationCooldown:100L', ("Inventory", "DuplicationCooldown")),
    ("text_display", 'text:\'"hi"\',billboard:"center",line_width:50', ("text", "billboard", "line_width")),
    ("item_display", 'item:{id:"minecraft:diamond",count:1},item_display:"head"', ("item", "item_display")),
    ("armor_stand", 'NoGravity:1b,Invulnerable:1b,ShowArms:1b,Small:1b,Pose:{Head:[10f,20f,30f]},equipment:{head:{id:"minecraft:iron_helmet",count:1}}',
     ("ShowArms", "Small", "Pose", "equipment")),
]


def save02_entity_zoo(S):
    """SAVE-02. Thirteen entity kinds with typed NBT (item frames, painting, horse with saddle, wolf with owner and collar,
    villager with offers, chest minecart, parrot, tropical fish, allay inventory, text and item display, armor stand) are saved,
    unloaded with their chunk and read back: the listed NBT paths are identical before and after on both servers."""
    S.rules(**RULES)
    S.bot("Sz", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 100)
    S.setup.append(f"forceload add {X} {Z}")
    hs = []
    for i, (et, nbt, paths) in enumerate(ZOO):
        # the scenario origin is 8 blocks into its chunk (x) and 12 (z): keep every entity inside that one forced chunk
        h = S.summon(et, -6.5 + (i % 6) * 2, 0, 100.5 + (i // 6) * 1.5, nbt, tick=1)
        hs.append((h, paths))
    S.cmd("save-all flush", tick=3)
    S.cmd(f"forceload remove {X} {Z}", tick=4)
    S.cmd("save-all flush", tick=8)
    S.cmd(f"forceload add {X} {Z}", tick=12)
    for h, paths in hs:
        for p in paths:
            S.record(h, p, mode="tick", window=(1, 2), tol=1e-6)
            S.record(h, p, mode="final", tol=1e-6)


BES = [
    ("chest", 'chest{Items:[{Slot:0b,id:"minecraft:diamond",count:3},{Slot:13b,id:"minecraft:stick",count:1}],CustomName:\'"Box"\'}',
     ('{CustomName:\'"Box"\'}', '{Items:[{Slot:0b,id:"minecraft:diamond",count:3}]}', '{Items:[{Slot:13b,id:"minecraft:stick"}]}')),
    ("hopper", 'hopper{Items:[{Slot:2b,id:"minecraft:iron_ingot",count:7}],TransferCooldown:5}', ('{Items:[{Slot:2b,id:"minecraft:iron_ingot",count:7}]}',)),
    ("furnace", 'furnace[lit=false]{Items:[{Slot:0b,id:"minecraft:raw_iron",count:4}],CustomName:\'"F"\'}',
     ('{Items:[{Slot:0b,id:"minecraft:raw_iron",count:4}]}', '{CustomName:\'"F"\'}')),
    ("jukebox", 'jukebox{RecordItem:{id:"minecraft:music_disc_cat",count:1}}', ('{RecordItem:{id:"minecraft:music_disc_cat"}}',)),
    ("oak_sign", 'oak_sign{front_text:{messages:[\'"a"\',\'"b"\',\'""\',\'""\'],color:"red",has_glowing_text:1b},is_waxed:1b}',
     ('{is_waxed:1b}', '{front_text:{color:"red",has_glowing_text:1b}}')),
    ("white_banner", 'white_banner{patterns:[{pattern:"minecraft:stripe_top",color:"red"}]}', ('{patterns:[{pattern:"minecraft:stripe_top",color:"red"}]}',)),
    ("beacon", 'beacon{primary_effect:"minecraft:speed",secondary_effect:"minecraft:regeneration"}',
     ('{primary_effect:"minecraft:speed"}', '{secondary_effect:"minecraft:regeneration"}')),
    # 26.x: setblock reads the `minecraft:pot_decorations` data component (`sherds:[..]` is ignored there), the block entity saves/reads `sherds`
    ("decorated_pot", 'decorated_pot{components:{"minecraft:pot_decorations":["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick","minecraft:arms_up_pottery_sherd"]}}',
     ('{sherds:["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick","minecraft:arms_up_pottery_sherd"]}',)),
    ("shulker_box", 'shulker_box{Items:[{Slot:26b,id:"minecraft:emerald",count:9}]}', ('{Items:[{Slot:26b,id:"minecraft:emerald",count:9}]}',)),
    ("bee_nest", 'bee_nest{bees:[{entity_data:{id:"minecraft:bee"},ticks_in_hive:5,min_ticks_in_hive:100}]}', ('{bees:[{min_ticks_in_hive:100}]}',)),
    ("command_block", 'command_block{Command:"say hi",auto:1b,TrackOutput:0b}', ('{Command:"say hi"}', '{auto:1b}')),
    ("spawner", 'spawner{SpawnCount:3s,MaxNearbyEntities:9s,SpawnData:{entity:{id:"minecraft:pig"}}}',
     ('{SpawnCount:3s}', '{MaxNearbyEntities:9s}', '{SpawnData:{entity:{id:"minecraft:pig"}}}')),
    ("lectern", 'lectern[has_book=true]{Book:{id:"minecraft:writable_book",count:1},Page:2}', ('{Page:2}', '{Book:{id:"minecraft:writable_book"}}')),
    ("brewing_stand", 'brewing_stand{Items:[{Slot:3b,id:"minecraft:blaze_powder",count:2}],BrewTime:0s,Fuel:9b}', ('{Fuel:9b}', '{Items:[{Slot:3b,id:"minecraft:blaze_powder"}]}')),
]

BES_MAIN = None  # set below
BES2 = [
    ("trapped_chest", 'trapped_chest{Items:[{Slot:4b,id:"minecraft:coal",count:6}],CustomName:\'"T"\'}', ('{Items:[{Slot:4b,id:"minecraft:coal",count:6}]}', '{CustomName:\'"T"\'}')),
    ("barrel", 'barrel{Items:[{Slot:26b,id:"minecraft:apple",count:2}]}', ('{Items:[{Slot:26b,id:"minecraft:apple",count:2}]}',)),
    ("dispenser", 'dispenser{Items:[{Slot:8b,id:"minecraft:arrow",count:9}]}', ('{Items:[{Slot:8b,id:"minecraft:arrow",count:9}]}',)),
    ("dropper", 'dropper{Items:[{Slot:0b,id:"minecraft:dirt",count:3}]}', ('{Items:[{Slot:0b,id:"minecraft:dirt",count:3}]}',)),
    ("smoker", 'smoker[lit=false]{Items:[{Slot:0b,id:"minecraft:beef",count:2}],cooking_time_spent:7,cooking_total_time:100}',
     ('{Items:[{Slot:0b,id:"minecraft:beef",count:2}]}', '{cooking_time_spent:7}', '{cooking_total_time:100}')),
    ("blast_furnace", 'blast_furnace[lit=false]{Items:[{Slot:1b,id:"minecraft:coal",count:5}],lit_time_remaining:30}',
     ('{Items:[{Slot:1b,id:"minecraft:coal",count:5}]}', '{lit_time_remaining:30}')),
    ("oak_hanging_sign", 'oak_hanging_sign{front_text:{messages:[\'"h"\',\'""\',\'""\',\'""\'],color:"blue"}}', ('{front_text:{color:"blue"}}',)),
    ("chiseled_bookshelf", 'chiseled_bookshelf{Items:[{Slot:0b,id:"minecraft:book",count:1},{Slot:5b,id:"minecraft:book",count:1}],last_interacted_slot:5}',
     ('{last_interacted_slot:5}', '{Items:[{Slot:5b,id:"minecraft:book"}]}')),
    ("campfire", 'campfire{Items:[{Slot:0b,id:"minecraft:beef",count:1}],CookingTimes:[I;40,0,0,0],CookingTotalTimes:[I;600,0,0,0]}',
     ('{Items:[{Slot:0b,id:"minecraft:beef"}]}', '{CookingTimes:[I;40,0,0,0]}')),
    ("player_head", 'player_head[rotation=3]{profile:{name:"Notch"}}', ('{profile:{name:"Notch"}}',)),
    ("comparator", 'comparator[facing=north]{OutputSignal:7}', ('{OutputSignal:7}',)),
    ("enchanting_table", 'enchanting_table{CustomName:\'"E"\'}', ('{CustomName:\'"E"\'}',)),
    ("structure_block", 'structure_block{name:"parity:x",mode:"SAVE",sizeX:3,sizeY:4,sizeZ:5,author:"a"}',
     ('{name:"parity:x"}', '{sizeX:3,sizeY:4,sizeZ:5}', '{author:"a"}')),
    ("red_bed", 'red_bed[part=head,facing=north]', ('{}',)),
    ("trial_spawner", 'trial_spawner', ('{}',)),
    ("crafter", 'crafter{crafting_ticks:0,disabled_slots:[I;2,4]}', ('{disabled_slots:[I;2,4]}',)),
]


def _bes_scenario(S, table):
    BES = table
    return _bes_body(S, BES)


def _bes_body(S, BES):
    """SAVE-02, BLOCK-09, PERS-05. Fourteen block entities (chest with named stacks, hopper, furnace, jukebox, sign with colour/glow/wax, banner
    patterns, beacon powers, decorated pot sherds, shulker box, bee nest occupants, command block, spawner data, lectern book/page,
    brewing stand) created from NBT in a far chunk survive save, unload and reload: every `execute if data block` snippet
    still matches (probe 1) after the reload."""
    S.rules(**RULES)
    S.bot("Sb", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 100)
    S.setup.append(f"forceload add {X} {Z}")
    # the origin is 8 blocks into its chunk in x and 12 in z: two rows of 8 stay inside the one forced chunk
    pos = [(X - 8 + 2 * (i % 8), Z + 2 * (i // 8)) for i in range(len(BES))]
    S.cmd("fill %d %d %d %d %d %d minecraft:air" % (X - 8, Y, Z - 1, X + 7, Y + 2, Z + 3), tick=0)
    probes = []
    for i, (blk, spec, snippets) in enumerate(BES):
        S.cmd(f"setblock {pos[i][0]} {Y} {pos[i][1]} minecraft:{spec}", tick=1)
        for j, sn in enumerate(snippets):
            probes.append((i, sn))
    S.cmd("save-all flush", tick=3)
    S.cmd(f"forceload remove {X} {Z}", tick=4)
    S.cmd("save-all flush", tick=8)
    S.cmd(f"forceload add {X} {Z}", tick=12)
    ps = [S.summon("zombie", -6.5 + k % 14, 0, 8.5 + k // 14, C.PNOAI, label=f"sp{k}_{S.idx}") for k in range(len(probes))]
    for p, (i, sn) in zip(ps, probes):
        known = ""
        if sn.startswith("{sherds"):
            known = ("D57: vanilla 26.x drops the `minecraft:pot_decorations` component of a `setblock decorated_pot{components:{..}}` (the pot "
                     "keeps default sherds); Pumpkin applies it and saves `sherds` (more useful, same save format; DEVIATIONS.md)")
        store(S, p, 24, f"if data block {pos[i][0]} {Y} {pos[i][1]} {sn}", how="success", known=known)


def save02_block_entities(S):
    """SAVE-02, BLOCK-09, PERS-05. Fourteen block entities (chest with named stacks, hopper, furnace, jukebox, sign with colour/glow/wax,
    banner patterns, beacon powers, decorated pot sherds, shulker box, bee nest occupants, command block, spawner data, lectern
    book/page, brewing stand) created from NBT in a far chunk survive save, unload and reload: every `execute if data block`
    snippet still matches after the reload."""
    _bes_scenario(S, BES_MAIN)


def save02_block_entities_more(S):
    """SAVE-02, BLOCK-09. Sixteen more block entity types (trapped chest, barrel, dispenser, dropper, smoker, blast furnace,
    hanging sign, chiseled bookshelf, campfire, player head, comparator, enchanting table, structure block, bed, trial spawner,
    crafter) created from NBT in a far chunk survive save, unload and reload: every `execute if data block` snippet still
    matches after the reload (same method as `save02_block_entities`)."""
    _bes_scenario(S, BES2)


def save04_light_after_reload(S):
    """SAVE-04. Light levels (as `light_level` predicates: at least 4, 7, 10, 13) at five spots of a far chunk (under a torch, beside
    a glowstone, in a roofed cave, under open sky, under a slab roof) after the chunk was saved, unloaded and read back."""
    S.rules(**RULES)
    S.bot("Sl", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 100)
    S.setup.append(f"forceload add {X} {Z}")
    S.setup.append(f"forceload add {X + 8} {Z}")  # spots dx >= 8 are in the next chunk: vanilla counts the border ring of a forced chunk as loaded, Pumpkin only holds the forced chunks (D20)
    S.cmd(f"fill {X - 2} {Y - 1} {Z - 2} {X + 18} {Y - 1} {Z + 6} minecraft:stone", tick=0)
    S.cmd(f"fill {X - 2} {Y} {Z - 2} {X + 18} {Y + 6} {Z + 6} minecraft:air", tick=0)
    S.cmd(f"setblock {X} {Y} {Z} minecraft:torch", tick=1)
    S.cmd(f"setblock {X + 4} {Y} {Z} minecraft:glowstone", tick=1)
    S.cmd(f"fill {X + 7} {Y + 2} {Z - 1} {X + 11} {Y + 2} {Z + 1} minecraft:stone", tick=1)
    S.cmd(f"fill {X + 14} {Y + 1} {Z - 1} {X + 16} {Y + 1} {Z + 1} minecraft:stone_slab", tick=1)
    S.cmd("save-all flush", tick=3)
    S.cmd(f"forceload remove {X} {Z}", tick=4)
    S.cmd(f"forceload remove {X + 8} {Z}", tick=4)
    S.cmd("save-all flush", tick=8)
    S.cmd(f"forceload add {X} {Z}", tick=12)
    S.cmd(f"forceload add {X + 8} {Z}", tick=12)
    spots = [(0, 0, 1), (5, 0, 0), (9, 0, 0), (12, 0, 0), (15, 0, 0)]
    k = 0
    for dx, dy, dz in spots:
        for lv in (4, 7, 10, 13):
            p = S.summon("zombie", -6.5 + k % 14, 0, 8.5 + k // 14, C.PNOAI, label=f"lp{k}_{S.idx}")
            pred = '{type:"minecraft:location_check",predicate:{light:{light:{min:%d}}}}' % lv
            known = ""
            store(S, p, 24, f"if predicate {pred}", how="success", prefix=f"execute positioned {X + dx} {Y + dy} {Z + dz} run ", known=known)
            k += 1
    # control probes before the save (tick 2): the light as first computed, to tell a lighting difference from a reload one
    for dx, dy, dz in spots:
        for lv in (4, 7, 10, 13):
            p = S.summon("zombie", -6.5 + k % 14, 0, 8.5 + k // 14, C.PNOAI, label=f"lp{k}_{S.idx}")
            pred = '{type:"minecraft:location_check",predicate:{light:{light:{min:%d}}}}' % lv
            store(S, p, 2, f"if predicate {pred}", how="success", prefix=f"execute positioned {X + dx} {Y + dy} {Z + dz} run ")
            k += 1


BES_MAIN = BES

SCENARIOS = [
    ("save02_entity_zoo", save02_entity_zoo, 26),
    ("save02_block_entities", save02_block_entities, 28),
    ("save02_block_entities_more", save02_block_entities_more, 28),
    ("save04_light_after_reload", save04_light_after_reload, 28),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
