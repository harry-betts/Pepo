"""Live L3 traces for single row gaps, second set (vanilla 26.3 server vs Pumpkin, bots): undead burning (BIOM-04), light dependent
plant survival (BIOM-05), decay (BIOM-07), trampling and bone meal (BIOM-08), command blocks (BLKS-05, PERS-05 `LastOutput`), totem of
undying (ITMS-09), item stack identity (ITEM-01). Written code-only (2026-12-07, never run): expect harness tuning on the first run.
Random outcomes are checked as envelopes (probes), as in `live_l3_blks4.py`; `LIVE_ONLY=<name,...>`."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_blks4 as B4  # noqa: E402
import live_l3_blks_more as M  # noqa: E402

NAME = "live_l3_rows6"
AREA = "L3 row gaps 2: burning, plant light, decay, trampling, command blocks, totem, item stacks (live)"

RULES = M.RULES
give, U, floor, use_on, cmd_at, store_probe = M.give, M.U, M.floor, M.use_on, M.cmd_at, B4.store_probe


def biom04_undead_burn(S):
    """BIOM-04: by day a zombie in the open and a skeleton in the open are hurt by fire; a zombie under a roof, one in water and one
    wearing a helmet are not (envelope after 240 ticks: ignition is a per-tick draw)."""
    S.rules(**dict(RULES, random_tick_speed=0, time=1000))
    floor(S)
    S.bot("Qu", 0.5, 0, -4.5)
    still = "NoAI:1b,Silent:1b,PersistenceRequired:1b"
    S.block(4, 3, 4, "stone")
    S.block(8, 0, 4, "water")
    mobs = [S.summon("zombie", 0.5, 0, 4.5, still), S.summon("skeleton", -4.5, 0, 4.5, still),
            S.summon("zombie", 4.5, 0, 4.5, still), S.summon("zombie", 8.5, 0, 4.5, still),
            S.summon("zombie", 12.5, 0, 4.5, still + ',equipment:{head:{id:"minecraft:iron_helmet",count:1}}')]
    for i, m in enumerate(mobs):                   # only the first two (in the open, no helmet) burn
        B4.want(S, 240, f"{'unless' if i < 2 else 'if'} data entity {U(m)} {{Health:20.0f}}")


def biom05_plant_light(S):
    """BIOM-05: wheat enclosed in the dark is removed at the next neighbour update (raw brightness below 8), wheat in the open stays;
    a brown mushroom on stone stays at the next neighbour update in daylight (26.4 dropped its light requirement) and in the dark box."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    S.bot("Ql", 0.5, 0, -2.5)
    for x in (0, 8):
        S.block(x, -1, 4, "farmland[moisture=7]")
        S.block(x, 0, 4, "wheat[age=3]")
    S.block(4, 0, 4, "brown_mushroom")
    S.fill(-1, 0, 3, 2, 2, 5, "stone")
    S.block(0, 0, 4, "wheat[age=3]")
    S.block(1, 0, 4, "air")
    S.block(1, -1, 4, "stone")
    cmd_at(S, 20, "setblock ~1 ~ ~4 minecraft:brown_mushroom")
    cmd_at(S, 24, "setblock ~5 ~ ~4 minecraft:stone")
    cmd_at(S, 24, "setblock ~9 ~ ~4 minecraft:stone")
    for word, expr in (("unless", "~ ~ ~4 minecraft:wheat"), ("if", "~1 ~ ~4 minecraft:brown_mushroom"),
                       ("if", "~4 ~ ~4 minecraft:brown_mushroom"), ("if", "~8 ~ ~4 minecraft:wheat")):
        B4.want(S, 30, f"{word} block {expr}")


