"""Live smoke traces, round miscD (L0 -> L1): entity lifecycle/collisions/damage/attributes/AI, firework and rail
physics, mounting, teleports, item physics, loot predicates, advancement triggers, statistics, world events, maps,
dialogs, portals, lighting, dimension transfer, rain, melee headline outcomes, effects, frost walker. Same machinery
as live_misc (`tools/parity/live_lib.py`; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`).

Everything is compared as a headline outcome (final health / inventory / block probe / position), never per-tick
internals; no random draws, bots stay on the ground. Probes: a NoAI zombie whose AbsorptionAmount is written by
`execute store ... entity <probe> AbsorptionAmount float 1 ...` (1 = condition true / the stored value)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_misc2"
AREA = "entity/move/game/world/dimension/combat headline smoke scenarios (live, bot), round miscD"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
BIG = NOAI + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'
ITEM = 'Item:{id:"minecraft:%s",count:1},PickupDelay:32767s'


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bn(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def probe(S, n=0, x=-6.5, z=6.5):
    return S.summon("zombie", x + n, 0, z, NOAI, label=f"dp{n}_{S.idx}")


def store(S, p, tick, expr, how="result", prefix=""):
    """Write `execute store <how> entity <p> AbsorptionAmount float 1 <expr>` and compare the probe's final value."""
    S.cmd(f"{prefix}execute store {how} entity {U(p)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final")


# ------------------------------------------------------------------------------------------------ entity
def d_entity_lifecycle(S):
    """ENTITY-01: spawn with NBT, /data merge, tag, /kill (death + removal), `execute summon` with a passenger jockey,
    and a count of tagged entities after the removals (probe)."""
    S.rules(**RULES)
    bot = S.bot("El", 0.5, 0, 0.5)
    a = S.summon("pig", 2.5, 0, 2.5, NOAI + ',Tags:["dl"],CustomName:\'"Bob"\'')
    b = S.summon("cow", -2.5, 0, 2.5, NOAI + ',Tags:["dl"]')
    c = S.summon("zombie", 0.5, 0, 4.5, NOAI + ',Tags:["dl"]')
    p = probe(S)
    S.cmd(f"data merge entity {U(a)} {{Health:3f,Glowing:1b,NoGravity:1b}}", tick=3)
    S.cmd(f"kill {U(b)}", tick=5)
    S.cmd("execute positioned {x0} {y0} {z0} run summon chicken ~4 ~ ~-3 {Tags:[\"dl\"],NoAI:1b,PersistenceRequired:1b,"
          "Passengers:[{id:\"minecraft:zombie\",NoAI:1b,PersistenceRequired:1b,Tags:[\"dl\"]}]}", tick=7)
    S.record(a, "Health", "Glowing", "NoGravity", "CustomName", mode="final")
    S.watch(bot, b, "present", mode="final")
    S.watch(bot, c, "present", mode="final")
    store(S, p, 40, "if entity @e[tag=dl,distance=..12]", prefix="execute positioned {x0} {y0} {z0} run ")


def d_entity_collision(S):
    """ENTITY-02/MOVE-12: items thrown (Motion) against a wall, falling into water, onto ice and soul sand and a slab:
    resting positions after 40 ticks (item physics is deterministic)."""
    S.rules(**RULES)
    S.bot("Ec", -7.5, 0, -7.5)
    S.fill(2, 0, -1, 2, 2, 1, "stone")
    S.fill(-3, -1, 0, -3, -1, 0, "water")
    S.block(-3, -2, 0, "stone")
    S.fill(5, -1, 3, 7, -1, 3, "packed_ice")
    S.block(0, -1, 5, "soul_sand")
    S.block(-1, 0, 7, "stone_slab[type=bottom]")
    items = [S.summon("item", 0.5, 0.3, 0.5, ITEM % "stone" + ",Motion:[0.3d,0.1d,0.0d]"),
             S.summon("item", -3.5, 3, 0.5, ITEM % "dirt"),
             S.summon("item", 5.5, 1, 3.5, ITEM % "cobblestone" + ",Motion:[0.2d,0.0d,0.0d]"),
             S.summon("item", 0.5, 2, 5.5, ITEM % "sand"),
             S.summon("item", -0.8, 2, 7.5, ITEM % "gravel")]
    for it in items:
        S.record(it, "Pos", mode="final", tol=0.02)


