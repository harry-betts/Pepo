"""Live L3 menu traces (vanilla 26.3 server vs Pumpkin, bots): click validation (MENU-01b), carried/cursor sync and quick-craft
drags (MENU-01c), equipment broadcast (MENU-01d), creative slots and pick block (MENU-02), a crafting table flow (MENU-03), furnace
fuel remainders (MENU-04), anvil / grindstone / stonecutter / loom flows (MENU-05), seeded loot chests and lid events (MENU-06),
hand swaps and attribute refresh (MENU-09) and remote changes / auto close (MENU-10). Same DSL as live_l2_items.py
(`tools/parity/live_lib.py`); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`. NOT RUN when written (code-only round).
Menu slots: player inventory menu 5-8 armor, 9-35 main, 36-44 hotbar, 45 offhand; crafting table 0 result, 1-9 grid, 10-36 main,
37-45 hotbar; furnace/blast 0 input, 1 fuel, 2 output, 3-29 main, 30-38 hotbar; anvil 0/1 input, 2 result, 3-29 main, 30-38 hotbar;
grindstone same; stonecutter 0 input, 1 result, 2-28 main, 29-37 hotbar; loom 0 banner, 1 dye, 2 pattern, 3 result, 4-30 main,
31-39 hotbar; chest (3 rows) 0-26 / 27-53 / 54-62."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_menu"
AREA = "L3 menu traces: click validation, cursor sync, creative, crafting flow, furnace remainders, station flows, loot chests (live, bot)"

RULES = dict(difficulty="normal", time=6000, players_sleeping_percentage=100)
EV = dict(events=("open_screen", "container_set_content", "container_set_slot", "container_close", "set_cursor_item"),
          event_ignore=("state",))
D59_DATA = ("D59: the furnace data (burn/cook progress) changed by the block entity tick reaches the menu one tick later: Pumpkin broadcasts "
            "menus in the player tick, which runs before the world tick (vanilla: after)")
D1 = "D1: random draw (furnace xp fraction / grindstone xp / anvil break)"
D60 = "D60: wire-equivalent encoding"
D1_SEED = ("D1: random draw (the enchantment seed rerolled by an enchant is `Player.random.nextInt()`, an entity random stream "
           "Pumpkin does not reproduce: the new seed and the offers derived from it differ)")


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def floor(S, x0=-12, z0=-8, x1=12, z1=8):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def click(S, bot, tick, slot, button=0, mode=0):
    S.at(tick, lambda T: T.bot(bot).container_click(slot, button, mode))


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face)))


def close(S, bot, tick):
    S.at(tick, lambda T: T.bot(bot).close_container())


def button(S, bot, tick, btn):
    def go(T):
        from proto import W
        b = T.bot(bot)
        b.send("container_button_click", W().varint(b.open_container_id()).varint(btn).bytes())
    S.at(tick, go)


def raw_click(S, bot, tick, state, slot, button=0, mode=0, container=None):
    """`container_click` with an explicit (possibly stale) state id; container None = the menu open at that tick."""
    def go(T):
        from proto import W
        b = T.bot(bot)
        cid = b.open_container_id() if container is None else container
        b.send("container_click", W().varint(cid).varint(state).i16(slot).u8(button & 0xFF)
               .varint(mode).varint(0).bool(False).bytes())
    S.at(tick, go)


def U(h):
    return L.hyphen(h.uuid)


def inv_watch(S, bot, slots):
    S.record(bot, "Inventory")
    S.watch(bot, None, "held", *[f"slot.{n}" for n in slots], **EV)


# ------------------------------------------------------------------------------------------------ MENU-01b
def menu01_click_validation(S):
    """MENU-01b: `container_click` validation in an open chest: a click on slot 99 (outside the menu) and slot -5, button 2 and 3 in
    pickup mode, a swap with hotbar key 12 (invalid), a clone click in survival (needs creative), a throw-all with a stale state id,
    a stale-state pickup, a click on window id 77 (unknown) and, after the garbage, one valid pickup and place. Compared: window ids,
    container_set_slot/content resyncs (state ids ignored) and the inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mv", 0.5, 0, 0.5)
    S.block(1, 0, 3, 'chest[facing=north,type=single]{Items:[{Slot:0b,id:"minecraft:stone",count:30},'
                     '{Slot:1b,id:"minecraft:dirt",count:12},{Slot:13b,id:"minecraft:apple",count:5}]}')
    give(S, bot, "hotbar.0", "oak_log 8")
    use_on(S, bot, 3, 1, 0, 3, 2)
    garbage = [(99, 0, 0), (-5, 0, 0), (0, 2, 0), (0, 3, 0), (0, 12, 2), (1, 0, 3), (13, 1, 4)]
    for i, (slot, btn, mode) in enumerate(garbage):
        click(S, bot, 6 + i, slot, btn, mode)
    raw_click(S, bot, 14, 4242, 1, 0, 0)
    raw_click(S, bot, 15, 0, 0, 0, 0, container=77)
    click(S, bot, 17, 1)
    click(S, bot, 18, 5)
    click(S, bot, 19, 5, 1)
    close(S, bot, 21)
    inv_watch(S, bot, (9, 10, 11, 36, 37))


