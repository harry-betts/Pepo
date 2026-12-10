"""Live L3 row scenarios, redstone / block family (vanilla 26.3 server vs Pumpkin): BLOCK-05, BLOCK-12x, BLOCK-17p, BLKS-03, BLKS-05, CONN-08.
Written code-only (2026-12-07, never run): expect harness tuning on the first run. `LIVE_ONLY=<name,...>`.
Also holds the helpers (`env`, `has`, `grid`) shared by the other `live_l3_scn_*` files."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_blks4 as B4  # noqa: E402
import live_l3_blks_more as M  # noqa: E402

NAME = "live_l3_scn_blocks"
AREA = "L3 row scenarios: redstone matrix, turtle hatching, damage attribution, redstone inputs, structure blocks, light updates (live)"

RULES = M.RULES
give, U, floor, use_on, cmd_at, stand, store_probe = M.give, M.U, M.floor, M.use_on, M.cmd_at, M.stand, B4.store_probe


def env(S, tick, number_cmd, lo, hi, tag):
    """Probe = 1 when the number returned by `run <number_cmd>` is in lo..hi (random outcomes become envelopes)."""
    S._probe_n = getattr(S, "_probe_n", 0)
    return B4.in_range(S, tick, "run " + number_cmd, lo, hi, tag)


def has(S, tick, expr, must=True):
    """Probe = success of `execute ... <expr>` (scenario-relative `~`). The condition must hold on vanilla (else the pass is
    vacuous and reported); `must=False` for the checks that are expected to fail."""
    p = store_probe(S, tick, "success", expr)
    return L.must_true(S, p) if must else p


def watch_cells(S, bot, cells, **kw):
    S.watch(bot, None, *[S.blk(*c) for c in cells], **kw)


def quiet(**extra):
    return dict(RULES, random_tick_speed=0, **extra)


def block05_wire_repeater_comparator(S):
    """BLOCK-05: signal strength along a bent wire with a step up and a step down; the four repeater delays; a locked repeater;
    comparator compare and subtract with a side input and a container behind it. All cells compared per tick."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Wa", 0.5, 0, -6.5, gamemode="spectator")
    cells = []

    def put(x, y, z, state, watch=True):
        S.block(x, y, z, state)
        if watch:
            cells.append((x, y, z))

    for x in range(-11, 6):
        if x in (-5, -4):
            put(x, 0, 0, "stone", False)
            put(x, 1, 0, "redstone_wire")
        else:
            put(x, 0, 0, "redstone_wire")
    for i, delay in enumerate((1, 2, 3, 4)):
        x = -8 + 3 * i
        put(x, 0, 3, f"repeater[facing=north,delay={delay}]")
        put(x, 0, 4, "redstone_lamp")
    put(6, 0, 3, "repeater[facing=north]")
    put(6, 0, 4, "redstone_lamp")
    put(7, 0, 3, "repeater[facing=east]")
    put(9, 0, 3, "comparator[facing=north,mode=compare]")
    put(11, 0, 3, "comparator[facing=north,mode=subtract]")
    for x in (9, 11):
        S.block(x, 0, 2, 'barrel{Items:[{Slot:0b,id:"minecraft:stone",count:64},{Slot:1b,id:"minecraft:stone",count:64},{Slot:2b,id:"minecraft:stone",count:64}]}')
        put(x, 0, 4, "redstone_wire")
        put(x, 0, 5, "redstone_wire")
    cmd_at(S, 4, "setblock ~-12 ~ ~ redstone_block")
    for x in (-8, -5, -2, 1, 6):
        cmd_at(S, 8, f"setblock ~{x} ~ ~2 redstone_block")
        cmd_at(S, 20, f"setblock ~{x} ~ ~2 air")
    cmd_at(S, 12, "setblock ~8 ~ ~3 redstone_block")
    cmd_at(S, 28, "setblock ~8 ~ ~3 air")
    cmd_at(S, 24, "setblock ~12 ~ ~3 redstone_block")
    cmd_at(S, 24, "setblock ~10 ~ ~3 redstone_block")
    cmd_at(S, 32, "setblock ~-12 ~ ~ air")
    watch_cells(S, bot, cells)