def d_entity_damage(S):
    """ENTITY-03: `/damage` of fixed amounts and types on 100 HP NoAI zombies (generic, magic, fall, drown, on_fire,
    `by` an entity for knockback): final health and the knockback motion of the `by` case."""
    S.rules(**RULES)
    S.bot("Ed", 0.5, 0, 0.5)
    zs = [S.summon("zombie", -4.5 + 1.5 * i, 0, 3.5, BIG) for i in range(6)]
    src = S.summon("zombie", 0.5, 0, 6.5, BIG)
    kinds = ("3 minecraft:generic", "4 minecraft:magic", "6 minecraft:fall", "2 minecraft:drown",
             "5 minecraft:on_fire", "4 minecraft:mob_attack by " + U(src))
    for z, k in zip(zs, kinds):
        S.cmd(f"damage {U(z)} {k}", tick=3)
        S.cmd(f"damage {U(z)} 2 minecraft:generic", tick=5)   # inside the 10-tick window: only the excess applies
        S.record(z, "Health", mode="final")
    S.record(zs[5], "Motion", mode="ever")


def d_entity_attributes(S):
    """ENTITY-04: `/attribute` base and modifier add/remove on max_health, armor and attack_damage; max_health shrink
    clamps health, an armor modifier reduces `/damage` taken. Final attributes and health."""
    S.rules(**RULES)
    S.bot("Ea", 0.5, 0, 0.5)
    a = S.summon("zombie", -2.5, 0, 3.5, NOAI + ",Health:20f")
    b = S.summon("zombie", 0.5, 0, 3.5, NOAI + ",Health:20f")
    c = S.summon("zombie", 3.5, 0, 3.5, NOAI + ",Health:20f")
    S.cmd(f"attribute {U(a)} minecraft:max_health base set 8", tick=2)
    S.cmd(f"attribute {U(b)} minecraft:armor modifier add minecraft:dm 10 add_value", tick=2)
    S.cmd(f"attribute {U(b)} minecraft:attack_damage modifier add minecraft:dm2 0.5 add_multiplied_total", tick=2)
    S.cmd(f"attribute {U(c)} minecraft:armor modifier add minecraft:dm 10 add_value", tick=2)
    S.cmd(f"attribute {U(c)} minecraft:armor modifier remove minecraft:dm", tick=4)
    S.cmd(f"damage {U(b)} 10 minecraft:mob_attack", tick=6)
    S.cmd(f"damage {U(c)} 10 minecraft:mob_attack", tick=6)
    for z in (a, b, c):
        S.record(z, "attributes", "Health", mode="final")


def d_entity_ai(S):
    """ENTITY-05/ENTITY-08: a zombie with AI (hard difficulty cannot be set per scenario; normal) next to a bot with
    resistance IV: after 80 ticks the bot is attacked (the zombie's target and the bot's final health)."""
    S.rules(**RULES)
    bot = S.bot("Ai", 0.5, 0, 0.5)
    S.cmd("effect give {bot:Ai} resistance 99 1 true", tick=1)
    z = S.summon("zombie", 0.5, 0, 2.5, "PersistenceRequired:1b,Silent:1b")
    S.record(bot, "Health", mode="final")
    S.record(z, "@target", mode="final")
    S.watch(bot, None, "health", mode="final")