# ------------------------------------------------------------------------------------------------ MENU-01c
def menu01_cursor_drag_sync(S):
    """MENU-01c: cursor and slot synchronisation in the player inventory menu: pick up a stack (carried item), right-click one
    onto an empty slot, a left quick-craft drag of the carried stone over three main slots, a right drag over two slots,
    a double-click collect (pickup all) gathering the stone stacks, a swap with hotbar key 1, an offhand swap (key 40), a
    throw of one and a stack, and a click outside with the cursor. Cursor (set_cursor_item), slot packets (state ids ignored)
    and the inventory each tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mc", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "stone 64")
    give(S, bot, "hotbar.1", "stone 20")
    give(S, bot, "hotbar.2", "apple 5")
    give(S, bot, "inventory.0", "stone 30")
    give(S, bot, "inventory.1", "apple 3")
    steps = [(36, 0, 0), (12, 1, 0),                                      # pick up 64 stone; put one into slot 12
             (-999, 0, 5), (10, 1, 5), (11, 1, 5), (13, 1, 5), (-999, 2, 5),     # left drag over 10, 11, 13
             (-999, 4, 5), (14, 5, 5), (15, 5, 5), (-999, 6, 5),                  # right drag over 14, 15
             (9, 0, 6),                                                            # pickup all of the stone type
             (9, 0, 0), (37, 1, 2), (38, 40, 2), (39, 0, 4), (39, 1, 4), (-999, 0, 0), (-999, 1, 0)]
    for i, (slot, btn, mode) in enumerate(steps):
        click(S, bot, 4 + 2 * i, slot, btn, mode)
    inv_watch(S, bot, (9, 10, 11, 12, 13, 14, 15, 36, 37, 38, 39, 45))


# ------------------------------------------------------------------------------------------------ MENU-01d
def menu01_equipment_broadcast(S):
    """MENU-01d: equipment changes seen by another player: an observer joins first; the worker moves armor into the four armor
    slots by menu clicks (pick up, place), swaps the offhand with `F` and a swap click (key 40), selects other hotbar slots
    (main hand change) and drops the held item. The observer's view of equipment.mainhand/offhand/head/chest/legs/feet and its
    equipment packets every tick."""
    S.rules(**RULES)
    floor(S)
    obs = S.bot("Mo", 4.5, 0, 0.5)
    w = S.bot("Mw", 0.5, 0, 0.5)
    for i, it in enumerate(["iron_helmet", "iron_chestplate", "iron_leggings", "iron_boots", "shield", "iron_sword", "apple 3"]):
        give(S, w, f"hotbar.{i}", it)
    for i, slot in enumerate((36, 37, 38, 39)):
        click(S, w, 4 + 4 * i, slot, 0, 0)
        click(S, w, 6 + 4 * i, 5 + i, 0, 0)
    t = 22
    S.at(t, lambda T: T.bot(w).hotbar(4))
    S.at(t + 2, lambda T: T.bot(w).swap_hands())
    S.at(t + 4, lambda T: T.bot(w).hotbar(5))
    click(S, w, t + 6, 41, 40, 2)
    S.at(t + 8, lambda T: T.bot(w).hotbar(6))
    S.at(t + 10, lambda T: T.bot(w).drop())
    S.at(t + 12, lambda T: T.bot(w).drop(stack=True))
    for sl in ("mainhand", "offhand", "head", "chest", "legs", "feet"):
        S.watch(obs, w, f"equipment.{sl}")
    S.watch(obs, None, events=("set_equipment", "entity_event"))
    S.record(w, "Inventory", "equipment")


# ------------------------------------------------------------------------------------------------ MENU-02
def menu02_creative_slots(S):
    """MENU-02: creative inventory packets: stone x64 into a hotbar slot, stone x32 into another (an over-stacked count disconnects vanilla: D70), an item with count
    0 (cleared slot), an armor slot and the offhand, a drop through slot -1 (item entity spawns), clearing a slot, and pick block
    (`pick_item_from_block`) on a named chest with and without block entity data, on stone, bedrock and air. Inventory slots
    and slot packets every tick; the dropped item's presence."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Cc", 0.5, 0, 0.5, gamemode="creative")
    S.block(-2, 0, 3, 'chest[facing=north]{CustomName:\'"Named"\',Items:[{Slot:0b,id:"minecraft:stone",count:3}]}')
    S.block(0, 0, 3, "stone")
    S.block(2, 0, 3, "bedrock")
    X, Y, Z = S.abs(0, 0, 3)
    steps = [lambda b: b.set_creative_slot(36, "stone", 64), lambda b: b.set_creative_slot(37, "stone", 32),
             lambda b: b.set_creative_slot(38, "apple", 0), lambda b: b.set_creative_slot(6, "iron_chestplate"),
             lambda b: b.set_creative_slot(45, "shield"), lambda b: b.set_creative_slot(-1, "apple", 3),
             lambda b: b.set_creative_slot(36, None), lambda b: b.pick_block(X - 2, Y, Z, False),
             lambda b: b.pick_block(X - 2, Y, Z, True), lambda b: b.pick_block(X, Y, Z, False),
             lambda b: b.pick_block(X + 2, Y, Z, False), lambda b: b.pick_block(X + 1, Y + 3, Z, False)]
    for i, f in enumerate(steps):
        S.at(3 + 2 * i, lambda T, f=f: f(T.bot(bot)))
    inv_watch(S, bot, (36, 37, 38, 39, 40, 6, 45))
    S.watch(bot, "item#1", "present", mode="final")