def biom07_decay(S):
    """BIOM-07: with a high random tick speed, grass and mycelium under a solid block turn to dirt, non-persistent leaves far from a
    log vanish, persistent leaves and leaves next to a log stay."""
    S.rules(**dict(RULES, random_tick_speed=1000))
    floor(S)
    S.bot("Qd", 0.5, 0, -2.5)
    for x, base in ((0, "grass_block"), (2, "mycelium")):
        S.block(x, -1, 4, base)
        S.block(x, 0, 4, "stone")
    S.block(5, 3, 4, "oak_leaves[persistent=false,distance=7]")
    S.block(8, 3, 4, "oak_leaves[persistent=true,distance=7]")
    S.block(11, 3, 4, "oak_log")
    S.block(12, 3, 4, "oak_leaves[persistent=false,distance=1]")
    for expr in ("~ ~-1 ~4 minecraft:dirt", "~2 ~-1 ~4 minecraft:dirt", "~5 ~3 ~4 minecraft:air",
                 "~8 ~3 ~4 minecraft:oak_leaves", "~12 ~3 ~4 minecraft:oak_leaves"):
        B4.want(S, 120, f"if block {expr}")


def biom08_trample_bonemeal(S):
    """BIOM-08: a pig falling four blocks onto farmland turns it to dirt and the crop pops; bone meal advances wheat (random amount:
    envelope) and is used up; bone meal on ripe wheat is not used."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qb", 0.5, 0, 0.5, yaw=0)
    S.fill(7, -1, 3, 9, -1, 5, "farmland[moisture=7]")
    S.fill(7, 0, 3, 9, 0, 5, "wheat[age=2]")
    S.fill(7, 1, 3, 9, 3, 3, "air")
    S.summon("pig", 8.5, 5, 4.5, "NoGravity:0b,PersistenceRequired:1b", tick=4)
    B4.want(S, 40, "if block ~8 ~-1 ~4 minecraft:dirt")
    B4.want(S, 40, "if block ~8 ~ ~4 minecraft:air")
    for x, age in ((0, 0), (2, 7)):
        S.block(x, -1, 3, "farmland[moisture=7]")
        S.block(x, 0, 3, f"wheat[age={age}]")
    give(S, bot, "hotbar.0", "bone_meal 4")
    use_on(S, bot, 6, 0, 0, 3, 1)
    use_on(S, bot, 10, 2, 0, 3, 1)
    B4.want(S, 14, "unless block ~ ~ ~3 minecraft:wheat[age=0]")
    B4.want(S, 14, "unless block ~ ~ ~3 minecraft:wheat[age=1]")
    S.record(bot, "Inventory", mode="final")


def blks05_command_blocks(S):
    """BLKS-05 / PERS-05: an impulse block drives a chain and a conditional chain once; a conditional chain behind a failing command
    is skipped; a repeating block counts every tick until removed; `LastOutput` is stored only while `TrackOutput` is on."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    S.bot("Qm", 0.5, 0, -2.5)
    sb = f"r6{S.idx}"
    S.cmd(f"scoreboard objectives add {sb} dummy", tick=0)

    def put(tick, x, z, kind, command, extra="auto:1b", props="facing=east"):
        cmd_at(S, tick, f'setblock ~{x} ~ ~{z} minecraft:{kind}[{props}]{{Command:"{command}",{extra}}}')

    put(4, 1, 3, "chain_command_block", f"scoreboard players add #c {sb} 1")
    put(4, 2, 3, "chain_command_block", f"scoreboard players add #cc {sb} 1", props="facing=east,conditional=true")
    put(4, 1, 5, "chain_command_block", f"scoreboard players add #f {sb} 1", props="facing=east,conditional=true")
    put(8, 0, 3, "command_block", f"scoreboard players add #i {sb} 1")
    put(8, 0, 5, "command_block", f"scoreboard players remove #nobody nothing_{sb} 1")
    put(12, 0, 7, "repeating_command_block", f"scoreboard players add #r {sb} 1")
    cmd_at(S, 22, "setblock ~ ~ ~7 minecraft:air")
    put(12, 4, 3, "command_block", "say quiet", extra="auto:1b,TrackOutput:0b")
    for i, name in enumerate(("#i", "#c", "#cc", "#f", "#r")):
        q = store_probe(S, 30 + i, "result", f"run scoreboard players get {name} {sb}")
        if name != "#f":                            # the chain behind the failing command never runs
            L.must_true(S, q)
    B4.want(S, 36, "if data block ~ ~ ~3 LastOutput")
    B4.want(S, 36, "unless data block ~4 ~ ~3 LastOutput")
    B4.want(S, 36, "if data block ~ ~ ~3 {TrackOutput:1b}")