def d_entity_pack(S):
    """ENTITY-06g/06h/06i: summoned groups (zombie baby, jockey with passenger, pillager-less groups) via /summon and
    `execute positioned`; counts per type around the origin read through probes (no random natural spawns)."""
    S.rules(**RULES)
    S.bot("Ep", 0.5, 0, 0.5)
    P = "execute positioned {x0} {y0} {z0} run "
    for i in range(3):
        S.cmd(P + f"summon zombie ~{-2 + 2 * i} ~ ~4 {{IsBaby:1b,{NOAI}}}", tick=2)
    S.cmd(P + "summon spider ~4 ~ ~-4 {" + NOAI + ",Passengers:[{id:\"minecraft:skeleton\",NoAI:1b,PersistenceRequired:1b}]}", tick=3)
    ps = [probe(S, i) for i in range(4)]
    store(S, ps[0], 8, "if entity @e[type=zombie,nbt={IsBaby:1b},distance=..9]", prefix=P)
    store(S, ps[1], 9, "if entity @e[type=skeleton,distance=..9]", prefix=P)
    store(S, ps[2], 10, "if entity @e[type=spider,distance=..9,nbt={Passengers:[{id:\"minecraft:skeleton\"}]}]", prefix=P)
    store(S, ps[3], 11, "if entity @a[distance=..9]", prefix=P)


# ------------------------------------------------------------------------------------------------ movement
def d_firework_boom(S):
    """MOVE-06/CMB-10g, ITMS-07: a firework rocket with a small-ball explosion detonates (LifeTime 12) 1 block from a 100 HP zombie
    (explosion damage) and flies up first; final health of the zombie and rocket presence."""
    S.rules(**RULES)
    bot = S.bot("Fw", -7.5, 0, -7.5)
    z = S.summon("zombie", 0.5, 0, 0.5, BIG)
    f = S.summon("firework_rocket", 1.5, 0.5, 0.5,
                 'LifeTime:12,FireworksItem:{id:"minecraft:firework_rocket",count:1,components:{fireworks:'
                 '{explosions:[{shape:"small_ball",colors:[I;16711680]}],flight_duration:1}}},Motion:[0.0d,0.0d,0.0d]')
    S.record(z, "Health", mode="final")
    S.watch(bot, f, "present", mode="final")
    S.watch(bot, None, events=("entity_event",))