# ------------------------------------------------------------------------------------------------ MENU-03
def menu03_crafting_table_flow(S):
    """MENU-03: crafting table menu flow: four logs placed in a grid slot and shift-clicked out as planks (repeated crafting), planks
    placed one per slot with right clicks into a crafting table recipe (result taken to the cursor and put down), a stone pickaxe
    shape (cobblestone row + two sticks, shift-click result), two damaged iron pickaxes combined (repair recipe), a result click
    while the cursor holds another item (refused), and the menu closed with ingredients left in the grid (returned to the inventory).
    Inventory, result slot and slot packets (state ids ignored) every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mf", 0.5, 0, 0.5)
    S.block(1, 0, 2, "crafting_table")
    give(S, bot, "container.0", "oak_log 4")           # menu 10
    give(S, bot, "container.1", "stick 4")             # 11
    give(S, bot, "container.2", "iron_ingot 3")        # 12
    give(S, bot, "container.3", "cobblestone 3")       # 13
    give(S, bot, "container.4", "oak_planks 8")        # 14
    give(S, bot, "container.5", "iron_pickaxe[damage=100]")   # 15
    give(S, bot, "container.6", "iron_pickaxe[damage=150]")   # 16
    give(S, bot, "container.7", "dirt 5")              # 17
    use_on(S, bot, 3, 1, 0, 2, 1)
    seq = [(10, 0, 0), (1, 0, 0), (0, 0, 1),                      # logs -> grid -> shift-click planks out
           (14, 0, 0), (1, 1, 0), (2, 1, 0), (4, 1, 0), (5, 1, 0), (0, 0, 0), (38, 0, 0), (14, 0, 0),   # crafting table
           (13, 0, 0), (1, 1, 0), (2, 1, 0), (3, 1, 0), (13, 0, 0), (11, 0, 0), (5, 1, 0), (8, 1, 0), (11, 0, 0), (0, 0, 1),   # pickaxe
           (15, 0, 0), (1, 0, 0), (16, 0, 0), (2, 0, 0), (0, 0, 0), (39, 0, 0),                          # repair
           (17, 0, 0), (0, 0, 0), (17, 0, 0), (12, 0, 0), (1, 0, 0)]                                      # refused result, leftovers
    for i, (slot, btn, mode) in enumerate(seq):
        click(S, bot, 6 + i, slot, btn, mode)
    close(S, bot, 6 + len(seq) + 2)
    inv_watch(S, bot, (10, 11, 12, 13, 14, 15, 16, 17, 36, 37, 38, 39, 40))


# ------------------------------------------------------------------------------------------------ MENU-04
def menu04_furnace_fuel_remainder(S):
    """MENU-04: fuel remainders and recipe data: a furnace and a blast furnace each filled with raw gold (xp 1.0, integral) and a
    lava bucket as fuel (the burning fuel runs out at tick 5; the next item consumes the bucket and leaves an empty bucket in the fuel
    slot); the first smelted ingot appears 10 ticks in; the bot opens each, shift-clicks the output (xp on take), clicks the fuel
    slot and closes. Inventory, XpTotal and the menu data packets (burn / cook progress) every tick."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Fa", -2.5, 0, 0.5)
    b = S.bot("Fb", 3.5, 0, 0.5)
    S.block(-2, 0, 3, 'furnace[facing=north,lit=true]{Items:[{Slot:0b,id:"minecraft:raw_gold",count:3},'
                      '{Slot:1b,id:"minecraft:lava_bucket",count:1}],cooking_time_spent:190,cooking_total_time:200,'
                      'lit_time_remaining:5,lit_total_time:20000}')
    S.block(4, 0, 3, 'blast_furnace[facing=north,lit=true]{Items:[{Slot:0b,id:"minecraft:raw_gold",count:3},'
                     '{Slot:1b,id:"minecraft:lava_bucket",count:1}],cooking_time_spent:90,cooking_total_time:100,'
                     'lit_time_remaining:5,lit_total_time:20000}')
    for bot, bx in ((a, -2), (b, 4)):
        use_on(S, bot, 3, bx, 0, 3, 2)
        click(S, bot, 20, 2, 0, 1)
        click(S, bot, 22, 1, 0, 0)
        click(S, bot, 24, 1, 0, 0)
        click(S, bot, 30, 2, 0, 0)
        click(S, bot, 32, 30, 0, 0)
        close(S, bot, 34)
        S.record(bot, "Inventory", "XpTotal", "XpLevel")
        S.watch(bot, None, "held", "xp", "slot.36", "slot.37", "slot.38", event_known=("container_set_data", D59_DATA),
                **{**EV, "events": EV["events"] + ("container_set_data",)})


