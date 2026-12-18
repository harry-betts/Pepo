"""L2 live traces for the dimension rows DIMN-01, 02, 04, 05, 06, 07 (and WORLD-10): vanilla 26.3 server vs Pumpkin, bots.

Written without being run (the coordinator debugs). Machinery: `tools/parity/live_lib.py`, METHODS.md "Writing a live
scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`; scenario docstrings start with the row ids so
`tools/parity/raise_l2.py l2_dimn:<results file>` maps scenarios to rows.

What is compared, tick by tick, with tolerance 0 unless noted:
  * the bot's NBT (`Dimension`, `Pos`, `Rotation`, `PortalCooldown`, `Health`, `respawn`, `seenCredits`) every tick,
  * the client-visible block states the bot folds from block packets (portal blocks, end portal interior, anchors),
  * the packets `respawn`, `set_default_spawn_position`, `player_position`, `game_event`, `level_event`, `sound`,
    `system_chat`, `explode` (bot/decode.py keeps the whole payload of `respawn` and `set_default_spawn_position`),
  * headline outcomes read through probes: NoAI zombies whose `AbsorptionAmount` holds a bit mask (bit k = check k, see
    `mask_probe`), so dozens of `execute if block/entity/predicate` checks cost one entity.

Destination terrain is the one thing that differs between the two world generators (KNOWN_ISSUES 4), so every scenario
that creates or searches a portal in the Nether first builds a flat arena there (`nether_arena`: stone floor y=60, air
above it up to a stone roof at y=127, force-loaded). The destination search/creation then only sees blocks the scenario
placed. Scenarios that create or find portals use a private rule set (`time`) so each one gets its own server run and one
scenario's portals are never found by another one.

Not covered here: the first-join spawn (the harness teleports bots away), gateway beam rendering, end city loot and
shulkers (DIMN-03), nether fungus growth / ancient debris / fortress-bastion spawn rules (need terrain or random draws,
see the DIMN-04 note), leashes across portals.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "l2_dimn"
AREA = "L2 dimension traces: portals, end portal and dragon kill, anchors/beds, dimension rules, respawn points, entity transfer (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
NETHER = "execute in minecraft:the_nether run "
END = "execute in minecraft:the_end run "
TRAVEL = ("respawn", "player_position", "game_event", "level_event", "set_default_spawn_position", "sound")


# ------------------------------------------------------------------------------------------------ helpers
def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def U(h):
    return L.hyphen(h.uuid)


def give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bn(S, bot), slot, item), tick=tick)


def me(S, bot):
    """Command prefix that runs at the bot (its dimension and position)."""
    return "execute as {bot:%s} at @s run " % bn(S, bot)


def probe(S, n):
    return S.summon("husk", -6.5 + n % 14, 0, 6.5 - 1.5 * (n // 14), NOAI, label=f"dp{n}_{S.idx}")


def mask_init(S, obj="l2m"):
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=1)


def mask_probe(S, p, tick, checks, obj="l2m", known=""):
    """`checks` = [(command prefix, "if ..." test)]. Bit k of the probe's final `AbsorptionAmount` (a float: at most 24
    checks) is 1 when `<prefix>execute store success score #c ... <test>` succeeded; a mismatch prints both floats."""
    assert len(checks) <= 24
    S.cmd(f"scoreboard players set #sum {obj} 0", tick=tick)
    for k, (prefix, test) in enumerate(checks):
        S.cmd(f"{prefix}execute store success score #c {obj} {test}", tick=tick)
        S.cmd(f"scoreboard players set #w {obj} {1 << k}", tick=tick)
        S.cmd(f"scoreboard players operation #c {obj} *= #w {obj}", tick=tick)
        S.cmd(f"scoreboard players operation #sum {obj} += #c {obj}", tick=tick)
    S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run scoreboard players get #sum {obj}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final", known=known)


def nether_arena(S, nx, nz, half=17):
    """Flat, terrain-free Nether area (floor y=60, air 61..126, roof y=127), force-loaded, filled at tick 3 and again at 8
    (Pumpkin can lose the first fill while the chunks are still loading, see m_nether_ultrawarm)."""
    x0, x1, z0, z1 = nx - half, nx + half, nz - half, nz + half
    S.setup.append(f"{NETHER}forceload add {x0} {z0} {x1} {z1}")
    for t in (3, 8):
        S.cmd(f"{NETHER}fill {x0} 60 {z0} {x1} 60 {z1} stone", tick=t)
        for y0, y1 in ((61, 82), (83, 104), (105, 126)):
            S.cmd(f"{NETHER}fill {x0} {y0} {z0} {x1} {y1} {z1} air", tick=t)
        S.cmd(f"{NETHER}fill {x0} 127 {z0} {x1} 127 {z1} stone", tick=t)


def nether_xz(S, dx=0.0, dz=4.5):
    """Nether column that the scenario's overworld point (dx, dz) relative to the origin maps to (coordinate scale 8)."""
    return int(round((S.ox + dx) / 8)), int(round((S.oz + dz) / 8))


def arrival_checks(prefix):
    """The blocks around the point a portal trip ended at (prefix puts the command at the bot)."""
    return [(prefix, t) for t in (
        "if block ~ ~ ~ minecraft:nether_portal[axis=x]", "if block ~ ~ ~ minecraft:nether_portal[axis=z]",
        "if block ~ ~1 ~ minecraft:nether_portal", "if block ~ ~-1 ~ minecraft:obsidian",
        "if block ~1 ~ ~ minecraft:nether_portal", "if block ~-1 ~ ~ minecraft:nether_portal",
        "if block ~ ~ ~1 minecraft:nether_portal", "if block ~ ~ ~-1 minecraft:nether_portal",
        "if block ~ ~-1 ~1 minecraft:obsidian", "if block ~ ~-1 ~-1 minecraft:obsidian",
        "if block ~1 ~-1 ~ minecraft:obsidian", "if block ~-1 ~-1 ~ minecraft:obsidian")]


def record_traveller(S, bot, pos_tol=1e-3):
    S.record(bot, "Dimension", "PortalCooldown", "Health")
    S.record(bot, "Pos", "Rotation", tol=pos_tol)
    S.record(bot, "Inventory", mode="final")


