"""Live item/menu smoke traces (pass A, L1): inventory menu clicks, creative inventory, furnace/crafting/anvil menus,
food, cooldown, buckets, tools, placement items, dyes and wax. Same scenario DSL as live_blocks/live_player
(`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`.

The bot sends `container_click` with empty changed-slot hashes (`Bot.container_click`), so both servers resync after
every click: the compared state is the per-tick inventory NBT, the client-visible `slot.<n>` of the player inventory
menu and the `container_set_slot` packets (state ids ignored). Menu slot numbers: inventory menu 0 result, 1-4 grid,
5-8 armor, 9-35 main, 36-44 hotbar, 45 offhand; opened crafting table 0 result, 1-9 grid, 10-36 main, 37-45 hotbar;
furnace 0 input, 1 fuel, 2 output, 3-29 main, 30-38 hotbar; anvil 0/1 input, 2 result, 3-29 main, 30-38 hotbar.
Dropped items fly with a random velocity, so only their existence is compared."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_items"
AREA = "inventory/creative/furnace/crafting/anvil menus, food, cooldown, buckets, tools, placement, dye/wax (live, bot)"

RULES = dict(difficulty="normal", time=6000)
SLOTS = ("slot.9", "slot.10", "slot.11", "slot.12", "slot.13", "slot.14", "slot.36", "slot.37", "slot.38", "slot.39",
         "slot.45", "slot.5", "slot.6", "slot.7", "slot.8")


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def click(S, bot, tick, slot, button=0, mode=0):
    S.at(tick, lambda T: T.bot(bot).container_click(slot, button, mode))


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: T.bot(bot).use_item_on(X, Y, Z, face))


def hotbar(S, bot, tick, n):
    S.at(tick, lambda T: T.bot(bot).hotbar(n))


def floor(S, x0=-5, z0=-3, x1=6, z1=7):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def watch_inv(S, bot, *slots):
    S.record(bot, "Inventory", "SelectedItemSlot")
    S.watch(bot, None, *(slots or SLOTS), "held", events=("container_set_slot", "container_set_content"),
            event_ignore=("state",))


def inv_pickup_place(S):
    """MENU-01/MENU-01c: player-inventory menu pickup/place with left and right clicks: pick up a stack of 10 stone,
    place it in the main inventory, pick half, place one with a right click, merge with a left click."""
    S.rules(**RULES)
    bot = S.bot("Ip", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "stone 10")
    for t, (slot, b) in enumerate(((36, 0), (9, 0), (9, 1), (10, 1), (10, 0), (36, 0), (9, 0), (36, 0)), start=3):
        click(S, bot, t, slot, b)
    watch_inv(S, bot)


def inv_quick_move(S):
    """MENU-01/ITMS-10: shift-click routing in the inventory menu: hotbar stone merges into the main inventory, an
    iron chestplate goes to the armor slot, a shield to the offhand, boots to the boots slot, main dirt to the hotbar,
    and the armor piece back to the inventory."""
    S.rules(**RULES)
    bot = S.bot("Qm", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "stone 64")
    give(S, bot, "hotbar.1", "iron_chestplate")
    give(S, bot, "hotbar.2", "shield")
    give(S, bot, "hotbar.3", "diamond_boots")
    give(S, bot, "container.0", "dirt 20")
    give(S, bot, "container.1", "stone 40")
    for t, slot in enumerate((36, 37, 38, 39, 9, 6, 45), start=3):
        click(S, bot, t, slot, 0, 1)
    watch_inv(S, bot)


def inv_swap_throw(S):
    """MENU-01/MENU-09: swap mode with a hotbar key and the offhand key (40), throw one / a stack from a slot,
    cursor stack thrown by clicking outside the window. Thrown items only compared for existence (random velocity)."""
    S.rules(**RULES)
    bot = S.bot("Sw", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "stone 10")
    give(S, bot, "container.0", "dirt 5")
    give(S, bot, "hotbar.1", "apple 5")
    click(S, bot, 3, 9, 0, 2)
    click(S, bot, 4, 9, 40, 2)
    click(S, bot, 5, 37, 0, 4)
    click(S, bot, 6, 37, 1, 4)
    click(S, bot, 7, 36, 0, 0)
    click(S, bot, 8, -999, 0, 0)
    click(S, bot, 9, 45, 0, 0)
    click(S, bot, 10, -999, 1, 0)
    click(S, bot, 11, 9, 0, 0)
    click(S, bot, 12, 36, 0, 0)
    watch_inv(S, bot)
    for n in (1, 2, 3):
        S.watch(bot, f"item#{n}", "present", mode="final")


def inv_drag_pickup_all(S):
    """MENU-01: quick craft (drag) with the left button over three slots (even split, remainder stays in the cursor),
    then pickup-all (double click, mode 6) gathering stone from every slot."""
    S.rules(**RULES)
    bot = S.bot("Dr", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "stone 10")
    give(S, bot, "container.1", "stone 20")
    give(S, bot, "container.2", "stone 60")
    click(S, bot, 3, 36, 0, 0)
    click(S, bot, 4, -999, 0, 5)       # start left drag
    click(S, bot, 5, 12, 1, 5)
    click(S, bot, 6, 13, 1, 5)
    click(S, bot, 7, 14, 1, 5)
    click(S, bot, 8, -999, 2, 5)       # end drag
    click(S, bot, 9, 10, 0, 0)
    click(S, bot, 10, 10, 0, 0)
    click(S, bot, 11, 10, 0, 0)
    click(S, bot, 12, 11, 0, 6)        # pickup all
    click(S, bot, 14, 36, 0, 0)
    click(S, bot, 15, 15, 0, 0)        # cursor leftovers into an empty slot
    watch_inv(S, bot)


def offhand_hotbar(S):
    """MENU-09/ITMS-10: swap hands (with items, with an empty hand), change the selected hotbar slot, drop one / the
    stack from the selected slot with the drop keys."""
    S.rules(**RULES)
    bot = S.bot("Oh", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "apple 3")
    give(S, bot, "weapon.offhand", "stone 5")
    S.at(3, lambda T: T.bot(bot).swap_hands())
    hotbar(S, bot, 4, 1)
    S.at(5, lambda T: T.bot(bot).swap_hands())
    S.at(6, lambda T: T.bot(bot).drop())
    hotbar(S, bot, 7, 0)
    S.at(8, lambda T: T.bot(bot).drop())
    S.at(9, lambda T: T.bot(bot).drop(stack=True))
    watch_inv(S, bot)
    S.watch(bot, "item#1", "present", mode="final")
    S.watch(bot, "item#2", "present", mode="final")


def creative_slot_set(S):
    """MENU-02: `set_creative_mode_slot` into hotbar/armor/offhand slots, clearing a slot, dropping via slot -1,
    middle-click clone (mode 3) and placing the clone, over-stacked count."""
    S.rules(**RULES)
    bot = S.bot("Cs", 0.5, 0, 0.5, gamemode="creative")
    S.at(2, lambda T: T.bot(bot).set_creative_slot(36, "stone", 64))
    S.at(3, lambda T: T.bot(bot).set_creative_slot(37, "diamond_sword"))
    S.at(4, lambda T: T.bot(bot).set_creative_slot(37, None))
    S.at(5, lambda T: T.bot(bot).set_creative_slot(5, "iron_helmet"))
    S.at(6, lambda T: T.bot(bot).set_creative_slot(45, "shield"))
    S.at(7, lambda T: T.bot(bot).set_creative_slot(-1, "apple", 3))
    click(S, bot, 8, 36, 2, 3)
    click(S, bot, 9, 38, 0, 0)
    S.at(10, lambda T: T.bot(bot).set_creative_slot(39, "stone", 64))
    watch_inv(S, bot)
    S.watch(bot, "item#1", "present", mode="final")


def creative_pick_block(S):
    """MENU-02/MENU-09: creative pick block (`pick_item_from_block`): a block not in the hotbar goes into the selected
    slot, a second pick of the same block reselects it, a different block uses the next free slot, air does nothing."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Pb", 0.5, 0, 0.5, gamemode="creative")
    S.block(-1, 0, 3, "dirt")
    S.block(0, 0, 3, "oak_planks")
    S.block(1, 0, 3, "stone")
    X, Y, Z = S.abs(0, 0, 3)
    S.at(2, lambda T: T.bot(bot).set_creative_slot(36, "apple", 3))
    S.at(3, lambda T: T.bot(bot).pick_block(X - 1, Y, Z))
    S.at(4, lambda T: T.bot(bot).pick_block(X, Y, Z))
    S.at(5, lambda T: T.bot(bot).pick_block(X - 1, Y, Z))
    S.at(6, lambda T: T.bot(bot).pick_block(X + 1, Y + 3, Z))
    S.at(7, lambda T: T.bot(bot).pick_block(X + 1, Y, Z))
    watch_inv(S, bot)