# ------------------------------------------------------------------------------------------------ MENU-05
def menu05_anvil_flow(S):
    """MENU-05 (anvil): a bot with 30 levels shift-clicks a damaged iron sword and iron ingots into the anvil, renames it
    (`rename_item`), takes the result (levels spent, ingots consumed in the cost order), combines the repaired sword with an
    enchanted book, then closes the menu with an item in the input slots (returned). The anvil's 12% break chance is random (not
    observed: the bot does not watch the block). Inventory, XpLevel and the menu data packets (cost) every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mn", 0.5, 0, 0.5)
    S.block(1, 0, 3, "anvil[facing=north]")
    give(S, bot, "hotbar.0", "iron_sword[damage=100]")
    give(S, bot, "hotbar.1", "iron_ingot 5")
    give(S, bot, "hotbar.2", "enchanted_book[stored_enchantments={sharpness:3}]")
    give(S, bot, "hotbar.3", "iron_pickaxe[damage=30]")
    S.cmd("xp set {bot:Mn} 30 levels", tick=1)
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 6, 30, 0, 1)
    click(S, bot, 8, 31, 0, 1)
    S.at(10, lambda T: T.bot(bot).rename_item("Blade"))
    click(S, bot, 12, 2, 0, 1)
    click(S, bot, 15, 30, 0, 1)
    click(S, bot, 17, 32, 0, 1)
    click(S, bot, 19, 2, 0, 1)
    click(S, bot, 22, 33, 0, 1)
    S.at(24, lambda T: T.bot(bot).rename_item(""))
    close(S, bot, 27)
    S.record(bot, "Inventory", "XpLevel", "XpTotal")
    S.watch(bot, None, "held", "xp", *[f"slot.{n}" for n in range(36, 41)],
            **{**EV, "events": EV["events"] + ("container_set_data",)})


def menu05_grindstone_flow(S):
    """MENU-05 (grindstone): an enchanted sword (sharpness III, unbreaking II, a curse) goes in with shift-click, the result (curses
    stay, other enchantments removed) is taken by shift-click; a damaged pickaxe pair is combined (repair bonus 5%); the closed menu
    returns an item left in the inputs. The disenchant experience has a random part (D1): XpTotal is tolerated, the item flow is exact."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mg", 0.5, 0, 0.5)
    S.block(1, 0, 3, "grindstone[face=floor,facing=north]")
    give(S, bot, "hotbar.0", "iron_sword[enchantments={sharpness:3,unbreaking:2,binding_curse:1}]")
    give(S, bot, "hotbar.1", "iron_pickaxe[damage=100]")
    give(S, bot, "hotbar.2", "iron_pickaxe[damage=150]")
    give(S, bot, "hotbar.3", "diamond_sword[enchantments={mending:1}]")
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 6, 30, 0, 1)
    click(S, bot, 8, 2, 0, 1)
    click(S, bot, 11, 31, 0, 1)
    click(S, bot, 13, 32, 0, 1)
    click(S, bot, 15, 2, 0, 1)
    click(S, bot, 18, 33, 0, 1)
    close(S, bot, 21)
    S.record(bot, "Inventory")
    S.record(bot, "XpLevel", "XpTotal", mode="final", known=D1)
    S.watch(bot, None, "held", *[f"slot.{n}" for n in range(36, 41)], **{**EV, "events": EV["events"] + ("container_set_data",)})


def menu05_stonecutter_loom_buttons(S):
    """MENU-05 (stonecutter, loom): bot A puts 8 stone in a stonecutter and takes three different recipes in turn (button 0, 2 and
    5; shift-click result); bot B puts a banner and dye in a loom and selects the patterns for buttons 1, 4 and 9, taking each result
    (a banner is a single item, so each take uses a fresh banner). Inventory, slot packets and the menu data packets."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Ma", -3.5, 0, 0.5)
    b = S.bot("Mb", 4.5, 0, 0.5)
    S.block(-3, 0, 3, "stonecutter[facing=north]")
    S.block(4, 0, 3, "loom[facing=north]")
    give(S, a, "hotbar.0", "stone 8")
    use_on(S, a, 3, -3, 0, 3, 2)
    for i, btn in enumerate((0, 2, 5)):
        t = 6 + 8 * i
        if i == 0:
            click(S, a, t, 29, 0, 1)
        button(S, a, t + 2, btn)
        click(S, a, t + 4, 1, 0, 1)
    close(S, a, 32)
    for i in range(3):
        give(S, b, f"hotbar.{i}", "white_banner")
    give(S, b, "hotbar.3", "red_dye 8")
    use_on(S, b, 3, 4, 0, 3, 2)
    for i, btn in enumerate((1, 4, 9)):
        t = 6 + 10 * i
        click(S, b, t, 31 + i, 0, 1)
        if i == 0:
            click(S, b, t + 1, 34, 0, 1)
        button(S, b, t + 3, btn)
        click(S, b, t + 5, 3, 0, 1)
    close(S, b, 40)
    for bot in (a, b):
        S.record(bot, "Inventory")
        S.watch(bot, None, "held", *[f"slot.{n}" for n in range(36, 41)], **{**EV, "events": EV["events"] + ("container_set_data",)})


# ------------------------------------------------------------------------------------------------ MENU-06
def menu06_loot_seed_chests(S):
    """MENU-06d/MENU-06f: loot generation on first open with fixed seeds: a chest (simple dungeon table, seed 12345), a barrel (abandoned
    mineshaft, seed 777), a shulker box (village weaponsmith, seed 5). Opened and closed in turn: the generated contents
    (container_set_content), the lid block events and open/close sounds (pitch ignored; one tick of sound shift)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ml", 0.5, 0, 0.5)
    S.block(-2, 0, 3, 'chest[facing=north]{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:12345L}')
    S.block(0, 0, 3, 'barrel[facing=up]{LootTable:"minecraft:chests/abandoned_mineshaft",LootTableSeed:777L}')
    S.block(2, 0, 3, 'shulker_box{LootTable:"minecraft:chests/village/village_weaponsmith",LootTableSeed:5L}')
    for i, bx in enumerate((-2, 0, 2)):
        t = 3 + i * 14
        use_on(S, bot, t, bx, 0, 3, 2 if bx != 0 else 1)
        close(S, bot, t + 8)
    S.watch(bot, None, **EV)
    S.watch(bot, None, events=("block_event", "sound"), event_ignore=("pitch", "seed"), event_shift=1)


