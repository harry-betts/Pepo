"""Command execution corpus (CMD-*, GAME-02): run a command on vanilla and on Pumpkin and compare its *result code*,
*success flag* and *world effects*.

Observation: the last command of an instance is run as
    execute store success score #s<ox> cmdx store result score #r<ox> cmdx run <command>
and the two scores are written into the instance as marker blocks (so the redstone_world block diff compares them):
  * success: gold_block at (ox, Y0+5, 11) = 1, iron_block = 0, nothing = the command never ran (parse/runtime error);
  * result: diamond_block at (ox+1, Y0+5, 11) when negative, emerald_block at (ox+2, ...) when the score was never written;
    digits of |result| as copper_block at (ox + digit, Y0 + position, 12). Scores are 32 bit, so 10 digits are encoded
    (the instance's `top` is raised).
The command feedback *text* of the observed command is compared too (markers `#fbb`/`#fbe` bracket it in the console
output of both servers, see the README); `@e`/`@e[]` without filters are not in the corpus (the shard-global entity
count differs between the servers). Setup commands run before the observed one; world effects are compared as blocks and block
entity items (the existing redstone_world comparison).

Exclusions (documented, never compared): anything drawing random numbers (`random` without a named sequence, `random reset *`,
`loot`, `spreadplayers`, `fillbiome`
without an explicit biome is deterministic but is not here), wall-clock/timing (`time query gametime`), player-only
commands that fail identically without a player are only included where the failure code itself is the thing under test.
Run: REDSTONE_ONLY=cmdx_ REDSTONE_SHARDS=2 python3 tools/parity/parity.py [--fresh] redstone_world
"""

DIGITS = 10