# ================================================================================================ DIMN-01 portals
def dimn01_portal_to_nether(S):
    """DIMN-01/07, WORLD-10. A survival bot lights an obsidian frame with flint and steel (portal blocks appear), walks
    into it, waits the 80 survival portal ticks and arrives in the (flat, pre-built) Nether at the scaled position where
    the portal search finds nothing and creates a portal. Compared every tick: bot `Dimension`, `PortalCooldown`, `Pos`
    and `Rotation`, the four portal cell states the bot sees, and the packets respawn / player_position / game_event /
    level_event / sound; then the blocks around the arrival point (portal axis, neighbours, obsidian frame under and
    beside it) as a bit mask. Covers frame ignition, travel delay, coordinate scaling 1:8, destination search + portal
    creation and the arrival position/rotation."""
    S.rules(**{**RULES, "time": 18101})
    S.near_any = True
    bot = S.bot("Pa", 0.5, 0, 0.5)
    nx, nz = nether_xz(S, 0.5)
    nether_arena(S, nx, nz)
    S.fill(-1, 0, 4, 2, 4, 4, "obsidian")
    S.fill(0, 1, 4, 1, 3, 4, "air")
    give(S, bot, "weapon.mainhand", "flint_and_steel")
    IX, IY, IZ = S.abs(0, 0, 4)
    S.at(3, lambda T: T.bot(bot).use_item_on(IX, IY, IZ, face=1))
    S.at(10, lambda T: T.bot(bot).move(*S.abs(0.5, 1.0, 4.5)))
    S.every(11, 88, lambda T: T.bot(bot).move(dx=0.0))
    record_traveller(S, bot)
    S.watch(bot, None, S.blk(0, 1, 4), S.blk(1, 2, 4), S.blk(0, 3, 4), mode="shift", shift=1, events=TRAVEL, event_ignore=("pitch", "seed"),
            event_known=(', -25, ', "D3: lava/water fizz and break-block level events of generated terrain 225 blocks below the arena at tick 52, only on Pumpkin (cave fluids of the generated world, not scenario blocks)"))
    mask_init(S)
    mask_probe(S, probe(S, 0), 125, arrival_checks(me(S, bot)))


def dimn01_portal_nether_to_overworld_linked(S):
    """DIMN-01/07, WORLD-10. The reverse trip with a portal already standing at the destination: an active portal in the
    Nether (built at tick 9) and a linked one in the overworld (built in the setup, inside the 128-block search radius of
    the scaled position). The bot is moved to the Nether portal, waits 80 ticks and must arrive at the existing overworld
    portal (POI based `findClosestPortalPosition`, no new portal). Same per-tick fields and packets as
    dimn01_portal_to_nether, plus the arrival blocks (existing frame, no extra portal)."""
    S.rules(**{**RULES, "time": 18102})
    S.near_any = True
    bot = S.bot("Pb", 0.5, 0, 0.5)
    nx, nz = nether_xz(S, 4.0, 8.0)
    nether_arena(S, nx, nz)
    S.fill(-1, 0, 4, 2, 4, 4, "obsidian")
    S.fill(0, 1, 4, 1, 3, 4, "nether_portal[axis=x]")
    S.cmd(f"{NETHER}fill {nx - 1} 61 {nz} {nx + 2} 65 {nz} obsidian", tick=9)
    S.cmd(f"{NETHER}fill {nx} 62 {nz} {nx + 1} 64 {nz} nether_portal[axis=x]", tick=9)
    S.cmd(f"{NETHER}tp {{bot:Pb}} {nx + 0.5} 62 {nz + 0.5}", tick=12)
    S.every(13, 92, lambda T: T.bot(bot).move(dx=0.0))
    record_traveller(S, bot)
    S.watch(bot, None, S.blk(0, 2, 4), mode="shift", shift=1, events=TRAVEL,
            event_known=('"event": 2001', "D3: a single break-block level event (state tall_grass) of terrain 12 blocks from the portal at tick 118, only on Pumpkin (natural terrain plant outside the arena; support/neighbour tick order of generated terrain, unattributed)"))
    mask_init(S)
    mask_probe(S, probe(S, 0), 130, arrival_checks(me(S, bot)))