# ------------------------------------------------------------------------------------------------ MENU-09
def menu09_hand_swaps_attributes(S):
    """MENU-09: held-item changes and attribute refresh: a netherite sword is swapped to the offhand (its attack modifiers leave with the
    mainhand slot) and back, a stick with an armor modifier for the mainhand slot is selected, an item with an `any` slot modifier is
    selected and moved to the offhand with `F`, the held item and a stack are dropped and the first slot re-selected. The bot's attributes
    (armor, attack damage, speed) every tick, held/offhand slots and an observer's view of the mainhand/offhand."""
    S.rules(**RULES)
    floor(S)
    obs = S.bot("Mo", 4.5, 0, 0.5)
    w = S.bot("Mh", 0.5, 0, 0.5)
    give(S, w, "hotbar.0", "netherite_sword")
    give(S, w, "hotbar.1", 'stick[attribute_modifiers=[{type:"minecraft:armor",id:"parity:main",amount:5,operation:"add_value",slot:"mainhand"}]]')
    give(S, w, "hotbar.2", 'stick 4[attribute_modifiers=[{type:"minecraft:armor_toughness",id:"parity:any",amount:2,operation:"add_value",slot:"any"}]]')
    give(S, w, "hotbar.3", 'stick[attribute_modifiers=[{type:"minecraft:armor",id:"parity:off",amount:3,operation:"add_value",slot:"offhand"}]]')
    plan = [("swap", 0), ("swap", 0), ("hot", 1), ("hot", 2), ("swap", 0), ("hot", 3), ("swap", 0), ("drop", 0), ("hot", 0)]
    for i, (kind, n) in enumerate(plan):
        t = 4 + 3 * i
        if kind == "swap":
            S.at(t, lambda T: T.bot(w).swap_hands())
        elif kind == "hot":
            S.at(t, lambda T, n=n: T.bot(w).hotbar(n))
        else:
            S.at(t, lambda T: T.bot(w).drop())
            S.at(t + 1, lambda T: T.bot(w).drop(stack=True))
    S.record(w, "attributes", "Inventory", "SelectedItemSlot")
    S.watch(w, None, "held", "slot.36", "slot.37", "slot.38", "slot.39", "slot.45", **{"events": ("container_set_slot", "set_held_slot"),
                                                                                       "event_ignore": ("state",)})
    for sl in ("mainhand", "offhand"):
        S.watch(obs, w, f"equipment.{sl}")


# ------------------------------------------------------------------------------------------------ MENU-10
def menu10_remote_changes(S):
    """MENU-10: remote inventory changes and auto close: a bot with a chest open sees `/item replace block` and a hopper pulling items
    out of that chest (slot updates), then the chest is removed (menu closes); a barrel is opened and the bot teleported 12 blocks away
    (menu closes by distance); a chest is opened and the bot killed (menu closes with the death), respawn (random point: Pos
    excluded). Window ids, open_screen / container_close / slot packets (state ids ignored) and the inventory every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mr", 0.5, 0, 0.5)
    S.block(-2, 0, 3, 'chest[facing=north]{Items:[{Slot:0b,id:"minecraft:stone",count:30},{Slot:1b,id:"minecraft:dirt",count:12}]}')
    S.block(-2, -1, 3, 'hopper[facing=down]')
    S.block(-2, -2, 3, 'barrel[facing=up]')
    S.block(2, 0, 3, 'barrel[facing=up]{Items:[{Slot:0b,id:"minecraft:apple",count:5}]}')
    S.block(0, 0, 3, 'chest[facing=north]{Items:[{Slot:0b,id:"minecraft:stone",count:3}]}')
    X, Y, Z = S.abs(-2, 0, 3)
    use_on(S, bot, 3, -2, 0, 3, 2)
    S.cmd(f"item replace block {X} {Y} {Z} container.5 with diamond 4", tick=8)
    S.cmd(f"setblock {X} {Y} {Z} air", tick=26)
    use_on(S, bot, 32, 2, 0, 3, 2)
    X2, Y2, Z2 = S.abs(0.5, 0, 15.5)
    S.cmd(f"tp {{bot:Mr}} {X2} {Y2} {Z2}", tick=38)
    S.cmd("tp {bot:Mr} %d %d %d" % S.abs(0.5, 0, 0.5), tick=46)
    use_on(S, bot, 52, 0, 0, 3, 2)
    S.cmd("kill {bot:Mr}", tick=58)
    S.at(70, lambda T: T.bot(bot).respawn())
    S.record(bot, "Inventory", "Health")
    S.exclude(bot, "Pos", "respawn point search draws from the level random")
    S.watch(bot, None, "held", "health", *[f"slot.{n}" for n in (9, 10, 11, 36, 37)],
            event_known=('"count": 26, "id": "stone"', "D59: the hopper's transfer of the last stone and the removal of the chest fall in the same tick; "
                         "vanilla's player tick (menu broadcast) runs after the world tick, Pumpkin's before it"), **EV)


def menu10_dimension_close(S):
    """MENU-10: a chest menu is open when the bot changes dimension (`execute in the_nether run tp`): window id, container_close
    and slot packets, and a second open after coming back (window ids continue); the inventory every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Md", 0.5, 0, 0.5)
    S.block(-2, 0, 3, 'chest[facing=north]{Items:[{Slot:0b,id:"minecraft:stone",count:5}]}')
    use_on(S, bot, 3, -2, 0, 3, 2)
    S.cmd("execute in minecraft:the_nether run tp {bot:Md} 0 80 0", tick=10)
    S.cmd("execute in minecraft:overworld run tp {bot:Md} %d %d %d" % S.abs(0.5, 0, 0.5), tick=30)
    use_on(S, bot, 40, -2, 0, 3, 2)
    S.record(bot, "Inventory")
    S.watch(bot, None, "held", **EV)


