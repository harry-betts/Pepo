"""Live L1 extra headline scenarios 4 (vanilla vs Pumpkin, bot): monument guardian spawn override (MOB-17d), dragon
respawn from four crystals (MOB-12d), `item_durability_changed` advancement (ITMS-11f), dispenser equipping an elytra
(ITMS-11g). Same DSL as live_l1_extra*.py (`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario");
`LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`.

Written without being run: the coordinator debugs. New live_lib hooks used here: `S.near_any = True` (every entity the bot
sees gets a `<type>#<n>` label, needed when the bot is far from the scenario origin or in another dimension) and the
module-level `DATAPACKS = {pack name: {relative path: text}}` (written into both worlds before the servers start).
Unverified guesses are listed in each docstring."""
import json
import os
import re
import struct
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402

NAME = "live_l1_extra4"
AREA = "L1 extra live headline scenarios 4: monument guardians, dragon respawn, durability advancement, dispenser elytra"

NIGHT = 18000
P = "PersistenceRequired:1b"
NOAI = "NoAI:1b," + P


def _dash(h):
    u = h.uuid
    return f"{u[0:8]}-{u[8:12]}-{u[12:16]}-{u[16:20]}-{u[20:32]}"


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


# ------------------------------------------------------------------------------------------------ MOB-17d
def mob17d_monument_guardians(S):
    """MOB-17d, STRU-13. The live worlds are normal-type worlds of seed 12345 with generate-structures on (vanilla_world.Server
    defaults), so both servers hold the same ocean monument. At tick 1 `/locate structure minecraft:monument` runs on the
    side's console; the vanilla run stores the coordinates in `worlds/mob17d_monument.json` and the Pumpkin run reuses
    them (it notes its own locate answer, so a locate difference is visible in the notes), then a creative bot (counts as
    a player for spawning, cannot be hurt) is teleported into the monument's middle (y 50) and waits 3200 ticks at night
    with monsters on. The monument's whole bounding box has a monster override (guardians), so the first `guardian#1`
    appears for the bot: presence `ever` is compared (spawning is random).
    Unverified: the locate answer format `[x, ~, z]`; the interior y 50 is inside the 39..61 box (the bot may stand in
    prismarine, harmless in creative); both worlds must generate the monument chunks identically (worldgen is a separate row)."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=True, spawn_monsters=True)
    S.near_any = True
    bot = S.bot("Mg", 0.5, 0, 0.5, gamemode="creative")
    name = _name(S, bot)

    def go(T):
        d = T.run.d
        f = Path(d.root).parent / "mob17d_monument.json"
        lines = d.feedback("locate structure minecraft:monument")
        T.run.notes.append(f"{d.side} locate monument: {lines}")
        m = re.search(r"\[(-?\d+), (?:~|-?\d+), (-?\d+)\]", " ".join(lines))
        mine = (int(m.group(1)), int(m.group(2))) if m else None
        if d.side == "vanilla":
            if mine:
                f.write_text(json.dumps({"x": mine[0], "z": mine[1]}))
            pos = mine
        else:
            pos = mine
            if f.exists():
                j = json.loads(f.read_text())
                pos = (j["x"], j["z"])
        if pos is None:
            T.run.notes.append("monument not located: bot stays at the scenario origin")
            return
        T.cmd("tp {bot:%s} %d 50.0 %d" % (name, pos[0], pos[1]))

    S.at(1, go)
    S.watch(bot, "guardian#1", "present", mode="ever")


# ------------------------------------------------------------------------------------------------ STRU-13
# What fills the Nether's monster cap around a fortress besides its own blazes and wither skeletons
NETHER_FILLERS = ("zombified_piglin", "piglin", "magma_cube", "skeleton", "ghast", "enderman", "strider", "hoglin")


def _structure_spawn(S, label, struct, dim, y, mob, cache, cull=(), cull_until=0):
    """Common body of the STRU-13 scenarios: `/locate structure <struct>` (in `dim`) on each side's console at tick 1; the vanilla run
    stores the answer in `worlds/<cache>.json` and the Pumpkin run reuses it (its own answer is noted); a creative bot (a player for
    spawning, cannot be hurt) is teleported there at height `y` and waits at night with monsters on; the first `<mob>#1` is compared
    (`present ever`: the spawn itself is random, the structure's spawn override decides whether it can happen at all).
    `cull`: entity types killed around the bot every 40 ticks up to `cull_until`. Without it the surrounding biome's own mobs fill
    the monster cap within the first seconds and spawning stops, so whether one of the few early attempts drew the override's mob
    was chance (fortress blazes: vanilla False / Pumpkin True in one pair of runs, the reverse in the next). With the cap kept
    free every tick has spawn attempts and the override's mob comes with near certainty on a server that has the override."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=True, spawn_monsters=True)
    S.near_any = True
    bot = S.bot(label, 0.5, 0, 0.5, gamemode="creative")
    name = _name(S, bot)

    def go(T):
        d = T.run.d
        f = Path(d.root).parent / f"{cache}.json"
        lines = d.feedback(f"execute in minecraft:{dim} run locate structure minecraft:{struct}")
        T.run.notes.append(f"{d.side} locate {struct}: {lines}")
        m = re.search(r"\[(-?\d+), (?:~|-?\d+), (-?\d+)\]", " ".join(lines))
        pos = (int(m.group(1)), int(m.group(2))) if m else None
        if d.side == "vanilla":
            if pos:
                f.write_text(json.dumps({"x": pos[0], "z": pos[1]}))
        elif f.exists():
            j = json.loads(f.read_text())
            pos = (j["x"], j["z"])
        if pos is None:
            T.run.notes.append(f"{struct} not located: bot stays at the scenario origin")
            return
        T.cmd("execute in minecraft:%s run tp {bot:%s} %d %d.0 %d" % (dim, name, pos[0], y, pos[1]))

    S.at(1, go)
    if cull:
        def sweep(T):
            for t in cull:
                T.cmd("execute at {bot:%s} run kill @e[type=minecraft:%s,distance=..160]" % (name, t))
        S.every(60, cull_until, sweep, step=40)
    S.watch(bot, f"{mob}#1", "present", mode="ever")


def stru13_outpost_pillagers(S):
    """STRU-13. Pillager outpost spawn override: a bot above the outpost found by `/locate` (seed 12345) at night sees pillagers
    spawn (the structure's whole box has a monster override of pillagers; elsewhere they only come with patrols and raids)."""
    _structure_spawn(S, "Op", "pillager_outpost", "overworld", 100, "pillager", "stru13_outpost")


def stru13_fortress_blazes(S):
    """STRU-13. Nether fortress spawn override: a bot in the Nether above the fortress found by `/locate` sees blazes spawn on its
    pieces (nether wastes have no blaze spawns of their own, the fortress piece override supplies them). The other Nether mobs
    are culled every 40 ticks so the monster cap never ends the spawning (see `_structure_spawn`)."""
    _structure_spawn(S, "Fb", "fortress", "the_nether", 80, "blaze", "stru13_fortress", cull=NETHER_FILLERS, cull_until=2400)


# ------------------------------------------------------------------------------------------------ MOB-12d
def mob12d_dragon_respawn_crystals(S):
    """MOB-12d. A creative bot goes to the end (`execute in minecraft:the_end run tp`); the fight starts and the first dragon
    appears (`ender_dragon#1`). At tick 100 the exit portal's central bedrock column is probed with
    `execute if block 0 y 0 bedrock` (y 55..119; the highest hit is the column top, portal block py = top - 3).
    At 110 the dragon is `kill`ed: vanilla `EnderDragon.kill` calls `fight.setDragonKilled`, which sets `dragonKilled`,
    spawns the active exit portal and (first kill only) places a dragon egg on the heightmap pos above the column, i.e. at
    py+4, directly on top of the column's top bedrock.
    What vanilla requires (EnderDragonFight.tryRespawn, EndCrystalItem.useOn, jar 26.3):
    (1) `EndCrystalItem.useOn` only proceeds when the clicked block is obsidian or bedrock AND the block above it is EMPTY
    (`isEmptyBlock`) and no entity overlaps the 1x2x1 space above; the crystal is then spawned at the block above and
    `level.getDragonFight().tryRespawn()` is called. The earlier version of this scenario clicked the column top while the
    dragon egg sat on it, so useOn returned FAIL (no crystal, no tryRespawn). Fix: the egg at (0, top+1, 0) is removed first.
    (2) `tryRespawn` needs `dragonKilled` (true after the kill) and `respawnStage == null`, and finds the exit portal by the
    7x7x5 bedrock `exitPortalPattern`; the match origin (3,3,3) is the portal-layer centre `portalLocation` (py).
    (3) For each of the 4 horizontal directions it needs at least one EndCrystal whose bounding box intersects the block at
    `portalLocation.above(1).relative(dir, 3)`, i.e. (+-3, py+1, 0) and (0, py+1, +-3): the four spots on the ring around the
    portal, NOT on the pillar. The 4th crystal (the one placed by the bot on the column top at py+4) only serves as trigger;
    the other 3 are summoned here at py+1 and the 4th ring crystal is summoned too (all four ring spots are required, the
    placed crystal is the trigger, as in the wiki's recipe where the player places the 4th and the scan then finds all
    four ring crystals; here the ring crystals are summoned by command, which vanilla treats identically).
    Then `respawnDragon` starts the ritual (stage START, replaces portal/bedrock by end stone, respawns the pillar crystals)
    and ~600+ ticks later `ender_dragon#2` is created. Compared: presence `ever` of `ender_dragon#1` and `ender_dragon#2`.
    Run length 1500 ticks. Crystal beams are not compared. The fight only ticks while the bot is in the End."""
    S.rules(difficulty="normal", time=6000)
    S.near_any = True
    bot = S.bot("Dr", 0.5, 0, 0.5, gamemode="creative")
    name = _name(S, bot)
    E = "execute in minecraft:the_end run "
    S.cmd(E + "tp {bot:%s} 0.5 80 24.5" % name, tick=1)

    def probe(T):
        cmds = [E + f"execute if block 0 {y} 0 minecraft:bedrock" for y in range(55, 120)]
        res = T.run.d.feedback_many(cmds)
        ys = [y for y, lines in zip(range(55, 120), res) if any("passed" in l.lower() for l in lines)]
        T.run.ytop = max(ys) if ys else None
        T.run.notes.append(f"{T.run.d.side}: end pillar bedrock ys {ys}")

    S.at(100, probe)
    S.cmd(E + "kill @e[type=minecraft:ender_dragon]", tick=110)

    def crystals(T):
        y = getattr(T.run, "ytop", None)
        if y is None:
            return
        # the dragon egg (placed by the first kill) blocks EndCrystalItem.useOn: clear the block above the column top
        T.cmd(E + "setblock 0 %d 0 minecraft:air" % (y + 1))
        # ring crystals: portalLocation (py = top - 3) .above(1) .relative(dir, 3)
        for dx, dz in ((3, 0), (-3, 0), (0, 3), (0, -3)):
            T.cmd(E + "summon end_crystal %s %d %s {ShowBottom:0b}" % (dx + 0.5, y - 2, dz + 0.5))
        T.cmd(E + "tp {bot:%s} 0.5 %s 2.5" % (name, y + 2.5))
        T.cmd("item replace entity {bot:%s} hotbar.0 with minecraft:end_crystal" % name)

    def place(T):
        y = getattr(T.run, "ytop", None)
        if y is None:
            return
        T.bot(bot).hotbar(0)
        T.bot(bot).use_item_on(0, y, 0, 1)

    S.at(300, crystals)
    S.at(306, place)
    S.watch(bot, "ender_dragon#1", "present", mode="ever")
    S.watch(bot, "ender_dragon#2", "present", mode="ever")


# ------------------------------------------------------------------------------------------------ ITMS-11f
DATAPACKS = {
    "itms11f_pack": {
        "pack.mcmeta": json.dumps({"pack": {"description": "itms11f", "min_format": 121, "max_format": 121}}),
        # durability = max damage - new damage (239 after one use of a damage-10 iron pickaxe: 250 max)
        "data/parity/advancement/dur_value.json": json.dumps({
            "display": {"icon": {"id": "minecraft:iron_pickaxe"}, "title": "Dur Value", "description": "durability",
                        "background": "minecraft:gui/advancements/backgrounds/stone", "announce_to_chat": True, "show_toast": False, "hidden": False},
            "criteria": {"t": {"trigger": "minecraft:item_durability_changed", "conditions": {
                "item": {"items": "minecraft:iron_pickaxe"}, "durability": {"max": 240}}}}}),
        # vanilla delta = old damage - new damage, i.e. negative when the item is damaged
        "data/parity/advancement/dur_delta_neg.json": json.dumps({
            "display": {"icon": {"id": "minecraft:iron_pickaxe"}, "title": "Dur Delta Neg", "description": "delta",
                        "background": "minecraft:gui/advancements/backgrounds/stone", "announce_to_chat": True, "show_toast": False, "hidden": False},
            "criteria": {"t": {"trigger": "minecraft:item_durability_changed", "conditions": {
                "item": {"items": "minecraft:iron_pickaxe"}, "delta": {"max": -1}}}}}),
        "data/parity/advancement/dur_delta_pos.json": json.dumps({
            "display": {"icon": {"id": "minecraft:iron_pickaxe"}, "title": "Dur Delta Pos", "description": "delta",
                        "background": "minecraft:gui/advancements/backgrounds/stone", "announce_to_chat": True, "show_toast": False, "hidden": False},
            "criteria": {"t": {"trigger": "minecraft:item_durability_changed", "conditions": {
                "item": {"items": "minecraft:iron_pickaxe"}, "delta": {"min": 1}}}}}),
        "data/parity/advancement/dur_wrong_item.json": json.dumps({
            "display": {"icon": {"id": "minecraft:diamond_pickaxe"}, "title": "Dur Wrong Item", "description": "item",
                        "background": "minecraft:gui/advancements/backgrounds/stone", "announce_to_chat": True, "show_toast": False, "hidden": False},
            "criteria": {"t": {"trigger": "minecraft:item_durability_changed", "conditions": {
                "item": {"items": "minecraft:diamond_pickaxe"}}}}}),
    },
}


def itms11f_item_durability_advancement(S):
    """ITMS-11f. A data pack (module `DATAPACKS`, identical on both servers) defines four announce-to-chat advancements on the
    `minecraft:item_durability_changed` trigger: iron pickaxe with durability <= 240, iron pickaxe with delta <= -1, with
    delta >= 1 (which of the two delta advancements fires shows the sign convention) and a diamond pickaxe one that must
    not fire. A haste-4 efficiency-V iron pickaxe at damage 10 breaks one stone block (instant mining) so its damage goes
    10 -> 11 (durability 239). The announcements arrive as `system_chat` packets (compared per tick, 2 ticks of shift);
    the pickaxe's final slot and the stone block are compared too. Unverified: the `item_durability_changed` condition
    names `item`/`durability`/`delta` as parsed by Pumpkin's predicate.rs, and that the pack is auto-enabled."""
    # no block drops: the cobblestone's flight and pick-up tick are random (D1) and would add the `mine_stone` advancement and a second
    # inventory entry on a run-dependent side
    S.rules(difficulty="normal", time=6000, block_drops=False)
    bot = S.bot("Id", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Id} minecraft:haste 999 4 true", tick=1)
    S.cmd("item replace entity {bot:Id} hotbar.0 with iron_pickaxe[damage=10,enchantments={efficiency:5}]", tick=1)
    X, Y, Z = S.abs(0, 0, 1)
    S.cmd(f"setblock {X} {Y} {Z} stone", tick=3)
    S.at(4, lambda T: T.bot(bot).hotbar(0))
    S.at(6, lambda T: T.bot(bot).dig(X, Y, Z, 1, 0))
    S.at(13, lambda T: T.bot(bot).dig(X, Y, Z, 1, 2))
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.36", S.blk(0, 0, 1), mode="final", events=("system_chat",), event_shift=2)


# ------------------------------------------------------------------------------------------------ MOB-14e / MOB-14f
def mob14e_sculk_catalyst_kill(S):
    """MOB-14e. A sculk catalyst next to a helmeted NoAI zombie (no sunburn): `/kill` of the zombie at tick 6 makes the
    catalyst bloom (`bloom=true` at the kill tick, back to false 8 ticks later), plays the bloom sound and starts sculk
    cursors worth the zombie's experience (5). Compared: the catalyst's block state every tick (shift 1), the sound/game
    events near it, and the number of sculk blocks within 5 blocks after 120 ticks (the cursor walk draws from the level
    random: known, only presence/headline is exact)."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Sk", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    S.fill(-8, -1, -8, 8, -1, 8, "stone")
    S.block(0, 0, 3, "sculk_catalyst")
    z = S.summon("zombie", 1.5, 0, 3.5, f"{NOAI},equipment:{{head:{{id:\"minecraft:stone\",count:1}}}}", tick=0)
    S.cmd(f"kill {_dash(z)}", tick=6)
    S.watch(bot, None, S.blk(0, 0, 3), mode="shift", shift=1, events=("sound",), event_shift=1, event_ignore=("pitch", "seed", "pos"),
            event_known=("block.sculk.spread", "D1: the number of cursor steps that spread sculk (a step per 2 ticks, up to ~10 steps) draws from the level random: vanilla itself varies between runs (14 to 18 sounds)"))
    P = S.summon("zombie", 5.5, 0, -5.5, f"{NOAI},Health:100f", tick=0)
    S.cmd("execute positioned {x0} {y0} {z0} run execute store result entity %s AbsorptionAmount float 1 "
          "run fill ~-5 ~-1 ~-2 ~5 ~2 ~8 minecraft:air replace minecraft:sculk" % _dash(P), tick=120)
    S.record(P, "AbsorptionAmount", mode="final", tol=1e9,
             known="D1: the sculk cursor walk (`SculkSpreader.updateCursors`) draws from the level random: the count of sculk blocks differs per run, tolerance covers presence only")


def mob14f_sculk_veins(S):
    """MOB-14f. Sculk veins (multiface block): the bot places sculk veins on the top of a stone block and on its east side
    (each a different face state of a different cell), then a vein onto the first vein's cell from another face, adding a
    face to the same block; the supporting stone is then removed (`/setblock air`) and the veins that lost their only face
    disappear while a multi-face vein keeps its supported face. Block states of the five cells every tick (shift 1) and the
    bot's inventory count."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Sv", 0.5, 0, 0.5, yaw=0)
    S.fill(-8, -1, -2, 8, -1, 8, "stone")
    S.block(0, 0, 3, "stone")
    S.block(3, 0, 3, "stone")
    S.cmd("item replace entity {bot:Sv} hotbar.0 with sculk_vein 16", tick=1)
    X, Y, Z = S.abs(0, 0, 3)
    S.at(3, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5)))
    S.at(4, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 1.0, 0.5)))      # top of the stone -> vein at (0,1,3)
    S.at(6, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=5, cursor=(1.0, 0.5, 0.5)))      # east side -> vein at (1,0,3)
    S.at(8, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 1.0, 0.5)))      # same cell again: adds nothing / refuses
    X2, Y2, Z2 = S.abs(3, 0, 3)
    S.at(10, lambda T: T.bot(bot).use_item_on(X2, Y2, Z2, face=1, cursor=(0.5, 1.0, 0.5)))  # second stone top
    S.at(12, lambda T: T.bot(bot).use_item_on(X2, Y2, Z2, face=3, cursor=(0.5, 0.5, 1.0)))  # south side of the second stone
    S.cmd("setblock %d %d %d air" % S.abs(0, 0, 3), tick=16)
    cells = [S.blk(0, 1, 3), S.blk(1, 0, 3), S.blk(3, 1, 3), S.blk(3, 0, 4), S.blk(0, 0, 3)]
    S.watch(bot, None, *cells, "slot.36", mode="shift", shift=1)
    S.record(bot, "Inventory", mode="final")