def dimn07_entities_through_portal(S):
    """DIMN-07/01, WORLD-10. Entities standing in an active overworld portal change dimension at once (non-player portal
    wait is 0): an item, a NoAI pig, an armor stand and an arrow flying in, while a boat carrying a zombie (entity with
    passengers: `canUsePortal(false)`) stays. Final bit mask of presence in the Nether and in the overworld (selectors with
    `distance` so each dimension is asked separately), and the final `Pos` of the transferred entities (same exit portal
    offsets, items settle on the floor). Chunk ticket of the destination: the Nether arena is force-loaded, see
    dimn07_unloaded_destination for the unloaded case."""
    S.rules(**{**RULES, "time": 18103})
    S.bot("Pe", -7.5, 0, -7.5)
    nx, nz = nether_xz(S, 1.5)
    nether_arena(S, nx, nz)
    S.fill(-1, 0, 4, 4, 5, 4, "obsidian")
    S.fill(0, 1, 4, 3, 4, 4, "nether_portal[axis=x]")
    item = S.summon("item", 0.5, 1.0, 4.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,Motion:[0.0d,0.0d,0.0d],Tags:["dpx_item"]', tick=10)
    pig = S.summon("pig", 1.5, 1.0, 4.5, NOAI + ',Tags:["dpx_pig"]', tick=10)
    stand = S.summon("armor_stand", 2.5, 1.0, 4.5, 'Tags:["dpx_stand"]', tick=10)
    S.summon("oak_boat", 3.3, 1.0, 4.5, 'Tags:["dpx_boat"],Passengers:[{id:"minecraft:zombie",NoAI:1b,Silent:1b,'
             'PersistenceRequired:1b,Tags:["dpx_rider"]}]', tick=10)
    arrow = S.summon("arrow", 0.5, 3.0, 3.0, 'Tags:["dpx_arrow"],Motion:[0.0d,0.0d,0.3d]', tick=10)
    S.record(arrow, "Pos", "Motion", "inGround", tol=1e-3, known="D59: arrow flight through the exit portal, see the mask probe")
    S.record(item, "Pos", mode="final", tol=0.05)
    S.record(stand, "Pos", mode="final", tol=0.05,
             known="D59: the stand and the pig arrive at the same exit point in the same tick; vanilla's entity push separates them in an order that depends on the entity iteration order (the pig's known 0.49 offset is the same effect), the stand ends 2.0 blocks along the portal normal apart on the two servers; not reproduced")
    S.record(pig, "Pos", mode="final", tol=0.05,
             known="D59: pig (width 0.9) exits 0.49 block further along the portal axis in vanilla (34.31 vs 33.82) while the item and stand exits are exact; the relative-position maths is the same, the extra offset is vanilla's entity push/open-position adjustment next to the stand that arrives in the same tick; not reproduced (cosmetic, entity not lost)")
    inn = f"execute in minecraft:the_nether positioned {nx} 64 {nz} run "
    out = "execute positioned %d %d %d run " % S.abs(1.5, 2, 4.5)
    tags = ("dpx_item", "dpx_pig", "dpx_stand", "dpx_arrow", "dpx_boat", "dpx_rider")
    checks = [(inn, f"if entity @e[tag={t},distance=..40]") for t in tags] + [(out, f"if entity @e[tag={t},distance=..12]") for t in tags]
    mask_init(S)
    arrow_known = ("D59: the arrow (mask bit 3) hits the pig in the Nether on Pumpkin (PARITY_TRACE arrow_hit: pig x 34.82, hit x 34.36) and is discarded, "
                   "vanilla's arrow passes: the pig exits 0.49 block apart from vanilla's exit point because of the entity push order (D59), so the "
                   "arrow's path crosses its box on one server only")
    mask_probe(S, probe(S, 0), 20, checks, known=arrow_known)
    mask_probe(S, probe(S, 1), 55, checks, known=arrow_known)


def dimn07_passenger_stack_tp(S):
    """DIMN-07. `/tp` of a NoAI pig carrying a zombie into the Nether (`canTeleport` with passengers allowed): both change
    dimension, the passenger link survives (`Passengers` of the pig, final) and the position is the requested one. A
    second pig without passenger is teleported the same way as a control. Presence bit mask per dimension."""
    S.rules(**RULES)
    S.bot("Pp", -7.5, 0, -7.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz)
    pig = S.summon("pig", 4.5, 0, 2.5, NOAI + ',Tags:["dps_pig"],Passengers:[{id:"minecraft:zombie",UUID:[I;77001,77002,77003,77004],NoAI:1b,Silent:1b,'
                   'PersistenceRequired:1b,Tags:["dps_rider"]}]')
    solo = S.summon("pig", 6.5, 0, 2.5, NOAI + ',Tags:["dps_solo"]')
    S.cmd(f"{NETHER}tp {U(pig)} {nx + 0.5} 61 {nz + 0.5}", tick=12)
    S.cmd(f"{NETHER}tp {U(solo)} {nx + 2.5} 61 {nz + 0.5}", tick=12)
    S.record(pig, "Passengers", "Pos", mode="final", tol=1e-3)
    S.record(solo, "Pos", mode="final", tol=1e-3)
    inn = f"execute in minecraft:the_nether positioned {nx} 61 {nz} run "
    out = "execute positioned %d %d %d run " % S.abs(5.5, 0, 2.5)
    checks = [(inn, f"if entity @e[tag={t},distance=..10]") for t in ("dps_pig", "dps_rider", "dps_solo")] + \
             [(out, f"if entity @e[tag={t},distance=..10]") for t in ("dps_pig", "dps_rider", "dps_solo")]
    mask_init(S)
    mask_probe(S, probe(S, 0), 16, checks)
    mask_probe(S, probe(S, 1), 28, checks)


def dimn07_leash_trade_chain(S):
    """DIMN-07. Three transfers by `/tp` into the Nether, state read after: (a) a plain NoAI pig is teleported alone (the leash part is not compared: loading a `leash` compound did not
    give a leash on vanilla in the first run, KNOWN_ISSUES / B78); (b) a villager with a fixed
    trade (`Offers`, `Xp`, `VillagerData`) keeps them (final); (c) a three-deep riding chain pig > zombie > skeleton moves as
    one (`Passengers` of the pig, final). Presence masks (selector in the Nether / at the origin) show where each entity and the
    dropped lead ended up."""
    S.rules(**RULES)
    S.bot("Pl", -7.5, 0, -7.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz)
    cow = S.summon("cow", 2.5, 0, 6.5, NOAI + ',Tags:["dlt_cow"]')
    pig = S.summon("pig", 4.5, 0, 6.5, NOAI + ',Tags:["dlt_pig"]')
    vil = S.summon("villager", 6.5, 0, 6.5, NOAI + ',Tags:["dlt_vil"],VillagerData:{type:"minecraft:plains",profession:"minecraft:librarian",level:2},Xp:5,'
                   'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:3},sell:{id:"minecraft:paper",count:4},maxUses:12,uses:1,xp:2,priceMultiplier:0.05f}]}')
    chain = S.summon("pig", 8.5, 0, 6.5, NOAI + ',Tags:["dlt_chain"],Passengers:[{id:"minecraft:zombie",NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;88001,88002,88003,88004],Tags:["dlt_z"],'
                     'Passengers:[{id:"minecraft:skeleton",NoAI:1b,Silent:1b,PersistenceRequired:1b,UUID:[I;88011,88012,88013,88014],Tags:["dlt_s"]}]}]')
    for i, h in enumerate((pig, vil, chain)):
        S.cmd(f"{NETHER}tp {U(h)} {nx + 0.5 + 2 * i} 61 {nz + 0.5}", tick=12)
    S.record(pig, "Pos", mode="final", tol=1e-3)
    S.record(vil, "Offers", "Xp", "VillagerData", "Pos", mode="final", tol=1e-3)
    S.record(chain, "Passengers", "Pos", mode="final", tol=1e-3)
    inn = f"execute in minecraft:the_nether positioned {nx} 61 {nz} run "
    out = "execute positioned %d %d %d run " % S.abs(5.5, 0, 6.5)
    tags = ("dlt_pig", "dlt_vil", "dlt_chain", "dlt_z", "dlt_s")
    checks = [(inn, f"if entity @e[tag={t},distance=..12]") for t in tags] + [(out, f"if entity @e[tag={t},distance=..12]") for t in tags] + \
             [(inn, "if entity @e[type=item,distance=..12]"), (out, "if entity @e[type=item,distance=..12]")]
    mask_init(S)
    mask_probe(S, probe(S, 0), 16, checks)
    mask_probe(S, probe(S, 1), 40, checks)


def dimn07_leash_knot(S):
    """DIMN-07. A NoAI pig leashed to a fence post (`leash:[I;x,y,z]`, the holder is the leash knot vanilla creates at the
    fence) and a second NoAI pig leashed to a NoAI cow (`leash:{UUID:[I;..]}`) are teleported into the Nether. Each pig
    keeps its leash only while holder and animal are in the same level: the leash must be gone after the transfer on both
    servers, with the lead item dropped or not as vanilla does. Masks: entities (selectors in the Nether / at the origin),
    item entities, leash knots; the leash NBT of each pig is recorded before (tick 8) and after the transfer."""
    S.rules(**RULES)
    S.bot("Pk", -7.5, 0, -7.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz)
    FX, FY, FZ = S.abs(2, 0, 6)
    S.cmd(f"setblock {FX} {FY} {FZ} minecraft:oak_fence", tick=1)
    cow = S.summon("cow", 6.5, 0, 6.5, NOAI + ',Tags:["dlk_cow"]')
    cow_ints = [0x5000 + S.idx, S.n - 1, 0x1234, 0x5678]
    pig1 = S.summon("pig", 3.5, 0, 6.5, NOAI + ',Tags:["dlk_pig1"],leash:[I;%d,%d,%d]' % (FX, FY, FZ), tick=2)
    pig2 = S.summon("pig", 5.5, 0, 6.5, NOAI + ',Tags:["dlk_pig2"],leash:{UUID:[I;%d,%d,%d,%d]}' % tuple(cow_ints), tick=2)
    S.cmd(f"{NETHER}tp {U(pig1)} {nx + 0.5} 61 {nz + 0.5}", tick=12)
    S.cmd(f"{NETHER}tp {U(pig2)} {nx + 2.5} 61 {nz + 0.5}", tick=12)
    inn = f"execute in minecraft:the_nether positioned {nx} 61 {nz} run "
    out = "execute positioned %d %d %d run " % S.abs(4.5, 0, 6.5)
    checks = [(inn, f"if entity @e[tag=dlk_pig{i},distance=..12]") for i in (1, 2)] + [(out, f"if entity @e[tag=dlk_pig{i},distance=..12]") for i in (1, 2)] + \
             [(inn, "if entity @e[type=item,distance=..12]"), (out, "if entity @e[type=item,distance=..12]"), (out, "if entity @e[type=leash_knot,distance=..12]")]
    mask_init(S)
    mask_probe(S, probe(S, 0), 8, checks)
    mask_probe(S, probe(S, 1), 40, checks)


def dimn03_end_city_entities(S):
    """DIMN-03. The End city whose start chunk is (62, 24) on seed 12345 (blocks verified by `l2_stru` end_city_blocks): five
    chunks around it are force-loaded in the End and probed (one bit each) at tick 250 and 330 for generated entities and
    block entities: the elytra item frame of the end ship, shulkers, chests with a loot table, brewing stand, and the
    `if loaded` state of the centre. The structure geometry itself is compared offline, this adds its entities."""
    S.rules(**RULES)
    S.bot("Pe", -7.5, 0, -7.5)
    mask_init(S)
    for cx in range(60, 65):
        for cz in range(22, 27):
            S.cmd(END + f"forceload add {cx * 16 + 8} {cz * 16 + 8}", tick=1)
    c = "execute in minecraft:the_end positioned 1000 100 392 run "
    checks = [(c, "if loaded 1000 100 392"), (c, "run forceload query 1000 392"),
              (c, 'if entity @e[type=minecraft:item_frame,distance=..70,nbt={Item:{id:"minecraft:elytra"}}]'),
              (c, "if entity @e[type=minecraft:shulker,distance=..70]"),
              (c, "if entity @e[type=minecraft:item_frame,distance=..70]"),
              (c, "if entity @e[type=minecraft:shulker,distance=..70,limit=1,sort=nearest]")]
    for i, t in enumerate((250, 330)):
        mask_probe(S, probe(S, i), t, checks)
    cnt = [S.summon("husk", -6.5 + 14 * 0, 0, 4.0, NOAI, label=f"dc{k}_{S.idx}") for k in range(2)]
    S.cmd(f"execute store result entity {U(cnt[0])} AbsorptionAmount float 1 run " + c.replace("run ", "run ") +
          "execute if entity @e[type=minecraft:shulker,distance=..70]", tick=330)
    S.record(cnt[0], "AbsorptionAmount", mode="final")
    S.cmd(f"execute store result entity {U(cnt[1])} AbsorptionAmount float 1 run " + c +
          'execute if entity @e[type=minecraft:item_frame,distance=..70,nbt={Item:{id:"minecraft:elytra"}}]', tick=330)
    S.record(cnt[1], "AbsorptionAmount", mode="final")


def dimn07_unloaded_destination(S):
    """DIMN-07. An item with `NoGravity` is teleported with `/execute in minecraft:the_nether run tp` to a Nether column
    that is not loaded (3000, 100, 3000): the destination chunk gets loaded for the arrival. Presence probes (selector
    with `distance` in the Nether) at ticks 6, 12, 40 and 100 show whether the chunk and the entity are still there while
    nothing but the arrival ticket holds the chunk (vanilla keeps a portal-style entity ticket for a while)."""
    S.rules(**RULES)
    S.bot("Pu", -7.5, 0, -7.5)
    mask_init(S)
    it = S.summon("item", 0.5, 1.0, 0.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,NoGravity:1b,'
                  'Motion:[0.0d,0.0d,0.0d],Tags:["dun_item"]')
    S.cmd(f"{NETHER}tp {U(it)} 3000.5 100.0 3000.5", tick=3)
    far = "execute in minecraft:the_nether positioned 3000 100 3000 run "
    for i, t in enumerate((6, 12, 40, 100)):
        mask_probe(S, probe(S, i), t, [(far, "if entity @e[tag=dun_item,distance=..5]"), (far, "if loaded 3000 100 3000")],
                   known="D51: vanilla leaves the item of a `tp` into an unloaded Nether column unreachable (selector finds nothing, `if loaded` false, even 6 ticks later); Pumpkin loads the destination chunk and keeps the entity (behaviour deviation, entity not lost)")


# ================================================================================================ DIMN-02 end
def _end_frame(S, cx, cz):
    ring = []
    for d in (-1, 0, 1):
        ring += [(cx + d, cz - 2, "south"), (cx + d, cz + 2, "north"), (cx - 2, cz + d, "east"), (cx + 2, cz + d, "west")]
    return ring


def dimn02_end_portal_activate_and_arrive(S):
    """DIMN-02/01, WORLD-10. A ring of 12 end portal frames, 11 of them with an eye; the bot (survival) puts an ender eye
    into the last one. Compared every tick: the 9 interior cells and the last frame as the bot sees them, level_event /
    sound packets (1503 eye placed, 1038 portal opened), the eye stack in the hand. At tick 8 the bot steps into the
    portal and must arrive on the End platform: `Dimension`, `Pos`, `Rotation`, the `respawn` packet, and a bit mask of
    the obsidian platform (5x5 at y=49), the cleared air above it and the end crystals at tick 50. The first dragon-fight state
    (a dragon exists) is probed at tick 150: the fight creates the dragon once the 17x17 arena chunks are loaded
    (`EnderDragonFight.isArenaLoaded`), which takes each server its own time (vanilla had it by tick 50, Pumpkin under a
    loaded machine had not)."""
    S.rules(**RULES)
    S.near_any = True
    cx, cz = 0, -3
    # the bot starts inside the ring (a move through the frame blocks is rejected by vanilla's collision check, Pumpkin
    # accepts any client position by design)
    bot = S.bot("Pf", 0.5, 0, cz + 0.5)
    ring = _end_frame(S, cx, cz)
    for x, z, f in ring[:-1]:
        S.block(x, 0, z, f"end_portal_frame[facing={f},eye=true]")
    lx, lz, lf = ring[-1]
    S.block(lx, 0, lz, f"end_portal_frame[facing={lf},eye=false]")
    give(S, bot, "weapon.mainhand", "ender_eye")
    X, Y, Z = S.abs(lx, 0, lz)
    S.at(3, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=1))
    S.every(8, 9, lambda T: T.bot(bot).move(dx=0.0))
    record_traveller(S, bot)
    cells = [S.blk(cx + dx, 0, cz + dz) for dx in (-1, 0, 1) for dz in (-1, 0, 1)] + [S.blk(lx, 0, lz)]
    S.watch(bot, None, *cells, "slot.36", mode="shift", shift=1, events=("level_event", "sound", "respawn", "player_position", "game_event"))
    mask_init(S)
    pl = "execute in minecraft:the_end positioned 100 50 0 run "
    mask_probe(S, probe(S, 0), 50, [(pl, "if block ~ ~-1 ~ minecraft:obsidian"), (pl, "if block ~2 ~-1 ~2 minecraft:obsidian"),
                                    (pl, "if block ~-2 ~-1 ~-2 minecraft:obsidian"), (pl, "if block ~3 ~-1 ~ minecraft:obsidian"),
                                    (pl, "if block ~ ~ ~ minecraft:air"), (pl, "if block ~ ~1 ~ minecraft:air"),
                                    (pl, "if block ~2 ~2 ~-2 minecraft:air"), (pl, "if block ~ ~-2 ~ minecraft:air"),
                                    (END, "if entity @e[type=minecraft:end_crystal]")])
    mask_probe(S, probe(S, 1), 150, [(END, "if entity @e[type=minecraft:ender_dragon]")])


