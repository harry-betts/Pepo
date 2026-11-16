"""MENU-06: block-entity container behaviour in a live world (`cb_*`): loot generation by non-player access (comparator read,
hopper pull), `lock` persistence and codec rules, double chests. The complete saved block entity tag of every container is
compared (`read_block_entities(full_all=True)` for `cb_` instances): items with components, `LootTable`, `LootTableSeed`, `lock`.

Deterministic because every loot table carries an explicit non-zero `LootTableSeed` (seed 0 means "use the level random").
Player-only behaviour (lid animation, open sounds, viewer counting, the locked message) needs a client and is NOT in this corpus.
Run: `REDSTONE_ONLY=cb_ REDSTONE_SHARDS=2 python3 tools/parity/parity.py redstone_world`
"""

KINDS = ["chest", "trapped_chest", "barrel", "shulker_box", "dispenser", "dropper", "hopper"]
TABLES = ["chests/simple_dungeon", "chests/igloo_chest", "chests/buried_treasure"]
SEEDS = [12345, -99]
LOCKS = [
    '{items:"minecraft:stick"}',
    '{items:["minecraft:stick","minecraft:apple"]}',
    '{items:"#minecraft:logs"}',
    '{count:3}',
    '{count:{min:2,max:5}}',
    '{}',
    '{items:"minecraft:nonexistent"}',
    '{count:"x"}',
    '{count:{min:5,max:2}}',
    '{unknown_key:1,items:"minecraft:stick"}',
    '"stick"',
    '{predicates:{"minecraft:damage":{damage:{min:5}}}}',
    '{components:{"minecraft:custom_name":"\\"Key\\""}}',
]


def block(kind, extra=""):
    if kind == "hopper":
        return f"hopper[facing=down]{extra}"
    if kind in ("dispenser", "dropper"):
        return f"{kind}[facing=up]{extra}"
    if kind == "shulker_box":
        return f"shulker_box{extra}"
    return f"{kind}[facing=north]{extra}" if kind != "barrel" else f"barrel[facing=up]{extra}"


def loot(table, seed):
    return f'{{LootTable:"minecraft:{table}",LootTableSeed:{seed}L}}'


def register(add, ctx):
    Y = ctx.Y0

    # comparator read generates the loot (vanilla getItem -> unpackLootTable(null))
    for kind in KINDS:
        for table in TABLES:
            for seed in SEEDS:
                def build(ox, kind=kind, table=table, seed=seed):
                    x = ox + 2
                    return [f"setblock {x} {Y} 3 {block(kind, loot(table, seed))}",
                            f"setblock {x + 1} {Y} 3 comparator[facing=east,mode=compare]", f"setblock {x + 2} {Y} 3 redstone_wire"]
                for t in (2, 6):
                    add(f"cb_comp_{kind}_{table.split('/')[1]}_{seed}", build, t)
    # loot is NOT generated while nothing reads the container: the saved tag still holds LootTable + seed
    for kind in KINDS:
        def build(ox, kind=kind):
            return [f"setblock {ox + 2} {Y} 3 {block(kind, loot(TABLES[0], 777))}"]
        add(f"cb_idle_{kind}", build, 4)

    # double chests: both halves carry their own loot, the comparator reads the pair (unpacks both)
    for kind in ("chest", "trapped_chest"):
        for seed in SEEDS:
            def build(ox, kind=kind, seed=seed):
                x = ox + 4
                return [f"setblock {x} {Y} 3 {kind}[facing=north,type=left]{loot(TABLES[0], seed)}",
                        f"setblock {x + 1} {Y} 3 {kind}[facing=north,type=right]{loot(TABLES[1], seed + 1)}",
                        f"setblock {x - 1} {Y} 3 comparator[facing=west,mode=compare]", f"setblock {x - 2} {Y} 3 redstone_wire"]
            add(f"cb_double_{kind}_{seed}", build, 4)

    # a hopper below / next to a loot container pulls the first item (unpacks first)
    for kind in KINDS:
        if kind == "hopper":
            continue
        for table in TABLES[:2]:
            def build(ox, kind=kind, table=table):
                x = ox + 2
                return [f"setblock {x + 1} {Y} 3 chest[facing=north]", f"setblock {x} {Y} 3 hopper[facing=east]",
                        f"setblock {x} {Y + 1} 3 {block(kind, loot(table, 4242))}"]
            for t in (3, 10, 30):
                add(f"cb_hopper_{kind}_{table.split('/')[1]}", build, t)

    # lock: written back as the compound the codec decoded; rejected / empty predicates are dropped
    for kind in KINDS:
        for i, lk in enumerate(LOCKS):
            def build(ox, kind=kind, lk=lk):
                return [f"setblock {ox + 2} {Y} 3 {block(kind, '{lock:' + lk + '}')}"]
            add(f"cb_lock_{kind}_{i}", build, 3)
    # lock + loot together, lock via /data merge on a placed container
    for kind in KINDS:
        def build(ox, kind=kind):
            return [f"setblock {ox + 2} {Y} 3 {block(kind, '{lock:{items:\"minecraft:stick\"},LootTable:\"minecraft:' + TABLES[1] + '\",LootTableSeed:5L}')}"]
        add(f"cb_lockloot_{kind}", build, 3)

        def build2(ox, kind=kind):
            x = ox + 2
            return [f"setblock {x} {Y} 3 {block(kind)}", f"data merge block {x} {Y} 3 {{lock:{{items:\"minecraft:apple\"}}}}"]
        add(f"cb_lockmerge_{kind}", build2, 3)