def itms09_totem(S):
    """ITMS-09: lethal damage with a totem of undying in the off hand leaves one health, uses the totem and grants its effects
    (entity event 35); lethal `out_of_world` damage ignores it."""
    S.rules(**dict(RULES, random_tick_speed=0, immediate_respawn=True))
    floor(S)
    a = S.bot("Qt", 0.5, 0, 0.5)
    b = S.bot("Qv", 6.5, 0, 0.5)
    give(S, a, "weapon.offhand", "totem_of_undying")
    give(S, b, "weapon.offhand", "totem_of_undying")
    S.cmd("damage {bot:Qt} 100 minecraft:generic", tick=6)
    S.cmd("damage {bot:Qv} 100 minecraft:out_of_world", tick=6)
    S.record(a, "Health", "active_effects", "AbsorptionAmount")
    S.record(a, "Inventory", mode="final")
    S.watch(a, None, events=("entity_event",))
    S.record(b, "Inventory", mode="final")


def item01_stack_identity(S):
    """ITEM-01: which stacks merge and how they are counted: plain, custom name, max_stack_size override, damaged tools and a
    component removed with `!`; `clear <item> 0` counts per predicate and `item replace ... from` copies all components."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qi", 0.5, 0, 0.5)
    gives = ("stone 40", "stone 40", 'stone[custom_name="a"] 40', 'stone[custom_name="a"] 30', 'stone[custom_name="b"] 1',
             "stick[max_stack_size=3] 7", "iron_pickaxe[damage=5] 2", "iron_pickaxe 1", "apple[!food] 3", "apple 3")
    for i, item in enumerate(gives):
        S.cmd("give {bot:Qi} " + item, tick=2 + i)
    S.cmd("item replace entity {bot:Qi} weapon.offhand from entity {bot:Qi} hotbar.2", tick=16)
    for i, pred in enumerate(("stone", 'stone[custom_name="a"]', "stick", "iron_pickaxe", "apple")):
        store_probe(S, 20 + i, "result", "run clear {bot:Qi} " + pred + " 0")
    S.record(bot, "Inventory", "equipment", mode="final")


def block04k_fill_removes_support(S):
    """BLOCK-04k / BLOCK-04d: `/fill ... air` under blocks that need support (pale moss carpet, red carpet, poppy, torch, rail,
    redstone wire, oak pressure plate, lever, oak sapling): vanilla's fill runs the neighbours' shape updates (flags 2|256, drops
    not suppressed), so each block breaks and drops its item. Also the same with `fill ... destroy` and with a hollow fill whose
    shell replaces the supports by glass (carpet stays)."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    S.bot("Qf", 0.5, 0, -4.5)
    kinds = [("pale_moss_carpet", "stone"), ("red_carpet", "stone"), ("poppy", "dirt"), ("torch", "stone"), ("rail", "stone"),
             ("redstone_wire", "stone"), ("oak_pressure_plate", "stone"), ("lever[face=floor]", "stone"), ("oak_sapling", "dirt")]
    # the set-up itself drops one item per plant (the area is cleared and written in two passes): remove them, or the count
    # below depends on when two stacks merge (random drop positions, D1)
    cmd_at(S, 8, "kill @e[type=minecraft:item,distance=..40]")
    for z, mode in ((4, ""), (8, " destroy")):
        for i, (kind, base) in enumerate(kinds):
            S.block(i * 2 - 8, 0, z, base)
            S.block(i * 2 - 8, 1, z, kind)
        cmd_at(S, 10, f"fill ~-8 ~ ~{z} ~8 ~ ~{z} minecraft:air{mode}")
        for i, (kind, _) in enumerate(kinds):
            B4.want(S, 16, f"if block ~{i * 2 - 8} ~1 ~{z} minecraft:air")
    for z in (4, 8):
        for i, (kind, _) in enumerate(kinds):
            item = {"redstone_wire": "redstone"}.get(kind.split("[")[0], kind.split("[")[0])
            B4.want(S, 16, how="result", expr=f'positioned ~{i * 2 - 8} ~ ~{z} run execute if entity '
                                              f'@e[type=minecraft:item,distance=..3,nbt={{Item:{{id:"minecraft:{item}"}}}}]')
    S.block(12, 0, 4, "stone")
    S.block(12, 1, 4, "pale_moss_carpet")
    cmd_at(S, 10, "fill ~12 ~ ~4 ~12 ~ ~4 minecraft:glass")
    B4.want(S, 16, "if block ~12 ~1 ~4 minecraft:pale_moss_carpet")