def dimn02_end_exit_portal_return_and_credits(S):
    """DIMN-02/01, WORLD-10. Leaving the End by an end portal twice. Each trip sends the credits (game_event
    WIN_GAME value 0.0, `seenCredits` becomes true); in vanilla the player is out of the world (no entity data, D100)
    until the client asks to respawn (`bot.respawn()`), and then lands at the world spawn (set to a known spot) with the
    `respawn` packet that keeps the inventory. Compared: `Dimension`, `Pos`, `Rotation`, `seenCredits`, Health every tick and
    game_event / respawn / player_position / set_default_spawn_position packets."""
    S.rules(**{**RULES, "time": 18108})            # private run: `/setworldspawn` is global
    S.near_any = True
    bot = S.bot("Px", 0.5, 0, 0.5)
    S.cmd("setworldspawn %d %d %d" % S.abs(6, 0, 6), tick=1)
    for t in (3, 8):
        S.cmd(f"{END}forceload add 0 0 15 15", tick=t)
        S.cmd(f"{END}fill 0 100 0 2 100 2 minecraft:end_portal", tick=t + 1)
    S.cmd(f"{END}tp {{bot:Px}} 1.5 100 1.5", tick=12)
    S.every(13, 14, lambda T: T.bot(bot).move(dx=0.0))
    S.at(20, lambda T: T.bot(bot).respawn())
    S.cmd(f"{END}tp {{bot:Px}} 1.5 100 1.5", tick=30)
    S.every(31, 32, lambda T: T.bot(bot).move(dx=0.0))
    S.at(38, lambda T: T.bot(bot).respawn())
    K = ("D100: vanilla `showEndCredits` takes the player out of the level until the client's PERFORM_RESPAWN (no entity data while the "
         "credits play); Pumpkin keeps the invulnerable player in the End until the respawn request, then moves it to the respawn spot")
    K2 = "D100 / portal contact: Pumpkin checks the portal block one tick after the teleport into it (credits and the second trip's respawn packets are one tick later)"
    S.record(bot, "Dimension", "Health", known=K)
    S.record(bot, "Pos", "Rotation", tol=1e-3, known=K)
    S.record(bot, "seenCredits", mode="final")
    S.watch(bot, None, events=("game_event", "respawn", "player_position", "set_default_spawn_position"), known=K2)


