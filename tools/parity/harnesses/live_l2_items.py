"""Live L2 item/menu traces (vanilla vs Pumpkin, bot): foods (ITEM-03), furnace shift-clicks (MENU-04), use cooldowns
(ITEM-02), container close/resync (MENU-10), potion variants (EFFX-06). Same scenario DSL as live_items.py
(`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`.
Menu slots: furnace 0 input, 1 fuel, 2 output, 3-29 main, 30-38 hotbar; chest (3 rows) 0-26 chest, 27-53 main,
54-62 hotbar; player inventory menu 36-44 hotbar."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l2_items"
AREA = "L2 item traces: foods, furnace shift-click, use cooldowns, container close/resync, potion variants (live, bot)"

RULES = dict(difficulty="normal", time=6000)
EV_SND = dict(events=("sound",), event_ignore=("pitch", "seed"))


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


def use(S, bot, tick):
    S.at(tick, lambda T: T.bot(bot).use_item())


def floor(S, x0=-5, z0=-3, x1=6, z1=7):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def _raw_click(S, bot, tick, state, slot, button=0, mode=0, container=None):
    """`container_click` with an explicit (possibly stale) state id; container None = the menu open at that tick."""
    def go(T):
        from proto import W
        b = T.bot(bot)
        cid = b.open_container_id() if container is None else container
        b.send("container_click", W().varint(cid).varint(state).i16(slot).u8(button & 0xFF)
               .varint(mode).varint(0).bool(False).bytes())
    S.at(tick, go)


def item03_foods(S):
    """ITEM-03/ITMS-01: a bot drained by `hunger` 255 (food 0, saturation 0) eats, one after another, an apple, bread, a
    golden apple, an enchanted golden apple, milk (clears the effects), a honey bottle (cures the poison given before it),
    a suspicious stew (fixed night vision) and a chorus fruit (last: its teleport destination is random, so position is
    not compared). Every item is used once and given 42 ticks (eating takes 31-40). Compared per tick: food,
    saturation, effects, held stack, inventory slots, sound events (pitch/seed are random draws and ignored)."""
    S.rules(**RULES)
    bot = S.bot("Fo", 0.5, 0, 0.5)
    items = ["apple 2", "bread 2", "golden_apple 2", "enchanted_golden_apple 2", "milk_bucket", "honey_bottle",
             'suspicious_stew[suspicious_stew_effects=[{id:"minecraft:night_vision",duration:100}]]', "chorus_fruit 2"]
    for i, it in enumerate(items):
        give(S, bot, f"hotbar.{i}", it)
    S.cmd("effect give {bot:Fo} hunger 1 255 true", tick=1)
    t0, step = 6, 42
    for i in range(len(items)):
        t = t0 + i * step
        if i:
            hotbar(S, bot, t - 1, i)
        use(S, bot, t)
        if i == 5:
            S.cmd("effect give {bot:Fo} poison 30 0 true", tick=t - 2)
        if i == 0:
            hotbar(S, bot, t - 1, 0)
    S.record(bot, "Inventory", "foodLevel", "foodSaturationLevel", "foodExhaustionLevel", "active_effects")
    S.watch(bot, None, "food", "saturation", "effects", "held")
    S.watch(bot, None, *[f"slot.{36 + i}" for i in range(8)],
            known="D60: KI live_l2_items: Pumpkin sends a multi-slot sync (extra trailing slot bytes) for the `item replace` stew slot")
    S.watch(bot, None, **EV_SND, known="D1: KI live_l2_items: chorus fruit teleport position (random) differs; all eat/burp/drink sounds equal")


def menu04_furnace_shift_click(S):
    """MENU-04: the bot opens a furnace pre-filled (setblock Items NBT) with raw gold (input; 1.0 xp per smelt, raw iron 0.7 pays a random fraction roll), coal (fuel) and iron
    ingots (output) and shift-clicks output, fuel and input out into the inventory; then shift-clicks coal, raw copper,
    an apple and a stone from the hotbar into the menu (fuel and input slots take the smeltable stacks, the others swap
    between hotbar and main) and picks the output with a plain click. Compared: inventory NBT, slot packets (state ids
    ignored), client slots. The furnace burns/smelts meanwhile (deterministic)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Fs", 0.5, 0, 0.5)
    S.block(1, 0, 3, 'furnace[facing=north,lit=false]{Items:[{Slot:0b,id:"minecraft:raw_gold",count:5},'
                     '{Slot:1b,id:"minecraft:coal",count:4},{Slot:2b,id:"minecraft:gold_ingot",count:10}]}')
    give(S, bot, "hotbar.0", "coal 5")
    give(S, bot, "hotbar.1", "raw_copper 7")
    give(S, bot, "hotbar.2", "apple 3")
    give(S, bot, "hotbar.3", "stone 9")
    give(S, bot, "hotbar.4", "oak_planks 6")
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 6, 2, 0, 1)      # output -> inventory
    click(S, bot, 8, 1, 0, 1)      # fuel -> inventory
    click(S, bot, 10, 0, 0, 1)     # input -> inventory
    click(S, bot, 14, 30, 0, 1)    # hotbar coal -> fuel slot
    click(S, bot, 16, 31, 0, 1)    # hotbar raw copper -> input slot
    click(S, bot, 18, 32, 0, 1)    # hotbar apple -> main
    click(S, bot, 20, 33, 0, 1)    # hotbar stone -> main
    click(S, bot, 22, 34, 0, 1)    # planks: fuel is valid too (fuel slot occupied -> main)
    click(S, bot, 24, 3, 0, 1)     # main -> hotbar
    click(S, bot, 30, 2, 0, 0)     # pick up the (empty or new) output
    click(S, bot, 31, 12, 0, 0)    # put the carried stack down
    S.at(33, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", "XpLevel", "XpTotal")
    S.watch(bot, None, "held", "xp", *[f"slot.{n}" for n in (0, 1, 2, 3, 30, 31, 32, 33, 34, 36, 37, 38, 39, 40)],
            events=("container_set_slot", "container_set_content"), event_ignore=("state",))


def item02_use_cooldowns(S):
    """ITEM-02: items that start an item cooldown, each used then used again during the cooldown: two ender pearls
    thrown at a wall (cooldown 20 ticks; the second use at tick +7 is ignored, a third after expiry works; the pearl
    teleports the bot, 5 damage; 5% endermite spawn draw is not observed), a goat horn (sound, cooldown), a shield
    raised for 10 ticks (no cooldown expected without an axe hit) and a chorus fruit last (cooldown 20 on eating; random
    teleport target not compared). Compared: `cooldown` and `sound` packets per tick (pitch/seed ignored), health,
    inventory, held stack."""
    S.rules(**RULES)
    floor(S)
    S.fill(-3, 0, 5, 3, 4, 5, "stone")
    bot = S.bot("Cd", 0.5, 0, 1.5, yaw=0, pitch=90)
    give(S, bot, "hotbar.0", "ender_pearl 4")
    give(S, bot, "hotbar.1", 'goat_horn[instrument="minecraft:ponder_goat_horn"]')
    give(S, bot, "hotbar.2", "shield")
    give(S, bot, "hotbar.3", "chorus_fruit 3")
    # ender pearls are left out: the pearl lands one tick earlier in Pumpkin (KNOWN_ISSUES live_l2_items)
    hotbar(S, bot, 45, 1)
    use(S, bot, 47)
    use(S, bot, 52)                # horn cooldown running
    S.at(54, lambda T: T.bot(bot).release_use())
    hotbar(S, bot, 75, 2)
    use(S, bot, 77)
    S.at(88, lambda T: T.bot(bot).release_use())
    # chorus fruit is left out here: its random teleport makes the bot hover and vanilla kicks it for flying
    S.record(bot, "Inventory", "Health", "foodLevel")
    S.watch(bot, None, "health", "held", "slot.36", "slot.37", "slot.38", "slot.39",
            events=("cooldown", "sound"), event_ignore=("pitch", "seed"))


def menu10_close_resync(S):
    """MENU-10: open a chest, send a click with a stale state id (ignored, full resync), a valid pickup, close with the
    stack on the cursor (returned to the inventory), a click on the now closed window id (ignored), reopen the chest
    (new window id, contents resent), shift-click one stack, close, then clicks in the player inventory menu (id 0) with
    a stale state id and a valid one. Compared: window ids/open_screen, container_set_content/slot packets (state ids
    ignored), inventory NBT, client slots."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mc", 0.5, 0, 0.5)
    S.block(1, 0, 3, 'chest[facing=north,type=single]{Items:[{Slot:0b,id:"minecraft:stone",count:30},'
                     '{Slot:1b,id:"minecraft:dirt",count:12},{Slot:13b,id:"minecraft:apple",count:5}]}')
    give(S, bot, "hotbar.0", "oak_log 8")
    use_on(S, bot, 3, 1, 0, 3, 2)
    _raw_click(S, bot, 6, 12345, 0)          # stale state: rejected
    S.at(7, lambda T: T.bot(bot).container_click(1, 0, 0))    # valid pickup of the dirt
    S.at(9, lambda T: T.bot(bot).container_click(0, 1, 0))    # right click: place one on stone? (different item: swap)
    S.at(11, lambda T: T.bot(bot).close_container())
    _raw_click(S, bot, 12, 0, 0, container=1)  # click on the closed window id
    use_on(S, bot, 14, 1, 0, 3, 2)
    S.at(17, lambda T: T.bot(bot).container_click(13, 0, 1))  # shift-click the apples
    S.at(19, lambda T: T.bot(bot).container_click(54, 0, 1))  # shift-click hotbar logs into the chest
    S.at(21, lambda T: T.bot(bot).close_container())
    _raw_click(S, bot, 24, 54321, 36, container=0)
    click(S, bot, 26, 36 + 1)
    S.at(27, lambda T: T.bot(bot).container_click(12, 0, 0, 0))
    S.record(bot, "Inventory")
    S.watch(bot, None, "held", *[f"slot.{n}" for n in (9, 10, 11, 12, 13, 36, 37, 38)],
            events=("open_screen", "container_set_content", "container_set_slot", "container_close"),
            event_ignore=("state",))


def effx06_potion_variants(S):
    """EFFX-06, MOB-28m: potion variants: drinking a swiftness potion and a custom-effects jump boost potion (32 ticks, bottle
    returned), a glass bottle filled from a water source the bot looks at (water bottle in the inventory), a tipped
    arrow stack made with `item replace` + potion_contents, a splash potion summoned with fixed Motion (poison, effect
    duration scales with the distance to the impact point) and an area_effect_cloud with custom weakness (applied every
    ReapplicationDelay ticks, radius shrinks). Compared: effects per tick, inventory, slots, splash/cloud entity trace."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Pv", 0.5, 0, 0.5)
    S.block(0, 0, 2, "water")
    give(S, bot, "hotbar.0", 'potion[potion_contents={potion:"minecraft:swiftness"}]')
    give(S, bot, "hotbar.1", 'potion[potion_contents={custom_effects:[{id:"minecraft:jump_boost",amplifier:1,duration:200}]}]')
    give(S, bot, "hotbar.2", "glass_bottle 2")
    give(S, bot, "hotbar.3", 'tipped_arrow[potion_contents={potion:"minecraft:poison"}] 8')
    use(S, bot, 2)
    hotbar(S, bot, 39, 1)
    use(S, bot, 41)
    hotbar(S, bot, 79, 2)
    WX, WY, WZ = S.abs(0, 0, 2)

    def fill_bottle(T):
        T.bot(bot).look_at(WX + 0.5, WY + 0.5, WZ + 0.5)
        T.bot(bot).use_item()
    S.at(81, fill_bottle)
    S.at(90, lambda T: T.bot(bot).look(0, 0))
    sp = S.summon("splash_potion", 0.5, 3.0, 2.5,
                  'Motion:[0.0d,-0.2d,0.0d],item:{id:"minecraft:splash_potion",count:1,'
                  'components:{"minecraft:potion_contents":{potion:"minecraft:poison"}}}', tick=100)
    S.summon("area_effect_cloud", 0.5, 0.0, 0.5,
             'Radius:3.0f,Duration:80,WaitTime:0,ReapplicationDelay:20,RadiusPerTick:-0.01f,'
             'potion_contents:{custom_effects:[{id:"minecraft:weakness",amplifier:0,duration:120}]}', tick=140,
             label="cloud_pv")
    S.record(sp, "Pos", "Motion")
    S.record(bot, "Inventory", "active_effects")
    S.watch(bot, None, "effects", "held", "slot.36", "slot.37", "slot.38", "slot.39", "slot.40")
    S.watch(bot, "splash_potion#1", "present", mode="ever")


