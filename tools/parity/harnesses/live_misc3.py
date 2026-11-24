"""Live smoke traces, round misc3 (L0 -> L1): command feedback results, /locate /place, item-component and text-component
data commands, chest viewers / locks / loot / ender chest, camel saddle / allay hand-over / merchant menu, advancement
rewards and trigger order, vibration and level events, time progress, join/leave/chat formats, player data files,
block events to clients, biome / tag / POI queries, fluid source conversion rules, nether ignition, harvesting drops,
map clone/extend, recipe unlock, durability call sites and tool breaking, llama spit and cushion entities. Same machinery
as live_misc2 (`tools/parity/live_lib.py`; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`).

Everything is compared as a headline outcome (probe values written with `execute store`, final health / inventory /
block state, a few event multisets), never per-tick internals; no random draws, bots stay on the ground. Probes are
NoAI zombies whose AbsorptionAmount receives the stored command result (see `live_misc2.store`)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_misc2 as M  # noqa: E402
from live_conn import rejoin, tolerant  # noqa: E402
from live_mobs import uuid_ints  # noqa: E402

NAME = "live_misc3"
AREA = "command/menu/container/item/world headline smoke scenarios (live, bot), round misc3"

RULES = M.RULES
NOAI = M.NOAI
BIG = M.BIG
U = M.U


def probe(S, n=0, x=-6.5, z=6.5):
    """`live_misc2.probe` made Invulnerable (see `probes`)."""
    return S.summon("zombie", x + n, 0, z, NOAI + ",Invulnerable:1b", label=f"dp{n}_{S.idx}")


store = M.store
P = "execute positioned {x0} {y0} {z0} run "


def give(S, bot, slot, item, tick=1):
    M.give(S, bot, slot, item, tick=tick)


def nm(S, bot):
    return M.bn(S, bot)


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: T.bot(bot).use_item_on(X, Y, Z, face))


def click(S, bot, tick, slot, button=0, mode=0):
    S.at(tick, lambda T: T.bot(bot).container_click(slot, button, mode))


def at_entity(S, bot, tick, target, fn="interact"):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), getattr(T.bot(bot), fn)(T.eid(target))))


def cmd_b(S, text, tick, bot):
    S.cmd(text.replace("@B", "{bot:%s}" % nm(S, bot)), tick=tick)


def probes(S, n):
    # debug21: unique labels (`probe` labels by x offset only, rows past 14 collided and were compared twice)
    # Invulnerable probes: a NoAI zombie burns in random daylight/sun draws and every point of damage first eats the stored
    # AbsorptionAmount, which zeroed or decremented stored results at random ticks on both servers.
    nbt = NOAI + ",Invulnerable:1b"
    return [S.summon("zombie", -6.5 + i % 14, 0, 6.5 + (i // 14), nbt, label=f"dp{i}_{S.idx}") for i in range(n)]


def run_stores(S, bot, items, ps, t0, step=1):
    """items: (command, prefix, how); the command text may use `@B` for the bot."""
    for i, (c, prefix, how) in enumerate(items):
        t = t0 + i * step
        c = c.replace("@B", "{bot:%s}" % nm(S, bot))
        store(S, ps[i], t, "run " + c, how=how, prefix=prefix)


# ------------------------------------------------------------------------------------------------ commands
def m3_cmd_feedback_results(S):
    """CMD-09d, CMD-07: result values of effect/give/clear/enchant/xp/playsound/title/particle/attribute/tag/recipe/gamemode/
    list commands run through `execute store result` on a bot holding a sword; each result lands in a probe."""
    S.rules(**RULES)
    bot = S.bot("Cf", 0.5, 0, 0.5)
    give(S, bot, "weapon.mainhand", "diamond_sword")
    X, Y, Z = S.abs(3, 0, 3)
    items = [("effect give @B minecraft:speed 30 1 true", "", "result"),
             ("effect clear @B minecraft:speed", "", "result"),
             ("give @B minecraft:stone 5", "", "result"),
             ("clear @B minecraft:stone 2", "", "result"),
             ("clear @B minecraft:stone 0", "", "result"),
             ("enchant @B minecraft:sharpness 2", "", "result"),
             ("xp add @B 7 points", "", "result"),
             ("xp query @B points", "", "result"),
             ("experience set @B 3 levels", "", "result"),
             ("playsound minecraft:block.note_block.harp master @B", "", "result"),
             ("title @B times 5 20 5", "", "result"),
             ("particle minecraft:flame ~ ~ ~ 0 0 0 0 1", P, "result"),
             ("attribute @B minecraft:max_health get", "", "result"),
             ("tag @B add t1", "", "result"),
             ("tag @B add t1", "", "result"),
             ("tag @B remove t1", "", "result"),
             ("recipe give @B minecraft:crafting_table", "", "result"),
             ("gamemode creative @B", "", "result"),
             ("gamemode survival @B", "", "result"),
             ("spawnpoint @B %d %d %d" % (X, Y, Z), "", "result"),
             ("list", "", "result"),
             ("kill @e[tag=nonexistent_cf]", "", "result")]
    ps = probes(S, len(items))
    run_stores(S, bot, items, ps, 4)
    S.record(bot, "Inventory", "XpLevel", "XpTotal", "Tags", mode="final")


def m3_cmd_feedback_errors(S):
    """CMD-09d: failing command forms (nothing to clear, enchant on an empty hand or beyond the maximum level, effect clear
    without the effect, negative xp points, duplicate tag, unknown modifier, selector without target) stored as success:
    0 on both servers; the final state is unchanged."""
    S.rules(**RULES)
    bot = S.bot("Ce", 0.5, 0, 0.5)
    items = [("clear @B minecraft:diamond", "", "success"),
             ("enchant @B minecraft:sharpness 1", "", "success"),
             ("effect clear @B minecraft:speed", "", "success"),
             ("xp set @B -1 points", "", "success"),
             ("tag @B remove nothere", "", "success"),
             ("attribute @B minecraft:armor modifier remove minecraft:nothere", "", "success"),
             ("effect give @e[tag=none_ce] minecraft:speed", "", "success"),
             ("give @e[tag=none_ce] minecraft:stone", "", "success"),
             ("item replace entity @B hotbar.0 with minecraft:not_an_item", "", "success"),
             ("time set 1000", "", "success"),
             ("gamemode survival @B", "", "success"),
             ("clear @B", "", "success")]
    ps = probes(S, len(items))
    run_stores(S, bot, items, ps, 3)
    S.record(bot, "Inventory", "XpLevel", mode="final")


def cmd07_xp_time_rule_values(S):
    """CMD-07. Game administration commands and the state they leave: `/xp add|set` with levels and points (XpLevel, XpP,
    XpTotal of the bot and the xp packet), `/xp query`, `/time set|add|query daytime` results, boolean/int `/gamerule` queries
    (`keep_inventory`, `respawn_radius`, `max_command_sequence_length`), `/gamerule respawn_radius` set and query again."""
    S.rules(**RULES)
    bot = S.bot("Cx", 0.5, 0, 0.5)
    items = [("xp set @B 5 levels", "", "result"),
             ("xp add @B 30 points", "", "result"),
             ("xp query @B levels", "", "result"),
             ("xp query @B points", "", "result"),
             ("xp add @B -3 levels", "", "result"),
             ("xp set @B 100000 points", "", "success"),
             ("xp add @B 2 levels", "", "result"),
             ("time set 1000", "", "result"),
             ("time add 500", "", "result"),
             ("time query daytime", "", "result"),
             ("time set noon", "", "result"),
             ("gamerule keep_inventory", "", "result"),
             ("gamerule respawn_radius", "", "result"),
             ("gamerule respawn_radius 7", "", "result"),
             ("gamerule respawn_radius", "", "result"),
             ("gamerule max_command_sequence_length", "", "result"),
             ("gamerule keep_inventory notabool", "", "success")]
    ps = probes(S, len(items))
    run_stores(S, bot, items, ps, 4)
    S.cmd("gamerule respawn_radius 0", tick=3 + len(items) + 3)
    S.record(bot, "XpLevel", "XpTotal", "XpP", mode="final")
    S.watch(bot, None, "xp", mode="final")


def m3_locate_place(S):
    """CMD-10a/CMD-10b/CMD-10c, CMD-10: success of `/locate biome|structure|poi` in the flat test world (nothing generated to find vs
    biome under the bot), a `/place feature` call and `/place template minecraft:igloo/top` followed by a count of the
    snow blocks it placed (fill ... replace result)."""
    S.rules(**RULES)
    bot = S.bot("Lp", -7.5, 0, -7.5)
    X, Y, Z = S.abs(1, 0, 1)
    ps = probes(S, 8)
    store(S, ps[0], 3, "run locate biome minecraft:plains", how="success", prefix=P)
    store(S, ps[1], 3, "run locate biome minecraft:desert", how="success", prefix=P)
    store(S, ps[2], 3, "run locate structure minecraft:village_plains", how="success", prefix=P)
    store(S, ps[3], 3, "run locate structure #minecraft:village", how="success", prefix=P)
    store(S, ps[4], 3, "run locate poi minecraft:home", how="success", prefix=P)
    S.cmd("place template minecraft:igloo/top %d %d %d none none 1.0 0" % (X, Y, Z), tick=5)
    store(S, ps[5], 8, "run fill %d %d %d %d %d %d minecraft:air replace minecraft:snow_block" %
          (X - 1, Y, Z - 1, X + 8, Y + 6, Z + 8), how="result")
    store(S, ps[6], 10, "run place feature minecraft:oak %d %d %d" % S.abs(-4, 0, 4), how="success")
    store(S, ps[7], 12, "run place feature minecraft:not_a_feature %d %d %d" % S.abs(-4, 0, 4), how="success")


def m3_data_item_components(S):
    """CMD-11b: item component edits through data commands: `data modify block ... Items[0].components` set/remove of
    custom_name and enchantments, `item replace block ... with diamond_sword[damage=5]`, an item entity merged with
    components. Probes store the read-back values; the item entity's `Item` is compared."""
    S.rules(**RULES)
    S.bot("Di", -7.5, 0, -7.5)
    X, Y, Z = S.abs(3, 0, 3)
    B = "%d %d %d" % (X, Y, Z)
    S.block(3, 0, 3, 'chest[facing=north]{Items:[{Slot:0b,id:"minecraft:stick",count:1,components:{"minecraft:custom_name":\'"Orig"\'}}]}')
    it = S.summon("item", -3.5, 0, 3.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s')
    ps = probes(S, 6)
    S.cmd(f'data modify block {B} Items[0].components."minecraft:custom_name" set value \'"Renamed"\'', tick=2)
    S.cmd(f'data modify block {B} Items[0].components."minecraft:enchantments" set value {{"minecraft:sharpness":2}}', tick=3)
    S.cmd(f"item replace block {B} container.2 with diamond_sword[damage=5]", tick=4)
    S.cmd('data merge entity %s {Item:{id:"minecraft:stone",count:4,components:{"minecraft:custom_name":\'"Rock"\','
          '"minecraft:rarity":"epic"}}}' % U(it), tick=5)
    store(S, ps[0], 7, f'run data get block {B} Items[0].components."minecraft:enchantments"."minecraft:sharpness"')
    store(S, ps[1], 7, f'run data get block {B} Items[0].components."minecraft:custom_name"')
    store(S, ps[2], 7, f'run data get block {B} Items[2].components."minecraft:damage"')
    S.cmd(f'data remove block {B} Items[0].components."minecraft:custom_name"', tick=8)
    store(S, ps[3], 10, f'run data get block {B} Items[0].components."minecraft:custom_name"')
    S.cmd(f'data merge block {B} {{Items:[{{Slot:1b,id:"minecraft:apple",count:3}}]}}', tick=11)
    store(S, ps[4], 13, f"run data get block {B} Items")
    store(S, ps[5], 13, f"run data get block {B} Items[0].count")
    S.record(it, "Item", mode="final")


def m3_text_component_snbt(S):
    """CMD-11c: how text components are printed back as SNBT: armor stand custom names built from a plain string, a styled
    compound with extra, a translate with arguments, a score, a selector and a keybind component, a JSON-looking string
    via /data modify (stays literal text), and a `/tellraw` compound with a hover event (chat packet)."""
    S.rules(**RULES)
    bot = S.bot("Tx", 0.5, 0, 0.5)
    A = NOAI + ",Marker:1b,Invisible:1b,"
    names = ['\'"plain"\'',
             '{text:"a",color:"red",bold:true,extra:[{text:"b",italic:false},"c"]}',
             '{translate:"chat.type.text",with:["x",{text:"y",color:"gold"}]}',
             '{score:{name:"@s",objective:"o"}}',
             '{selector:"@e[limit=1]",separator:{text:", "}}',
             '{keybind:"key.jump"}']
    stands = [S.summon("armor_stand", -4.5 + 1.5 * i, 0, 3.5, A + "CustomName:" + n) for i, n in enumerate(names)]
    extra = S.summon("armor_stand", -4.5, 0, 5.5, A + 'CustomName:"seed"')
    S.cmd('data modify entity %s CustomName set value \'{"text":"j"}\'' % U(extra), tick=3)
    for s in stands + [extra]:
        S.record(s, "CustomName", mode="final")
    S.cmd('tellraw @B {text:"hi",color:"green",extra:[{translate:"death.attack.fall",with:["a"]}],'
          'hover_event:{action:"show_text",value:"tip"},click_event:{action:"copy_to_clipboard",value:"v"}}'
          .replace("@B", "{bot:Tx}"), tick=5)
    S.watch(bot, None, events=("system_chat",))


# ------------------------------------------------------------------------------------------------ containers / menus
def m3_chest_viewers(S):
    """MENU-06g/MENU-06j: two bots open the same chest one after the other and close it in the same order; an observer sees
    the block events (viewer count 1 -> 2 -> 1 -> 0 with the 5-tick recheck) and the open/close sounds. Then the first bot
    opens and closes an ender chest."""
    S.rules(**RULES)
    a = S.bot("Va", 0.5, 0, 0.5)
    b = S.bot("Vb", 1.5, 0, 0.5)
    o = S.bot("Vo", 5.5, 0, 0.5)
    S.block(2, 0, 3, "chest[facing=north]")
    S.block(-2, 0, 3, "ender_chest[facing=north]")
    use_on(S, a, 3, 2, 0, 3)
    use_on(S, b, 8, 2, 0, 3)
    S.at(14, lambda T: T.bot(a).close_container())
    S.at(18, lambda T: T.bot(b).close_container())
    use_on(S, a, 30, -2, 0, 3)
    S.at(36, lambda T: T.bot(a).close_container())
    S.watch(o, None, events=("block_event", "sound"), event_ignore=("pitch",), event_shift=1)
    S.watch(o, None, S.blk(2, 0, 3), mode="final")


def m3_locked_container(S):
    """MENU-06h: a chest locked to a stick: opening it without the key shows the locked overlay and plays the locked sound,
    with the key in the main hand it opens (block events). Compared: chat/overlay packets, sounds, block events."""
    S.rules(**RULES)
    bot = S.bot("Lk", 0.5, 0, 0.5)
    S.block(2, 0, 3, 'chest[facing=north]{lock:{items:"minecraft:stick"}}')
    use_on(S, bot, 3, 2, 0, 3)
    give(S, bot, "hotbar.0", "stick", tick=6)
    use_on(S, bot, 8, 2, 0, 3)
    S.at(14, lambda T: T.bot(bot).close_container())
    S.watch(bot, None, events=("system_chat", "sound", "block_event"), event_ignore=("pitch",), event_shift=1)


def m3_loot_open(S):
    """MENU-06i: a chest with a seeded loot table is opened by a bot: the table reference is gone afterwards, items exist
    and their count equals vanilla's (the seed makes generation deterministic); read back through probes."""
    S.rules(**RULES)
    bot = S.bot("Lo", 0.5, 0, 0.5)
    S.block(2, 0, 3, 'chest[facing=north]{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:7L}')
    B = "%d %d %d" % S.abs(2, 0, 3)
    ps = probes(S, 4)
    store(S, ps[0], 2, f"run data get block {B} LootTable")
    use_on(S, bot, 4, 2, 0, 3)
    S.at(12, lambda T: T.bot(bot).close_container())
    store(S, ps[1], 14, f"run data get block {B} LootTable")
    store(S, ps[2], 14, f"if data block {B} Items[0]", how="success")
    store(S, ps[3], 14, f"run data get block {B} Items")


def m3_camel_saddle(S):
    """MENU-07c: a camel NoAI: `/item replace` of its saddle slot and chest slot (a camel has none: fails), the bot mounts it
    with an empty hand; saddle visible in the equipment packets, the bot becomes passenger."""
    S.rules(**RULES)
    bot = S.bot("Cs", 0.5, 0, 0.5)
    c = S.summon("camel", 0.5, 0, 3.5, NOAI + ",Tame:1b,Owner:" + uuid_ints(bot))
    ps = probes(S, 2)
    store(S, ps[0], 2, f"run item replace entity {U(c)} saddle with minecraft:saddle", how="success")
    store(S, ps[1], 3, f"run item replace entity {U(c)} horse.chest 0 with minecraft:chest", how="success")
    at_entity(S, bot, 6, c)
    S.record(c, "equipment", "Passengers", mode="final")
    S.watch(bot, c, "equipment.saddle", mode="final", events=("set_passengers",))


def m3_allay_handover(S):
    """MENU-07d: the bot hands a diamond to an allay (it takes the item), then takes it back with an empty hand; allay Inventory
    and the bot's inventory are compared."""
    S.rules(**RULES)
    bot = S.bot("Ah", 0.5, 0, 0.5)
    a = S.summon("allay", 0.5, 0, 2.5, NOAI + ",NoGravity:1b")
    give(S, bot, "hotbar.0", "diamond", tick=1)
    at_entity(S, bot, 4, a)
    give(S, bot, "hotbar.0", "air", tick=7)
    at_entity(S, bot, 10, a)
    S.record(a, "Inventory", "equipment", mode="final")
    S.record(bot, "Inventory", mode="final")


def m3_copper_golem_handover(S):
    """MENU-07d (copper golem): a NoAI copper golem holding a diamond in its main hand is clicked by a bot with an empty hand: the golem
    throws the item toward the player (`BehaviorUtils.throwItem`) and its hand is empty. The golem's equipment, the item entity (presence
    and item metadata per tick; its velocity is a random draw, D1) and the bot's inventory are compared."""
    S.rules(**RULES)
    bot = S.bot("Cg", 0.5, 0, 0.5)
    g = S.summon("copper_golem", 0.5, 0, 2.5, NOAI + ',equipment:{mainhand:{id:"minecraft:diamond",count:1}}')
    at_entity(S, bot, 4, g)
    S.record(g, "equipment", mode="final")
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, "item#1", "present", "meta.DATA_ITEM", mode="tick")
    S.watch(bot, g, "equipment.mainhand", mode="tick")