def furnace_menu_smelt(S):
    """MENU-04/ITEM-09h: the bot opens a furnace whose raw gold is 10 ticks from done, the ingot appears in the output
    slot, a shift-click moves it to the inventory (xp awarded on take), the fuel slot is shift-clicked and the input
    stack picked up and put back. Compared: inventory, xp level/total, lit state."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Fm", 0.5, 0, 0.5)
    S.block(1, 0, 3, 'furnace[facing=north,lit=true]{Items:[{Slot:0b,id:"minecraft:raw_gold",count:2},'
                     '{Slot:1b,id:"minecraft:coal",count:1}],cooking_time_spent:190,cooking_total_time:200,'
                     'lit_time_remaining:500,lit_total_time:1600}')
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 18, 2, 0, 1)
    click(S, bot, 19, 1, 0, 1)
    click(S, bot, 20, 0, 0, 0)
    click(S, bot, 21, 0, 0, 0)
    S.at(23, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", "XpLevel", "XpTotal", "XpP")
    S.watch(bot, None, "xp", "held", S.blk(1, 0, 3), events=("container_set_slot",), event_ignore=("state",))


def crafting_table_menu(S):
    """MENU-03/ITEM-08c/MENU-10: open a crafting table, spread planks into a 2x2 grid with right clicks (result slot
    shows a crafting table), take the result with a left click, repeat and shift-click the result, then close the menu
    with a stack on the cursor (returned to the inventory)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ct", 0.5, 0, 0.5)
    S.block(2, 0, 2, "crafting_table")
    give(S, bot, "hotbar.0", "oak_planks 8")
    use_on(S, bot, 3, 2, 0, 2)
    seq = [(37, 0, 0), (1, 1, 0), (2, 1, 0), (4, 1, 0), (5, 1, 0), (37, 0, 0), (0, 0, 0), (38, 0, 0),
           (37, 0, 0), (1, 1, 0), (2, 1, 0), (4, 1, 0), (5, 1, 0), (0, 0, 1), (38, 0, 0)]
    for t, (slot, b, m) in enumerate(seq, start=6):
        click(S, bot, t, slot, b, m)
    S.at(24, lambda T: T.bot(bot).close_container())
    watch_inv(S, bot)