def block04m_pale_moss_carpet_sides(S):
    """BLOCK-04m: pale moss carpet side states (`MossyCarpetBlock.getUpdatedState` -> `MultifaceBlock.canAttachTo`: a full face of the
    neighbour's support shape OR of its collision shape). A `/setblock` carpet beside one neighbour to the west (stone, leaves,
    glass, barrier, pumpkin, melon, shulker box, stairs back and front, top slab, fence, soul sand, honey block, ice, chest,
    another carpet) and, two ticks later, the same neighbour kind placed to the east (the shape update of an existing carpet)."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qm", 0.5, 0, -4.5)
    kinds = ["stone", "oak_leaves[persistent=true]", "glass", "barrier", "pumpkin", "melon", "shulker_box", "oak_stairs[facing=west]",
             "oak_stairs[facing=east]", "oak_slab[type=top]", "oak_fence", "soul_sand", "honey_block", "ice", "chest", "red_carpet",
             "pale_oak_log", "mud", "farmland", "dirt_path", "tinted_glass", "slime_block"]
    cells = []
    for i, kind in enumerate(kinds):
        x, z = (i % 8) * 4 - 14, 2 + (i // 8) * 3
        cmd_at(S, 4, f"setblock ~{x - 1} ~ ~{z} minecraft:{kind}")
        cmd_at(S, 6, f"setblock ~{x} ~ ~{z} minecraft:pale_moss_carpet")
        cmd_at(S, 8, f"setblock ~{x + 1} ~ ~{z} minecraft:{kind}")
        cmd_at(S, 12, f"setblock ~{x - 1} ~ ~{z} minecraft:air")
        cells.extend([S.blk(x, 0, z), S.blk(x, 1, z)])
    S.watch(bot, None, *cells)


def block04k_air_into_air_section(S):
    """BLOCK-04k: `LevelChunk.setBlockState` ignores an air-like state written into a section that holds only air: `/setblock` and
    `/fill` of `cave_air` / `void_air` 40 blocks up (empty section) fail and leave `air`; 60 blocks up, in a section holding one
    stone block, they are placed."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    S.bot("Qv", 0.5, 0, -4.5)
    cmd_at(S, 4, "setblock ~1 ~60 ~ minecraft:stone")
    for y in (40, 60):
        store_probe(S, 6, "success", f"run setblock ~ ~{y} ~ minecraft:cave_air")
        store_probe(S, 6, "success", f"run setblock ~ ~{y} ~1 minecraft:void_air")
        store_probe(S, 6, "result", f"run fill ~3 ~{y} ~ ~5 ~{y} ~ minecraft:cave_air")
        store_probe(S, 8, "success", f"if block ~ ~{y} ~ minecraft:cave_air")
        store_probe(S, 8, "success", f"if block ~ ~{y} ~1 minecraft:void_air")
        store_probe(S, 8, "success", f"if block ~4 ~{y} ~ minecraft:cave_air")
    B4.want(S, 8, "if block ~ ~40 ~ minecraft:air")
    B4.want(S, 8, "if block ~ ~60 ~ minecraft:cave_air")


SCENARIOS = [
    ("block04k_air_into_air_section", block04k_air_into_air_section, 12),
    ("block04m_pale_moss_carpet_sides", block04m_pale_moss_carpet_sides, 16),
    ("block04k_fill_removes_support", block04k_fill_removes_support, 20),
    ("biom04_undead_burn", biom04_undead_burn, 244),
    ("biom05_plant_light", biom05_plant_light, 34),
    ("biom07_decay", biom07_decay, 124),
    ("biom08_trample_bonemeal", biom08_trample_bonemeal, 44),
    ("blks05_command_blocks", blks05_command_blocks, 40),
    ("itms09_totem", itms09_totem, 16),
    ("item01_stack_identity", item01_stack_identity, 28),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