def _sweep_place(S, bot_h, tick0, shift, per_tick=8, total=2600):
    """`place_recipe` over every display id (see live_l1_extra `_sweep`): only the single unlocked recipe can be placed."""
    def batch(first):
        def go(T):
            from proto import W
            b = T.bot(bot_h)
            cid = b.open_container_id()
            for i in range(first, min(first + per_tick, total)):
                if i != b.unlocked_display_id():   # 26.4 vanilla kicks for a display id past the end of its list
                    continue
                b.send("place_recipe", W().varint(cid).varint(i).bool(shift).bytes())
        return go
    n = 0
    for first in range(0, total, per_tick):
        S.at(tick0 + n, batch(first))
        n += 1
    return tick0 + n


def menu04_recipe_book_furnace(S):
    """MENU-04: recipe book fill of a furnace, a blast furnace and a smoker menu: with only the raw iron smelting recipe unlocked
    (and 12 raw iron in the inventory) a sweep of `place_recipe` display ids fills the ingredient slot (normal place: one item,
    shift place: the whole stack); a second place over a filled slot swaps the stack back. Menu slots 0..2 (ingredient, fuel,
    result) and the final inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mq", 0.5, 0, 0.5)
    S.block(1, 0, 3, "furnace[facing=north]")
    S.cmd("recipe take {bot:Mq} *", tick=1)
    S.cmd("recipe give {bot:Mq} minecraft:iron_ingot_from_smelting_raw_iron", tick=2)
    give(S, bot, "hotbar.0", "raw_iron 12", tick=2)
    use_on(S, bot, 6, 1, 0, 3, 2)
    t = _sweep_place(S, bot, 10, False)
    S.at(t + 3, lambda T: T.bot(bot).close_container())
    use_on(S, bot, t + 7, 1, 0, 3, 2)
    t2 = _sweep_place(S, bot, t + 11, True)
    S.at(t2 + 3, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.0", "slot.1", "slot.2", mode="final")
    S.watch(bot, None, "slot.0", "slot.1", "slot.2", mode="seq", window=(t - 8, t + 2))


def menu03_dynamic_recipes(S):
    """MENU-03: dynamic (special) crafting recipes in a table menu: a shield and a red banner (shield decoration, the banner
    pattern component), paper and two gunpowder (firework rockets, flight duration 1), leather armor with two dyes (colour
    blend), a book-less fireworks star-free rocket and an invalid combination (stone + banner: no result); each result is
    shift-clicked out. Inventory, grid/result slot packets (state ids ignored) every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Md", 0.5, 0, 0.5)
    S.block(1, 0, 2, "crafting_table")
    for i, it in enumerate(("shield", "red_banner", "paper", "gunpowder 3", "leather_chestplate", "red_dye", "blue_dye", "stone")):
        give(S, bot, f"container.{i}", it)
    use_on(S, bot, 3, 1, 0, 2, 1)
    seq = [(10, 0, 0), (1, 0, 0), (11, 0, 0), (2, 0, 0), (0, 0, 1),                                  # shield + banner
           (12, 0, 0), (1, 0, 0), (13, 0, 0), (2, 1, 0), (3, 1, 0), (13, 0, 0), (0, 0, 1),         # rocket
           (14, 0, 0), (1, 0, 0), (15, 0, 0), (2, 0, 0), (16, 0, 0), (3, 0, 0), (0, 0, 1),         # dyed armor
           (17, 0, 0), (1, 0, 0), (2, 0, 0), (0, 0, 1)]                                              # stone + put-back: no result
    for i, (slot, btn, mode) in enumerate(seq):
        click(S, bot, 6 + i, slot, btn, mode)
    close(S, bot, 6 + len(seq) + 2)
    inv_watch(S, bot, (10, 11, 12, 13, 14, 15, 16, 17, 36, 37, 38, 39, 40))