def anvil_menu_repair(S):
    """MENU-05/ITEM-11: anvil menu: a damaged iron sword plus iron ingots, rename to "Blade", take the result (xp
    levels deducted, inputs consumed), put it back into the hotbar. The 12% anvil damage draw is not observed."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Av", 0.5, 0, 0.5)
    S.block(2, 0, 2, "anvil[facing=east]")
    S.cmd("xp add {bot:Av} 10 levels", tick=1)
    give(S, bot, "hotbar.0", "iron_sword[damage=100]")
    give(S, bot, "hotbar.1", "iron_ingot 3")
    use_on(S, bot, 3, 2, 0, 2)
    click(S, bot, 6, 30)
    click(S, bot, 7, 0)
    click(S, bot, 8, 31)
    click(S, bot, 9, 1)
    S.at(10, lambda T: T.bot(bot).rename_item("Blade"))
    click(S, bot, 12, 2)
    click(S, bot, 13, 30)
    S.at(15, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", "XpLevel", "XpTotal")
    S.watch(bot, None, "xp", "slot.36", "slot.37", events=("container_set_slot",), event_ignore=("state",))


def eat_foods_hungry(S):
    """ITMS-01/ITEM-03: after a `hunger` effect drained food and saturation, eat bread (32 ticks), suspicious stew (night
    vision, bowl returned) and a honey bottle (40 ticks, cures poison, bottle returned): food, saturation, effects,
    slots. Eating sounds are not compared (pitch draws)."""
    S.rules(**RULES)
    bot = S.bot("Fd", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "bread 3")
    give(S, bot, "hotbar.1", 'suspicious_stew[suspicious_stew_effects=[{id:"minecraft:night_vision",duration:100}]]')
    give(S, bot, "hotbar.2", "honey_bottle")
    S.cmd("effect give {bot:Fd} hunger 2 255", tick=1)
    S.cmd("effect give {bot:Fd} poison 10 0", tick=100)
    S.at(45, lambda T: T.bot(bot).use_item())
    hotbar(S, bot, 79, 1)
    S.at(80, lambda T: T.bot(bot).use_item())
    hotbar(S, bot, 114, 2)
    S.at(115, lambda T: T.bot(bot).use_item())
    # (NBT `active_effects` is in HashMap order, not comparable by index: the client view `effects` is keyed by id; debug16)
    S.record(bot, "Inventory", "foodLevel", "foodSaturationLevel")
    S.watch(bot, None, "food", "saturation", "effects", "slot.36", "slot.37", "slot.38", "health",
            events=("entity_event",))


def golden_apples(S):
    """ITMS-01/ITEM-03: golden apples are eaten at full food (regeneration/absorption), the enchanted one adds
    resistance and fire resistance; a plain apple at full food is refused. Compared: effects, absorption, health."""
    S.rules(**RULES)
    bot = S.bot("Ga", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "golden_apple 2")
    give(S, bot, "hotbar.1", "enchanted_golden_apple")
    give(S, bot, "hotbar.2", "apple")
    S.at(3, lambda T: T.bot(bot).use_item())
    hotbar(S, bot, 37, 1)
    S.at(38, lambda T: T.bot(bot).use_item())
    hotbar(S, bot, 72, 2)
    S.at(73, lambda T: T.bot(bot).use_item())
    S.at(90, lambda T: T.bot(bot).release_use())
    S.record(bot, "Inventory", "active_effects", "AbsorptionAmount", "foodLevel", "foodSaturationLevel")
    S.watch(bot, None, "food", "saturation", "effects", "slot.36", "slot.37", "slot.38", "health")


def goat_horn_cooldown(S):
    """ITEM-02/ITMS-08: using a goat horn plays its sound and starts the item cooldown (cooldown packet); a second use
    during the cooldown is ignored; after release the cooldown still runs."""
    S.rules(**RULES)
    bot = S.bot("Gh", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", 'goat_horn[instrument="minecraft:ponder_goat_horn"]')
    S.at(3, lambda T: T.bot(bot).use_item())
    S.at(10, lambda T: T.bot(bot).use_item())
    S.at(12, lambda T: T.bot(bot).release_use())
    S.at(20, lambda T: T.bot(bot).use_item())
    S.at(22, lambda T: T.bot(bot).release_use())
    S.record(bot, "Inventory")
    S.watch(bot, None, events=("cooldown", "sound", "animate"), event_ignore=("pitch",))


def bucket_fill_empty(S):
    """ITMS-02/ITEM-02: the bot looks at the floor ahead and empties a water bucket (water source), refills the empty
    bucket from it, empties lava and refills it, then places powder snow: block states and the bucket items."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bk", 0.5, 0, 0.5, yaw=0, pitch=45)
    give(S, bot, "hotbar.0", "water_bucket")
    give(S, bot, "hotbar.1", "lava_bucket")
    give(S, bot, "hotbar.2", "powder_snow_bucket")
    S.at(3, lambda T: T.bot(bot).use_item())
    S.at(6, lambda T: T.bot(bot).use_item())
    hotbar(S, bot, 8, 1)
    S.at(9, lambda T: T.bot(bot).use_item())
    S.at(12, lambda T: T.bot(bot).use_item())
    hotbar(S, bot, 14, 2)
    S.at(15, lambda T: T.bot(bot).use_item())
    S.record(bot, "Inventory")
    S.watch(bot, None, S.blk(0, 0, 2), "slot.36", "slot.37", "slot.38", mode="seq")