def dimn02_dragon_kill_exit_portal_gateway_egg(S):
    """DIMN-02/03. A creative bot hovers over the End island while the first dragon fight runs; at tick 100 the dragon is
    killed with `/kill` (`EnderDragon.kill` calls `EnderDragonFight.setDragonKilled` directly). The fight then places the
    exit portal (bedrock podium + end portal blocks) and the dragon egg (first kill) and spawns the first end gateway
    (position from the level-seed shuffle, global level_event 3000). Compared: every block_update / section_blocks_update
    the bot receives (the new blocks, tick exact), level_event, game_event and sound packets. Risk: the
    order of entries inside one section_blocks_update is the server's changed-position set order; a mismatch that only
    reorders entries is not a behaviour difference."""
    S.rules(**{**RULES, "time": 18109})            # private run: one dragon fight, nobody else in the End
    S.near_any = True
    bot = S.bot("Pk", 0.5, 0, 0.5, gamemode="creative")
    S.cmd(f"{END}tp {{bot:Pk}} 0.5 100 0.5", tick=3)
    S.cmd(f"{END}kill @e[type=minecraft:ender_dragon]", tick=100)
    S.record(bot, "Dimension", mode="final")
    # known: see D101 (the podium's block-destroy level events 2001 are sent since 2026-11-24)
    S.watch(bot, None, events=("block_update", "section_blocks_update", "level_event", "game_event"),
            known="D101: End fight start-up phase (podium a few ticks apart), section update grouping (D60), arena platform and terrain updates (D3, D58)")
    mask_init(S)
    mask_probe(S, probe(S, 0), 150, [(END, "if entity @e[type=minecraft:ender_dragon]"),
                                     (END, "if entity @e[type=minecraft:end_crystal]")])