def menu03_remainders(S):
    """MENU-03: result taking with remainders: a cake (three milk buckets, two sugar, an egg, three wheat) crafted in a table menu
    leaves three empty buckets in the grid; the result is shift-clicked, then taken a second time with nothing left (no result),
    and the menu closed with the buckets in the grid (returned to the inventory). Inventory, grid and result slot packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mr", 0.5, 0, 0.5)
    S.block(1, 0, 2, "crafting_table")
    for i, it in enumerate(("milk_bucket", "milk_bucket", "milk_bucket", "sugar 2", "egg", "wheat 3")):
        give(S, bot, f"container.{i}", it)
    use_on(S, bot, 3, 1, 0, 2, 1)
    seq = [(10, 0, 0), (1, 0, 0), (11, 0, 0), (2, 0, 0), (12, 0, 0), (3, 0, 0),
           (13, 0, 0), (4, 1, 0), (6, 1, 0), (14, 0, 0), (5, 0, 0),
           (15, 0, 0), (7, 1, 0), (8, 1, 0), (9, 1, 0), (0, 0, 1), (0, 0, 1)]
    for i, (slot, btn, mode) in enumerate(seq):
        click(S, bot, 6 + i, slot, btn, mode)
    close(S, bot, 6 + len(seq) + 2)
    inv_watch(S, bot, (10, 11, 12, 13, 14, 15, 36, 37, 38, 39, 40))


def menu03_book_copy(S):
    """ITMS-05/MENU-03: book cloning in a table menu: a written book (generation 0) + a writable book gives the original and a
    generation 1 copy (shift-clicked out), a generation 1 book + a writable book gives a generation 2 copy, a generation 2 book
    gives a generation 3 (tattered) copy that cannot be copied again (no result), and a written book alone gives no result.
    Inventory, grid and result slot packets (state ids ignored) every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mb", 0.5, 0, 0.5)
    S.block(1, 0, 2, "crafting_table")
    wb = 'written_book[written_book_content={title:"T",author:"A",pages:["x"],generation:%d}]'
    items = [wb % 0, "writable_book", wb % 1, "writable_book", wb % 2, "writable_book", wb % 3, "writable_book"]
    for i, it in enumerate(items):
        give(S, bot, f"container.{i}", it)
    use_on(S, bot, 3, 1, 0, 2, 1)
    seq = []
    for k in range(4):
        base = 10 + 2 * k
        seq += [(base, 0, 0), (1, 0, 0), (base + 1, 0, 0), (2, 0, 0), (0, 0, 1)]
        seq += [(1, 0, 1), (2, 0, 1)]                      # grid back to the inventory
    for i, (slot, btn, mode) in enumerate(seq):
        click(S, bot, 6 + i, slot, btn, mode)
    close(S, bot, 6 + len(seq) + 2)
    inv_watch(S, bot, tuple(range(10, 18)) + (36, 37, 38, 39, 40))


def _enchant_rings(S, tx, tz, power):
    """Bookshelves for an enchanting table at relative (tx, 0, tz): the ring at distance 2 (vanilla `BOOKSHELF_OFFSETS`, the cell halfway to
    the table stays air), `power` shelves on the ground level first (corner (2,2) skipped: 15 shelves), then the upper level."""
    ring = [(dx, dz) for dx in range(-2, 3) for dz in range(-2, 3) if max(abs(dx), abs(dz)) == 2 and (dx, dz) != (2, 2)]
    cells = [(dx, 0, dz) for dx, dz in ring] + [(dx, 1, dz) for dx, dz in ring]
    for dx, dy, dz in cells[:power]:
        S.block(tx + dx, dy, tz + dz, "bookshelf")