def tool_use_on(S):
    """ITMS-03/ITEM-04: axe strips a log, shovel turns grass into a path, hoe tills dirt, shears carve a pumpkin,
    flint and steel lights fire on stone: resulting block states and the tool durability in the inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Tl", 0.5, 0, 0.5)
    S.block(-2, -1, 3, "grass_block")
    S.block(-1, -1, 3, "dirt")
    S.block(0, 0, 3, "oak_log[axis=y]")
    S.block(1, 0, 3, "pumpkin")
    for i, it in enumerate(("diamond_axe", "diamond_shovel", "diamond_hoe", "shears", "flint_and_steel")):
        give(S, bot, f"hotbar.{i}", it)
    hotbar(S, bot, 2, 0)
    use_on(S, bot, 3, 0, 0, 3)
    hotbar(S, bot, 4, 1)
    use_on(S, bot, 5, -2, -1, 3)
    hotbar(S, bot, 6, 2)
    use_on(S, bot, 7, -1, -1, 3)
    hotbar(S, bot, 8, 3)
    use_on(S, bot, 9, 1, 0, 3, 3)
    hotbar(S, bot, 10, 4)
    use_on(S, bot, 11, 2, -1, 3)
    for p in ((-2, -1, 3), (-1, -1, 3), (0, 0, 3), (1, 0, 3), (2, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.record(bot, "Inventory")


def place_sign_banner_bed(S):
    """ITMS-04: placing a standing sign, a wall sign, a banner, a bed (two halves), a door and a skull from yaw 0:
    resulting block states (rotation/facing/part/half)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Pl", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 4, "stone")
    for i, it in enumerate(("oak_sign 2", "white_banner", "red_bed", "oak_door", "skeleton_skull")):
        give(S, bot, f"hotbar.{i}", it)
    use_on(S, bot, 3, -2, -1, 3)
    use_on(S, bot, 4, 0, 0, 4, 2)
    hotbar(S, bot, 5, 1)
    use_on(S, bot, 6, -1, -1, 3)
    hotbar(S, bot, 7, 2)
    use_on(S, bot, 8, 1, -1, 3)
    hotbar(S, bot, 9, 3)
    use_on(S, bot, 10, 2, -1, 3)
    hotbar(S, bot, 11, 4)
    use_on(S, bot, 12, -3, -1, 3)
    for p in ((-2, 0, 3), (0, 0, 3), (-1, 0, 3), (1, 0, 3), (1, 0, 4), (2, 0, 3), (2, 1, 3), (-3, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.record(bot, "Inventory")


def dye_wax_sign_copper(S):
    """ITMS-06/ITMS-03: red dye, a glow ink sac and honeycomb on a sign (colour, glowing, waxed), honeycomb on copper
    (waxed copper), an axe removing the wax, an axe scraping oxidized copper. Sign state is read with
    `execute if block` into marker blocks (block entity data is not decoded)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Dy", 0.5, 0, 0.5)
    S.block(-1, 0, 3, "oak_sign[rotation=8]")
    S.block(1, 0, 3, "copper_block")
    S.block(2, 0, 3, "oxidized_copper")
    for i, it in enumerate(("red_dye", "glow_ink_sac", "honeycomb", "diamond_axe")):
        give(S, bot, f"hotbar.{i}", it)
    use_on(S, bot, 3, -1, 0, 3, 2)
    hotbar(S, bot, 4, 1)
    use_on(S, bot, 5, -1, 0, 3, 2)
    hotbar(S, bot, 6, 2)
    use_on(S, bot, 7, -1, 0, 3, 2)
    use_on(S, bot, 8, 1, 0, 3, 2)
    hotbar(S, bot, 9, 3)
    use_on(S, bot, 10, 1, 0, 3, 2)
    use_on(S, bot, 11, 2, 0, 3, 2)
    pre = "execute positioned {x0} {y0} {z0} if block ~-1 ~ ~3 oak_sign"
    S.cmd(pre + '{front_text:{color:"red"}} run setblock ~-1 ~ ~-2 gold_block', tick=14)
    S.cmd(pre + "{front_text:{has_glowing_text:1b}} run setblock ~ ~ ~-2 gold_block", tick=14)
    S.cmd(pre + "{is_waxed:1b} run setblock ~1 ~ ~-2 gold_block", tick=14)
    for p in ((-1, 0, -2), (0, 0, -2), (1, 0, -2), (1, 0, 3), (2, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.record(bot, "Inventory")


def _raw_click(S, bot, tick, state, slot, button=0, mode=0, container=0):
    """`container_click` with an explicit (possibly stale) state id and no changed-slot hashes."""
    def go(T):
        from proto import W
        T.bot(bot).send("container_click", W().varint(container).varint(state).i16(slot).u8(button & 0xFF)
                        .varint(mode).varint(0).bool(False).bytes())
    S.at(tick, go)


def container_click_stale(S):
    """MENU-01b: container clicks with a stale state id (the server ignores the click and resyncs the whole menu) and
    with invalid slot numbers (ignored without a reply), followed by a normal click that works again."""
    S.rules(**RULES)
    bot = S.bot("Cs", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "stone 10")
    give(S, bot, "hotbar.1", "dirt 4")
    _raw_click(S, bot, 4, 12345, 36)         # stale revision: pickup is rejected, full resync
    _raw_click(S, bot, 5, 12345, 37, 1)
    _raw_click(S, bot, 6, 0, 99)             # slot beyond the menu
    _raw_click(S, bot, 7, 0, -5)             # invalid negative slot
    click(S, bot, 9, 36)                     # normal click with the last known state: picked up
    click(S, bot, 10, 12)
    watch_inv(S, bot)


def equipment_broadcast(S):
    """MENU-01d: when a player puts armor into an armor slot with clicks (and takes it out with a shift-click), a second
    watcher bot sees `set_equipment` for that player; swapping the offhand shows up as well."""
    S.rules(**RULES)
    # the watcher joins FIRST (debug25: vanilla does not tell a later joiner about earlier stationary bots)
    w = S.bot("Ew", 2.5, 0, 0.5)
    a = S.bot("Ea", 0.5, 0, 0.5)
    give(S, a, "hotbar.0", "iron_helmet")
    give(S, a, "hotbar.1", "iron_chestplate")
    give(S, a, "hotbar.2", "shield")
    click(S, a, 4, 36)
    click(S, a, 5, 5)                        # helmet slot
    click(S, a, 7, 37, 0, 1)                 # shift-click chestplate: equips
    click(S, a, 9, 5, 0, 1)                  # shift-click the helmet out
    click(S, a, 11, 38)
    click(S, a, 12, 45)                      # shield into the offhand
    S.record(a, "Inventory", "equipment")
    S.watch(w, a, "present", "equipment.5", "equipment.4", "equipment.1", events=("set_equipment",))


def written_book_edit(S):
    """ITMS-05: a book and quill is edited with `edit_book` (pages only), then signed (title set): it becomes a
    written book with title, author and pages; the stack in the hotbar slot is replaced. A second edit of the signed
    book is ignored."""
    S.rules(**RULES)
    bot = S.bot("Wb", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "writable_book")

    def edit(T, pages, title=None):
        from proto import W
        w = W().varint(0).varint(len(pages))
        for pg in pages:
            w.string(pg)
        w.bool(title is not None)
        if title is not None:
            w.string(title)
        T.bot(bot).send("edit_book", w.bytes())

    S.at(3, lambda T: edit(T, ["Hello", "World"]))
    S.at(6, lambda T: edit(T, ["Hello", "World", "Third"], "Tome"))
    S.at(9, lambda T: edit(T, ["Changed"]))
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", events=("container_set_slot",), event_ignore=("state",))


def written_book_edit_offhand(S):
    """ITMS-05: `edit_book` names its slot (vanilla `handleEditBook`: hotbar 0..8 or 40 = off hand). A book and quill in
    the off hand is edited (slot 40) and signed; a packet for slot 20 (not hotbar, not off hand) is ignored."""
    S.rules(**RULES)
    bot = S.bot("Wo", 0.5, 0, 0.5)
    give(S, bot, "weapon.offhand", "writable_book")

    def edit(T, slot, pages, title=None):
        from proto import W
        w = W().varint(slot).varint(len(pages))
        for pg in pages:
            w.string(pg)
        w.bool(title is not None)
        if title is not None:
            w.string(title)
        T.bot(bot).send("edit_book", w.bytes())

    S.at(3, lambda T: edit(T, 40, ["Left", "Hand"]))
    S.at(5, lambda T: edit(T, 20, ["Ignored"]))
    S.at(7, lambda T: edit(T, 40, ["Left", "Hand", "Signed"], "Southpaw"))
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.45", "slot.36", events=("container_set_slot",), event_ignore=("state",))


def consume_vibrations(S):
    """ITMS-01: a finished consumable emits the game event `eat` / `drink` (vanilla `Consumable.onConsume`). A sneaking
    bot (item_interact_start/finish are then ignored) eats a golden apple and later drinks a water bottle 4 blocks from a
    sculk sensor; a comparator behind the sensor drives a wire, so the wire power is the vibration frequency. Block drops
    are off: the harness lays the setup twice and the second `fill air` takes the floor away under the comparator and the
    wire, whose items then landed beside the sensor at random spots (HIT_GROUND within one block restarted it)."""
    S.rules(**dict(RULES, block_drops=False))
    floor(S, -3, -3, 9, 5)
    bot = S.bot("Cv", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "golden_apple")
    give(S, bot, "hotbar.1", 'potion[potion_contents={potion:"minecraft:water"}]')
    S.at(2, lambda T: T.bot(bot).sneak(True))
    S.block(4, 0, 0, "sculk_sensor")
    S.block(5, 0, 0, "comparator[facing=west]")
    S.block(6, 0, 0, "redstone_wire")
    S.at(60, lambda T: T.bot(bot).use_item())
    hotbar(S, bot, 125, 1)
    S.at(130, lambda T: T.bot(bot).use_item())
    # from tick 55: the sensor has cooled down from the events of the join (landing before the sneak)
    S.watch(bot, None, *[L.F(S.blk(x, 0, 0), mode="shift", shift=1, window=(55, 190)) for x in (4, 6)])


SCENARIOS = [
    ("inv_pickup_place", inv_pickup_place, 14),
    ("inv_quick_move", inv_quick_move, 14),
    ("inv_swap_throw", inv_swap_throw, 20),
    ("inv_drag_pickup_all", inv_drag_pickup_all, 20),
    ("offhand_hotbar", offhand_hotbar, 16),
    ("creative_slot_set", creative_slot_set, 16),
    ("creative_pick_block", creative_pick_block, 14),
    ("furnace_menu_smelt", furnace_menu_smelt, 30),
    ("crafting_table_menu", crafting_table_menu, 30),
    ("anvil_menu_repair", anvil_menu_repair, 22),
    ("eat_foods_hungry", eat_foods_hungry, 160),
    ("golden_apples", golden_apples, 100),
    ("goat_horn_cooldown", goat_horn_cooldown, 30),
    ("bucket_fill_empty", bucket_fill_empty, 22),
    ("tool_use_on", tool_use_on, 18),
    ("place_sign_banner_bed", place_sign_banner_bed, 20),
    ("dye_wax_sign_copper", dye_wax_sign_copper, 20),
    ("container_click_stale", container_click_stale, 16),
    ("equipment_broadcast", equipment_broadcast, 18),
    ("written_book_edit", written_book_edit, 14),
    ("written_book_edit_offhand", written_book_edit_offhand, 14),
    ("consume_vibrations", consume_vibrations, 190),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