# ------------------------------------------------------------------------------------------------ ITMS-11g
def itms11g_dispenser_elytra(S):
    """ITMS-11g. Four dispensers facing east, each holding one elytra, are powered by a redstone block placed at tick 3, in
    front of (1) an armor stand, (2) a NoAI zombie, (3) the bot (empty chest slot) and (4) a NoAI zombie already wearing an
    iron chestplate. The equip behaviour puts the elytra in the chest slot of 1-3 (final `equipment`/`Inventory` and the
    client-visible `equipment.chest` / `slot.6`), while 4 cannot take it so the dispenser spits an item (`item#1` presence)."""
    S.rules(difficulty="normal", time=NIGHT)
    zs = (-6, -2, 2, 6)
    bot = S.bot("De", 1.5, 0, 2.5, yaw=-90)
    stand = S.summon("armor_stand", 1.5, 0, -5.5)
    z1 = S.summon("zombie", 1.5, 0, -1.5, NOAI)
    z2 = S.summon("zombie", 1.5, 0, 6.5, NOAI + ',equipment:{chest:{id:"minecraft:iron_chestplate",count:1}}')
    for z in zs:
        S.block(0, 0, z, 'dispenser[facing=east]{Items:[{Slot:0b,id:"minecraft:elytra",count:1}]}')
        X, Y, Zz = S.abs(-1, 0, z)
        S.cmd(f"setblock {X} {Y} {Zz} redstone_block", tick=3)
    S.record(stand, "equipment", mode="final")
    S.record(z1, "equipment", mode="final")
    S.record(z2, "equipment", mode="final")
    S.record(bot, "Inventory", "equipment", mode="final")
    S.watch(bot, stand, "equipment.chest", mode="final")
    S.watch(bot, z1, "equipment.chest", mode="final")
    S.watch(bot, z2, "equipment.chest", mode="final")
    S.watch(bot, None, "slot.6", mode="final", events=("sound",), event_ignore=("pitch", "seed"), event_shift=1)
    S.watch(bot, "item#1", "present", mode="ever")