def menu05_enchanting_seeded(S):
    """MENU-05 (enchanting table, live): the bot's `XpSeed` is preset in the player file on both servers (non-random offers). Table A has no
    bookshelves, table B 15. At each table the bot (30 levels, 20 lapis) puts a diamond sword and lapis in (shift-click: offers, clues and
    seed in the `container_set_data` packets), clicks button 1 (second offer: needs 2 lapis and a level cost) and takes the enchanted
    sword back (at table A the bot has 1 level and the press is refused, so table B still uses the preset seed); an unused book is put in
    (its offers come from the rerolled seed: D1), an invalid button id (5) and a button without enough levels (xp set 0, button 2) are ignored;
    the menu closes with the book in the input slot (returned). Inventory, XpLevel/XpTotal, slot and data packets every tick. The enchantment
    seed reroll after an enchant (Player.random) is exercised by `menu05_enchanting_reroll`."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mt", -2.5, 0, 0.5, xp_seed=0x1234560)
    S.block(-6, 0, 3, "enchanting_table")
    S.block(4, 0, 3, "enchanting_table")
    _enchant_rings(S, 4, 3, 15)
    give(S, bot, "hotbar.0", "diamond_sword")
    give(S, bot, "hotbar.1", "lapis_lazuli 20")
    give(S, bot, "hotbar.2", "book")
    S.cmd("xp set {bot:Mt} 30 levels", tick=1)
    use_on(S, bot, 3, -6, 0, 3, 2)
    click(S, bot, 6, 29, 0, 1)             # sword -> input slot 0
    click(S, bot, 8, 30, 0, 1)             # lapis -> slot 1
    S.cmd("xp set {bot:Mt} 1 levels", tick=9)
    button(S, bot, 11, 1)                  # second offer costs 2 levels at the bare table (preset seed): refused, no seed reroll
    click(S, bot, 14, 0, 0, 1)             # take the sword back
    close(S, bot, 17)
    S.cmd("tp {bot:Mt} %d %d %d" % S.abs(2, 0, 1), tick=18)
    S.cmd("xp set {bot:Mt} 30 levels", tick=19)
    use_on(S, bot, 21, 4, 0, 3, 2)
    click(S, bot, 24, 29, 0, 1)
    click(S, bot, 26, 30, 0, 1)
    button(S, bot, 29, 1)
    click(S, bot, 32, 0, 0, 1)             # enchanted sword out
    click(S, bot, 35, 31, 0, 1)            # book in (slot 0)
    button(S, bot, 38, 5)                  # invalid id
    S.cmd("xp set {bot:Mt} 0 levels", tick=40)
    button(S, bot, 42, 2)                  # not enough levels
    close(S, bot, 45)
    S.record(bot, "Inventory", "XpLevel", "XpTotal")
    # the enchant at tick 29 rerolls the seed (random): the seed data slot then and the book's offers derive from it
    S.watch(bot, None, "held", "xp", *[f"slot.{n}" for n in range(36, 41)],
            **{**EV, "events": EV["events"] + ("container_set_data",)},
            event_known=[('at tick 29: container_set_data {"hex": "020003', D1_SEED),
                         ("at tick 35: container_set_data", D1_SEED)])


def menu05_enchanting_reroll(S):
    """MENU-05 (enchanting table, seed reroll): two enchants in a row at a 15-shelf table (preset `XpSeed`): after the first the player's seed
    is rerolled (`Player.random.nextInt()`), so the offers of the second item differ from the first; the second enchant uses the new seed.
    The new seed is a draw from the player's entity random (not reproduced by Pumpkin: D1), so the seed data slot after the first enchant and
    the offers derived from it are known; the data sync (which slots, when) and the first enchant stay strict."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mr", 0.5, 0, 0.5, xp_seed=0x7654320)
    S.block(1, 0, 3, "enchanting_table")
    _enchant_rings(S, 1, 3, 15)
    give(S, bot, "hotbar.0", "iron_pickaxe")
    give(S, bot, "hotbar.1", "lapis_lazuli 20")
    give(S, bot, "hotbar.2", "iron_chestplate")
    S.cmd("xp set {bot:Mr} 30 levels", tick=1)
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 6, 29, 0, 1)
    click(S, bot, 8, 30, 0, 1)
    button(S, bot, 11, 0)
    click(S, bot, 14, 0, 0, 1)
    click(S, bot, 17, 31, 0, 1)
    button(S, bot, 20, 2)
    click(S, bot, 23, 0, 0, 1)
    close(S, bot, 26)
    S.record(bot, "Inventory", "XpLevel", "XpTotal")
    # the rerolled seed (tick 11) and the chestplate's offers derived from it (tick 17) are a random draw
    S.watch(bot, None, "held", "xp", *[f"slot.{n}" for n in range(36, 41)],
            **{**EV, "events": EV["events"] + ("container_set_data",)},
            event_known=[('at tick 11: container_set_data {"hex": "010003', D1_SEED),
                         ("at tick 17: container_set_data", D1_SEED)])


SCENARIOS = [
    ("menu01_click_validation", menu01_click_validation, 26),
    ("menu01_cursor_drag_sync", menu01_cursor_drag_sync, 46),
    ("menu01_equipment_broadcast", menu01_equipment_broadcast, 40),
    ("menu02_creative_slots", menu02_creative_slots, 34),
    ("menu03_crafting_table_flow", menu03_crafting_table_flow, 60),
    ("menu03_dynamic_recipes", menu03_dynamic_recipes, 60),
    ("menu03_remainders", menu03_remainders, 60),
    ("menu03_book_copy", menu03_book_copy, 80),
    ("menu04_furnace_fuel_remainder", menu04_furnace_fuel_remainder, 40),
    ("menu05_anvil_flow", menu05_anvil_flow, 32),
    ("menu05_grindstone_flow", menu05_grindstone_flow, 26),
    ("menu05_stonecutter_loom_buttons", menu05_stonecutter_loom_buttons, 45),
    ("menu05_enchanting_seeded", menu05_enchanting_seeded, 48),
    ("menu05_enchanting_reroll", menu05_enchanting_reroll, 30),
    ("menu06_loot_seed_chests", menu06_loot_seed_chests, 62),
    ("menu09_hand_swaps_attributes", menu09_hand_swaps_attributes, 38),
    ("menu04_recipe_book_furnace", menu04_recipe_book_furnace, 760),
    ("menu10_dimension_close", menu10_dimension_close, 60),
    ("menu10_remote_changes", menu10_remote_changes, 80),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