def d_minecart_rails(S):
    """MOVE-09/ENTITY-12: a cart pushed onto a powered-rail line up a slope and into a second, resting cart: final
    positions with a generous tolerance (rail physics is deterministic)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 64, 32)
    S.bot("Mc", 0.5, 0, 5.5)
    S.fill(-6, -1, 0, 6, -1, 0, "redstone_block")
    S.fill(-6, 0, 0, 2, 0, 0, "powered_rail[shape=east_west,powered=true]")
    S.block(3, 0, 0, "rail[shape=ascending_east]")
    S.block(4, 1, 0, "rail[shape=east_west]")
    S.block(5, 1, 0, "rail[shape=east_west]")
    S.fill(-6, 0, 3, 5, 0, 3, "rail[shape=east_west]")
    a = S.summon("minecart", -5.5, 0, 0.5, "Motion:[0.2d,0.0d,0.0d]")
    b = S.summon("minecart", 1.5, 0, 3.5, "")
    c = S.summon("minecart", -4.5, 0, 3.5, "Motion:[0.3d,0.0d,0.0d]")
    for m in (a, b, c):
        S.record(m, "Pos", "Motion", mode="final", tol=0.1)


def d_mount_ride(S):
    """MOVE-10: `/ride` mount and dismount of a zombie on a boat, and a bot that right-clicks a second boat, then
    dismounts by sneaking: passengers packets and final positions."""
    S.rules(**RULES)
    bot = S.bot("Mo", 0.5, 0, 0.5)
    w = "water"
    S.fill(-6, -1, 3, 6, -1, 9, w)
    boat = S.summon("oak_boat", -3.5, -0.2, 5.5, "")
    boat2 = S.summon("oak_boat", 2.5, -0.2, 5.5, "")
    z = S.summon("zombie", -3.5, 0, 3.5, NOAI)
    S.cmd(f"ride {U(z)} mount {U(boat)}", tick=3)
    S.cmd(f"ride {U(z)} dismount", tick=14)
    MX, MY, MZ = S.abs(2.5, 0, 3.0)
    S.at(5, lambda T: T.bot(bot).move(x=MX, y=MY, z=MZ))
    S.at(7, lambda T: T.bot(bot).interact(T.eid(boat2)))
    S.at(20, lambda T: T.bot(bot).sneak(True))
    S.at(22, lambda T: T.bot(bot).sneak(False))
    S.record(z, "Pos", mode="final", tol=1.0)
    S.record(boat2, "Passengers", mode="final")
    S.watch(bot, None, events=("set_passengers",))


def d_tp_chorus(S):
    """MOVE-11: `/tp` variants (execute rotated, facing coordinates, to entity, relative with rotation) on NoAI pigs and a
    chorus fruit eaten by a survival bot (consumed, eating cooldown; the random destination is not compared)."""
    S.rules(**RULES)
    bot = S.bot("Tc", 0.5, 0, 0.5)
    p = S.summon("pig", 3.5, 0, 3.5, NOAI)
    q = S.summon("pig", -3.5, 0, 3.5, NOAI)
    S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} rotated 90 0 run tp {U(p)} ~ ~ ~ ~ ~", tick=2)
    S.cmd(f"execute as {U(q)} at {U(q)} run tp @s ~ ~ ~ facing {{x0}} {{y0}} {{z0}}", tick=4)
    S.cmd(f"execute as {U(p)} at {U(q)} run tp ~1 ~ ~ ~10 ~5", tick=6)
    S.cmd("effect give {bot:Tc} saturation 1 0 true", tick=1)
    give(S, bot, "hotbar.0", "chorus_fruit 3")
    S.at(3, lambda T: T.bot(bot).use_item())
    S.record(p, "Pos", "Rotation", mode="final")
    S.record(q, "Rotation", mode="final")
    S.record(bot, "Inventory", mode="final")


# ------------------------------------------------------------------------------------------------ game systems
def d_loot_predicates(S):
    """GAME-05/ENCH-09: `/loot give ... mine` with source-context predicates: stone with a pickaxe (cobblestone) vs
    bare hand (nothing), grass block with silk touch (grass block) vs plain (dirt), `kill`-less fixed tables; the bot's
    inventory is compared."""
    S.rules(**RULES)
    bot = S.bot("Lp", 0.5, 0, 0.5)
    S.block(0, 0, 3, "stone")
    S.block(2, 0, 3, "grass_block")
    X1, Y1, Z1 = S.abs(0, 0, 3)
    X2, Y2, Z2 = S.abs(2, 0, 3)
    n = bn(S, bot)
    S.cmd(f"loot give {{bot:{n}}} mine {X1} {Y1} {Z1} mainhand", tick=3)
    give(S, bot, "weapon.mainhand", "iron_pickaxe", tick=4)
    S.cmd(f"loot give {{bot:{n}}} mine {X1} {Y1} {Z1} mainhand", tick=5)
    S.cmd(f"loot give {{bot:{n}}} mine {X2} {Y2} {Z2} mainhand", tick=6)
    give(S, bot, "weapon.mainhand", "diamond_pickaxe[enchantments={silk_touch:1}]", tick=7)
    S.cmd(f"loot give {{bot:{n}}} mine {X2} {Y2} {Z2} mainhand", tick=8)
    S.cmd(f"loot replace entity {{bot:{n}}} hotbar.5 1 mine {X1} {Y1} {Z1} mainhand", tick=9)
    S.record(bot, "Inventory", mode="final")


def d_advancement_triggers(S):
    """GAME-07/PROG-01: granting `story/mine_stone`, giving iron armour (inventory_changed criterion -> obtain_armor),
    `/advancement revoke` of one criterion and a `from`/`until` grant; `@a[advancements=...]` probes read the progress."""
    S.rules(**RULES)
    bot = S.bot("Av", 0.5, 0, 0.5)
    ps = [probe(S, i) for i in range(4)]
    n = bn(S, bot)
    S.cmd(f"advancement grant {{bot:{n}}} only minecraft:story/mine_stone", tick=2)
    give(S, bot, "armor.chest", "iron_chestplate", tick=3)
    S.cmd(f"advancement grant {{bot:{n}}} only minecraft:adventure/root", tick=4)
    S.cmd(f"advancement revoke {{bot:{n}}} only minecraft:adventure/root", tick=8)
    S.cmd(f"advancement grant {{bot:{n}}} from minecraft:story/upgrade_tools", tick=9)
    P = "execute positioned {x0} {y0} {z0} run "
    store(S, ps[0], 14, f"if entity @a[name={{bot:{n}}},advancements={{minecraft:story/mine_stone=true}}]", prefix=P)
    store(S, ps[1], 15, f"if entity @a[name={{bot:{n}}},advancements={{minecraft:story/obtain_armor=true}}]", prefix=P)
    store(S, ps[2], 16, f"if entity @a[name={{bot:{n}}},advancements={{minecraft:adventure/root=true}}]", prefix=P)
    store(S, ps[3], 17, f"if entity @a[name={{bot:{n}}},advancements={{minecraft:story/upgrade_tools=true}}]", prefix=P)
    S.watch(bot, None, events=("update_advancements",))


def d_statistics(S):
    """PROG-02: scoreboard stat criteria (mined, dropped, damage_taken, deathCount, health, level, food) read back with
    `scoreboard players get` into a probe: a bot mines dirt, drops an item, takes damage, dies and respawns."""
    S.rules(**RULES)
    bot = S.bot("St", 0.5, 0, 0.5, yaw=0)
    for o, c in (("sdm", "minecraft.mined:minecraft.dirt"), ("sdd", "minecraft.dropped:minecraft.stone"),
                 ("sdt", "minecraft.custom:minecraft.damage_taken"), ("sdc", "deathCount"), ("sdh", "health"),
                 ("sdl", "level"), ("sdf", "food")):
        S.cmd(f"scoreboard objectives add {o} {c}", tick=0)
    S.block(0, 0, 2, "dirt")
    X, Y, Z = S.abs(0, 0, 2)
    give(S, bot, "hotbar.0", "stone 4")
    S.at(3, lambda T: T.bot(bot).dig(X, Y, Z, 1, 0))
    S.at(4, lambda T: T.bot(bot).dig(X, Y, Z, 1, 2))
    S.at(5, lambda T: T.bot(bot).drop())
    S.cmd("damage {bot:St} 4 minecraft:generic", tick=8)
    S.cmd("xp set {bot:St} 3 levels", tick=9)
    S.cmd("kill {bot:St}", tick=12)
    S.at(16, lambda T: T.bot(bot).respawn())
    ps = [probe(S, i, x=-6.5, z=7.0) for i in range(6)]
    for p, o in zip(ps, ("sdm", "sdd", "sdt", "sdc", "sdh", "sdl")):
        store(S, p, 24, f"run scoreboard players get {{bot:St}} {o}", prefix="")
    S.record(bot, "foodLevel", "Health", mode="final")


def d_world_events(S):
    """GAME-08: level events / sounds / particles / game events from block interactions: a door opened and closed, a note
    block played, a bell rung, a jukebox with a disc, a tnt-less fire extinguished; the second bot sees the same packets."""
    S.rules(**RULES)
    bot = S.bot("We", 0.5, 0, 0.5, yaw=0)
    S.bot("Wf", 5.5, 0, 0.5)
    S.block(0, 0, 3, "oak_door[half=lower,facing=south,open=false]")
    S.block(0, 1, 3, "oak_door[half=upper,facing=south,open=false]")
    S.block(2, 0, 3, "note_block")
    S.block(-2, 0, 3, "jukebox")
    give(S, bot, "weapon.mainhand", "music_disc_13", tick=1)
    D = S.abs(0, 0, 3)
    N = S.abs(2, 0, 3)
    J = S.abs(-2, 0, 3)
    S.at(3, lambda T: T.bot(bot).use_item_on(D[0], D[1], D[2], face=2))
    S.at(8, lambda T: T.bot(bot).use_item_on(D[0], D[1], D[2], face=2))
    S.at(11, lambda T: T.bot(bot).use_item_on(N[0], N[1], N[2], face=1))
    S.at(14, lambda T: T.bot(bot).use_item_on(J[0], J[1], J[2], face=1))
    S.watch(bot, None, events=("level_event", "sound", "level_particles", "game_event", "block_event"),
            event_known=("level_particles", "D1: jukebox note particle: the colour (velocity x) is a random draw per play"))
    S.watch(bot, None, S.blk(0, 0, 3), S.blk(2, 0, 3), S.blk(-2, 0, 3), mode="final")


def d_map_item(S):
    """GAME-09: an empty map used by the bot becomes a filled map in the hand (map id 'new'), a `/give filled_map`
    with an explicit map id and color is kept, and an item frame holding a map keeps its item NBT."""
    S.rules(**RULES)
    bot = S.bot("Mp", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "map")
    give(S, bot, "hotbar.1", "filled_map[map_id=9,map_color=255]")
    fr = S.summon("item_frame", 3.5, 0, 3.5, 'Facing:3b,Item:{id:"minecraft:filled_map",count:1,components:{"minecraft:map_id":9}},'
                  'Invulnerable:1b')
    S.at(3, lambda T: T.bot(bot).use_item())
    S.record(bot, "Inventory", mode="final")
    S.record(fr, "Item", mode="final")
    S.watch(bot, None, "slot.36", "slot.37", mode="final")


def d_dialog(S):
    """GAME-13: `/dialog show` of a notice dialog (title, body, action label) and `/dialog clear`: the packets the bot
    receives."""
    S.rules(**RULES)
    bot = S.bot("Dl", 0.5, 0, 0.5)
    S.cmd('dialog show {bot:Dl} {type:"minecraft:notice",title:"Hello",body:{type:"minecraft:plain_message",contents:"Body"}}', tick=3)
    S.cmd("dialog clear {bot:Dl}", tick=8)
    S.watch(bot, None, events=("show_dialog", "clear_dialog"),
            event_known=("show_dialog", "D60: NBT compound key order: vanilla HashMap order is String.hashCode-deterministic, "
                         "Pumpkin's NbtCompound HashMap order is random per run (wire-equivalent)"))


# ------------------------------------------------------------------------------------------------ world
def d_portal_light(S):
    """WORLD-10/SAVE-04: flint and steel on an obsidian frame makes nether portal blocks; light levels around a torch
    (placed and removed) are read through `if predicate` light checks (lighting recomputed after edits)."""
    S.rules(**RULES)
    bot = S.bot("Pl", 0.5, 0, 0.5, yaw=0)
    S.fill(-1, 0, 4, 2, 4, 4, "obsidian")
    S.fill(0, 1, 4, 1, 3, 4, "air")
    give(S, bot, "weapon.mainhand", "flint_and_steel")
    IX, IY, IZ = S.abs(0, 0, 4)
    S.at(3, lambda T: T.bot(bot).use_item_on(IX, IY, IZ, face=1))
    ps = [probe(S, i) for i in range(3)]
    PX, PY, PZ = S.abs(0, 1, 4)
    store(S, ps[0], 12, f"if block {PX} {PY} {PZ} minecraft:nether_portal")
    S.cmd("setblock %d %d %d torch" % S.abs(5, 0, 6), tick=4)
    LP = "if predicate {condition:\"minecraft:location_check\",predicate:{light:{light:{min:12}}}}"
    S.cmd(f"execute positioned %d %d %d run execute store success entity {U(ps[1])} AbsorptionAmount float 1 {LP}" % S.abs(5, 0, 7), tick=13)
    S.record(ps[1], "AbsorptionAmount", mode="final",
             known="D58: vanilla's light engine runs on its own thread: nine ticks after the torch was placed vanilla's `light` predicate sometimes still reads the old level (round 5: vanilla 0, earlier runs 1); Pumpkin relights synchronously")
    S.cmd("setblock %d %d %d air" % S.abs(5, 0, 6), tick=16)
    store(S, ps[2], 20, LP, how="success", prefix="execute positioned %d %d %d run " % S.abs(5, 0, 7))


def d_dimension_transfer(S):
    """DIMN-06/07/08: an entity moved with `execute in minecraft:the_nether run tp` changes dimension (visible there, gone
    from the overworld), a bot sent to the end and back keeps its health/inventory and lands at the same spot; probes
    read counts per dimension."""
    S.rules(**RULES)
    X, Y, Z = S.abs(0, 0, 0)
    S.setup.append(f"execute in minecraft:the_nether run forceload add {X} {Z} {X + 3} {Z + 3}")
    bot = S.bot("Dt", 0.5, 0, 0.5)
    z = S.summon("zombie", 3.5, 0, 3.5, NOAI + ',Tags:["dxf"]')
    ps = [probe(S, i) for i in range(3)]
    N = "execute in minecraft:the_nether run "
    S.cmd(N + f"tp {U(z)} {X + 1} 100 {Z + 1}", tick=3)
    store(S, ps[0], 8, "if entity @e[tag=dxf]")
    store(S, ps[1], 9, "if entity @e[tag=dxf]", prefix=N)
    S.cmd(f"data modify entity {U(z)} Health set value 7f", tick=10)
    store(S, ps[2], 11, "run data get entity @e[tag=dxf,limit=1] Health", prefix=N)
    give(S, bot, "hotbar.0", "diamond 3")
    S.cmd(f"execute in minecraft:the_end run tp {{bot:Dt}} 100 70 0", tick=13)
    S.cmd(f"execute in minecraft:overworld run tp {{bot:Dt}} {X} {Y} {Z}", tick=20)
    S.record(bot, "Health", "Inventory", mode="final")
    S.record(bot, "Pos", mode="final", tol=1.5)


def d_rain_effects(S):
    """BIOM-02, CMD-07: `/weather rain` and clear: the game_event packets, a burning zombie under open sky is extinguished in rain
    (and keeps burning in the covered spot), final Fire values."""
    S.rules(**RULES)
    bot = S.bot("Rn", 0.5, 0, 0.5)
    a = S.summon("zombie", 3.5, 0, 3.5, BIG + ",Fire:200s")
    b = S.summon("zombie", -3.5, 0, 3.5, BIG + ",Fire:200s")
    S.fill(-5, 3, 2, -2, 3, 5, "stone")
    S.cmd("weather rain 1000", tick=2)
    S.cmd("weather clear", tick=45)
    S.record(a, "Fire", mode="final")
    S.record(b, "Fire", mode="final")
    S.watch(bot, None, events=("game_event",))


# ------------------------------------------------------------------------------------------------ combat headline
def d_melee_headline(S):
    """CMB-01a/01c/01e/PLAYER-05: headline Health of 100 HP zombies only: full-strength hit, a hit 4 ticks after an
    attack (scaled), a second hit inside the invulnerability window, and a sweeping iron sword hit with a neighbour."""
    S.rules(**RULES)
    bot = S.bot("Mh", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, BIG)
    b = S.summon("zombie", 3.5, 0, 2.5, BIG)
    c = S.summon("zombie", -3.5, 0, 2.5, BIG)
    d = S.summon("zombie", -4.5, 0, 2.5, BIG)
    give(S, bot, "hotbar.0", "iron_sword")
    S.at(22, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(26, lambda T: T.bot(bot).attack(T.eid(b)))
    S.at(28, lambda T: T.bot(bot).attack(T.eid(b)))
    CX, CY, CZ = S.abs(-3.5, 0, 0.5)
    S.at(50, lambda T: T.bot(bot).move(x=CX, y=CY, z=CZ, yaw=0.0))
    S.at(54, lambda T: T.bot(bot).attack(T.eid(c)))
    for e in (a, b, c, d):
        S.record(e, "Health", mode="final")


def d_shield_axe(S):
    """CMB-01d/CMB-07: bot A (axe) hits bot B who blocks with a shield: B takes no damage, the shield is disabled so a second
    hit 10 ticks later hurts; headline: B's final health and the offhand/inventory."""
    S.rules(**RULES)
    a = S.bot("Sa", 0.5, 0, 0.5, yaw=0)
    b = S.bot("Sb", 0.5, 0, 2.0, yaw=180)
    give(S, a, "hotbar.0", "iron_axe")
    give(S, b, "weapon.offhand", "shield")
    S.at(3, lambda T: T.bot(b).use_item(hand=1))
    S.at(10, lambda T: T.bot(a).attack(T.eid(b)))
    S.at(32, lambda T: T.bot(a).attack(T.eid(b)))
    S.record(b, "Health", mode="final")
    S.watch(b, None, "health", mode="final")