def block05_observer_torch_piston(S):
    """BLOCK-05: observer chain and its two-tick pulses, torch inverter ladder, torch burnout under a fast clock, a quasi-connected
    piston updated late, two pistons facing one cell (update order) and a sticky piston short pulse."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Wb", 0.5, 0, -6.5, gamemode="spectator")
    cells = [(x, 0, 0) for x in range(-10, -3)]
    for x in range(-9, -5):
        S.block(x, 0, 0, "observer[facing=west]")
    S.block(-5, 0, 0, "redstone_lamp")
    cmd_at(S, 4, "setblock ~-10 ~ ~ stone")
    S.block(-2, 0, 0, "stone")
    S.block(-2, 1, 0, "redstone_torch")
    S.block(-2, 2, 0, "stone")
    S.block(-2, 3, 0, "redstone_torch")
    cells += [(-2, 1, 0), (-2, 3, 0)]
    cmd_at(S, 8, "setblock ~-3 ~ ~ redstone_block")
    cmd_at(S, 16, "setblock ~-3 ~ ~ air")
    S.block(2, 0, 0, "stone")
    S.block(3, 0, 0, "redstone_wall_torch[facing=east]")
    cells.append((3, 0, 0))
    for i in range(12):
        cmd_at(S, 20 + 4 * i, "setblock ~1 ~ ~ redstone_block")
        cmd_at(S, 22 + 4 * i, "setblock ~1 ~ ~ air")
    S.block(6, 0, 0, "piston[facing=east]")
    cmd_at(S, 10, "setblock ~6 ~2 ~ redstone_block")
    cmd_at(S, 14, "setblock ~6 ~ ~1 stone")
    cells += [(6, 0, 0), (7, 0, 0)]
    S.block(6, 0, 4, "piston[facing=east]")
    S.block(8, 0, 4, "piston[facing=west]")
    cmd_at(S, 24, "fill ~6 ~1 ~4 ~8 ~1 ~4 redstone_block")
    cells += [(6, 0, 4), (7, 0, 4), (8, 0, 4)]
    S.block(-8, 0, 5, "sticky_piston[facing=east]")
    S.block(-7, 0, 5, "gold_block")
    cmd_at(S, 30, "setblock ~-9 ~ ~5 redstone_block")
    cmd_at(S, 31, "setblock ~-9 ~ ~5 air")
    cells += [(-8, 0, 5), (-7, 0, 5), (-6, 0, 5)]
    watch_cells(S, bot, cells, mode="shift", shift=0)


def block12x_turtle_hatching(S):
    """BLOCK-12x: turtle eggs on sand hatch in the guaranteed hatch window of the night (time 21100): every cluster size (1..4) becomes
    that many babies with a home position at the nest and a negative age; eggs on stone do not progress.
    The window is `timeline/day.json` `gameplay/turtle_egg_hatch_chance` = 1.0 for day ticks 21062..21905 (0.002 outside: at 22000
    nothing hatched within the scenario, all probes were vacuous on vanilla). The sand stands on stone: the floor is one block thick."""
    S.rules(**dict(RULES, random_tick_speed=1500, time=21100))
    floor(S)
    S.bot("Wt", 0.5, 0, -6.5, gamemode="spectator")
    for i, n in enumerate((1, 2, 3, 4)):
        x = -9 + 6 * i
        S.block(x, -2, 4, "stone")      # the floor is one layer thick: sand on air falls away and the eggs never hatch
        S.block(x, -1, 4, "sand")
        S.fill(x - 1, 0, 3, x + 1, 1, 5, "glass")
        # placed at tick 1, not in the setup: the setup also runs before the bots' warm-up ticks, whose random ticks hatch the eggs
        # once already (those turtles survive the re-setup and doubled every count)
        cmd_at(S, 1, f"setblock ~{x} ~ ~4 turtle_egg[eggs={n}]")
        # ..4: four babies in one cell push each other, one can squeeze out of the glass ring (both servers; nests are 6 apart)
        env(S, 200, f"execute positioned ~{x} ~ ~4 if entity @e[type=turtle,distance=..4]", n, n, f"n{i}")
        has(S, 202, f"positioned ~{x} ~ ~4 as @e[type=turtle,distance=..2,limit=1] if data entity @s home_pos")
        env(S, 202, f"data get entity @e[type=turtle,x={S.ox + x},y={L.Y0},z={S.oz + 4},distance=..2,limit=1] Age", -24000, -23000, f"a{i}")
        env(S, 202, f"data get entity @e[type=turtle,x={S.ox + x},y={L.Y0},z={S.oz + 4},distance=..2,limit=1] home_pos[0]", S.ox + x, S.ox + x, f"h{i}")
    S.block(0, -1, 9, "stone")
    S.block(0, 0, 9, "turtle_egg[eggs=4]")
    has(S, 202, "if block ~ ~ ~9 turtle_egg[eggs=4,hatch=0]")


def block17p_damage_attribution(S):
    """BLOCK-17p: who is blamed: an arrow owned by a bot, `/damage` with direct and causing entity, TNT primed by an owner; a ghast
    fireball punched back changes owner. Compared: damage events, death messages and the fireball's `Owner`."""
    S.rules(**quiet(show_death_messages=True, immediate_respawn=True))
    floor(S)
    a = S.bot("Wc", 0.5, 0, 0.5, yaw=0)
    b = S.bot("Wd", 6.5, 0, 0.5)
    # the zombie only names a cause; a non-damageable head item keeps it from burning in the sun (random ignition, D1)
    z = S.summon("zombie", -6.5, 0, 6.5, 'NoAI:1b,PersistenceRequired:1b,equipment:{head:{id:"minecraft:stone_button",count:1}}')
    # vanilla starts tracking a player for another one only when it changes section (`ChunkMap.tick`) or the viewer's chunk is
    # already sent at join; bots joining in a row miss each other until then (vanilla quirk, Pumpkin tracks at once). Wc steps
    # into the next chunk and back so both servers show Wc to Wd before anything is attributed to it
    stand(S, a, 1, -8.5, 0.5)
    stand(S, a, 2, 0.5, 0.5)
    ints = "[I;%s]" % ",".join(str(int(a.uuid[i:i + 8], 16) - (1 << 32 if int(a.uuid[i], 16) >= 8 else 0)) for i in range(0, 32, 8))
    # `{x0} {z0}` are block centres: the arrow flies along z = .5 through Wd; damage 1 x speed 1.5 -> 2 hearts' worth, not lethal
    S.cmd("execute positioned {x0} {y0} {z0} run summon arrow ~4 ~1.4 ~ {Motion:[1.5d,0d,0d],damage:1.0d,Owner:%s}" % ints, tick=4)
    S.cmd("damage {bot:Wd} 3 minecraft:mob_attack by " + U(z), tick=20)
    S.cmd("damage {bot:Wd} 3 minecraft:arrow by {bot:Wc} from " + U(z), tick=34)
    # PrimedTnt keeps its igniter under `owner` (lower case, `EntityReference`); a fixed UUID keeps the death message comparable
    S.summon("tnt", 7.5, 0, 1.5, "fuse:2s,owner:%s" % ints, tick=48)
    ball = S.summon("fireball", 0.5, 1.5, 3.5, "Motion:[0d,0d,-0.05d]", tick=60)
    S.at(63, lambda T: (T.bot(a).look_at_entity(T.eid(ball), 0.3), T.bot(a).attack(T.eid(ball))))
    S.record(ball, "Owner", window=(64, 68))
    S.record(b, "Health", mode="seq", known=(
        "D257: vanilla `LivingEntity.tickDeath` removes a dead player from the level after 20 ticks (`data get` finds no entity until "
        "the respawn); Pumpkin keeps dead players in the world until the client respawns (reconnect while dead)"))
    S.watch(b, None, events=("damage_event", "player_combat_kill", "system_chat"))