# ------------------------------------------------------------------------------------------------ MOB-14e / MOB-14f statistics (B105)
SPREAD_SITES = [(-20, -15), (0, -15), (20, -15), (-20, 15), (0, 15), (20, 15)]
SPREAD_ZOMBIES = 3
SPREAD_TICKS = 160
_SPREAD_PROBES = {}


def mob14ef_sculk_spread_statistics(S):
    """MOB-14e / MOB-14f (B105, statistical, D1 / D182). Six independent sites (20 blocks apart on a stone floor): a sculk catalyst with three helmeted
    NoAI zombies around it, all killed at tick 6, so each catalyst blooms three times (3 x 5 charge) and its cursors random-walk for 160 ticks
    (`SculkSpreader.updateCursors`, a step every 2 ticks, level random). The cursor walk is a random draw on both servers (vanilla itself varies
    between runs), so the number of `sculk` and of `sculk_vein` blocks within 8 blocks of every catalyst is stored into a probe zombie's
    `AbsorptionAmount` per site (`/fill .. replace` count) and `check_traces` compares the SUMS over the six sites with a tolerance
    (`SPREAD_TOL`, default +-40 percent of the vanilla sum) and checks the structure: at least one sculk block per site on both servers, a sculk
    charge never spreads further than the catalyst range. D1: random outcomes accepted."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-48, -40, 48, 40)
    S.bot("Ss", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.fill(-40, -1, -30, 40, -1, 30, "stone")
    probes = []
    for i, (sx, sz) in enumerate(SPREAD_SITES):
        S.block(sx, 0, sz, "sculk_catalyst")
        zs = []
        for k in range(SPREAD_ZOMBIES):
            z = S.summon("zombie", sx + 1.5 + (k % 2) * 0.0, 0, sz + 0.5 + k - 1, f"{NOAI},equipment:{{head:{{id:\"minecraft:stone\",count:1}}}}", tick=0)
            zs.append(z)
        for z in zs:
            S.cmd(f"kill {_dash(z)}", tick=6)
        pc = S.summon("zombie", sx + 0.5, 0, sz - 2.5, f"{NOAI},Health:100f", tick=0)
        pv = S.summon("zombie", sx + 0.5, 0, sz - 3.5, f"{NOAI},Health:100f", tick=0)
        a, b = S.abs(sx - 8, -2, sz - 8), S.abs(sx + 8, 3, sz + 8)
        for probe, kind in ((pc, "sculk"), (pv, "sculk_vein")):
            S.cmd("execute store result entity %s AbsorptionAmount float 1 run fill %d %d %d %d %d %d minecraft:air replace minecraft:%s"
                  % ((_dash(probe),) + a + b + (kind,)), tick=SPREAD_TICKS - 2)
            S.record(probe, "AbsorptionAmount", mode="final", tol=1e9, known="D1: sculk cursor walk draws from the level random (D182), only the SUM over the sites is compared (check_traces)")
        probes.append((pc, pv))
    _SPREAD_PROBES["mob14ef_sculk_spread_statistics"] = probes


def _final_value(trace, ticks, label):
    for t in range(ticks, -1, -1):
        row = trace.get(t, {})
        if (label, "AbsorptionAmount") in row:
            v = row[(label, "AbsorptionAmount")]
            if isinstance(v, str) and v.startswith("f:"):          # recorded floats are `f:<8 hex digits>` (big-endian IEEE single)
                return struct.unpack(">f", bytes.fromhex(v[2:10]))[0]
            return float(v)
    return None


def check_traces(group, V, P_):
    out = []
    for s in group:
        probes = _SPREAD_PROBES.get(s.name)
        if not probes:
            continue
        tol = float(os.environ.get("SPREAD_TOL", "0.4"))
        sums = {}
        for side, SD in (("vanilla", V), ("pumpkin", P_)):
            per = []
            for pc, pv in probes:
                per.append((_final_value(SD["trace"], s.ticks, pc.label), _final_value(SD["trace"], s.ticks, pv.label)))
            sums[side] = per
            print(f"    {side} per-site (sculk, sculk_vein) within 8 blocks of each catalyst: {per}")
        for idx, kind in ((0, "sculk"), (1, "sculk_vein")):
            tv = sum(x[idx] or 0 for x in sums["vanilla"])
            tp = sum(x[idx] or 0 for x in sums["pumpkin"])
            print(f"    {kind} sums over {len(probes)} sites: vanilla {tv:.0f}, pumpkin {tp:.0f} (ratio {tp / tv if tv else float('nan'):.2f})")
            if tv < 6:
                out.append(f"{s.name}: vanilla produced only {tv} {kind} blocks over the sites (fixture failed?)")
            elif abs(tp - tv) > tol * tv:
                out.append(f"{s.name}: {kind} sums differ by more than {tol * 100:.0f} percent: vanilla {tv:.0f}, pumpkin {tp:.0f}")
        for side in ("vanilla", "pumpkin"):
            empty = [i for i, x in enumerate(sums[side]) if not x[0]]
            if empty:
                out.append(f"{s.name}: {side} sites {empty} grew no sculk at all")
    return out


SCENARIOS = [
    ("mob17d_monument_guardians", mob17d_monument_guardians, 3200),
    ("stru13_outpost_pillagers", stru13_outpost_pillagers, 2400),
    ("stru13_fortress_blazes", stru13_fortress_blazes, 2400),
    ("mob12d_dragon_respawn_crystals", mob12d_dragon_respawn_crystals, int(os.environ.get("MOB12D_TICKS", "1500"))),
    ("itms11f_item_durability_advancement", itms11f_item_durability_advancement, 30),
    ("itms11g_dispenser_elytra", itms11g_dispenser_elytra, 25),
    ("mob14e_sculk_catalyst_kill", mob14e_sculk_catalyst_kill, 130),
    ("mob14f_sculk_veins", mob14f_sculk_veins, 30),
    ("mob14ef_sculk_spread_statistics", mob14ef_sculk_spread_statistics, SPREAD_TICKS),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