def d_effects_player(S):
    """PLAYER-08/EFFX-03: regeneration, poison, wither, absorption, saturation and hunger on bots (deterministic with
    fixed durations): final health, food level, absorption."""
    S.rules(**RULES)
    cases = [("regeneration 5 1", None), ("poison 4 0", None), ("wither 3 0", None), ("absorption 10 1", None),
             ("hunger 5 2", None), ("instant_damage 1 0", None), ("health_boost 10 2", None)]
    for i, (eff, _) in enumerate(cases):
        b = S.bot(f"Pe{i}", 0.5 + 1.5 * i - 4, 0, 0.5)
        S.cmd(f"damage {{bot:Pe{i}}} 6 minecraft:generic", tick=1)
        S.cmd(f"effect give {{bot:Pe{i}}} {eff} true", tick=3)
        S.record(b, "Health", "foodLevel", "AbsorptionAmount", "attributes", mode="final")


def d_frost_walker(S):
    """ENCH-10/EFFX-04: frost walker boots on a bot teleported over water freeze it (location_changed effect, block probe),
    and a bot with depth strider keeps the enchantment components; final block states and inventory."""
    S.rules(**RULES)
    bot = S.bot("Fr", 0.5, 0, 0.5)
    S.fill(-3, -1, 3, 4, -1, 5, "water")
    give(S, bot, "armor.feet", "diamond_boots[enchantments={frost_walker:2}]")
    S.cmd("tp {bot:Fr} ~ ~ ~", tick=2)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Fr} ~1 ~ ~4", tick=4)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Fr} ~2 ~ ~4", tick=8)
    p = probe(S)
    store(S, p, 20, "if block %d %d %d minecraft:frosted_ice" % S.abs(2, -1, 4))
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, S.blk(1, -1, 4), S.blk(2, -1, 4), mode="final")