def blks03_jukebox_bell(S):
    """BLKS-03: a disc put into a jukebox (state, block-entity item, comparator output by disc) and taken out again; a bell rung by
    hand and by redstone (block events and sounds)."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("We", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "jukebox")
    S.block(1, 0, 3, "comparator[facing=west]")
    S.block(2, 0, 3, "redstone_wire")
    S.block(-2, 0, 3, "bell[attachment=floor,facing=north]")
    give(S, bot, "hotbar.0", "music_disc_pigstep")
    use_on(S, bot, 5, 0, 0, 3, 2)
    has(S, 9, "if block ~ ~ ~3 jukebox[has_record=true]")
    env(S, 12, "data get block ~2 ~ ~3 OutputSignal", 0, 15, "o0")
    watch_cells(S, bot, [(0, 0, 3), (1, 0, 3), (2, 0, 3)], events=("block_event", "sound"), event_ignore=("pitch", "seed"))
    use_on(S, bot, 20, 0, 0, 3, 2)
    has(S, 24, "if block ~ ~ ~3 jukebox[has_record=false]")
    use_on(S, bot, 28, -2, 0, 3, 2)
    cmd_at(S, 40, "setblock ~-3 ~ ~3 redstone_block")
    cmd_at(S, 44, "setblock ~-3 ~ ~3 air")


def blks05_structure_blocks(S):
    """BLKS-05: a structure block in SAVE mode saves a small build when powered, a second one in LOAD mode places it (rotated);
    jigsaw, test and structure blocks keep their NBT; barrier and light blocks are placed and the light level of `light` is kept."""
    S.rules(**quiet())
    floor(S)
    S.bot("Wf", 0.5, 0, -6.5)
    name = f'"parity:scn{S.idx}"'
    S.block(-6, 0, 2, "gold_block")
    S.block(-5, 0, 2, "oak_stairs[facing=east]")
    S.block(-6, 1, 2, "torch")
    cmd_at(S, 6, f'setblock ~-7 ~ ~2 structure_block[mode=save]{{mode:"SAVE",name:{name},posX:1,posY:0,posZ:0,sizeX:2,sizeY:2,sizeZ:1}}')
    cmd_at(S, 10, "setblock ~-7 ~ ~1 redstone_block")
    # LOAD places at block + (posX, posY, posZ) and rotates about that corner (`placeInWorld(level, pos, pos, ...)`): with posX 1 the
    # rotated build would land on the load block itself; posX 3 puts gold at ~6, the stairs (now facing west) at ~5, the torch at ~6 ~1
    cmd_at(S, 16, f'setblock ~3 ~ ~2 structure_block[mode=load]{{mode:"LOAD",name:{name},posX:3,posY:0,posZ:0,rotation:"CLOCKWISE_180",showboundingbox:1b}}')
    cmd_at(S, 20, "setblock ~3 ~ ~1 redstone_block")
    for e in ("~6 ~ ~2 gold_block", "~5 ~ ~2 oak_stairs[facing=west]", "~6 ~1 ~2 torch", "~3 ~ ~2 structure_block[mode=load]"):
        has(S, 26, "if block " + e)
    cmd_at(S, 28, 'setblock ~ ~ ~5 jigsaw[orientation=up_north]{name:"parity:a",target:"parity:b",pool:"minecraft:empty",final_state:"minecraft:stone",joint:"aligned"}')
    cmd_at(S, 28, 'setblock ~2 ~ ~5 test_block[mode=log]{mode:"log",message:"hi"}')
    for e in ('~ ~ ~5 {final_state:"minecraft:stone",joint:"aligned"}', '~2 ~ ~5 {message:"hi",mode:"log"}', '~-7 ~ ~2 {sizeX:2,sizeY:2}'):
        has(S, 32, "if data block " + e)
    cmd_at(S, 28, "setblock ~4 ~ ~5 light[level=7]")
    cmd_at(S, 28, "setblock ~6 ~ ~5 barrier")
    has(S, 32, "if block ~4 ~ ~5 light[level=7]")
    has(S, 32, "if block ~6 ~ ~5 barrier")


def blks05_debug_stick_and_jigsaw(S):
    """BLKS-05: the debug stick (left click selects the next property, right click cycles its value, both with an action bar
    message) and the jigsaw screen's Generate button; both need game master rights: a creative player without them changes
    nothing."""
    S.rules(**quiet())
    floor(S)
    op = S.bot("Wj", 0.5, 0, 0.5, gamemode="creative")
    other = S.bot("Wk", 8.5, 0, 0.5, gamemode="creative")
    S.cmd("op {bot:Wj}", tick=1)
    for x, bot in ((0, op), (8, other)):
        S.block(x, 0, 3, "oak_stairs[facing=north]")
        give(S, bot, "hotbar.0", "debug_stick")
        X, Y, Z = S.abs(x, 0, 3)
        aim = lambda T, bot=bot, X=X, Y=Y, Z=Z: T.bot(bot).look_at(X + .5, Y + .25, Z + .5)
        for t, click in ((8, "left"), (14, "right"), (20, "left"), (26, "right")):
            if click == "left":
                S.at(t, lambda T, bot=bot, aim=aim, X=X, Y=Y, Z=Z: (aim(T), T.bot(bot).dig(X, Y, Z, 2, 0)))
            else:
                S.at(t, lambda T, bot=bot, aim=aim, X=X, Y=Y, Z=Z: (aim(T), T.bot(bot).use_item_on(X, Y, Z, 2)))
    has(S, 30, "if block ~ ~ ~3 oak_stairs[facing=south,half=top]")
    has(S, 30, "if block ~8 ~ ~3 oak_stairs[facing=north,half=bottom]")
    jig = ('jigsaw[orientation=up_north]{name:"minecraft:empty",target:"minecraft:bottom",pool:"minecraft:village/common/iron_golem",'
           'final_state:"minecraft:air",joint:"rollable"}')
    for x, bot, t in ((-8, other, 34), (16, op, 40)):
        S.block(x, 0, 8, jig)
        X, Y, Z = S.abs(x, 0, 8)
        S.at(t, lambda T, bot=bot, X=X, Y=Y, Z=Z: T.bot(bot).jigsaw_generate(X, Y, Z, 1, False))
    has(S, 46, "positioned ~-8 ~ ~8 unless entity @e[type=iron_golem,distance=..4]")
    has(S, 46, "positioned ~16 ~ ~8 if entity @e[type=iron_golem,distance=..4]")
    watch_cells(S, op, [(0, 0, 3), (8, 0, 3)], events=("system_chat",))
    S.record(op, "Inventory", mode="final")


def conn08_world_events(S):
    """CONN-08: block events (piston, note block), level events (door, composter), sounds, particles of a command and the removal of
    a block entity, as the client receives them and which chunks get a light update when a light source is placed and removed."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Wg", 0.5, 0, -4.5, gamemode="creative")
    S.block(0, 0, 3, "piston[facing=up]")
    S.block(2, 0, 3, "note_block")
    S.block(4, 0, 3, "iron_door[half=lower]")
    S.block(4, 1, 3, "iron_door[half=upper]")
    S.block(6, 0, 3, "chest")
    cmd_at(S, 6, "setblock ~-1 ~ ~3 redstone_block")
    cmd_at(S, 10, "setblock ~2 ~ ~2 redstone_block")
    cmd_at(S, 14, "setblock ~4 ~ ~2 redstone_block")
    cmd_at(S, 18, "setblock ~6 ~ ~3 air destroy")
    cmd_at(S, 22, "particle minecraft:flame ~ ~1 ~3 0 0 0 0 5")
    cmd_at(S, 26, "playsound minecraft:block.anvil.land block @a ~ ~ ~3")
    cmd_at(S, 30, "setblock ~8 ~ ~3 glowstone")
    cmd_at(S, 36, "setblock ~8 ~ ~3 air")
    S.watch(bot, None, events=("block_event", "level_event", "sound", "level_particles", "block_update", "section_blocks_update",
                               "light_update"), event_ignore=("seed", "pitch"), event_shift=1)
    S.near_events = 12


SCENARIOS = [
    ("block05_wire_repeater_comparator", block05_wire_repeater_comparator, 44),
    ("block05_observer_torch_piston", block05_observer_torch_piston, 72),
    ("block12x_turtle_hatching", block12x_turtle_hatching, 206),
    ("block17p_damage_attribution", block17p_damage_attribution, 72),
    ("blks03_jukebox_bell", blks03_jukebox_bell, 52),
    ("blks05_structure_blocks", blks05_structure_blocks, 36),
    ("conn08_world_events", conn08_world_events, 42),
    ("blks05_debug_stick_and_jigsaw", blks05_debug_stick_and_jigsaw, 50),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