# ================================================================================================ DIMN-04 / 05 nether
def dimn04_respawn_anchor_nether(S):
    """DIMN-04/05/06, PLAYER-07. Respawn anchor in the Nether (works there): the bot charges it twice with glowstone (charges 0 -> 2,
    block state seen tick by tick), uses it with an empty hand (sets the respawn point: set_default_spawn_position packet,
    set-spawn message in system_chat, sounds), uses an uncharged second anchor (nothing), is killed, asks to respawn and
    arrives next to the anchor with one charge less. Compared every tick: `Dimension`, `Pos`, `Health`, anchor state, and
    packets respawn / player_position / game_event / set_default_spawn_position / system_chat / sound / level_event; final
    `respawn` NBT and inventory (3 glowstone minus 2)."""
    S.rules(**{**RULES, "time": 18104})
    S.near_any = True
    bot = S.bot("Pr", 0.5, 0, 0.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz)
    S.cmd(f"{NETHER}setblock {nx + 2} 61 {nz} minecraft:respawn_anchor[charges=0]", tick=9)
    S.cmd(f"{NETHER}setblock {nx - 2} 61 {nz} minecraft:respawn_anchor[charges=0]", tick=9)
    give(S, bot, "hotbar.0", "glowstone 3")
    S.cmd(f"{NETHER}tp {{bot:Pr}} {nx + 0.5} 61 {nz + 0.5}", tick=11)
    ax, bx = (nx + 2, 61, nz), (nx - 2, 61, nz)
    S.at(13, lambda T: T.bot(bot).use_item_on(*ax, face=1))
    S.at(14, lambda T: T.bot(bot).use_item_on(*ax, face=1))
    S.at(16, lambda T: T.bot(bot).hotbar(1))
    S.at(17, lambda T: T.bot(bot).use_item_on(*ax, face=1))
    S.at(19, lambda T: T.bot(bot).use_item_on(*bx, face=1))
    S.cmd("kill {bot:Pr}", tick=22)
    S.at(26, lambda T: T.bot(bot).respawn())
    S.record(bot, "Dimension", "Health", "foodLevel")
    S.record(bot, "Pos", tol=1e-3)
    S.record(bot, "respawn", "Inventory", mode="final")
    S.watch(bot, None, "block.%d,%d,%d" % ax, "block.%d,%d,%d" % bx, mode="shift", shift=1,
            known="D59: vanilla depletes the anchor while the respawning player is not in the chunk map (the new state reaches the client inside the re-sent chunk data); Pumpkin broadcasts a block update to the dead player's connection at the same tick (same final client state)")
    S.watch(bot, None, events=("respawn", "player_position", "game_event", "set_default_spawn_position", "system_chat", "sound", "level_event"))


def dimn04_bed_explodes_in_nether(S):
    """DIMN-04/05. Using a bed in the Nether (`bed_rule`: cannot sleep, cannot set spawn, destroy on use) removes the
    bed and explodes it (power 5, fire): the bot (resistance IV) takes the damage, the explosion packet is sent (block
    list ignored: random rays, see m_respawn_anchor), the bed state seen by the bot goes to air. Also compared: Health
    every tick, system_chat (the bed message) and sounds."""
    S.rules(**{**RULES, "time": 18105, "fire_damage": False, "block_drops": False})   # drops: whether a stack lands in reach is random (D1)
    S.near_any = True
    bot = S.bot("Pd", 0.5, 0, 0.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz)
    S.cmd(f"{NETHER}setblock {nx + 2} 61 {nz} minecraft:red_bed[part=foot,facing=east]", tick=9)
    S.cmd(f"{NETHER}setblock {nx + 3} 61 {nz} minecraft:red_bed[part=head,facing=east]", tick=9)
    S.cmd("effect give {bot:Pd} resistance 99 3 true", tick=1)
    S.cmd(f"{NETHER}tp {{bot:Pd}} {nx + 0.5} 61 {nz + 0.5}", tick=11)
    S.at(14, lambda T: T.bot(bot).use_item_on(nx + 3, 61, nz, face=1, cursor=(0.5, 0.5, 0.5)))
    S.record(bot, "Health", "Dimension")
    S.watch(bot, None, "block.%d,%d,%d" % (nx + 3, 61, nz), "block.%d,%d,%d" % (nx + 2, 61, nz), "health", mode="final",
            events=("explode", "system_chat", "sound"), event_ignore=("blocks",))