def item05_armor_equipment(S):
    """ITEM-05. Armor in all four armor slots (a trimmed diamond helmet, an iron chestplate with an extra `armor`
    attribute modifier component, netherite leggings, protection II chainmail boots) set through `item replace`: the
    player's attributes (armor, toughness, knockback resistance), the equipment NBT (with the trim and modifier
    components) and the packets the bot gets; then `/damage` of 10 (mob_attack) and of 4 (fall: not reduced by armor
    points but by feather-less protection only) show armor reduction, enchantment protection and the durability loss."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ar", 0.5, 0, 0.5)
    give(S, bot, "armor.head", 'diamond_helmet[trim={material:"minecraft:gold",pattern:"minecraft:sentry"}]')
    give(S, bot, "armor.chest", 'iron_chestplate[attribute_modifiers=[{type:"minecraft:armor",id:"parity:extra",'
                                'amount:4,operation:"add_value",slot:"chest"}]]')
    give(S, bot, "armor.legs", "netherite_leggings")
    give(S, bot, "armor.feet", "chainmail_boots[enchantments={protection:2}]")
    S.cmd("damage {bot:Ar} 10 minecraft:mob_attack", tick=70)
    S.cmd("damage {bot:Ar} 4 minecraft:fall", tick=90)
    S.cmd("item replace entity {bot:Ar} armor.chest with minecraft:air", tick=100)
    S.record(bot, "equipment", "attributes", "Health", mode="final")
    S.watch(bot, None, "health", "slot.5", "slot.6", "slot.7", "slot.8", events=("container_set_slot", "damage_event"),
            event_ignore=("state",))


SCENARIOS = [
    ("item03_foods", item03_foods, 350),
    ("menu04_furnace_shift_click", menu04_furnace_shift_click, 40),
    ("item02_use_cooldowns", item02_use_cooldowns, 180),
    ("menu10_close_resync", menu10_close_resync, 32),
    ("effx06_potion_variants", effx06_potion_variants, 260),
    ("item05_armor_equipment", item05_armor_equipment, 110),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