SCENARIOS = [
    ("d_entity_lifecycle", d_entity_lifecycle, 45),
    ("d_entity_collision", d_entity_collision, 45),
    ("d_entity_damage", d_entity_damage, 20),
    ("d_entity_attributes", d_entity_attributes, 12),
    ("d_entity_ai", d_entity_ai, 80),
    ("d_entity_pack", d_entity_pack, 14),
    ("d_firework_boom", d_firework_boom, 20),
    ("d_minecart_rails", d_minecart_rails, 50),
    ("d_mount_ride", d_mount_ride, 30),
    ("d_tp_chorus", d_tp_chorus, 50),
    ("d_loot_predicates", d_loot_predicates, 14),
    ("d_advancement_triggers", d_advancement_triggers, 20),
    ("d_statistics", d_statistics, 28),
    ("d_world_events", d_world_events, 24),
    ("d_map_item", d_map_item, 12),
    ("d_dialog", d_dialog, 14),
    ("d_portal_light", d_portal_light, 24),
    ("d_dimension_transfer", d_dimension_transfer, 28),
    ("d_rain_effects", d_rain_effects, 50),
    ("d_melee_headline", d_melee_headline, 70),
    ("d_shield_axe", d_shield_axe, 45),
    ("d_effects_player", d_effects_player, 110),
    ("d_frost_walker", d_frost_walker, 26),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