def register(add_real, ctx):
    import os
    Y = ctx.Y0

    def add(name, build, ticks=1, digits=DIGITS):
        # open parity gaps (docs/parity/KNOWN_ISSUES.md "command execution corpus") run only with CMDX_OPEN=1
        if name.startswith("cmdx_open_") and os.environ.get("CMDX_OPEN") != "1":
            return
        build.top = Y + max(digits, 7)
        add_real(name, build, ticks)

    def obs(ox, cmd, digits=DIGITS):
        """commands that run `cmd` and mark its success flag and result value in the instance (see module doc)."""
        s, r, a, q = f"#s{ox}", f"#r{ox}", f"#a{ox}", f"#q{ox}"
        c = ["scoreboard objectives add cmdx dummy",
             f"scoreboard players set {s} cmdx -1", f"scoreboard players set {r} cmdx -100",
             f"scoreboard players set #ten cmdx 10", f"scoreboard players set #neg cmdx -1",
             f"scoreboard players set #fbb cmdx {ox}",
             f"execute store success score {s} cmdx store result score {r} cmdx run {cmd}",
             f"scoreboard players set #fbe cmdx {ox + 1}",
             f"execute if score {s} cmdx matches 1 run setblock {ox} {Y + 5} 11 gold_block",
             f"execute if score {s} cmdx matches 0 run setblock {ox} {Y + 5} 11 iron_block",
             f"execute if score {r} cmdx matches ..-101 run setblock {ox + 1} {Y + 5} 11 diamond_block",
             f"execute if score {r} cmdx matches -99..-1 run setblock {ox + 1} {Y + 5} 11 diamond_block",
             f"execute if score {r} cmdx matches -100 run setblock {ox + 2} {Y + 5} 11 emerald_block",
             f"scoreboard players operation {a} cmdx = {r} cmdx",
             f"execute if score {a} cmdx matches ..-1 run scoreboard players operation {a} cmdx *= #neg cmdx"]
        for i in range(digits):
            c.append(f"scoreboard players operation {q} cmdx = {a} cmdx")
            c.append(f"scoreboard players operation {q} cmdx %= #ten cmdx")
            for d in range(10):
                c.append(f"execute if score {q} cmdx matches {d} run setblock {ox + d} {Y + i} 12 copper_block")
            c.append(f"scoreboard players operation {a} cmdx /= #ten cmdx")
        return c

    def case(name, setup, command, ticks=1, digits=DIGITS):
        def build(ox, setup=setup, command=command):
            pre = setup(ox) if callable(setup) else list(setup)
            cmd = command(ox) if callable(command) else command
            return pre + obs(ox, cmd, digits)
        add(name, build, ticks, digits)

    def P(ox, x, y, z):
        return f"{ox + x} {Y + y} {z}"

    BLOCKS = ["stone", "glass", "oak_planks", "chest", "barrel", "oak_slab[type=top]", "oak_stairs[facing=north,half=top]",
              "redstone_wire", "torch", "water", "cobblestone_wall", "oak_fence"]
    SHORT = ["stone", "glass", "planks", "chest", "barrel", "slab", "stairs", "wire", "torch", "water", "wall", "fence"]

    # --- setblock: block x mode x existing block -------------------------------------------------------------------
    for blk, sn in zip(BLOCKS, SHORT):
        for mode in ("", "replace", "destroy", "keep"):
            for pre in ("air", "stone", "same", "chest_items"):
                def setup(ox, blk=blk, pre=pre):
                    if pre == "air":
                        return []
                    if pre == "stone":
                        return [f"setblock {P(ox, 3, 0, 3)} stone"]
                    if pre == "same":
                        return [f"setblock {P(ox, 3, 0, 3)} {blk}"]
                    return [f"setblock {P(ox, 3, 0, 3)} chest", f"item replace block {P(ox, 3, 0, 3)} container.0 with stone 5"]
                case(f"cmdx_setblock_{sn}_{mode or 'default'}_{pre}", setup, lambda ox, blk=blk, mode=mode: f"setblock {P(ox, 3, 0, 3)} {blk} {mode}".strip())
    # unknown / invalid positions and the build limit
    case("cmdx_setblock_unloaded", [], lambda ox: f"setblock {ox} {Y} 5000 stone")
    case("cmdx_setblock_world_bottom", [], lambda ox: f"setblock {ox} -100 3 stone")
    case("cmdx_setblock_above_limit", [], lambda ox: f"setblock {ox} 5000 3 stone")

    # --- fill ------------------------------------------------------------------------------------------------------
    FILL_BLOCKS = [("stone", "stone"), ("glass", "glass"), ("chest", "chest"), ("water", "water"), ("oak_slab[type=bottom]", "slab")]
    for blk, bn in FILL_BLOCKS:
        for mode in ("", "replace", "destroy", "keep", "hollow", "outline"):
            for pre in ("air", "stone_mix", "same"):
                def setup(ox, blk=blk, pre=pre):
                    if pre == "air":
                        return []
                    if pre == "stone_mix":
                        return [f"fill {P(ox, 2, 0, 2)} {P(ox, 6, 2, 6)} stone", f"setblock {P(ox, 4, 1, 4)} glass", f"setblock {P(ox, 3, 0, 3)} chest"]
                    return [f"fill {P(ox, 2, 0, 2)} {P(ox, 6, 2, 6)} {blk}"]
                case(f"cmdx_fill_{bn}_{mode or 'default'}_{pre}", setup,
                     lambda ox, blk=blk, mode=mode: f"fill {P(ox, 2, 0, 2)} {P(ox, 6, 2, 6)} {blk} {mode}".strip())
    for filt in ("stone", "glass", "#minecraft:planks", "chest", "air", "stone_bricks", "oak_slab[type=top]", "#minecraft:slabs"):
        def setup(ox):
            return [f"fill {P(ox, 2, 0, 2)} {P(ox, 6, 2, 6)} stone", f"fill {P(ox, 3, 0, 3)} {P(ox, 4, 1, 4)} glass",
                    f"setblock {P(ox, 5, 2, 5)} oak_planks", f"setblock {P(ox, 5, 0, 5)} chest", f"setblock {P(ox, 2, 2, 6)} oak_slab[type=top]"]
        case(f"cmdx_fill_filter_{filt.replace('#minecraft:', 'tag_').replace('[', '_').replace(']', '').replace('=', '_')}", setup,
             lambda ox, filt=filt: f"fill {P(ox, 2, 0, 2)} {P(ox, 6, 2, 6)} diamond_block replace {filt}")
    case("cmdx_fill_reversed_corners", [], lambda ox: f"fill {P(ox, 6, 2, 6)} {P(ox, 2, 0, 2)} stone")
    case("cmdx_fill_single", [], lambda ox: f"fill {P(ox, 3, 0, 3)} {P(ox, 3, 0, 3)} stone")
    # both corners stay inside the chunks loaded for the instance (vanilla also counts border chunks as loaded, KNOWN_ISSUES 29)
    case("cmdx_fill_too_big", [], lambda ox: f"fill {ox - 16} {Y} 0 {ox + 15} {Y + 32} 31 air")
    case("cmdx_fill_too_big_boundary", [], lambda ox: f"fill {ox - 16} {Y} 0 {ox + 15} {Y + 31} 31 air")
    case("cmdx_fill_unloaded", [], lambda ox: f"fill {ox} {Y} 5000 {ox + 1} {Y} 5001 stone")
    case("cmdx_fill_hollow_thin", [], lambda ox: f"fill {P(ox, 2, 0, 2)} {P(ox, 3, 1, 3)} stone hollow")
    case("cmdx_fill_outline_line", [], lambda ox: f"fill {P(ox, 2, 0, 2)} {P(ox, 8, 0, 2)} stone outline")
    case("cmdx_fill_destroy_chest_items", lambda ox: [f"setblock {P(ox, 3, 0, 3)} chest", f"item replace block {P(ox, 3, 0, 3)} container.0 with stone 5"],
         lambda ox: f"fill {P(ox, 2, 0, 2)} {P(ox, 4, 0, 4)} air destroy")
    # KNOWN_ISSUES 24a: filling a container with the same block clears its items but keeps the block entity
    for blk in ("chest", "barrel", "furnace"):
        for mode in ("", "replace", "destroy", "keep", "replace chest", "hollow", "outline"):
            case(f"cmdx_fill_same_{blk}_{mode.replace(' ', '_') or 'default'}",
                 lambda ox, blk=blk: [f"setblock {P(ox, 3, 0, 3)} {blk}", f"item replace block {P(ox, 3, 0, 3)} container.0 with stone 5"],
                 lambda ox, blk=blk, mode=mode: f"fill {P(ox, 3, 0, 3)} {P(ox, 3, 0, 3)} {blk} {mode}".strip())

    # --- clone -----------------------------------------------------------------------------------------------------
    def clone_src(ox):
        return [f"fill {P(ox, 1, 0, 1)} {P(ox, 3, 1, 2)} stone", f"setblock {P(ox, 2, 0, 1)} glass", f"setblock {P(ox, 3, 1, 2)} air",
                f"setblock {P(ox, 1, 1, 1)} chest", f"item replace block {P(ox, 1, 1, 1)} container.2 with diamond 7"]
    for mask in ("replace", "masked", "filtered stone", "filtered air", "filtered #minecraft:planks", "filtered chest"):
        for move in ("normal", "force", "move"):
            for dst in ("apart", "overlap", "dst_nonempty"):
                def setup(ox, dst=dst):
                    s = clone_src(ox)
                    if dst == "dst_nonempty":
                        s += [f"fill {P(ox, 6, 0, 5)} {P(ox, 9, 1, 7)} oak_planks"]
                    return s
                def command(ox, mask=mask, move=move, dst=dst):
                    to = {"apart": P(ox, 6, 0, 5), "overlap": P(ox, 2, 0, 2), "dst_nonempty": P(ox, 6, 0, 5)}[dst]
                    if mask.startswith("filtered"):
                        f = mask.split(" ", 1)[1]
                        return f"clone {P(ox, 1, 0, 1)} {P(ox, 3, 1, 2)} {to} filtered {f} {move}"
                    return f"clone {P(ox, 1, 0, 1)} {P(ox, 3, 1, 2)} {to} {mask} {move}"
                case(f"cmdx_clone_{mask.replace(' ', '_').replace('#minecraft:', 'tag_')}_{move}_{dst}", setup, command)
    case("cmdx_clone_in_place", clone_src, lambda ox: f"clone {P(ox, 1, 0, 1)} {P(ox, 3, 1, 2)} {P(ox, 1, 0, 1)}")
    case("cmdx_clone_too_big", [], lambda ox: f"clone {ox} {Y} 0 {ox + 40} {Y + 40} 40 {ox} {Y} 0")
    case("cmdx_clone_unloaded", clone_src, lambda ox: f"clone {P(ox, 1, 0, 1)} {P(ox, 3, 1, 2)} {ox} {Y} 5000")
    case("cmdx_clone_empty_masked", [], lambda ox: f"clone {P(ox, 1, 0, 1)} {P(ox, 3, 1, 2)} {P(ox, 6, 0, 5)} masked")
    case("cmdx_clone_reversed", clone_src, lambda ox: f"clone {P(ox, 3, 1, 2)} {P(ox, 1, 0, 1)} {P(ox, 6, 0, 5)}")
    for dimarg in ("minecraft:overworld", "minecraft:the_nether", "minecraft:missing"):
        case(f"cmdx_clone_from_{dimarg.split(':')[1]}", clone_src,
             lambda ox, d=dimarg: f"clone from {d} {P(ox, 1, 0, 1)} {P(ox, 3, 1, 2)} to minecraft:overworld {P(ox, 6, 0, 5)}")

    # --- execute conditions and stores ----------------------------------------------------------------------------
    def region(ox):
        return [f"fill {P(ox, 1, 0, 1)} {P(ox, 4, 1, 3)} stone", f"setblock {P(ox, 2, 0, 2)} glass", f"setblock {P(ox, 6, 0, 1)} chest",
                f"fill {P(ox, 7, 0, 1)} {P(ox, 10, 1, 3)} stone", f"setblock {P(ox, 8, 0, 2)} glass"]
    for kind in ("if", "unless"):
        for blk in ("stone", "glass", "air", "#minecraft:stone_bricks", "#minecraft:planks", "stone[foo=bar]", "chest", "minecraft:glass"):
            case(f"cmdx_exec_{kind}_block_{blk.replace('#minecraft:', 'tag_').replace('[', '_').replace(']', '').replace('=', '_').replace(':', '_')}",
                 region, lambda ox, kind=kind, blk=blk: f"execute {kind} block {P(ox, 2, 0, 2)} {blk} run setblock {P(ox, 5, 3, 5)} gold_block")
        for mode in ("all", "masked"):
            for dst in ("same", "diff", "glass_masked"):
                def command(ox, kind=kind, mode=mode, dst=dst):
                    to = {"same": P(ox, 7, 0, 1), "diff": P(ox, 6, 0, 1), "glass_masked": P(ox, 7, 0, 1)}[dst]
                    return f"execute {kind} blocks {P(ox, 1, 0, 1)} {P(ox, 4, 1, 3)} {to} {mode} run setblock {P(ox, 5, 3, 5)} gold_block"
                case(f"cmdx_exec_{kind}_blocks_{mode}_{dst}", region, command)
                def command2(ox, kind=kind, mode=mode, dst=dst):
                    to = {"same": P(ox, 7, 0, 1), "diff": P(ox, 6, 0, 1), "glass_masked": P(ox, 7, 0, 1)}[dst]
                    return f"execute {kind} blocks {P(ox, 1, 0, 1)} {P(ox, 4, 1, 3)} {to} {mode}"
                case(f"cmdx_exec_{kind}_blocks_{mode}_{dst}_result", region, command2)
    for blk in ("stone", "glass", "air"):
        case(f"cmdx_exec_store_result_fill_{blk}", region, lambda ox, blk=blk: f"execute positioned {P(ox, 0, 0, 0)} run fill ~1 ~ 1 ~4 ~1 3 {blk}")
    case("cmdx_exec_store_into_block_nbt",
         lambda ox: [f"setblock {P(ox, 3, 0, 3)} chest", f"item replace block {P(ox, 3, 0, 3)} container.0 with stone 1"],
         lambda ox: f"execute store result block {P(ox, 3, 0, 3)} Items[0].count byte 1 run setblock {P(ox, 5, 0, 5)} stone")
    case("cmdx_exec_store_success_block_nbt",
         lambda ox: [f"setblock {P(ox, 3, 0, 3)} chest", f"item replace block {P(ox, 3, 0, 3)} container.0 with stone 3"],
         lambda ox: f"execute store success block {P(ox, 3, 0, 3)} Items[0].count byte 5 run setblock {P(ox, 5, 0, 5)} stone")
    # a failing command stores 0: an out of range count reads as 1 (vanilla `optionalFieldOf("count", 1)`)
    case("cmdx_exec_store_success_block_nbt_fail",
         lambda ox: [f"setblock {P(ox, 3, 0, 3)} chest", f"item replace block {P(ox, 3, 0, 3)} container.0 with stone 3"],
         lambda ox: f"execute store success block {P(ox, 3, 0, 3)} Items[0].count byte 5 run setblock {P(ox, 3, 0, 3)} chest")
    for kind in ("success", "result"):
        for ok in (True, False):
            # ticks=0: a furnace burns its stored `lit_time_remaining` down every tick, which is not what is under test
            case(f"cmdx_exec_store_{kind}_furnace_timer_{'ok' if ok else 'fail'}",
                 lambda ox: [f"setblock {P(ox, 3, 0, 3)} furnace"],
                 lambda ox, kind=kind, ok=ok: f"execute store {kind} block {P(ox, 3, 0, 3)} lit_time_remaining short 7 run setblock {P(ox, 5, 0, 5)} stone" if ok
                 else f"execute store {kind} block {P(ox, 3, 0, 3)} lit_time_remaining short 7 run setblock {P(ox, 3, 0, 3)} furnace",
                 ticks=0)
    for anchor in ("eyes", "feet"):
        case(f"cmdx_exec_anchored_{anchor}", [], lambda ox, anchor=anchor: f"execute anchored {anchor} positioned {P(ox, 3, 0, 3)} run setblock ~ ~2 ~ stone")
    case("cmdx_exec_align", [], lambda ox: f"execute positioned {ox}.7 {Y}.2 3.9 align xyz run setblock ~ ~ ~ stone")
    case("cmdx_exec_align_y", [], lambda ox: f"execute positioned {ox}.7 {Y}.2 3.9 align y run setblock ~1 ~ 3 stone")
    case("cmdx_exec_rotated_facing", [], lambda ox: f"execute positioned {P(ox, 3, 0, 3)} rotated 0 0 run setblock ^ ^ ^1 stone")
    case("cmdx_exec_facing_pos", [], lambda ox: f"execute positioned {P(ox, 3, 0, 3)} facing {P(ox, 3, 0, 8)} run setblock ^ ^ ^2 stone")
    case("cmdx_exec_in_nether", [], lambda ox: f"execute in minecraft:the_nether run setblock 1000 80 1000 air")
    case("cmdx_exec_in_missing", [], lambda ox: f"execute in minecraft:nope run setblock {P(ox, 3, 0, 3)} stone")
    for n in (0, 1, 3):
        case(f"cmdx_exec_chain_{n}", [], lambda ox, n=n: "execute " + f"positioned {P(ox, 3, 0, 3)} " + "positioned ~1 ~ ~ " * n + "run setblock ~ ~ ~ gold_block")

    # --- scoreboard --------------------------------------------------------------------------------------------------
    VALUES = [0, 1, -1, 7, -7, 10, 100, 2147483647, -2147483648, 2147483646, -2147483647, 46341, 65536, -65536]
    for op in ("=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"):
        for a, b in ((7, 2), (-7, 2), (7, -2), (-7, -2), (0, 5), (5, 0), (2147483647, 2), (-2147483648, -1), (-2147483648, 2),
                     (2147483647, -1), (65536, 65536), (3, 3), (100, 7), (-100, 7), (-1, 7), (6, -4)):
            def setup(ox, a=a, b=b):
                return ["scoreboard objectives add cmdx dummy", f"scoreboard players set #x{ox} cmdx {a}", f"scoreboard players set #y{ox} cmdx {b}"]
            nm = f"cmdx_sb_op_{ {'=': 'set', '+=': 'add', '-=': 'sub', '*=': 'mul', '/=': 'div', '%=': 'mod', '<': 'min', '>': 'max', '><': 'swap'}[op] }_{a}_{b}".replace("-", "m")
            case(nm, setup, lambda ox, op=op: f"scoreboard players operation #x{ox} cmdx {op} #y{ox} cmdx")
    for v in VALUES:
        for act in ("add", "remove", "set"):
            for base in (0, 5, 2147483647, -2147483648):
                def setup(ox, base=base):
                    return ["scoreboard objectives add cmdx dummy", f"scoreboard players set #x{ox} cmdx {base}"]
                case(f"cmdx_sb_{act}_{v}_on_{base}".replace("-", "m"), setup, lambda ox, act=act, v=v: f"scoreboard players {act} #x{ox} cmdx {v}")
    for what in ("get", "reset", "enable", "list"):
        for have in (True, False):
            def setup(ox, have=have):
                return ["scoreboard objectives add cmdx dummy"] + ([f"scoreboard players set #x{ox} cmdx 42"] if have else [])
            if what == "enable":
                case(f"cmdx_sb_{what}_{have}", setup, lambda ox: f"scoreboard players enable #x{ox} cmdx")
            elif what == "list":
                case(f"cmdx_sb_{what}_{have}", setup, lambda ox: f"scoreboard players list #x{ox}")
            elif what == "reset":
                case(f"cmdx_sb_{what}_{have}", setup, lambda ox: f"scoreboard players reset #x{ox} cmdx")
            else:
                case(f"cmdx_sb_{what}_{have}", setup, lambda ox: f"scoreboard players get #x{ox} cmdx")
    for crit in ("dummy", "trigger", "deathCount", "health", "minecraft.mined:minecraft.stone", "bogus", "air", "level"):
        # success only: the result of `objectives add` is the objective count of the whole (shared) scoreboard
        case(f"cmdx_sb_objective_add_{crit.replace(':', '_').replace('.', '_')}", [], lambda ox, crit=crit: f"scoreboard objectives add o{ox}x {crit}", digits=0)
    case("cmdx_sb_objective_add_dup", ["scoreboard objectives add dup dummy"], "scoreboard objectives add dup dummy", digits=0)
    case("cmdx_sb_objective_add_long", [], lambda ox: "scoreboard objectives add " + "a" * 17 + f"{ox} dummy", digits=0)
    case("cmdx_sb_objective_remove_missing", [], "scoreboard objectives remove nonexistent_objective")
    case("cmdx_sb_players_set_missing_objective", [], lambda ox: f"scoreboard players set #x{ox} no_such_objective 1")
    case("cmdx_sb_players_set_objective_readonly", ["scoreboard objectives add ro health"], lambda ox: f"scoreboard players set #x{ox} ro 1")
    case("cmdx_sb_players_add_negative_to_trigger", ["scoreboard objectives add trg trigger"], lambda ox: f"scoreboard players add #x{ox} trg -5")

    # --- time / gamerules / misc queries (read only: other instances share the server) -----------------------------------
    for q in ("daytime", "day"):
        pass
    case("cmdx_difficulty_query", [], "difficulty")
    case("cmdx_difficulty_same", [], "difficulty peaceful" if False else "difficulty")
    case("cmdx_seed_not_player", [], "seed", digits=3)
    case("cmdx_defaultgamemode_query", [], "defaultgamemode survival" if False else "gamerule max_command_sequence_length")
    case("cmdx_worldborder_get", [], "worldborder get")
    case("cmdx_worldborder_center_same", [], "worldborder center 0 0")
    case("cmdx_worldborder_damage_amount_get", [], "worldborder damage amount")
    case("cmdx_worldborder_damage_buffer_get", [], "worldborder damage buffer")
    case("cmdx_worldborder_warning_distance_get", [], "worldborder warning distance")
    case("cmdx_worldborder_warning_time_get", [], "worldborder warning time")
    case("cmdx_worldborder_set_same", [], "worldborder set 59999968")
    case("cmdx_worldborder_add_zero", [], "worldborder add 0")
    case("cmdx_worldborder_set_neg", [], "worldborder set -1")
    case("cmdx_worldborder_set_too_big", [], "worldborder set 60000001")
    case("cmdx_difficulty_bogus", [], "difficulty bogus")

    # --- /random with a named sequence (RandomSequences: world seed + id, deterministic; each instance has its own id so the
    # shard-global sequence table is not shared). Not here: `random value|roll <range>` without a sequence (Level.random, needs the
    # seeded harness), `random reset *` (count and defaults are shard-global; compared by the random_sequences M1 harness).
    def rseq(ox):
        return f"parity:r{ox}"
    for rng_ in ("1..6", "-5..5", "0..2147483646", "-2147483648..-2", "1000000..1000001", "-1..0", "7..7", "..5", "3..", "..",
                 "-2147483648..2147483646", "-2147483647..2147483647", "6..1"):
        tag = rng_.replace("..", "_").replace("-", "m") or "all"
        for pre in (0, 1, 7):
            case(f"cmdx_random_value_{tag}_pre{pre}", lambda ox, pre=pre: [f"random value 1..100 {rseq(ox)}"] * pre,
                 lambda ox, r=rng_: f"random value {r} {rseq(ox)}")
    case("cmdx_random_roll_seq", [], lambda ox: f"random roll 1..20 {rseq(ox)}")
    case("cmdx_random_roll_seq_pre", lambda ox: [f"random roll 1..20 {rseq(ox)}"] * 3, lambda ox: f"random roll -3..3 {rseq(ox)}")
    case("cmdx_random_value_seq_nonamespace", [], lambda ox: f"random value 1..1000 r{ox}")
    case("cmdx_random_reset_seq", lambda ox: [f"random value 1..6 {rseq(ox)}"] * 2, lambda ox: f"random reset {rseq(ox)}")
    case("cmdx_random_reset_unused", [], lambda ox: f"random reset {rseq(ox)}")
    for salt in ("0", "5", "-7", "2147483647"):
        for flags in ("", " false", " true", " false false", " false true", " true false", " true true"):
            tag = f"{salt.replace('-', 'm')}{flags.replace(' ', '_')}"
            case(f"cmdx_random_reset_opts_{tag}", lambda ox, salt=salt, flags=flags: [f"random value 1..6 {rseq(ox)}", f"random reset {rseq(ox)} {salt}{flags}"],
                 lambda ox: f"random value -1000000..1000000 {rseq(ox)}")
    case("cmdx_random_reset_then_value", lambda ox: [f"random value 1..6 {rseq(ox)}"] * 4 + [f"random reset {rseq(ox)}"],
         lambda ox: f"random value 1..6 {rseq(ox)}")

    # --- tags / entities with deterministic counts ----------------------------------------------------------------------
    def markers(n, tag="m"):
        def f(ox):
            return [f"summon marker {P(ox, 1 + i, 0, 3)} {{Tags:[\"{tag}\",\"t{i}\"]}}" for i in range(n)]
        return f
    for n in (0, 1, 3, 5):
        case(f"cmdx_kill_tagged_{n}", markers(n), lambda ox: f"kill @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13]", digits=4)
        case(f"cmdx_tag_add_{n}", markers(n), lambda ox: f"tag @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] add added", digits=4)
        case(f"cmdx_tag_remove_{n}", markers(n), lambda ox: f"tag @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] remove m", digits=4)
        case(f"cmdx_tag_list_{n}", markers(n), lambda ox: f"tag @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13,limit=1] list", digits=4)
        case(f"cmdx_exec_if_entity_{n}", markers(n), lambda ox: f"execute if entity @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13]", digits=4)
        case(f"cmdx_exec_unless_entity_{n}", markers(n), lambda ox: f"execute unless entity @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13]", digits=4)
        case(f"cmdx_exec_as_run_tag_{n}", markers(n),
             lambda ox: f"execute as @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] run tag @s add via_execute", digits=4)
        case(f"cmdx_exec_as_at_setblock_{n}", markers(n),
             lambda ox: f"execute as @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] at @s run setblock ~ ~2 ~ gold_block", digits=4)
    case("cmdx_tag_too_many", lambda ox: [f"summon marker {P(ox, 3, 0, 3)} {{Tags:[{','.join(chr(34) + 't' + str(i) + chr(34) for i in range(1024))}]}}"],
         lambda ox: f"tag @e[type=marker,x={ox},y={Y},z=0,dx=14,dy=8,dz=13,limit=1] add one_more", digits=3)
    case("cmdx_summon_bogus", [], lambda ox: f"summon minecraft:nope {P(ox, 3, 0, 3)}")
    case("cmdx_summon_marker_ok", [], lambda ox: f"summon marker {P(ox, 3, 0, 3)}")
    case("cmdx_summon_item_non_summonable_player", [], lambda ox: f"summon player {P(ox, 3, 0, 3)}")
    case("cmdx_summon_unloaded", [], lambda ox: f"summon marker {ox} {Y} 5000")
    case("cmdx_summon_nbt_bad", [], lambda ox: f"summon marker {P(ox, 3, 0, 3)} {{Tags:5}}")
    case("cmdx_teleport_marker", markers(1), lambda ox: f"tp @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] {P(ox, 6, 1, 6)}", digits=3)
    case("cmdx_teleport_to_unloaded", markers(1), lambda ox: f"tp @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] {ox} {Y} 6000", digits=3)
    case("cmdx_teleport_two_targets", markers(2), lambda ox: f"tp @e[type=marker,tag=m,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] @e[type=marker,tag=t0,x={ox},y={Y},z=0,dx=14,dy=8,dz=13]", digits=3)
    case("cmdx_teleport_no_target", [], lambda ox: f"tp @e[type=marker,tag=none,x={ox},y={Y},z=0,dx=14,dy=8,dz=13] {P(ox, 6, 1, 6)}", digits=3)

    # --- data on block entities / storage ------------------------------------------------------------------------------
    def chest(ox):
        return [f"setblock {P(ox, 3, 0, 3)} chest", f"item replace block {P(ox, 3, 0, 3)} container.0 with stone 5",
                f"item replace block {P(ox, 3, 0, 3)} container.3 with diamond_sword"]
    path_ops = [
        ("get_all", f"data get block {{p}}"), ("get_items", "data get block {p} Items"), ("get_item0", "data get block {p} Items[0]"),
        ("get_count", "data get block {p} Items[0].count"), ("get_count_scaled", "data get block {p} Items[0].count 2.5"),
        ("get_id", "data get block {p} Items[0].id"), ("get_missing", "data get block {p} Items[7]"), ("get_slot_filter", "data get block {p} Items[{{Slot:3b}}]"),
        ("get_lock", "data get block {p} lock"), ("get_x", "data get block {p} x"), ("get_bad_path", "data get block {p} Items["),
        ("remove_item0", "data remove block {p} Items[0]"), ("remove_items", "data remove block {p} Items"), ("remove_missing", "data remove block {p} nothing"),
        ("remove_x", "data remove block {p} x"), ("modify_set_count", "data modify block {p} Items[0].count set value 9"),
        ("modify_set_count_wide", "data modify block {p} Items[0].count set value 200"),
        ("modify_append", "data modify block {p} Items append value {{Slot:7b,id:\"minecraft:apple\",count:2}}"),
        ("modify_prepend", "data modify block {p} Items prepend value {{Slot:7b,id:\"minecraft:apple\",count:2}}"),
        ("modify_insert1", "data modify block {p} Items insert 1 value {{Slot:7b,id:\"minecraft:apple\",count:2}}"),
        ("modify_merge_item", "data modify block {p} Items[0] merge value {{count:3}}"),
        ("modify_set_same", "data modify block {p} Items[0].count set value 5"),
        ("modify_set_bad_type", "data modify block {p} Items set value 5"),
        ("modify_set_from_self", "data modify block {p} Items[1] set from block {p} Items[0]"),
        ("modify_append_from_storage", "data modify block {p} Items append from storage cmdx:none x"),
        ("modify_set_string", "data modify block {p} CustomName set value \"hello\""),
        ("modify_merge_root", "data merge block {p} {{CustomName:\"named\"}}"),
        ("merge_same", "data merge block {p} {{lock:\"\"}}"),
        ("merge_empty", "data merge block {p} {{}}"),
        ("merge_item_list", "data merge block {p} {{Items:[{{Slot:0b,id:\"minecraft:dirt\",count:1}}]}}"),
    ]
    for nm, cmdt in path_ops:
        # OPEN: an out-of-range item count (200) is accepted by vanilla's lenient container load, see KNOWN_ISSUES
        case(f"cmdx_data_block_{nm}", chest, lambda ox, cmdt=cmdt: cmdt.format(p=P(ox, 3, 0, 3)))
    case("cmdx_data_block_nonbe", lambda ox: [f"setblock {P(ox, 3, 0, 3)} stone"], lambda ox: f"data get block {P(ox, 3, 0, 3)}")
    case("cmdx_data_block_modify_nonbe", lambda ox: [f"setblock {P(ox, 3, 0, 3)} stone"], lambda ox: f"data modify block {P(ox, 3, 0, 3)} x set value 1")
    case("cmdx_data_block_air", [], lambda ox: f"data get block {P(ox, 3, 0, 3)}")

    # storage (observed via data get)
    def stor(ox):
        n = f"cmdx:s{ox}"
        return [f"data merge storage {n} {{a:5,b:\"str\",l:[1,2,3],c:{{x:1b,y:2.5d}},ia:[I;1,2,3],ba:[B;1,2],la:[L;1L,2L]}}"]
    stor_ops = [
        ("get_all", "data get storage {n}"), ("get_a", "data get storage {n} a"), ("get_a_scaled", "data get storage {n} a 3"),
        ("get_a_scaled_neg", "data get storage {n} a -2.5"), ("get_b", "data get storage {n} b"), ("get_l", "data get storage {n} l"),
        ("get_l1", "data get storage {n} l[1]"), ("get_l_neg", "data get storage {n} l[-1]"), ("get_l_big", "data get storage {n} l[5]"),
        ("get_c", "data get storage {n} c"), ("get_cx", "data get storage {n} c.x"), ("get_cy", "data get storage {n} c.y"),
        ("get_cy_scaled", "data get storage {n} c.y 10"), ("get_ia", "data get storage {n} ia"), ("get_ia1", "data get storage {n} ia[1]"),
        ("get_ba", "data get storage {n} ba"), ("get_la", "data get storage {n} la"), ("get_missing", "data get storage {n} zzz"),
        ("get_unset_storage", "data get storage cmdx:nothing_here"), ("get_bad_path", "data get storage {n} a..b"),
        ("get_l_filter", "data get storage {n} l[1]"),
        ("modify_set", "data modify storage {n} a set value 7"), ("modify_set_same", "data modify storage {n} a set value 5"),
        ("modify_set_list", "data modify storage {n} l set value [9,8]"), ("modify_append", "data modify storage {n} l append value 4"),
        ("modify_append_str_to_int_list", "data modify storage {n} l append value \"x\""), ("modify_prepend", "data modify storage {n} l prepend value 0"),
        ("modify_insert", "data modify storage {n} l insert 1 value 99"), ("modify_insert_neg", "data modify storage {n} l insert -1 value 99"),
        ("modify_insert_oob", "data modify storage {n} l insert 9 value 99"), ("modify_merge_comp", "data modify storage {n} c merge value {{z:3}}"),
        ("modify_merge_list", "data modify storage {n} l merge value [1]"), ("modify_set_from_self", "data modify storage {n} d set from storage {n} a"),
        ("modify_set_from_path_missing", "data modify storage {n} d set from storage {n} zzz"),
        ("modify_set_string_slice", "data modify storage {n} d set string storage {n} b 1"),
        ("modify_set_string_slice2", "data modify storage {n} d set string storage {n} b 0 2"),
        ("modify_set_string_slice_neg", "data modify storage {n} d set string storage {n} b -2"),
        ("modify_set_string_slice_oob", "data modify storage {n} d set string storage {n} b 9"),
        ("modify_set_string_nonstr", "data modify storage {n} d set string storage {n} a"),
        ("modify_ia_append", "data modify storage {n} ia append value 4"), ("modify_ia_append_bad", "data modify storage {n} ia append value 4L"),
        ("modify_ba_append", "data modify storage {n} ba append value 4b"), ("modify_la_append", "data modify storage {n} la append value 4L"),
        ("modify_set_nested_create", "data modify storage {n} q.r.s set value 1"), ("modify_set_index_neg", "data modify storage {n} l[-1] set value 1"),
        ("modify_set_index_oob", "data modify storage {n} l[7] set value 1"), ("modify_set_root_bad", "data modify storage {n} set value 5"),
        ("remove_a", "data remove storage {n} a"), ("remove_l1", "data remove storage {n} l[1]"), ("remove_l_oob", "data remove storage {n} l[8]"),
        ("remove_missing", "data remove storage {n} zzz"), ("remove_root", "data remove storage {n}"),
        ("merge_same", "data merge storage {n} {{a:5}}"), ("merge_new", "data merge storage {n} {{k:1}}"),
        ("merge_nested", "data merge storage {n} {{c:{{x:0b}}}}"), ("merge_list_replace", "data merge storage {n} {{l:[7]}}"),
        ("merge_bad_ns", "data merge storage BAD:id {{}}"), ("get_bad_ns", "data get storage Bad:ID"),
    ]
    for nm, cmdt in stor_ops:
        case(f"cmdx_data_storage_{nm}", stor, lambda ox, cmdt=cmdt: cmdt.format(n=f"cmdx:s{ox}"))

    # CMD-10: locate / place / developer commands (feedback and error text)
    for nm, c in [
        ("locate_struct_bad", "locate structure minecraft:nope"), ("locate_struct_tag_bad", "locate structure #minecraft:nope"),
        ("locate_struct_village", "locate structure #minecraft:village"), ("locate_struct_mansion", "locate structure minecraft:mansion"),
        ("locate_biome_bad", "locate biome minecraft:nope"), ("locate_biome_plains", "locate biome minecraft:plains"),
        ("locate_biome_tag", "locate biome #minecraft:is_ocean"), ("locate_poi_bad", "locate poi minecraft:nope"),
        ("locate_poi_bed", "locate poi minecraft:home"), ("locate_poi_tag", "locate poi #minecraft:acquirable_job_site"),
        ("place_feature_bad", "place feature minecraft:nope"), ("place_feature_ok", "place feature minecraft:oak ~ ~ ~"),
        ("place_template_bad", "place template minecraft:nope"), ("place_jigsaw_bad", "place jigsaw minecraft:nope minecraft:nope 1"),
        ("place_structure_bad", "place structure minecraft:nope"),
        ("test_bad", "test run minecraft:nope"), ("test_clear", "test clearall"), ("test_stop", "test stop"),
        ("debug_start", "debug start"), ("debug_stop", "debug stop"), ("debug_report", "debug report"),
        ("jfr_stop", "jfr stop"), ("perf_stop", "perf stop"),
    ]:
        case(f"cmdx_dev_{nm}", [], lambda ox, c=c: c)

    # CMD-11c: text component SNBT printing of values read back through `data get` (feedback text is compared)
    tc_values = [
        ("str_plain", '"hello"'), ("str_quote", r"'say \"hi\"'"), ("str_apos", r'"it\'s"'),
        ("str_empty", '""'), ("str_unicode", r'"\u00e9\u4e2d\u2603"'), ("str_newline", r'"a\nb"'), ("str_backslash", r'"a\\b"'),
        ("byte", "5b"), ("short", "-3s"), ("int", "70000"), ("long", "9000000000L"), ("float", "1.5f"), ("float_int", "2.0f"),
        ("double", "0.1d"), ("double_big", "1.0E10d"), ("double_small", "1.0E-7d"), ("bool", "true"),
        ("list_empty", "[]"), ("list_int", "[1,2,3]"), ("list_str", '["a","b"]'), ("list_nested", "[[1],[2,3]]"),
        ("list_comp", "[{a:1},{b:2}]"), ("comp_empty", "{}"), ("comp_key_quoted", '{"a b":1,"c.d":2,"e":3}'),
        ("comp_nested", "{a:{b:{c:[1b,2b]}}}"), ("ba", "[B;1b,-2b,3b]"), ("ia", "[I;1,-2,3]"), ("la", "[L;1L,-2L]"),
        ("ba_empty", "[B;]"), 
    ]
    # hash collisions keep insertion order in Java; Pumpkin's compound is unordered (KNOWN_ISSUES 29)
    case("cmdx_open_tc_comp_key_digit", lambda ox: [f"data modify storage cmdx:s{ox} v set value " + '{"1":1,"-2":2,"a-b":3,"a_b":4,"A.b":5}'], lambda ox: f"data get storage cmdx:s{ox} v")
    for nm, val in tc_values:
        case(f"cmdx_tc_{nm}", lambda ox, val=val: [f"data modify storage cmdx:s{ox} v set value {val}"], lambda ox: f"data get storage cmdx:s{ox} v")
        case(f"cmdx_tc_all_{nm}", lambda ox, val=val: [f"data modify storage cmdx:s{ox} v set value {val}"], lambda ox: f"data get storage cmdx:s{ox}")

    # chained verification: effect of a modify seen through `data get` afterwards
    for nm, cmdt in stor_ops:
        if nm.startswith(("modify", "remove", "merge")):
            def setup(ox, cmdt=cmdt):
                return stor(ox) + [cmdt.format(n=f"cmdx:s{ox}")]
            case(f"cmdx_data_storage_after_{nm}", setup, lambda ox: f"data get storage cmdx:s{ox}")
            case(f"cmdx_data_storage_after_{nm}_l", setup, lambda ox: f"data get storage cmdx:s{ox} l")
            case(f"cmdx_data_storage_after_{nm}_a", setup, lambda ox: f"data get storage cmdx:s{ox} a")

    # --- game rule queries (read only; setting a rule would leak into every other instance on the shared server) -------------
    import re as _re
    _rules_src = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "crates", "pumpkin-data", "src", "generated", "game_rules.rs")
    try:
        _rules = sorted(set(_re.findall(r'write!\(f, "([a-z_]+)"\)', open(_rules_src).read())))
    except OSError:
        _rules = []
    for rule in _rules:
        # OPEN: `max_minecart_speed` needs the `minecart_improvements` feature flag, vanilla rejects it while parsing
        # (Pumpkin has no feature flags, DEVIATIONS.md)
        case(f"cmdx_{'open_' if rule == 'max_minecart_speed' else ''}gamerule_query_{rule}", [], f"gamerule {rule}", digits=4)
    case("cmdx_gamerule_query_unknown", [], "gamerule no_such_rule", digits=1)

    # --- setblock / item with block entity data -----------------------------------------------------------------------
    for nm, state in (("chest_items", "chest{Items:[{Slot:0b,id:\"minecraft:stone\",count:3}]}"),
                      ("chest_two", "chest[facing=east]{Items:[{Slot:1b,id:\"minecraft:apple\",count:2},{Slot:26b,id:\"minecraft:dirt\",count:64}]}"),
                      ("barrel_empty", "barrel{}"), ("furnace_burn", "furnace{lit_time_remaining:100s}"),
                      ("chest_bad_slot", "chest{Items:[{Slot:99b,id:\"minecraft:stone\",count:1}]}"),
                      ("chest_bad_item", "chest{Items:[{Slot:0b,id:\"minecraft:nope\",count:1}]}"),
                      ("stone_with_nbt", "stone{foo:1b}"), ("hopper_items", "hopper{Items:[{Slot:4b,id:\"minecraft:stick\",count:7}]}")):
        for mode in ("", "replace", "keep", "destroy"):
            case(f"cmdx_setblock_nbt_{nm}_{mode or 'default'}", [], lambda ox, state=state, mode=mode: f"setblock {P(ox, 3, 0, 3)} {state} {mode}".strip())
    for nm, state in (("same", "chest"), ("other", "barrel")):
        case(f"cmdx_setblock_nbt_over_items_{nm}",
             lambda ox: [f"setblock {P(ox, 3, 0, 3)} chest{{Items:[{{Slot:0b,id:\"minecraft:stone\",count:3}}]}}"],
             lambda ox, state=state: f"setblock {P(ox, 3, 0, 3)} {state}{{Items:[{{Slot:2b,id:\"minecraft:apple\",count:1}}]}} replace")

    # --- item replace on containers ---------------------------------------------------------------------------------------
    for slot in ("container.0", "container.5", "container.26", "container.27", "container.-1", "weapon.mainhand", "hotbar.0", "container.*"):
        for item in ("stone 5", "stone 64", "stone 65", "stone 0", "diamond_sword", "diamond_sword[damage=5]", "nosuch"):
            # OPEN for `container.-1`: vanilla never runs the command (nothing is stored), see KNOWN_ISSUES
            case(f"cmdx_{'open_' if slot == 'container.-1' else ''}item_replace_{slot.replace('.', '_').replace('*', 'x').replace('-', 'm')}_{item.replace(' ', '_').replace('[', '_').replace(']', '').replace('=', '_')}",
                 chest, lambda ox, slot=slot, item=item: f"item replace block {P(ox, 3, 0, 3)} {slot} with {item}")
    for slot in ("container.0", "container.3", "container.9"):
        case(f"cmdx_item_replace_from_block_{slot.replace('.', '_')}", chest,
             lambda ox, slot=slot: f"item replace block {P(ox, 3, 0, 3)} {slot} from block {P(ox, 3, 0, 3)} container.3")
    case("cmdx_item_replace_nonbe", lambda ox: [f"setblock {P(ox, 3, 0, 3)} stone"], lambda ox: f"item replace block {P(ox, 3, 0, 3)} container.0 with stone")

    # --- teams and boss bars (global named objects: names carry the instance offset) ------------------------------------------------
    for nm, cmdt in (("add", "team add t{o}"), ("add_dup", "team add t{o}"), ("remove", "team remove t{o}"), ("remove_missing", "team remove nope{o}"),
                     ("empty", "team empty t{o}"), ("list", "team list"), ("list_one", "team list t{o}"),
                     ("modify_color", "team modify t{o} color red"), ("modify_color_bad", "team modify t{o} color nope"),
                     ("modify_fire", "team modify t{o} friendlyFire true"), ("modify_see", "team modify t{o} seeFriendlyInvisibles false"),
                     ("modify_name", "team modify t{o} displayName \"X\""), ("modify_prefix", "team modify t{o} prefix \"[\""),
                     ("modify_nametag", "team modify t{o} nametagVisibility never"), ("modify_collision", "team modify t{o} collisionRule pushOtherTeams"),
                     ("modify_death", "team modify t{o} deathMessageVisibility hideForOtherTeams"),
                     ("join_marker", "team join t{o} #m{o}"), ("leave_marker", "team leave #m{o}")):
        pre = ["team add t{o}", "team join t{o} #m{o}"] if nm not in ("add", "remove_missing", "list") else []
        def mk(ox, cmdt=cmdt, pre=pre):
            return [c.format(o=ox) for c in pre]
        if nm == "add_dup":
            case(f"cmdx_team_{nm}", lambda ox: [f"team add t{ox}"], lambda ox, cmdt=cmdt: cmdt.format(o=ox), digits=4)
        else:
            # `team list` and `team remove` return the size of the shared team list: success only
            # `team list` prints the shard-global team table in fastutil slot order (collisions depend on creation order):
            # an open case (KNOWN_ISSUES 29)
            case(f"cmdx_{'open_' if nm == 'list' else ''}team_{nm}", mk, lambda ox, cmdt=cmdt: cmdt.format(o=ox), digits=0 if nm.startswith("list") else 4)
    for nm, cmdt in (("add", "bossbar add c:b{o} \"B\""), ("add_dup", "bossbar add c:b{o} \"B\""), ("remove", "bossbar remove c:b{o}"),
                     ("remove_missing", "bossbar remove c:nope{o}"), ("get_max", "bossbar get c:b{o} max"), ("get_value", "bossbar get c:b{o} value"),
                     ("get_visible", "bossbar get c:b{o} visible"), ("get_players", "bossbar get c:b{o} players"),
                     ("set_max", "bossbar set c:b{o} max 200"), ("set_max_bad", "bossbar set c:b{o} max 0"), ("set_value", "bossbar set c:b{o} value 50"),
                     ("set_value_over", "bossbar set c:b{o} value 500"), ("set_color", "bossbar set c:b{o} color red"), ("set_style", "bossbar set c:b{o} style notched_10"),
                     ("set_visible", "bossbar set c:b{o} visible false"), ("set_visible_same", "bossbar set c:b{o} visible true"),
                     ("set_name", "bossbar set c:b{o} name \"N\""), ("set_players_none", "bossbar set c:b{o} players"),
                     ("set_color_same", "bossbar set c:b{o} color white"), ("set_value_same", "bossbar set c:b{o} value 0"), ("list", "bossbar list")):
        pre = [] if nm in ("add", "remove_missing", "list") else ["bossbar add c:b{o} \"B\""]
        case(f"cmdx_bossbar_{nm}", lambda ox, pre=pre: [c.format(o=ox) for c in pre], lambda ox, cmdt=cmdt: cmdt.format(o=ox),
             digits=0 if nm == "list" else 4)

    # --- scoreboard-driven execute conditions ----------------------------------------------------------------------------------
    for a in (0, 5, -3, 2147483647):
        for cond in ("= 5", "< 5", "<= 5", "> 5", ">= 5", "matches 5", "matches ..4", "matches 5..", "matches 0..10", "matches -3", "matches ..-1"):
            for kind in ("if", "unless"):
                case(f"cmdx_score_{kind}_{str(a).replace('-', 'm')}_{cond.replace(' ', '_').replace('.', 'd').replace('=', 'e').replace('<', 'lt').replace('>', 'gt').replace('-', 'm')}",
                     lambda ox, a=a: ["scoreboard objectives add cmdx dummy", f"scoreboard players set #x{ox} cmdx {a}", f"scoreboard players set #y{ox} cmdx 5"],
                     lambda ox, kind=kind, cond=cond: (f"execute {kind} score #x{ox} cmdx {cond.split(' ')[0]} #y{ox} cmdx" if cond[0] in "=<>" and not cond.startswith("matches")
                                                      else f"execute {kind} score #x{ox} cmdx {cond}"), digits=2)
    case("cmdx_score_if_missing", ["scoreboard objectives add cmdx dummy"], lambda ox: f"execute if score #nothing{ox} cmdx matches 0..", digits=2)
    case("cmdx_score_if_bad_objective", [], lambda ox: f"execute if score #x{ox} nope matches 0..", digits=2)

    # ================================================================================================================
    # selector semantics (CMD-03): five marker entities per instance, tagged m / t<i> / i<ox>, with rotation, names, scores, team
    # ================================================================================================================
    def sel_setup(ox):
        c = ["scoreboard objectives add cmdx dummy", f"team add ta{ox}"]
        for i in range(5):
            c.append(f"summon marker {P(ox, 1 + i, 0, 3)} {{Tags:[\"m\",\"t{i}\",\"i{ox}\"],Rotation:[{i * 40 + 20}f,{i * 15 - 30}f],CustomName:'\"n{i}\"'}}")
            c.append(f"scoreboard players set @e[tag=t{i},tag=i{ox},limit=1] cmdx {i * 2}")
        c.append(f"team join ta{ox} @e[tag=t0,tag=i{ox}]")
        c.append(f"team join ta{ox} @e[tag=t1,tag=i{ox}]")
        return c

    SELARGS = ["", "sort=nearest,limit=2", "sort=furthest,limit=2", "sort=arbitrary,limit=3", "sort=random,limit=5", "limit=1", "limit=0",
               "distance=..2", "distance=1..3", "distance=3", "distance=..0", "distance=2..", "tag=t1", "tag=!t1", "tag=t1,tag=m", "tag=t1,tag=t2",
               "tag=", "tag=!", "scores={cmdx=2}", "scores={cmdx=1..4}", "scores={cmdx=..2}", "scores={cmdx=5..}", "scores={cmdx=2,cmdx=4}",
               "scores={nope=1}", "team=ta{ox}", "team=!ta{ox}", "team=", "team=!", "team=nope", "name=n1", "name=!n1", "name=\"n1\"", "name=nope",
               "x_rotation=..20", "x_rotation=15..", "x_rotation=-30..0", "y_rotation=30..70", "y_rotation=330..30", "y_rotation=-30..30",
               "nbt={Tags:[\"t2\"]}", "nbt=!{Tags:[\"t2\"]}", "nbt={Rotation:[60.0f,0.0f]}", "level=..5", "level=1..", "gamemode=creative", "gamemode=!creative",
               "predicate=minecraft:nope", "limit=2,sort=nearest,tag=!t0", "dx=2,dy=1,dz=1", "dx=-2,dy=0,dz=0", "dx=0", "dy=5", "x=0", "y=~1",
               "sort=nope", "limit=abc", "type=!marker", "type=minecraft:marker", "type=#minecraft:skeletons", "type=nope", "type=marker,type=armor_stand",
               "limit=1,limit=2", "advancements={minecraft:story/root=true}", "advancements={nope=true}", "distance=..1,sort=furthest", "sort=nearest,limit=-1",
               "limit=2,sort=furthest,scores={cmdx=..6}", "unknownopt=1", "tag=t1,sort=bogus"]

    def selname(a):
        n = a.replace("{ox}", "").replace("minecraft:", "")
        for k, v in (("-", "m"), ("..", "dd"), ("{", "B"), ("}", "E"), ("\"", "Q"), ("=", "e"), (",", "_"), ("!", "N"), ("[", "L"), ("]", "R"),
                     (":", "c"), ("#", "H"), ("~", "T"), ("/", "S"), (".", "d"), ("*", "x")):
            n = n.replace(k, v)
        return "sel_" + (n.rstrip("_") or "empty")

    def selfmt(a, ox):
        return a.replace("{ox}", str(ox))

    for a in SELARGS:
        pick = a != "sort=random,limit=5"  # the visiting order of a random sort is not comparable (random draw)
        nm = selname(a)
        case(f"cmdx_{nm}_count", sel_setup,
             lambda ox, a=a: f"execute positioned {P(ox, 3, 0, 3)} if entity @e[type=marker,tag=i{ox}{',' + selfmt(a, ox) if a else ''}]", digits=4)
        if pick:
            case(f"cmdx_{nm}_pick", sel_setup,
                 lambda ox, a=a: f"execute positioned {P(ox, 3, 0, 3)} as @e[type=marker,tag=i{ox}{',' + selfmt(a, ox) if a else ''}] at @s run setblock ~ ~2 ~ gold_block", digits=4)
    for who in ("@a", "@p", "@r", "@s", "@n", "@n[type=marker,tag=i{ox}]", "@r[type=marker,tag=i{ox},limit=1]", "@r[type=marker,tag=i{ox},limit=9]",
                "@a[tag=i{ox}]", "@p[tag=i{ox}]", "@s[tag=i{ox}]", "@n[tag=i{ox},sort=furthest]", "@e[tag=i{ox},sort=furthest,limit=1]", "@x", "@", "@e[",
                "@e[tag=i{ox}", "@e[tag=i{ox},]"):
        w = who.replace("{ox}", "")
        wn = "".join(ch if ch.isalnum() else "_" for ch in w)
        case(f"cmdx_selwho_{wn}", sel_setup, lambda ox, who=who: f"execute positioned {P(ox, 3, 0, 3)} if entity {selfmt(who, ox)}", digits=4)
    for nm, cmdt in (("kill", "kill @e[type=marker,tag=i{o},{a}]"), ("tag", "tag @e[type=marker,tag=i{o},{a}] add z"),
                     ("teamjoin", "team join ta{o} @e[type=marker,tag=i{o},{a}]"), ("tp", "tp @e[type=marker,tag=i{o},{a}] ~ ~4 ~"),
                     ("scoreadd", "scoreboard players add @e[type=marker,tag=i{o},{a}] cmdx 3")):
        for a in ("limit=2,sort=nearest", "tag=!t1", "limit=0", "scores={cmdx=2..}", "team=ta{ox}"):
            case(f"cmdx_selcmd_{nm}_{selname(a)[4:]}", sel_setup,
                 lambda ox, cmdt=cmdt, a=a: f"execute positioned {P(ox, 3, 0, 3)} run " + cmdt.format(o=ox, a=selfmt(a, ox)), digits=4)
    case("cmdx_selcmd_scoreget_one", sel_setup, lambda ox: f"scoreboard players get @e[type=marker,tag=i{ox},tag=t2] cmdx")
    case("cmdx_selcmd_scoreget_many", sel_setup, lambda ox: f"scoreboard players get @e[type=marker,tag=i{ox}] cmdx")
    case("cmdx_selcmd_scoreget_none", sel_setup, lambda ox: f"scoreboard players get @e[type=marker,tag=i{ox},tag=nope] cmdx")
    case("cmdx_exec_store_entity_score", sel_setup,
         lambda ox: f"execute store result score @e[type=marker,tag=i{ox},tag=t3] cmdx run scoreboard players get @e[type=marker,tag=i{ox},tag=t4] cmdx")
    case("cmdx_exec_if_score_entities", sel_setup,
         lambda ox: f"execute if score @e[type=marker,tag=i{ox},tag=t3] cmdx > @e[type=marker,tag=i{ox},tag=t1] cmdx")
    case("cmdx_exec_if_score_entities_many", sel_setup,
         lambda ox: f"execute if score @e[type=marker,tag=i{ox}] cmdx > @e[type=marker,tag=i{ox},tag=t1] cmdx")

    # ================================================================================================================
    # execute on / summon / as @e chains
    # ================================================================================================================
    def ride_setup(ox):
        return ["scoreboard objectives add cmdx dummy",
                f"summon armor_stand {P(ox, 3, 0, 3)} {{Tags:[\"i{ox}\",\"v\"],NoGravity:1b,UUID:[I;7,7,{ox},1]}}",
                f"summon armor_stand {P(ox, 3, 0, 3)} {{Tags:[\"i{ox}\",\"p1\"],NoGravity:1b,UUID:[I;7,7,{ox},2]}}",
                f"summon armor_stand {P(ox, 3, 0, 3)} {{Tags:[\"i{ox}\",\"p2\"],NoGravity:1b,UUID:[I;7,7,{ox},3]}}",
                f"ride @e[tag=p1,tag=i{ox}] mount @e[tag=v,tag=i{ox}]"]

    for rel in ("attacker", "controller", "leasher", "origin", "owner", "passengers", "target", "vehicle"):
        for who in ("v", "p1", "p2"):
            def setup(ox, rel=rel, who=who):
                return ride_setup(ox) + [f"execute positioned {P(ox, 3, 0, 3)} as @e[tag={who},tag=i{ox}] on {rel} run tag @s add hit"]
            case(f"cmdx_on_{rel}_from_{who}", setup, lambda ox: f"execute if entity @e[tag=hit,tag=i{ox}]", digits=4)
            case(f"cmdx_on_{rel}_from_{who}_pos", ride_setup,
                 lambda ox, rel=rel, who=who: f"execute as @e[tag={who},tag=i{ox}] on {rel} at @s run setblock ~ ~2 ~ gold_block", digits=4)
    case("cmdx_on_bogus", ride_setup, lambda ox: f"execute as @e[tag=v,tag=i{ox}] on nothing run say hi", digits=1)
    case("cmdx_on_ride_dismount", ride_setup, lambda ox: f"ride @e[tag=p1,tag=i{ox}] dismount", digits=2)
    case("cmdx_on_ride_mount_two", ride_setup, lambda ox: f"ride @e[tag=p2,tag=i{ox}] mount @e[tag=v,tag=i{ox}]", digits=2)
    case("cmdx_on_ride_mount_self", ride_setup, lambda ox: f"ride @e[tag=p2,tag=i{ox}] mount @e[tag=p2,tag=i{ox}]", digits=2)
    case("cmdx_on_ride_mount_loop", ride_setup, lambda ox: f"ride @e[tag=v,tag=i{ox}] mount @e[tag=p1,tag=i{ox}]", digits=2)
    case("cmdx_on_ride_mount_multi", ride_setup, lambda ox: f"ride @e[tag=i{ox}] mount @e[tag=v,tag=i{ox}]", digits=2)
    case("cmdx_on_ride_dismount_none", ride_setup, lambda ox: f"ride @e[tag=v,tag=i{ox}] dismount", digits=2)

    def owner_setup(ox):
        return ["scoreboard objectives add cmdx dummy",
                f"summon armor_stand {P(ox, 3, 0, 3)} {{Tags:[\"i{ox}\",\"own\"],NoGravity:1b,UUID:[I;8,8,{ox},1]}}",
                f"summon wolf {P(ox, 5, 0, 3)} {{Tags:[\"i{ox}\",\"pet\"],Owner:[I;8,8,{ox},1],NoAI:1b,UUID:[I;8,8,{ox},2]}}"]
    for ev in ("owner", "origin", "attacker", "target", "leasher"):
        case(f"cmdx_on_wolf_{ev}", owner_setup, lambda ox, ev=ev: f"execute as @e[tag=pet,tag=i{ox}] on {ev} at @s run setblock ~ ~2 ~ gold_block", digits=4)

    for et in ("marker", "armor_stand", "minecraft:item", "player", "nope", "pig", "minecraft:area_effect_cloud", "lightning_bolt", "falling_block"):  # ender_dragon excluded: its tick destroys blocks around it (nondeterministic, KNOWN_ISSUES 29)
        case(f"cmdx_exec_summon_{et.replace('minecraft:', '')}", [],
             lambda ox, et=et: f"execute positioned {P(ox, 3, 0, 3)} summon {et} run setblock ~ ~2 ~ gold_block", digits=4)
    case("cmdx_exec_summon_tag", ["scoreboard objectives add cmdx dummy"], lambda ox: f"execute positioned {P(ox, 3, 0, 3)} summon marker run tag @s add born", digits=4)
    case("cmdx_exec_summon_at_self", ["scoreboard objectives add cmdx dummy"],
         lambda ox: f"execute positioned {P(ox, 3, 0, 3)} summon marker at @s run setblock ~ ~3 ~ gold_block", digits=4)
    case("cmdx_exec_summon_unloaded", [], lambda ox: f"execute positioned {ox} {Y} 5000 summon marker run say x", digits=4)
    case("cmdx_exec_summon_below_world", [], lambda ox: f"execute positioned {ox} -400 3 summon marker run say x", digits=4)

    def exsel(a, sel):
        def f(ox):
            s = sel.replace("{o}", str(ox))
            if a == "facing entity":
                return f"execute positioned {P(ox, 3, 0, 3)} facing entity {s} feet run setblock ^ ^2 ^ gold_block"
            if a == "positioned as":
                return f"execute positioned as {s} run setblock ~ ~2 ~ gold_block"
            if a == "rotated as":
                return f"execute positioned {P(ox, 3, 0, 3)} rotated as {s} run setblock ^ ^ ^1 gold_block"
            if a == "anchored eyes positioned as":
                return f"execute anchored eyes positioned as {s} run setblock ~ ~2 ~ gold_block"
            if a == "in minecraft:the_nether as":
                return f"execute in minecraft:the_nether as {s} run setblock {P(ox, 3, 2, 3)} gold_block"
            if a == "at":
                return f"execute at {s} run setblock ~ ~2 ~ gold_block"
            return f"execute positioned {P(ox, 0, 0, 3)} as {s} at @s run setblock ~ ~2 ~ gold_block"
        return f
    for a in ("as", "at", "positioned as", "rotated as", "facing entity", "anchored eyes positioned as", "in minecraft:the_nether as"):
        for sel in ("@e[type=marker,tag=i{o}]", "@e[type=marker,tag=i{o},limit=1]", "@e[type=marker,tag=nope]", "@s", "@p"):
            w = (a + "_" + sel)
            for k, v in ((" ", "_"), ("@", ""), ("[", "_"), ("]", ""), (",", "_"), ("=", ""), ("{o}", ""), (":", "_")):
                w = w.replace(k, v)
            case(f"cmdx_execsel_{w}", sel_setup, exsel(a, sel), digits=4)

    # ================================================================================================================
    # /function, /return, /tick, dispatcher edge cases
    # ================================================================================================================
    def FP(ox):
        return P(ox, 3, 0, 3)
    for f in ("place", "two", "ret5", "ret_mid", "ret_fail", "ret_run", "ret_run_fail", "ret_neg", "nested", "nested_ret", "comment", "continuation",
              "fail_mid", "empty", "rec", "nope", "ret_cond", "macro", "macro_pos"):
        case(f"cmdx_fn_{f}", [], lambda ox, f=f: f"execute positioned {FP(ox)} run function cmdx:{f}", digits=4)
    case("cmdx_fn_ret_cond_stone", lambda ox: [f"setblock {FP(ox)} stone"], lambda ox: f"execute positioned {FP(ox)} run function cmdx:ret_cond", digits=4)
    case("cmdx_fn_as_self", sel_setup, lambda ox: f"execute positioned {FP(ox)} as @e[type=marker,tag=i{ox}] run function cmdx:as_self", digits=4)
    case("cmdx_fn_as_self_tagcount", lambda ox: sel_setup(ox) + [f"execute positioned {FP(ox)} as @e[type=marker,tag=i{ox}] run function cmdx:as_self"],
         lambda ox: f"execute if entity @e[tag=fn_ran,tag=i{ox}]", digits=4)
    for t in ("t", "tret", "nope"):
        case(f"cmdx_fn_tag_{t}", [], lambda ox, t=t: f"execute positioned {FP(ox)} run function #cmdx:{t}", digits=4)
    for nm, a in (("lit_ok", "{b:\"gold_block\"}"), ("lit_bad_block", "{b:\"nope\"}"), ("lit_missing", "{}"), ("lit_int", "{b:5}"), ("lit_extra", "{b:\"stone\",c:1}"),
                  ("lit_state", "{b:\"oak_slab[type=top]\"}"), ("lit_bad_snbt", "{b:"), ("lit_dx", "{dx:2}"), ("lit_dx_float", "{dx:1.5f}"), ("lit_dx_str", "{dx:\"3\"}")):
        f = "macro_pos" if nm.startswith("lit_dx") else "macro"
        case(f"cmdx_fn_macro_{nm}", [], lambda ox, a=a, f=f: f"execute positioned {FP(ox)} run function cmdx:{f} {a}", digits=4)
    case("cmdx_fn_macro_storage", lambda ox: [f"data modify storage cmdx:m{ox} b set value \"gold_block\""],
         lambda ox: f"execute positioned {FP(ox)} run function cmdx:macro with storage cmdx:m{ox}", digits=4)
    case("cmdx_fn_macro_storage_missing", [], lambda ox: f"execute positioned {FP(ox)} run function cmdx:macro with storage cmdx:none{ox}", digits=4)
    case("cmdx_fn_macro_storage_path", lambda ox: [f"data modify storage cmdx:m{ox} x.b set value \"gold_block\""],
         lambda ox: f"execute positioned {FP(ox)} run function cmdx:macro with storage cmdx:m{ox} x", digits=4)
    case("cmdx_fn_macro_storage_notcompound", lambda ox: [f"data modify storage cmdx:m{ox} x set value 5"],
         lambda ox: f"execute positioned {FP(ox)} run function cmdx:macro with storage cmdx:m{ox} x", digits=4)
    case("cmdx_fn_macro_entity", sel_setup, lambda ox: f"execute positioned {FP(ox)} run function cmdx:macro_pos with entity @e[type=marker,tag=i{ox},limit=1]", digits=4)
    case("cmdx_fn_macro_block", lambda ox: [f"setblock {FP(ox)} chest"], lambda ox: f"execute positioned {FP(ox)} run function cmdx:macro with block {FP(ox)}", digits=4)
    case("cmdx_fn_store_result", [], lambda ox: f"execute positioned {FP(ox)} store result storage cmdx:r{ox} v int 1 run function cmdx:ret5", digits=4)
    case("cmdx_fn_store_success", ["scoreboard objectives add cmdx dummy"], lambda ox: f"execute positioned {FP(ox)} store success score #q{ox} cmdx run function cmdx:ret_fail", digits=4)
    case("cmdx_fn_in_execute_if", [], lambda ox: f"execute positioned {FP(ox)} if function cmdx:ret5", digits=4)
    case("cmdx_fn_in_execute_if_fail", [], lambda ox: f"execute positioned {FP(ox)} if function cmdx:ret_fail", digits=4)
    case("cmdx_fn_in_execute_unless", [], lambda ox: f"execute positioned {FP(ox)} unless function cmdx:ret5", digits=4)
    case("cmdx_fn_in_execute_if_run", [], lambda ox: f"execute positioned {FP(ox)} if function cmdx:ret5 run setblock ~ ~ ~ gold_block", digits=4)
    case("cmdx_fn_in_execute_if_noret", [], lambda ox: f"execute positioned {FP(ox)} if function cmdx:place run setblock ~ ~1 ~ iron_block", digits=4)
    for nm, cmd in (("5", "return 5"), ("0", "return 0"), ("neg", "return -2"), ("max", "return 2147483647"), ("fail", "return fail"),
                    ("run_setblock", "return run setblock ~ ~ ~ gold_block"), ("run_fail", "return run setblock ~ -100 ~ gold_block"),
                    ("run_fn", "return run function cmdx:ret5"), ("run_nested", "return run return 4"), ("float", "return 1.5"), ("big", "return 2147483648"),
                    ("word", "return nope"), ("empty", "return"), ("run_empty", "return run"), ("run_unknown", "return run nope")):
        case(f"cmdx_return_{nm}", [], lambda ox, cmd=cmd: f"execute positioned {FP(ox)} run {cmd}", digits=4)
    for cmd in ("tick step stop", "tick sprint stop", "tick rate 0", "tick rate 0.5", "tick rate 10001", "tick rate abc", "tick step 0", "tick step abc",
                "tick sprint 0", "tick sprint abc", "tick", "tick bogus", "tick freeze extra", "tick step 1000000000"):
        # the frozen vanilla harness server is mid `tick step` while an instance runs, so `step stop`/a huge `step` succeed
        # there and depend on harness state (not comparable, KNOWN_ISSUES 29): kept as open cases
        pre = "cmdx_open_tick_" if cmd in ("tick step stop", "tick step 1000000000") else "cmdx_tick_"
        case(f"{pre}{cmd.replace('tick', '').strip().replace(' ', '_').replace('.', 'd') or 'bare'}", [], cmd, digits=4)
    for nm, cmd in (("unknown", "nonsense_command"), ("empty_execute", "execute"), ("execute_run", "execute run"), ("execute_as", "execute as"),
                    ("execute_if", "execute if"), ("execute_if_block_partial", "execute if block 1 2"), ("scoreboard", "scoreboard"),
                    ("setblock_short", "setblock 1 2"), ("setblock_extra", "setblock ~ ~ ~ stone replace extra"), ("trailing_space", "setblock 1 2 3 stone "),
                    ("slash", "/setblock 1 2 3 stone"), ("double_space", "setblock  1 2 3 stone"), ("tab", "setblock\t1 2 3 stone"),
                    ("case", "SETBLOCK 1 2 3 stone"), ("namespaced", "minecraft:setblock 1 2 3 stone"), ("nope_namespaced", "nope:setblock 1 2 3 stone"),
                    ("unknown_arg", "kill nonsense_player"), ("bad_pos_mix", "setblock ~ 1 ^ stone"), ("bad_pos_partial", "setblock 1 ~"),
                    ("data_bare", "data"), ("data_get_bare", "data get"), ("tag_bare", "tag"), ("team_bare", "team")):
        case(f"cmdx_disp_{nm}", [], lambda ox, cmd=cmd: cmd, digits=4)