def m3_merchant_sync(S):
    """MENU-07e: a NoAI farmer with one offer (emerald -> 2 bread, 5 uses, 3 xp): the bot opens the trade menu, moves an emerald
    into the payment slot and shift-clicks the result. Final bot inventory, villager Xp and offer use count."""
    S.rules(**RULES)
    bot = S.bot("Mc", 0.5, 0, 0.5)
    v = S.summon("villager", 0.5, 0, 2.5, NOAI + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},'
                 'Xp:0,Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},'
                 'maxUses:5,uses:0,xp:3,priceMultiplier:0.05f,demand:0,specialPrice:0}]}')
    give(S, bot, "hotbar.0", "emerald 3", tick=1)
    at_entity(S, bot, 4, v)
    click(S, bot, 8, 30)
    click(S, bot, 9, 0)
    click(S, bot, 10, 2, 0, 1)
    S.at(13, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", mode="final")
    S.record(v, "Xp", "Offers", mode="final")
    S.watch(bot, None, "slot.36", "slot.37", mode="final", events=("merchant_offers", "set_experience"), event_shift=1,
            event_ignore=("level", "progress", "total"),
            event_known=("set_experience", "B55: Pumpkin sends set_experience packets vanilla does not (a zero-xp resync at the trade take, tick 10) and its orb pickups come at other ticks; the orb flight is random (D1) but the extra resync is a real difference"))   # presence, count and tick of the xp packets are compared; the amount is the random 3..6 xp orb of the trade (D1)


# ------------------------------------------------------------------------------------------------ game systems
def m3_adv_rewards_order(S):
    """GAME-07: trigger evaluation and reward execution: giving a diamond awards `story/mine_diamond`, an iron pickaxe awards
    `story/iron_tools`, granting `nether/all_potions` awards its 100 xp reward and a recipe-less one nothing extra,
    revoking one criterion keeps the advancement incomplete. Probes read `@a[advancements=...]`; the bot's xp is compared."""
    S.rules(**RULES)
    bot = S.bot("Ar", 0.5, 0, 0.5)
    n = nm(S, bot)
    ps = probes(S, 5)
    give(S, bot, "hotbar.0", "diamond", tick=2)
    give(S, bot, "hotbar.1", "iron_pickaxe", tick=4)
    S.cmd(f"advancement grant {{bot:{n}}} only minecraft:nether/all_potions", tick=6)
    S.cmd(f"advancement grant {{bot:{n}}} only minecraft:story/enchant_item minecraft:enchanted_item", tick=7)
    S.cmd(f"advancement revoke {{bot:{n}}} only minecraft:story/mine_diamond", tick=12)
    for p, adv, t in ((ps[0], "story/mine_diamond=true", 10), (ps[1], "story/iron_tools=true", 10),
                      (ps[2], "nether/all_potions=true", 10), (ps[3], "story/enchant_item=true", 10),
                      (ps[4], "story/mine_diamond=true", 14)):
        # debug21: only the scenario's own bot (other scenarios' bots share the server and the `@a` selector)
        store(S, p, t, "if entity @a[name={bot:%s},advancements={minecraft:%s}]" % (n, adv), prefix=P)
    S.record(bot, "XpLevel", "XpTotal", "Inventory", mode="final")
    S.watch(bot, None, "xp", events=("system_chat",))


def m3_vibration_sensors(S):
    """GAME-08: a bot places a block; three sculk sensors listen to the block-place game event: one in range with a clear line,
    one beyond a wool wall (vibrations are blocked) and one out of range. Block states of the sensors and the vibration
    particles the observer sees."""
    S.rules(**RULES)
    bot = S.bot("Vs", 0.5, 0, 0.5)
    S.block(3, 0, 6, "sculk_sensor")
    S.block(-4, 0, 6, "sculk_sensor")
    S.block(9, 0, 6, "sculk_sensor")
    S.block(6, 0, 6, "white_wool")
    S.block(8, 0, 6, "sculk_sensor")
    give(S, bot, "hotbar.0", "stone", tick=1)
    use_on(S, bot, 3, 1, -1, 4, 1)
    for x in (3, -4, 9, 8):
        S.watch(bot, None, S.blk(x, 0, 6), mode="shift", shift=1)
    S.watch(bot, None, events=("level_particles", "block_event", "sound"), event_ignore=("pitch", "pos"), event_shift=1)


def m3_level_events(S):
    """GAME-08: level events and sounds: a dispenser fired by a redstone block (click + smoke events, the arrow), fire punched
    out by a bot (extinguish event), a bell rung by a bot (block event, bell sound)."""
    S.rules(**RULES)
    S.near_events = 40   # a natural block break far below the arena (y=65, tick 22) reached Pumpkin's bot only
    bot = S.bot("Le", 0.5, 0, 0.5, yaw=0)
    S.block(3, 0, 3, 'dispenser[facing=up]{Items:[{Slot:0b,id:"minecraft:stone",count:1}]}')
    S.block(-2, -1, 3, "netherrack")
    S.block(-2, 0, 3, "fire")
    S.block(0, 0, 3, "bell[facing=north,attachment=floor]")
    S.cmd("setblock %d %d %d redstone_block" % S.abs(4, 0, 3), tick=3)
    FX, FY, FZ = S.abs(-2, 0, 3)
    S.at(10, lambda T: T.bot(bot).dig(FX, FY, FZ, 1, 0))
    use_on(S, bot, 16, 0, 0, 3, 5)
    S.watch(bot, None, S.blk(-2, 0, 3), S.blk(3, 0, 3), mode="final",
            events=("level_event", "sound", "block_event"), event_ignore=("pitch",), event_shift=1)


def m3_time_progress(S):
    """SRVC-06: tick bookkeeping: the gametime difference between two `time query gametime` reads 20 ticks apart (stored in
    scoreboard values), aged item entities at 5 and 28 blocks from the bot (both in ticking range): Age after 60 ticks."""
    S.rules(**RULES)
    S.bot("Tp", 0.5, 0, 0.5)
    S.cmd("scoreboard objectives add m3t dummy", tick=0)
    S.cmd("execute store result score #a m3t run time query gametime", tick=4)
    S.cmd("execute store result score #b m3t run time query gametime", tick=24)
    S.cmd("scoreboard players operation #b m3t -= #a m3t", tick=25)
    p = probe(S)
    store(S, p, 26, "run scoreboard players get #b m3t")
    near = S.summon("item", 5.5, 0, 0.5, M.ITEM % "stone")
    far = S.summon("item", 6.5, 0, 7.5, M.ITEM % "dirt")
    for it in (near, far):
        S.record(it, "Age", mode="final")


def m3_join_leave_chat(S):
    """SRVC-08: message formats: leave message of a kicked bot, join message after it logs in again, console `/say`, `/me`,
    `/msg` and `/tellraw`; the observer's system chat packets are compared."""
    S.rules(**RULES)
    bot = S.bot("Sj", 0.5, 0, 0.5)
    obs = S.bot("So", 4.5, 0, 0.5)

    def kick(T):
        tolerant(T.bot(bot))
        T.cmd("kick {bot:Sj} bye")
    S.at(4, kick)
    S.at(10, lambda T: rejoin(T, bot))
    S.cmd("say hello all", tick=16)
    S.cmd("me waves", tick=17)
    S.cmd("msg {bot:So} private words", tick=18)
    S.cmd('tellraw {bot:So} {text:"raw",color:"aqua"}', tick=19)
    S.watch(obs, None, events=("system_chat",))


def m3_player_files(S):
    """PERS-03: player data after a disconnect and login: active effects, food level and saturation, xp, spawn point, score,
    recipe book, last death location, ender chest, advancements. NBT paths of the bot, probes read `@a[advancements]`."""
    S.rules(**RULES)
    bot = S.bot("Pf", 0.5, 0, 0.5)
    n = nm(S, bot)
    S.cmd("scoreboard objectives add pfs dummy", tick=0)
    S.cmd(f"scoreboard players set {{bot:{n}}} pfs 17", tick=1)
    S.cmd(f"effect give {{bot:{n}}} minecraft:night_vision 600 0 true", tick=1)
    S.cmd(f"effect give {{bot:{n}}} minecraft:hunger 3 0 true", tick=1)
    S.cmd(f"spawnpoint {{bot:{n}}} %d %d %d" % S.abs(4, 0, 4), tick=2)
    S.cmd(f"xp set {{bot:{n}}} 7 levels", tick=2)
    S.cmd(f"recipe give {{bot:{n}}} minecraft:crafting_table minecraft:stick", tick=2)
    S.cmd(f"advancement grant {{bot:{n}}} only minecraft:story/mine_stone", tick=2)
    give(S, bot, "enderchest.5", "emerald 3", tick=2)
    S.cmd(f"damage {{bot:{n}}} 3 minecraft:generic", tick=3)
    S.at(6, lambda T: rejoin(T, bot))
    p = probe(S)
    store(S, p, 18, "if entity @a[name={bot:%s},advancements={minecraft:story/mine_stone=true}]" % n, prefix=P)
    S.record(bot, "active_effects", mode="final",
             known="D59: a player that logs in during a tick is ticked once more in that tick on Pumpkin (effect duration one tick ahead)")
    S.record(bot, "foodLevel", "XpLevel", "XpTotal", "respawn", "recipeBook", "EnderItems",
             "LastDeathLocation", "Health", mode="final")
    S.watch(bot, None, "xp", mode="final")


def m3_block_events(S):
    """CONN-08: block events and world events to a client: a piston extended by a redstone block (block event, sound), a note
    block played by redstone (block event, note particle), a bell powered by redstone, a chest opened by a second bot; the
    observer's event multisets and the block states."""
    S.rules(**RULES)
    S.near_events = 24                 # terrain fluid ticks far from the arena are noise
    o = S.bot("Bo", 5.5, 0, 0.5)
    a = S.bot("Ba", 0.5, 0, 0.5)
    S.block(-3, 0, 4, "piston[facing=east]")
    S.block(2, 0, 4, "note_block")
    S.block(-2, 0, 7, "bell[facing=north,attachment=floor]")
    S.block(4, 0, 7, "chest[facing=north]")
    S.cmd("setblock %d %d %d redstone_block" % S.abs(-3, 1, 4), tick=3)
    S.cmd("setblock %d %d %d redstone_block" % S.abs(2, 1, 4), tick=6)
    S.cmd("setblock %d %d %d redstone_block" % S.abs(-2, 1, 7), tick=9)
    use_on(S, a, 12, 4, 0, 7)
    S.at(20, lambda T: T.bot(a).close_container())
    S.watch(o, None, S.blk(-3, 0, 4), S.blk(-2, 0, 4), mode="shift", shift=1,
            events=("block_event", "sound", "level_particles", "level_event", "block_update"), event_ignore=("pitch", "pos"),
            event_shift=1)


# ------------------------------------------------------------------------------------------------ data / world
def m3_biome_queries(S):
    """DATA-07: biome ambient data observed through `/fillbiome` and queries: `execute if biome` with ids and tags
    (is_ocean, is_overworld), a location_check biomes predicate, before and after the fill."""
    S.rules(**RULES)
    S.bot("Bq", -7.5, 0, -7.5)
    X, Y, Z = S.abs(0, 0, 0)
    ps = probes(S, 8)
    store(S, ps[0], 2, f"if biome {X} {Y} {Z} #minecraft:is_overworld", how="success")
    S.cmd(f"fillbiome {X} {Y} {Z} {X + 7} {Y + 7} {Z + 7} minecraft:desert", tick=3)
    store(S, ps[1], 6, f"if biome {X} {Y} {Z} minecraft:desert", how="success")
    store(S, ps[2], 6, f"if biome {X} {Y} {Z} #minecraft:is_ocean", how="success")
    store(S, ps[3], 6, f"if biome {X + 4} {Y + 4} {Z + 4} minecraft:desert", how="success")
    store(S, ps[4], 6, 'if predicate {type:"minecraft:location_check",predicate:{biomes:"minecraft:desert"}}',
          how="success", prefix=f"execute positioned {X} {Y} {Z} run ")
    S.cmd(f"fillbiome {X} {Y} {Z} {X + 3} {Y + 3} {Z + 3} minecraft:deep_ocean", tick=8)
    store(S, ps[5], 10, f"if biome {X} {Y} {Z} #minecraft:is_ocean", how="success")
    store(S, ps[6], 10, f"if biome {X} {Y} {Z} minecraft:desert", how="success")
    store(S, ps[7], 10, f"if biome {X + 4} {Y} {Z} minecraft:desert", how="success")


def m3_tag_reload(S):
    """DATA-15: block, item and entity tags resolved by commands before and after `/reload`: `if block #logs`, `clear #swords`,
    `@e[type=#skeletons]`, an unknown tag (parse failure) and a nested tag; results stored in probes."""
    S.rules(**RULES)
    bot = S.bot("Tr", 0.5, 0, 0.5)
    X, Y, Z = S.abs(2, 0, 3)
    S.block(2, 0, 3, "oak_log")
    S.block(3, 0, 3, "birch_planks")
    give(S, bot, "hotbar.0", "iron_sword")
    S.summon("stray", -3.5, 0, 3.5, NOAI)
    ps = probes(S, 12)

    def queries(t0, idx):
        qs = [(f"if block {X} {Y} {Z} #minecraft:logs", "success"),
              (f"if block {X + 1} {Y} {Z} #minecraft:logs", "success"),
              (f"if block {X + 1} {Y} {Z} #minecraft:planks", "success"),
              (f"if block {X} {Y} {Z} #minecraft:no_such_tag_m3", "success"),
              ("run clear @a #minecraft:swords 0", "result"),
              ("if entity @e[type=#minecraft:skeletons,distance=..8]", "success")]
        for i, (q, how) in enumerate(qs):
            store(S, ps[idx + i], t0 + i, q, how=how, prefix=P if "@e" in q else "")
    queries(3, 0)
    S.cmd("reload", tick=12)
    queries(40, 6)


def m3_poi_lifecycle(S):
    """WORLD-14: point-of-interest index through `/locate poi`: lectern (librarian), composter (farmer) and bed (home) found
    with their distance, the lectern removed (not found any more), and a smoker 100 blocks away that survives a save,
    unload and reload of its chunk (butcher found again)."""
    S.rules(**RULES)
    S.bot("Po", -7.5, 0, -7.5)
    S.block(3, 0, 0, "lectern[facing=north]")
    S.block(-3, 0, 0, "composter")
    S.block(0, 0, 3, "red_bed[part=foot,facing=south]")
    S.block(0, 0, 4, "red_bed[part=head,facing=south]")
    X, Y, Z = S.abs(0, 0, 100)
    S.setup.append(f"forceload add {X} {Z}")
    S.cmd("setblock %d %d %d smoker" % (X, Y, Z), tick=1)
    ps = probes(S, 9)
    H = "execute positioned {x0} {y0} {z0} run "
    far = f"execute positioned {X} {Y} {Z} run "
    store(S, ps[0], 5, "run locate poi minecraft:librarian", prefix=H)
    store(S, ps[1], 5, "run locate poi minecraft:farmer", prefix=H)
    store(S, ps[2], 5, "run locate poi minecraft:home", prefix=H)
    S.cmd("setblock %d %d %d air" % S.abs(3, 0, 0), tick=7)
    store(S, ps[3], 10, "run locate poi minecraft:librarian", how="success", prefix=H)
    store(S, ps[4], 10, "run locate poi minecraft:farmer", how="success", prefix=H)
    store(S, ps[5], 10, "run locate poi minecraft:butcher", how="success", prefix=far)
    S.cmd("save-all flush", tick=12)
    S.cmd(f"forceload remove {X} {Z}", tick=13)
    S.cmd("save-all flush", tick=17)
    S.cmd(f"forceload add {X} {Z}", tick=20)
    store(S, ps[6], 26, "run locate poi minecraft:butcher", how="success", prefix=far)
    store(S, ps[7], 26, "if block %d %d %d minecraft:smoker" % (X, Y, Z), how="success")
    store(S, ps[8], 26, "run locate poi minecraft:home", how="success", prefix=H)


def _fluid_channel(S, fluid, rule, conv):
    """Two sources with a one-block gap in a stone channel, source conversion rule `rule` set to `conv`."""
    S.rules(**{**RULES, rule: conv})
    bot = S.bot("Fc", -7.5, 0, -7.5)
    S.fill(-3, 0, 2, 3, 0, 2, "stone")
    S.fill(-3, 0, 4, 3, 0, 4, "stone")
    S.fill(-3, -1, 3, 3, -1, 3, "stone")
    S.block(-3, 0, 3, "stone")
    S.block(3, 0, 3, "stone")
    for x in (-1, 1):
        S.cmd("setblock %d %d %d %s" % (*S.abs(x, 0, 3), fluid), tick=2)
    S.cmd("setblock %d %d %d stone" % S.abs(0, 1, 3), tick=1)
    for x in (-2, -1, 0, 1, 2):
        S.watch(bot, None, S.blk(x, 0, 3), mode="final")
    S.watch(bot, None, S.blk(0, 0, 3), mode="shift", shift=2)


def m3_water_conversion_on(S):
    """BLOCK-06e: `water_source_conversion` true (default): two water sources with a one-block gap between them make the gap
    a source block."""
    _fluid_channel(S, "water", "water_source_conversion", True)


def m3_water_conversion_off(S):
    """BLOCK-06e: `water_source_conversion` false: the same layout leaves the gap as flowing water."""
    _fluid_channel(S, "water", "water_source_conversion", False)


def m3_lava_conversion_on(S):
    """BLOCK-06e: `lava_source_conversion` true: two lava sources with a gap make the gap a source (lava ticks every 30)."""
    _fluid_channel(S, "lava", "lava_source_conversion", True)


def m3_nether_ignition(S):
    """BLOCK-13g: a fire block placed inside an obsidian frame creates nether portal blocks in the nether; the same frame in the
    end does not. Probes read both frames."""
    S.rules(**RULES)
    S.bot("Ng", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 0)
    N = "execute in minecraft:the_nether run "
    E = "execute in minecraft:the_end run "
    S.setup.append(f"{N}forceload add {X} {Z} {X + 7} {Z + 7}")
    S.setup.append(f"{E}forceload add {X} {Z} {X + 7} {Z + 7}")
    NY, EY = 100, 70
    for pre, yy, t in ((N, NY, 3), (E, EY, 4)):
        S.cmd(f"{pre}fill {X} {yy - 1} {Z} {X + 5} {yy - 1} {Z + 4} stone", tick=t)
        S.cmd(f"{pre}fill {X + 1} {yy} {Z + 2} {X + 4} {yy + 4} {Z + 2} obsidian", tick=t)
        S.cmd(f"{pre}fill {X + 2} {yy + 1} {Z + 2} {X + 3} {yy + 3} {Z + 2} air", tick=t)
    S.cmd(f"{N}setblock {X + 2} {NY + 1} {Z + 2} fire", tick=6)
    S.cmd(f"{E}setblock {X + 2} {EY + 1} {Z + 2} fire", tick=7)
    ps = probes(S, 2)
    store(S, ps[0], 14, f"if block {X + 3} {NY + 2} {Z + 2} minecraft:nether_portal", how="success", prefix=N)
    store(S, ps[1], 14, f"if block {X + 3} {EY + 2} {Z + 2} minecraft:nether_portal", how="success", prefix=E)


def m3_harvest_drops(S):
    """BLOCK-12w: a bot with haste and an efficiency V pickaxe mines stone, diamond ore (plain pickaxe: the gem), coal ore with
    silk touch (the ore block), glass with silk touch, leaves with shears (the leaf block) and stone with shears (nothing):
    final inventory."""
    S.rules(**RULES)
    bot = S.bot("Hd", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Hd} minecraft:haste 999 4 true", tick=1)
    give(S, bot, "hotbar.0", "diamond_pickaxe[enchantments={efficiency:5}]")
    give(S, bot, "hotbar.1", "diamond_pickaxe[enchantments={efficiency:5,silk_touch:1}]")
    give(S, bot, "hotbar.2", "shears")
    X, Y, Z = S.abs(0, 0, 1)
    stages = [("stone", 0), ("diamond_ore", 0), ("coal_ore", 1), ("glass", 1), ("oak_leaves[persistent=true]", 2), ("stone", 2)]
    for i, (blk, slot) in enumerate(stages):
        t = 3 + 22 * i
        S.cmd(f"setblock {X} {Y} {Z} {blk}", tick=t)
        S.at(t + 1, lambda T, s=slot: T.bot(bot).hotbar(s))
        S.at(t + 3, lambda T: T.bot(bot).dig(X, Y, Z, 1, 0))
        S.at(t + 10, lambda T: T.bot(bot).dig(X, Y, Z, 1, 2))
    R = ("D1: a mined block's drop leaves with a random velocity (`ItemEntity` spawn draw) and is collected only when it stays inside the "
         "pickup box: which of the stacks reach the bot differs from run to run on both servers (vanilla lacked the cobblestone in round 6, "
         "Pumpkin in round 5)")
    S.record(bot, "Inventory", mode="final", known=R)
    S.watch(bot, None, "slot.39", "slot.40", "slot.41", "slot.42", "slot.43", mode="final", known=R)
    S.watch(bot, None, S.blk(0, 0, 1), mode="final")


def m3_map_clone(S):
    """ITEM-08f: an empty map used by the bot becomes a filled map; a second empty map and the filled map in the 2x2 crafting grid
    clone it (two filled maps with the same id). Final inventory."""
    S.rules(**RULES)
    bot = S.bot("Mk", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "map")
    give(S, bot, "hotbar.1", "map")
    S.at(3, lambda T: T.bot(bot).use_item())
    for t, (slot, b) in enumerate([(36, 0), (1, 1), (37, 0), (2, 1), (0, 0), (38, 0)], start=6):
        click(S, bot, t, slot, b)
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.0", mode="final")


def m3_map_extend(S):
    """ITEM-08f: a filled map surrounded by eight paper in a crafting table makes a map of the next zoom level (scale 1)."""
    S.rules(**RULES)
    bot = S.bot("Mx", 0.5, 0, 0.5)
    S.block(2, 0, 2, "crafting_table")
    give(S, bot, "hotbar.0", "map")
    give(S, bot, "hotbar.1", "paper 8")
    # tick 4, not 3: `m3_map_clone` uses its map at tick 3 in the same server run, and map ids are handed out in tick/player order
    # (vanilla served the extend scenario first, Pumpkin the clone first: clone id 1 vs 0)
    S.at(4, lambda T: T.bot(bot).use_item())
    use_on(S, bot, 6, 2, 0, 2)
    click(S, bot, 8, 37)
    click(S, bot, 9, 5)
    click(S, bot, 10, 38)
    for i, slot in enumerate((1, 2, 3, 4, 6, 7, 8, 9)):
        click(S, bot, 11 + i, slot, 1)
    click(S, bot, 20, 0)
    click(S, bot, 21, 37)
    S.at(23, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.0", mode="final")


def m3_recipe_unlock(S):
    """ITEM-08h: crafting a crafting table from four planks in the 2x2 inventory grid (right-click placement, shift-click the
    result) unlocks recipes: the recipe book of the bot and its inventory are compared."""
    S.rules(**RULES)
    bot = S.bot("Ru", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "oak_planks 4")
    click(S, bot, 4, 36)
    for i, slot in enumerate((1, 2, 3, 4)):
        click(S, bot, 5 + i, slot, 1)
    click(S, bot, 10, 0, 0, 1)
    S.record(bot, "recipeBook", "Inventory", mode="final")
    S.watch(bot, None, "slot.36", "slot.9", "slot.10", mode="final")


# ------------------------------------------------------------------------------------------------ items
def m3_durability_sites(S):
    """ITMS-11d: per-action durability use: flint and steel on a block, shears on a sheep, a hoe on dirt and a full-draw bow shot
    each cost 1 durability for a survival bot and nothing for a creative bot doing the same. Final inventories."""
    S.rules(**RULES)
    a = S.bot("Du", 0.5, 0, 0.5)
    c = S.bot("Dc", -3.5, 0, 0.5, gamemode="creative")
    sheep = S.summon("sheep", 0.5, 0, 3.5, NOAI + ",Sheared:0b")
    sheep2 = S.summon("sheep", -3.5, 0, 3.5, NOAI + ",Sheared:0b")
    S.block(3, 0, 1, "dirt")
    S.block(-1, 0, 1, "dirt")
    for b, dirt in ((a, (3, 0, 1)), (c, (-1, 0, 1))):
        give(S, b, "hotbar.0", "flint_and_steel")
        give(S, b, "hotbar.1", "shears")
        give(S, b, "hotbar.2", "diamond_hoe")
        give(S, b, "hotbar.3", "bow")
        give(S, b, "inventory.0", "arrow 16")
    for b, dirt, sh, f in ((a, (3, 0, 1), sheep, (1, -1, 3)), (c, (-1, 0, 1), sheep2, (-3, -1, 3))):
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        use_on(S, b, 4, *f)
        S.at(7, lambda T, b=b: T.bot(b).hotbar(1))
        at_entity(S, b, 8, sh)
        S.at(11, lambda T, b=b: T.bot(b).hotbar(2))
        use_on(S, b, 12, *dirt)
        S.at(15, lambda T, b=b: T.bot(b).hotbar(3))
        S.at(16, lambda T, b=b: T.bot(b).use_item())
        S.at(38, lambda T, b=b: T.bot(b).release_use())
        S.record(b, "Inventory", mode="final")
        S.record(b, "Inventory", mode="tick", known="D1: PROBE (round 8): per-tick view of the item, compare the vanishing tick and position with vanilla")
    S.watch(a, None, "slot.36", "slot.37", "slot.38", "slot.39", mode="final")


def m3_item_break(S):
    """ITMS-11e: the last point of durability of flint and steel (used on a block) and shears (used on a sheep) breaks the item: the
    item is gone, entity event 47/48-style break status and the break sound (pitch ignored) reach the client."""
    S.rules(**RULES)
    bot = S.bot("Ib", 0.5, 0, 0.5)
    sheep = S.summon("sheep", 0.5, 0, 3.5, NOAI + ",Sheared:0b")
    give(S, bot, "hotbar.0", "flint_and_steel[damage=63]")
    give(S, bot, "hotbar.1", "shears[damage=237]")
    S.at(3, lambda T: T.bot(bot).hotbar(0))
    use_on(S, bot, 4, 1, -1, 3)
    S.at(10, lambda T: T.bot(bot).hotbar(1))
    at_entity(S, bot, 11, sheep)
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.36", "slot.37", mode="final", events=("entity_event", "sound", "sound_entity"),
            event_ignore=("pitch", "pos", "seed"), event_shift=1)  # debug21: vanilla sends entity-bound sounds


# ------------------------------------------------------------------------------------------------ mobs
def m3_llama_spit(S):
    """MOB-28k: a llama_spit entity owned by a llama flies 3 blocks into a 100 HP zombie: the spit is removed and the zombie takes 1
    damage; a spit without owner does no damage."""
    S.rules(**RULES)
    S.bot("Ls", -7.5, 0, -7.5)
    llama = S.summon("llama", 0.5, 0, -2.5, NOAI)
    z1 = S.summon("zombie", 0.5, 0, 4.5, BIG)
    z2 = S.summon("zombie", 4.5, 0, 4.5, BIG)
    s1 = S.summon("llama_spit", 0.5, 1.6, 1.5, "Owner:%s,Motion:[0.0d,0.0d,0.5d]" % uuid_ints(llama), tick=2)
    s2 = S.summon("llama_spit", 4.5, 1.6, 1.5, "Motion:[0.0d,0.0d,0.5d]", tick=2)
    S.record(z1, "Health", mode="final")
    S.record(z2, "Health", mode="final")
    S.watch(M_first(S), s1, "present", mode="final")
    S.watch(M_first(S), s2, "present", mode="final")


def M_first(S):
    return S.bots[0][0]


def m3_cushion(S):
    """MOB-28g: a cushion entity summoned with NoAI stays where it is and exists (record of position; the entity type is absent
    on both servers if the version has none, which also matches)."""
    S.rules(**RULES)
    bot = S.bot("Cu", 0.5, 0, 0.5)
    c = S.summon("cushion", 2.5, 0, 3.5, NOAI)
    S.record(c, "Pos", "Rotation", mode="final")
    S.watch(bot, c, "present", "pos", mode="final")


SCENARIOS = [
    ("m3_cmd_feedback_results", m3_cmd_feedback_results, 32),
    ("m3_cmd_feedback_errors", m3_cmd_feedback_errors, 20),
    ("m3_locate_place", m3_locate_place, 18),
    ("cmd07_xp_time_rule_values", cmd07_xp_time_rule_values, 28),
    ("m3_data_item_components", m3_data_item_components, 18),
    ("m3_text_component_snbt", m3_text_component_snbt, 12),
    ("m3_chest_viewers", m3_chest_viewers, 44),
    ("m3_locked_container", m3_locked_container, 20),
    ("m3_loot_open", m3_loot_open, 20),
    ("m3_camel_saddle", m3_camel_saddle, 14),
    ("m3_allay_handover", m3_allay_handover, 16),
    ("m3_copper_golem_handover", m3_copper_golem_handover, 16),
    ("m3_merchant_sync", m3_merchant_sync, 20),
    ("m3_adv_rewards_order", m3_adv_rewards_order, 20),
    ("m3_vibration_sensors", m3_vibration_sensors, 40),
    ("m3_level_events", m3_level_events, 26),
    ("m3_time_progress", m3_time_progress, 62),
    ("m3_join_leave_chat", m3_join_leave_chat, 24),
    ("m3_player_files", m3_player_files, 24),
    ("m3_block_events", m3_block_events, 28),
    ("m3_biome_queries", m3_biome_queries, 14),
    ("m3_tag_reload", m3_tag_reload, 52),
    ("m3_poi_lifecycle", m3_poi_lifecycle, 32),
    ("m3_water_conversion_on", m3_water_conversion_on, 40),
    ("m3_water_conversion_off", m3_water_conversion_off, 40),
    ("m3_lava_conversion_on", m3_lava_conversion_on, 110),
    ("m3_nether_ignition", m3_nether_ignition, 20),
    ("m3_harvest_drops", m3_harvest_drops, 140),
    ("m3_map_clone", m3_map_clone, 16),
    ("m3_map_extend", m3_map_extend, 28),
    ("m3_recipe_unlock", m3_recipe_unlock, 16),
    ("m3_durability_sites", m3_durability_sites, 48),
    ("m3_item_break", m3_item_break, 18),
    ("m3_llama_spit", m3_llama_spit, 20),
    ("m3_cushion", m3_cushion, 10),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