def _bed_explodes(S, tag, dim, color, time):
    """Shared body of the BLKS-07 bed colour / dimension scenarios: a `<color>_bed` in the given dimension is used by a bot with
    resistance IV (flat stone platform at y=60 around the bed). Block drops are off: the explosion merges the platform's
    cobblestone into stacks that lie where the first block of its shuffled block list was (`Util.shuffle` with the level
    random, D1), so whether a stack lands in the bot's reach (pickup, `Stone Age` advancement message) differed between
    vanilla runs."""
    S.rules(**{**RULES, "time": time, "fire_damage": False, "block_drops": False})
    S.near_any = True
    bot = S.bot(tag, 0.5, 0, 0.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    pre = NETHER if dim == "nether" else END
    if dim == "nether":
        nether_arena(S, nx, nz)
    else:
        S.setup.append(f"{pre}forceload add {nx - 8} {nz - 8} {nx + 8} {nz + 8}")
        for t in (3, 8):
            S.cmd(f"{pre}fill {nx - 8} 60 {nz - 8} {nx + 8} 60 {nz + 8} stone", tick=t)
            S.cmd(f"{pre}fill {nx - 8} 61 {nz - 8} {nx + 8} 70 {nz + 8} air", tick=t)
    S.cmd(f"{pre}setblock {nx + 2} 61 {nz} minecraft:{color}_bed[part=foot,facing=east]", tick=9)
    S.cmd(f"{pre}setblock {nx + 3} 61 {nz} minecraft:{color}_bed[part=head,facing=east]", tick=9)
    S.cmd("effect give {bot:%s} resistance 99 3 true" % tag, tick=1)
    S.cmd(f"{pre}tp {{bot:{tag}}} {nx + 0.5} 61 {nz + 0.5}", tick=11)
    S.at(14, lambda T: T.bot(bot).use_item_on(nx + 3, 61, nz, face=1, cursor=(0.5, 0.5, 0.5)))
    S.record(bot, "Health", "Dimension")
    S.watch(bot, None, "block.%d,%d,%d" % (nx + 3, 61, nz), "block.%d,%d,%d" % (nx + 2, 61, nz), "health", mode="final",
            events=("explode", "system_chat", "sound"), event_ignore=("blocks",))


def dimn05_bed_explodes_in_end(S):
    """BLKS-07 / DIMN-05: a red bed used in the End explodes like in the Nether (`bed_rule`): bed cells, Health, the explode packet
    (block list ignored), the bed message and sounds."""
    _bed_explodes(S, "Pf", "end", "red", 18106)


def dimn05_blue_bed_explodes_in_nether(S):
    """BLKS-07: bed colours: a blue bed in the Nether (colour comes from the block, not a block entity field) explodes the same."""
    _bed_explodes(S, "Pg", "nether", "blue", 18107)


def dimn05_black_bed_explodes_in_end(S):
    """BLKS-07: a black bed in the End."""
    _bed_explodes(S, "Ph", "end", "black", 18108)


BOUNDARY_RACE = "D58: command/scheduled-tick race at the exact delay tick: the probe is submitted in real time at the boundary tick, so whether the 10/30-tick spread has run yet flips between runs (r3 identical, r4 one bit)"


def dimn05_lava_flow_delay(S):
    """DIMN-05. The `fast_lava` dimension attribute: a lava source placed on a flat floor spreads to its neighbour after 10
    game ticks in the Nether and after 30 in the overworld. Three probes around the expected tick per dimension (placed at
    tick 12, probed before/at/after the delay: the exact tick the neighbour turns into flowing lava is compared)."""
    S.rules(**{**RULES, "time": 6000})
    S.bot("Pl", -7.5, 0, -7.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz)
    mask_init(S)
    S.cmd(f"{NETHER}setblock {nx} 61 {nz} minecraft:lava", tick=12)
    S.cmd("setblock %d %d %d minecraft:lava" % S.abs(0, 0, 0), tick=12)
    n, o = nx + 1, S.abs(1, 0, 0)
    for i, d in enumerate((9, 10, 11)):
        mask_probe(S, probe(S, i), 12 + d, [(NETHER, f"if block {n} 61 {nz} minecraft:lava")], known=BOUNDARY_RACE if d >= 10 else "")
    for i, d in enumerate((29, 30, 31)):
        mask_probe(S, probe(S, 3 + i), 12 + d, [("", "if block %d %d %d minecraft:lava" % o)], known=BOUNDARY_RACE if d >= 30 else "")


def dimn05_dimension_attribute_probes(S):
    """DIMN-05. Dimension-type rules read with commands on both servers, one bit each: sky light (overworld daylight 15,
    Nether 0, End 0), `time query daytime` success per dimension (clock per dimension type), rain in the overworld vs
    Nether/End (`weather_check`), the dimension predicate, and the build limits of the three dimension types
    (`setblock` just inside / outside min_y..max_y, logical height does not limit blocks: y=200 in the Nether works).
    The bit order is the order of `checks` in the source."""
    S.rules(**{**RULES, "time": 6001})             # private run: `weather rain` is global
    S.bot("Pa", -7.5, 0, -7.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz, half=3)
    S.setup.append(f"{END}forceload add 0 0 15 15")
    mask_init(S)
    S.cmd("weather rain", tick=2)
    sky = 'if predicate {type:"minecraft:location_check",predicate:{light:{light:{min:15}}}}'
    dark = 'if predicate {type:"minecraft:location_check",predicate:{light:{light:{max:0}}}}'
    at_o = "execute positioned %d %d %d run " % S.abs(0, 3, 0)
    at_n = f"execute in minecraft:the_nether positioned {nx} 90 {nz} run "
    at_e = "execute in minecraft:the_end positioned 8 100 8 run "
    rain = 'if predicate {type:"minecraft:weather_check",raining:true}'
    checks = [(at_o, sky), (at_n, dark), (at_e, dark),
              ("", "run time query daytime"), (NETHER, "run time query daytime"), (END, "run time query daytime"),
              (at_o, rain), (at_n, rain), (at_e, rain),
              (NETHER, 'if predicate {type:"minecraft:location_check",predicate:{dimension:"minecraft:the_nether"}}'),
              (END, 'if predicate {type:"minecraft:location_check",predicate:{dimension:"minecraft:the_end"}}'),
              (NETHER, f"run setblock {nx} 200 {nz} minecraft:stone"), (NETHER, f"run setblock {nx} 256 {nz} minecraft:stone"),
              (NETHER, f"run setblock {nx} -1 {nz} minecraft:stone"),
              ("", "run setblock %d 319 %d minecraft:stone" % (S.ox, S.oz)), ("", "run setblock %d 320 %d minecraft:stone" % (S.ox, S.oz)),
              ("", "run setblock %d -64 %d minecraft:stone" % (S.ox, S.oz)), ("", "run setblock %d -65 %d minecraft:stone" % (S.ox, S.oz)),
              (END, "run setblock 8 255 8 minecraft:stone"), (END, "run setblock 8 256 8 minecraft:stone"),
              (END, "run setblock 8 -1 8 minecraft:stone")]
    mask_probe(S, probe(S, 0), 40, checks,
               known="D58: KNOWN_ISSUES round 5 (DIMN-05): bit 0 (sky light 15 in the overworld, tick 40) sits in the rain ramp, where the vanilla console command lands one tick earlier or later from run to run (the cached `skyDarken` is updated at the end of the level tick)")


# ================================================================================================ DIMN-06 respawn points
def dimn06_bed_spawn_set_and_lost(S):
    """DIMN-06. A survival bot sleeps in a bed at night (the bed sets the respawn point: set-spawn message in system_chat,
    spawn packet), is killed and respawns beside the bed (`BedBlock.findStandUpPosition`); the bed is then removed and the
    next death falls back to the world spawn with the `block.minecraft.spawn.not_valid` message and the
    NO_RESPAWN_BLOCK_AVAILABLE game event. Compared every tick: Pos, Health, `respawn` NBT; packets system_chat /
    game_event / respawn / set_default_spawn_position / player_position."""
    S.rules(**{**RULES, "time": 18107})            # private run: `/setworldspawn` is global
    bot = S.bot("Pb", 1.5, 0, 2.5)
    S.block(3, 0, 3, "red_bed[part=foot,facing=south]")
    S.block(3, 0, 4, "red_bed[part=head,facing=south]")
    S.cmd("setworldspawn %d %d %d" % S.abs(6, 0, -6), tick=1)
    X, Y, Z = S.abs(3, 0, 4)
    S.at(3, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 0.5, 0.5)))
    S.cmd("kill {bot:Pb}", tick=8)
    S.at(10, lambda T: T.bot(bot).respawn())
    S.cmd("setblock %d %d %d air" % S.abs(3, 0, 4), tick=14)
    S.cmd("setblock %d %d %d air" % S.abs(3, 0, 3), tick=14)
    S.cmd("kill {bot:Pb}", tick=16)
    S.at(18, lambda T: T.bot(bot).respawn())
    S.record(bot, "Pos", tol=1e-3)
    S.record(bot, "Health", "respawn")
    S.watch(bot, None, events=("system_chat", "game_event", "respawn", "set_default_spawn_position", "player_position"),
            event_ignore=("teleport",),
            event_known=("200.6875", "D60: vanilla 26.3 sends the sleep `player_position` twice in the tick the bot goes to bed (the "
                         "trigger of the second is not identified: not a move packet, not the 20-tick `updateAwaitingTeleport` resend); "
                         "the teleport ids of this scenario are ignored because that second teleport shifts every later id"))


def dimn06_spawnpoint_dimension_and_fallback(S):
    """DIMN-06/07. Bot A gets `/spawnpoint` in the Nether (forced spawn without a block); bot B has none and has
    `/setworldspawn` in the overworld. Both are in the Nether when killed and ask to respawn: A must arrive at its point in
    the Nether, B in the overworld at the world spawn (respawn location fallback across dimensions). Compared: `Dimension`,
    `Pos`, `respawn` NBT, Health every tick; respawn / player_position / set_default_spawn_position / game_event packets
    of both bots."""
    S.rules(**{**RULES, "time": 18106})
    S.near_any = True
    a = S.bot("Sa", 0.5, 0, 0.5)
    b = S.bot("Sb", 3.5, 0, 0.5)
    nx, nz = nether_xz(S, 0.0, 0.0)
    nether_arena(S, nx, nz)
    S.cmd("setworldspawn %d %d %d" % S.abs(6, 0, 6), tick=1)
    S.cmd(f"{NETHER}spawnpoint {{bot:Sa}} {nx + 4} 61 {nz + 4}", tick=10)
    S.cmd(f"{NETHER}tp {{bot:Sa}} {nx + 0.5} 61 {nz + 0.5}", tick=11)
    S.cmd(f"{NETHER}tp {{bot:Sb}} {nx - 3.5} 61 {nz + 0.5}", tick=11)
    S.cmd("kill {bot:Sa}", tick=16)
    S.cmd("kill {bot:Sb}", tick=16)
    S.at(18, lambda T: (T.bot(a).respawn(), T.bot(b).respawn()))
    for h in (a, b):
        S.record(h, "Dimension", "Health")
        S.record(h, "Pos", tol=1e-3)
        S.record(h, "respawn", mode="final")
        S.watch(h, None, events=("respawn", "player_position", "set_default_spawn_position", "game_event"))


def cmd07_rule_allow_entering_nether(S):
    """CMD-07 (`allow_entering_nether_using_portals`, vanilla `ServerLevel.isAllowedToEnterPortal` read by `Entity.teleportToPortalDestination`).
    A survival bot stands in an active overworld portal with the rule off from tick 2: the 80 tick wait runs out (tick ~90), the
    destination is computed (a portal is created in the flat Nether arena) but the bot must stay in the overworld. The rule is switched
    on at tick 100 and the bot must arrive in the Nether once the portal cooldown allows the next attempt. Per tick: `Dimension`,
    `PortalCooldown`, `Pos`, `Rotation`, travel packets, the arrival blocks as a bit mask. The inventory is cleared at tick 1:
    the survival bot joins at the world spawn before it is moved to its lane and can pick up what lies there (vanilla ended
    three runs with 2, 1 and 0 stacks; the scenario itself gives the bot nothing)."""
    S.rules(**{**RULES, "time": 18104})
    S.near_any = True
    bot = S.bot("Pg", 0.5, 0, 0.5)
    S.cmd("clear {bot:Pg}", tick=1)
    nx, nz = nether_xz(S, 0.5)
    nether_arena(S, nx, nz)
    # The arena fills pop the Nether vegetation standing on the replaced floor (warped roots, fungi) as item drops at random
    # offsets on both servers. One lying where the destination portal is created at tick ~90 travels back through it at once
    # (items have no portal wait, and the rule only bars the way into the Nether) and the bot picks it up: Pumpkin ended a
    # run with one `warped_roots`, vanilla earlier runs with 2, 1 and 0 stacks. The drops are removed after both fills.
    for t in (9, 12):
        S.cmd(f"{NETHER}kill @e[type=item]", tick=t)
    S.fill(-1, 0, 4, 2, 4, 4, "obsidian")
    S.fill(0, 1, 4, 1, 3, 4, "nether_portal[axis=x]")
    S.cmd("gamerule allow_entering_nether_using_portals false", tick=2)
    S.cmd("gamerule allow_entering_nether_using_portals true", tick=100)
    S.at(10, lambda T: T.bot(bot).move(*S.abs(0.5, 1.0, 4.5)))
    S.every(11, 139, lambda T: T.bot(bot).move(dx=0.0))
    record_traveller(S, bot)
    S.watch(bot, None, S.blk(0, 1, 4), mode="shift", shift=1, events=TRAVEL)
    mask_init(S)
    mask_probe(S, probe(S, 0), 150, arrival_checks(me(S, bot)))


SCENARIOS = [
    ("dimn01_portal_to_nether", dimn01_portal_to_nether, 135),
    ("dimn01_portal_nether_to_overworld_linked", dimn01_portal_nether_to_overworld_linked, 135),
    ("dimn07_entities_through_portal", dimn07_entities_through_portal, 60),
    ("dimn07_passenger_stack_tp", dimn07_passenger_stack_tp, 30),
    ("dimn07_leash_trade_chain", dimn07_leash_trade_chain, 45),
    ("dimn07_leash_knot", dimn07_leash_knot, 45),
    ("dimn03_end_city_entities", dimn03_end_city_entities, 340),
    ("dimn07_unloaded_destination", dimn07_unloaded_destination, 104),
    ("dimn02_end_portal_activate_and_arrive", dimn02_end_portal_activate_and_arrive, 160),
    ("dimn02_end_exit_portal_return_and_credits", dimn02_end_exit_portal_return_and_credits, 45),
    ("dimn02_dragon_kill_exit_portal_gateway_egg", dimn02_dragon_kill_exit_portal_gateway_egg, 160),
    ("dimn04_respawn_anchor_nether", dimn04_respawn_anchor_nether, 40),
    ("dimn04_bed_explodes_in_nether", dimn04_bed_explodes_in_nether, 30),
    ("dimn05_bed_explodes_in_end", dimn05_bed_explodes_in_end, 30),
    ("dimn05_blue_bed_explodes_in_nether", dimn05_blue_bed_explodes_in_nether, 30),
    ("dimn05_black_bed_explodes_in_end", dimn05_black_bed_explodes_in_end, 30),
    ("dimn05_lava_flow_delay", dimn05_lava_flow_delay, 48),
    ("dimn05_dimension_attribute_probes", dimn05_dimension_attribute_probes, 45),
    ("dimn06_bed_spawn_set_and_lost", dimn06_bed_spawn_set_and_lost, 26),
    ("dimn06_spawnpoint_dimension_and_fallback", dimn06_spawnpoint_dimension_and_fallback, 26),
    ("cmd07_rule_allow_entering_nether", cmd07_rule_allow_entering_nether, 155),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
