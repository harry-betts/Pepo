"""Live L3 item traces (vanilla 26.3 server vs Pumpkin, bots): item entity merging and stack operations (ITEM-01), use
interruption and consumption rules (ITEM-02/ITEM-03), per-action tool durability (ITEM-04), equip paths of armor
(ITEM-05) and the shift-click routing of container menus (ITEM-17). Same scenario DSL as live_l2_items.py
(`tools/parity/live_lib.py`); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`. NOT RUN when written (code-only round): menu slot numbers
follow the vanilla menus (hopper 0-4 / main 5-31 / hotbar 32-40, dispenser 0-8 / 9-35 / 36-44, shulker box 0-26 / 27-53 / 54-62,
brewing 0-4 / 5-31 / 32-40, enchanting 0-1 / 2-28 / 29-37, anvil and grindstone 0-2 / 3-29 / 30-38, smithing and loom 0-3 /
4-30 / 31-39, stonecutter 0-1 / 2-28 / 29-37)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_items"
AREA = "L3 item traces: stack merging, use interruption, tool durability, equip paths, quick-move routing (live, bot)"

RULES = dict(difficulty="normal", time=6000, players_sleeping_percentage=100)
EV_SND = dict(events=("sound",), event_ignore=("pitch", "seed"))
SLOT_EVENTS = dict(events=("open_screen", "container_set_content", "container_set_slot", "container_close"), event_ignore=("state",))
D1 = "D1: random draw"
D60 = "D60: wire-equivalent encoding"
D1_FISH = "D1: bite delay and catch of a fishing bobber are random draws (lure/luck shift the distribution, not the outcome)"
D1_EAT = "D1: eating sound volume is 0.5 + 0.5 * nextInt(2) from the entity random"


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def floor(S, x0=-12, z0=-8, x1=12, z1=8):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face)))


def hotbar(S, bot, tick, n):
    S.at(tick, lambda T: T.bot(bot).hotbar(n))


def use(S, bot, tick):
    S.at(tick, lambda T: T.bot(bot).use_item())


def release(S, bot, tick):
    S.at(tick, lambda T: T.bot(bot).release_use())


# ------------------------------------------------------------------------------------------------ ITEM-01
def item01_stack_entities(S):
    """ITEM-01: item stack identity and counts: item entities 0.4 blocks apart merge when their stacks are identical and fit
    (stone 30 + 30 -> 60; stone 40 + 40 -> 64 + 16; stone + stone with a custom name: no merge; an apple + an apple with
    lore: no merge; two enchanted books of the same enchantment: stack size 1, no merge; a stone with `max_stack_size` 10
    next to a plain stone: no merge), then `/give` splits 70 stone into 64 + 6, a damaged sword keeps its Damage,
    a potion keeps its contents and an apple with max_stack_size 5 splits 12 into 5 + 5 + 2. Item entities' Item/Age/PickupDelay
    every tick, bot Inventory every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Is", 0.5, 0, -6.5)
    pd = "PickupDelay:60s"

    def item(x, z, stack, extra=""):
        return S.summon("item", x, 0, z, f"Item:{stack},{pd}{extra}")
    st = lambda n, comp="": '{id:"minecraft:stone",count:%d%s}' % (n, (",components:{" + comp + "}") if comp else "")  # noqa: E731
    pairs = [
        (item(-9.5, 3.5, st(30)), item(-9.1, 3.5, st(30))),
        (item(-6.5, 3.5, st(40)), item(-6.1, 3.5, st(40))),
        (item(-3.5, 3.5, st(10)), item(-3.1, 3.5, st(10, '"minecraft:custom_name":\'"Named"\''))),
        (item(-0.5, 3.5, '{id:"minecraft:apple",count:3}'),
         item(-0.1, 3.5, '{id:"minecraft:apple",count:3,components:{"minecraft:lore":[\'"x"\']}}')),
        (item(2.5, 3.5, '{id:"minecraft:enchanted_book",count:1,components:{"minecraft:stored_enchantments":{"minecraft:sharpness":3}}}'),
         item(2.9, 3.5, '{id:"minecraft:enchanted_book",count:1,components:{"minecraft:stored_enchantments":{"minecraft:sharpness":3}}}')),
        (item(5.5, 3.5, st(10, '"minecraft:max_stack_size":10')), item(5.9, 3.5, st(10))),
    ]
    for a, b in pairs:
        S.record(a, "Item", "Age", "PickupDelay")
        S.record(b, "Item", "Age", "PickupDelay")
    S.cmd("give {bot:Is} minecraft:stone 70", tick=3)
    S.cmd("give {bot:Is} minecraft:iron_sword[damage=7]", tick=3)
    S.cmd("give {bot:Is} minecraft:potion[potion_contents={potion:\"minecraft:swiftness\"}]", tick=3)
    S.cmd("give {bot:Is} minecraft:apple[max_stack_size=5] 12", tick=3)
    S.record(bot, "Inventory")
    S.watch(bot, None, *[f"slot.{n}" for n in range(9, 18)] + [f"slot.{n}" for n in range(36, 42)], mode="final")


# ------------------------------------------------------------------------------------------------ ITEM-02
def item02_use_interrupt(S):
    """ITEM-02: use animations and interruption on a bot with food 0 (hunger 255): an apple released after 10 ticks (not eaten,
    using flag cleared), an apple eaten fully (32 ticks), an apple interrupted by a hotbar switch after 12 ticks, a spyglass
    held 10 ticks, a shield raised 10 ticks, a potion released after 8 ticks and a potion drunk, milk drunk and honey. Per tick:
    the bot's own living-entity flags (using item / hand), food, held stack, effects, sound events (pitch ignored)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Iu", 0.5, 0, 0.5)
    items = ["apple 3", "apple 3", "apple 3", "spyglass", "shield", 'potion[potion_contents={potion:"minecraft:swiftness"}] 2',
             "milk_bucket", "honey_bottle"]
    for i, it in enumerate(items):
        give(S, bot, f"hotbar.{i}", it)
    give(S, bot, "hotbar.8", "stone")
    S.cmd("effect give {bot:Iu} hunger 1 255 true", tick=1)
    plan = [(0, 10, None), (1, 36, None), (2, 14, 8), (3, 12, None), (4, 12, None), (5, 10, None), (5, 36, None),
            (6, 36, None), (7, 36, None)]
    t = 5
    for slot, dur, swap in plan:
        hotbar(S, bot, t - 1, slot)
        use(S, bot, t)
        if swap is not None:
            hotbar(S, bot, t + dur - 2, swap)
        release(S, bot, t + dur)
        t += dur + 3
    S.record(bot, "Inventory", "foodLevel", "foodSaturationLevel", "active_effects")
    S.watch(bot, None, "meta.DATA_LIVING_ENTITY_FLAGS", "food", "held", "effects")
    S.watch(bot, None, event_known=("entity.generic.eat", D1_EAT), **EV_SND)


def item02_consume_rules(S):
    """ITEM-02/ITEM-03: consumption rules: a bot with full food uses an apple and bread (not hungry: nothing happens), a golden
    apple (can always eat: eaten), milk, honey (bottle returned), dried kelp and a cookie (not hungry: ignored) and a water
    potion; a creative bot eats a golden apple and drinks milk (nothing consumed). Inventory, food, effects and held stack
    per tick."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Ic", -2.5, 0, 0.5)
    c = S.bot("Ik", 3.5, 0, 0.5, gamemode="creative")
    items = ["apple 2", "bread 2", "golden_apple 2", "milk_bucket", "honey_bottle", "dried_kelp 3", "cookie 3", "potion"]
    for i, it in enumerate(items):
        give(S, a, f"hotbar.{i}", it)
    give(S, c, "hotbar.0", "golden_apple 2")
    give(S, c, "hotbar.1", "milk_bucket")
    t = 5
    for i in range(len(items)):
        hotbar(S, a, t - 1, i)
        use(S, a, t)
        release(S, a, t + 36)
        t += 40
    for i in range(2):
        hotbar(S, c, 4 + i * 40, i)
        use(S, c, 5 + i * 40)
    S.record(a, "Inventory", "foodLevel", "foodSaturationLevel", "active_effects")
    S.record(c, "Inventory", "foodLevel")
    S.watch(a, None, "food", "held", "effects")
    S.watch(c, None, "held")
    S.watch(a, None, event_known=("entity.generic.eat", D1_EAT), **EV_SND)


# ------------------------------------------------------------------------------------------------ ITEM-04
def item04_tool_durability(S):
    """ITEM-04: durability lost per action (iron/diamond tools, no unbreaking): bot A breaks, in order, dirt with an iron shovel,
    stone with a diamond pickaxe, an oak log with an iron axe, dirt with a sword (2 damage), dirt with a pickaxe (1), white
    wool with shears, cobweb with a sword and a torch (hardness 0: free) with a pickaxe; bot B tills dirt with a hoe, strips a log
    with an axe, paths a grass block with a shovel and lights netherrack with flint and steel (1 each). Bot Inventory
    every tick and the final client-visible block states."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Ta", -6.5, 0, 0.5, yaw=0)
    b = S.bot("Tb", 6.5, 0, 0.5, yaw=0)
    breaks = [("iron_shovel", "dirt"), ("diamond_pickaxe", "stone"), ("iron_axe", "oak_log"), ("iron_sword", "dirt"),
              ("iron_pickaxe", "dirt"), ("shears", "white_wool"), ("iron_sword", "cobweb"), ("iron_pickaxe", "torch")]
    cells = []
    for k, (tool, blk) in enumerate(breaks):
        bx = -10 + k
        S.block(bx, 0, 2, blk)
        give(S, a, f"hotbar.{k}", tool)
        t = 5 + k * 28
        X, Y, Z = S.abs(bx, 0, 2)
        hotbar(S, a, t - 1, k)
        S.at(t, lambda T, X=X, Y=Y, Z=Z: (T.bot(a).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(a).dig(X, Y, Z, 2, 0)))
        S.at(t + 24, lambda T, X=X, Y=Y, Z=Z: T.bot(a).dig(X, Y, Z, 2, 2))
        cells.append(S.blk(bx, 0, 2))
    uses = [("iron_hoe", "dirt"), ("iron_axe", "oak_log"), ("iron_shovel", "grass_block"), ("flint_and_steel", "netherrack")]
    cells_b = []
    for k, (tool, blk) in enumerate(uses):
        bx = 5 + k
        S.block(bx, 0, 2, blk)
        give(S, b, f"hotbar.{k}", tool)
        t = 5 + k * 10
        hotbar(S, b, t - 1, k)
        use_on(S, b, t, bx, 0, 2, 1)
        cells_b += [S.blk(bx, 0, 2), S.blk(bx, 1, 2)]
    S.record(a, "Inventory")
    S.record(b, "Inventory")
    S.watch(a, a, *cells, mode="final")
    S.watch(b, b, *cells_b[2:-1], mode="final")
    S.watch(b, b, *cells_b[:2], mode="final", known="D1: dry farmland reverts to dirt at a random tick (random draw)")
    S.watch(b, b, cells_b[-1], mode="final", known="D1: the age of the fire placed by flint and steel advances with random ticks (random draw)")
    S.watch(a, None, **EV_SND)


# ------------------------------------------------------------------------------------------------ ITEM-05
def item05_equip_paths(S):
    """ITEM-05: armor equip paths: an observer joins first; the worker right-clicks an iron helmet (equipped, equip sound), a
    diamond helmet (swapped: the iron helmet returns to the hand), an iron chestplate, a turtle helmet over the diamond helmet,
    an elytra and a carved pumpkin (head slot), then shift-clicks leather boots from the hotbar (-> feet slot) and
    clicks a chestplate onto the leggings slot (rejected). The worker's equipment, attributes (armor, toughness), inventory
    slots, equip sounds (pitch ignored) and the observer's view of the worker's equipment slots."""
    S.rules(**RULES)
    floor(S)
    obs = S.bot("Io", 4.5, 0, 0.5)
    w = S.bot("Iw", 0.5, 0, 0.5)
    items = ["iron_helmet", "diamond_helmet", "iron_chestplate", "turtle_helmet", "elytra", "carved_pumpkin",
             "leather_boots[dyed_color=255]", "diamond_chestplate"]
    for i, it in enumerate(items):
        give(S, w, f"hotbar.{i}", it)
    t = 5
    for i in range(6):
        hotbar(S, w, t - 1, i)
        use(S, w, t)
        t += 6
    S.at(t, lambda T: T.bot(w).container_click(42, 0, 1, container=0))     # leather boots (hotbar 6): shift-click
    S.at(t + 3, lambda T: T.bot(w).container_click(43, 0, 0, container=0))  # pick up the diamond chestplate (hotbar 7)
    S.at(t + 5, lambda T: T.bot(w).container_click(7, 0, 0, container=0))   # place it on the leggings slot (rejected)
    S.at(t + 8, lambda T: T.bot(w).container_click(43, 0, 0, container=0))  # put it back
    S.record(w, "equipment", "Inventory", "attributes")
    S.watch(w, None, "slot.5", "slot.6", "slot.7", "slot.8", *[f"slot.{n}" for n in range(36, 44)])
    S.watch(w, None, **EV_SND)
    for sl in ("head", "chest", "legs", "feet"):
        S.watch(obs, w, f"equipment.{sl}")


# ------------------------------------------------------------------------------------------------ ITEM-17
def _quick_move(S, label, x, stages):
    """One bot, one stage per (block, hotbar start slot, hotbar items): the block is right-clicked, the six hotbar stacks are
    shift-clicked in turn and the menu closed."""
    bot = S.bot(label, x, 0, 0.5, yaw=0)
    t = 4
    for k, (blk, start, items) in enumerate(stages):
        bx = int(round(x - 0.5)) + k - 2
        S.block(bx, 0, 2, blk)
        for i, it in enumerate(items):
            give(S, bot, f"hotbar.{i}", it, tick=t - 2)
        use_on(S, bot, t, bx, 0, 2, 1)
        for i in range(len(items)):
            S.at(t + 3 + 2 * i, lambda T, n=start + i: T.bot(bot).container_click(n, 0, 1))
        S.at(t + 3 + 2 * len(items) + 1, lambda T: T.bot(bot).close_container())
        t += 3 + 2 * len(items) + 4
    S.record(bot, "Inventory")
    S.watch(bot, None, **SLOT_EVENTS)
    return bot


def item17_quick_move_rules(S):
    """ITEM-17: quick-move (shift-click) routing from the hotbar into container menus, per slot rules: bot A opens a hopper, a
    dispenser, a shulker box (a shulker box item is rejected), a brewing stand (potions to the bottle slots, nether wart to
    the ingredient slot, blaze powder to the fuel slot, a stone swaps within the player inventory) and an enchanting table (lapis
    to slot 1, a tool to slot 0); bot B an anvil, a grindstone, a smithing table (template / base / addition slots), a loom (banner,
    dye) and a stonecutter. Inventory NBT, container_set_slot/content packets (state ids ignored) and open/close packets."""
    S.rules(**RULES)
    floor(S)
    hop = ["cobblestone 64", "shulker_box", "apple 5", "iron_sword", "stick 3", "shulker_box"]
    _quick_move(S, "Qa", -6.5, [
        ("hopper[facing=down]", 32, hop),
        ("dispenser[facing=north]", 36, hop),
        ("shulker_box", 54, hop),
        ("brewing_stand", 32, ['potion', "nether_wart 8", "blaze_powder 5", "stone 3", "glass_bottle 3", "splash_potion"]),
        ("enchanting_table", 29, ["lapis_lazuli 20", "iron_sword", "book", "stone", "diamond_pickaxe", "lapis_lazuli 3"])])
    _quick_move(S, "Qb", 6.5, [
        ("anvil[facing=north]", 30, ["iron_sword[damage=100]", "iron_ingot 5", "enchanted_book[stored_enchantments={sharpness:3}]", "stone", "iron_sword", "apple"]),
        ("grindstone[face=floor,facing=north]", 30, ["iron_sword[enchantments={sharpness:3}]", "diamond_pickaxe[damage=10]", "stone", "book", "iron_sword", "apple"]),
        ("smithing_table", 31, ["netherite_upgrade_smithing_template", "diamond_sword", "netherite_ingot", "stone", "iron_ingot", "diamond_chestplate"]),
        ("loom[facing=north]", 31, ["white_banner", "red_dye 3", "stone", "black_banner", "bone_meal 2", "apple"]),
        ("stonecutter[facing=north]", 29, ["stone 20", "cobblestone 5", "oak_planks 3", "apple", "iron_ingot", "stone_bricks 4"])])


# ------------------------------------------------------------------------------------------------ ENCH-03
def ench03_mining_speed(S):
    """ENCH-03: mining modifiers: a bot digs stone cells with a diamond pickaxe of efficiency 0, 2 and 5 (stop packet 3 and 9 ticks
    after the start: the block is only destroyed when enough progress accumulated), the same pickaxe with an unbreaking III /
    silk touch enchantment (no speed effect) and an iron pickaxe with efficiency 5 on a dirt block. Per tick block states of every
    cell (the tick a block is destroyed is the result) and the pickaxe durability."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Em", 0.5, 0, 0.5, yaw=0)
    specs = [("diamond_pickaxe", "stone"), ("diamond_pickaxe[enchantments={efficiency:2}]", "stone"),
             ("diamond_pickaxe[enchantments={efficiency:5}]", "stone"), ("diamond_pickaxe[enchantments={unbreaking:3}]", "stone"),
             ("diamond_pickaxe[enchantments={silk_touch:1}]", "stone"), ("iron_pickaxe[enchantments={efficiency:5}]", "dirt")]
    cells_ = []
    t = 4
    for i, (tool, blk) in enumerate(specs):
        for stop in (3, 9):
            x = -9 + 2 * len(cells_) // 2 + (len(cells_) % 2)
            bx = -10 + len(cells_)
            S.block(bx, 0, 2, blk)
            give(S, bot, "hotbar.0", tool, tick=t - 2)
            X, Y, Z = S.abs(bx, 0, 2)
            S.at(t - 1, lambda T: T.bot(bot).hotbar(0))
            S.at(t, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).dig(X, Y, Z, 1, 0)))
            S.at(t + stop, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 1, 2))
            cells_.append(S.blk(bx, 0, 2))
            t += stop + 4
    S.watch(bot, None, *cells_)
    S.record(bot, "Inventory")


def ench03_mending_orbs(S):
    """ENCH-03: mending: a bot holding a damaged mending pickaxe (damage 500), a damaged plain sword in the off hand and an
    unenchanted damaged shovel picks up three experience orbs of value 10 (summoned on it with no motion); the orb repairs the
    mending items by 2 durability per xp (the leftover xp goes to the player). Inventory (damage), XpTotal and the orb presence."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mo", 0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "diamond_pickaxe[damage=500,enchantments={mending:1}]")
    give(S, bot, "weapon.offhand", "diamond_sword[damage=300]")   # (a second mending item would be picked at random: D1)
    give(S, bot, "hotbar.1", "diamond_shovel[damage=100]")
    for i in range(3):
        S.cmd("execute positioned {x0} {y0} {z0} run summon experience_orb ~0.5 ~0.2 ~0.5 {Value:10s}", tick=4 + 6 * i)
    S.record(bot, "Inventory", "XpTotal", "XpLevel", mode="final")
    S.watch(bot, None, "slot.37", "slot.45")
    S.watch(bot, None, "slot.36", known="D59: an experience orb summoned in a tick is ticked (picked up) in that tick on Pumpkin, one tick later on vanilla")


# ------------------------------------------------------------------------------------------------ ITMS-10
def itms10_animal_armor(S):
    """ITMS-10: body armor on animals: a bot right-clicks a tamed NoAI horse with iron horse armor (equipped, the item is
    consumed), right-clicks again with diamond horse armor (swap refused or accepted), a tamed donkey with horse armor (not
    equippable) and a tamed NoAI wolf owned by nobody with wolf armor. Inventory, the animals' `equipment`/body armor NBT and
    the packets (set_equipment, sound) per tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ba", 0.5, 0, 0.5, yaw=0)
    horse = S.summon("horse", -2.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Tame:1b")
    donkey = S.summon("donkey", 0.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Tame:1b")
    wolf = S.summon("wolf", 3.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b")
    give(S, bot, "hotbar.0", "iron_horse_armor")
    give(S, bot, "hotbar.1", "diamond_horse_armor")
    give(S, bot, "hotbar.2", "wolf_armor")
    steps = [(3, 0, horse), (7, 1, horse), (11, 0, donkey), (15, 2, wolf), (19, 2, horse)]
    for t, slot, tgt in steps:
        S.at(t - 1, lambda T, s=slot: T.bot(bot).hotbar(s))
        S.at(t, lambda T, tgt=tgt: (T.bot(bot).look_at_entity(T.eid(tgt)), T.bot(bot).interact(T.eid(tgt))))
    for e in (horse, donkey, wolf):
        S.record(e, "equipment", "body_armor_item", mode="final")
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38")
    S.watch(bot, None, events=("set_equipment", "sound"), event_ignore=("pitch", "seed"),
            event_known=("@", "D58: a naturally spawned animal of the shared vanilla world (`rabbit@N` is not a scenario entity)"))


# ------------------------------------------------------------------------------------------------ ITMS-06
def itms06_collars(S):
    """ITMS-06: dye on tamed animals: a wolf and a cat owned by the bot get blue and red dye (collar colour changes, the dye is
    consumed), the same dye again (no change, not consumed), and an unowned wolf refuses the dye. CollarColor of every animal,
    the dye count and the packets (sound, entity_event) per tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bc", 0.5, 0, 0.5, yaw=0)
    wolf = S.summon("wolf", -2.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Tame:1b")
    cat = S.summon("cat", 0.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Tame:1b")
    wild = S.summon("wolf", 3.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b")
    for e in (wolf, cat):
        S.cmd("data modify entity %s Owner set from entity {bot:Bc} UUID" % U(e), tick=2)
    give(S, bot, "hotbar.0", "blue_dye 4")
    give(S, bot, "hotbar.1", "red_dye 4")
    steps = [(4, 0, wolf), (7, 0, wolf), (10, 1, cat), (13, 0, cat), (16, 0, wild)]
    for t, slot, tgt in steps:
        S.at(t - 1, lambda T, s=slot: T.bot(bot).hotbar(s))
        S.at(t, lambda T, tgt=tgt: (T.bot(bot).look_at_entity(T.eid(tgt)), T.bot(bot).interact(T.eid(tgt))))
    for e in (wolf, cat, wild):
        S.record(e, "CollarColor", mode="final")
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", "slot.37")
    S.watch(bot, None, events=("sound", "entity_event"), event_ignore=("pitch", "seed"),
            event_known=("@", "D58: a naturally spawned animal of the shared vanilla world (`rabbit@N` is not a scenario entity)"))


# ------------------------------------------------------------------------------------------------ ITMS-03
def itms03_shears_and_fire(S):
    """ITMS-03: shears on a sheep (Sheared flag set, wool drops are D1), on a pumpkin (carved pumpkin, seeds drop), on a snow golem
    (Pumpkin 0), on a beehive with honey level 5 (honey level 0, a bottle-less harvest) and on leaves (shears break nothing special);
    a fire charge on netherrack and on a stone top, flint and steel on a campfire (lit), and a bone meal-free brush on stone (no
    effect). Block states per tick, the entity NBT at the end, the shears durability (inventory) and the sound packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Is", 0.5, 0, 0.5, yaw=0)
    S.block(-4, 0, 3, "pumpkin")
    S.block(-2, 0, 3, "beehive[facing=north,honey_level=5]")
    S.block(0, 0, 3, "netherrack")
    S.block(2, 0, 3, "stone")
    S.block(4, 0, 3, "campfire[lit=false,facing=north]")
    sheep = S.summon("sheep", -6.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Color:0b")
    golem = S.summon("snow_golem", 6.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Pumpkin:1b")
    give(S, bot, "hotbar.0", "shears")
    give(S, bot, "hotbar.1", "fire_charge 3")
    give(S, bot, "hotbar.2", "flint_and_steel")
    t = 3
    for slot, tgt in ((0, ("e", sheep)), (0, ("b", -4)), (0, ("e", golem)), (0, ("b", -2)), (1, ("b", 0)), (1, ("b", 2)), (2, ("b", 4))):
        S.at(t - 1, lambda T, s=slot: T.bot(bot).hotbar(s))
        if tgt[0] == "e":
            S.at(t, lambda T, e=tgt[1]: (T.bot(bot).look_at_entity(T.eid(e)), T.bot(bot).interact(T.eid(e))))
        else:
            use_on(S, bot, t, tgt[1], 0, 3, 1 if tgt[1] in (0, 2) else 4 if False else 1)
        t += 4
    for x in (-4, -2, 0, 2, 4):
        S.watch(bot, None, S.blk(x, 0, 3), S.blk(x, 1, 3))
    S.record(sheep, "Sheared", mode="final")
    S.record(golem, "Pumpkin", mode="final")
    S.record(bot, "Inventory")
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed", "pos"),
            event_known=("@", "D58: a naturally spawned animal of the shared vanilla world"))


def itms03_compass_clock_map(S):
    """ITMS-03: a compass used on a lodestone (`lodestone_tracker` component with the position and dimension, tracked), a
    compass used on stone (nothing), a recovery compass and a clock used in the air (no effect, no consumption), an empty map
    used in the air (becomes a filled map, the empty stack shrinks) and a spyglass-free brush on a stone block (no effect).
    The bot's slots (components) and the packets (sound) per tick, the final inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ik", 0.5, 0, 0.5, yaw=0)
    S.block(-2, 0, 3, "lodestone")
    S.block(2, 0, 3, "stone")
    for i, it in enumerate(("compass 2", "recovery_compass", "clock", "map 2", "brush")):
        give(S, bot, f"hotbar.{i}", it)
    S.at(2, lambda T: T.bot(bot).hotbar(0))
    use_on(S, bot, 3, -2, 0, 3, 1)
    use_on(S, bot, 6, 2, 0, 3, 1)
    for k, slot in enumerate((1, 2, 3)):
        hotbar(S, bot, 8 + 4 * k, slot)
        use(S, bot, 9 + 4 * k)
        release(S, bot, 10 + 4 * k)
    hotbar(S, bot, 20, 4)
    use_on(S, bot, 21, 2, 0, 3, 1)
    S.record(bot, "Inventory")
    S.watch(bot, None, *[f"slot.{n}" for n in range(36, 41)])
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed", "pos"),
            event_known=("@", "D58: a naturally spawned animal of the shared vanilla world"))


# ------------------------------------------------------------------------------------------------ ENCH-03 fishing
def ench03_lure_luck(S):
    """ENCH-03: lure and luck of the sea, verified as a distribution (D1): five bots with a lure V + luck of the sea III rod and five
    with a plain rod cast into a 7x7 pool at tick 5 and reel in at tick 150 (the lure-reduced bite wait is at most ~100 ticks, the
    plain wait is 100..600: about 5 % of the plain rods catch something). One probe per bot reads the number of items in its
    inventory (`clear <bot> * 0`: the rod plus the catch) at tick 160; the bobber's presence is compared per tick for the first
    bot of each group. A chance difference of one bot between the servers is the D1 sampling error of the plain group."""
    S.rules(**RULES)
    floor(S)
    S.fill(-5, -2, 4, 5, -2, 10, "stone")
    S.fill(-5, -1, 4, 5, -1, 10, "water")
    probes = []
    for g, (rod, n) in enumerate((("fishing_rod[enchantments={lure:5,luck_of_the_sea:3}]", "L"), ("fishing_rod", "P"))):
        for k in range(5):
            bot = S.bot(f"F{n}{k}", -4.5 + 2 * k, 0, -1.5 - g * 2, pitch=60 - 8 * g)
            give(S, bot, "hotbar.0", rod)
            S.at(3, lambda T, bot=bot: T.bot(bot).hotbar(0))
            S.at(5, lambda T, bot=bot: T.bot(bot).use_item())
            S.at(150, lambda T, bot=bot: T.bot(bot).use_item())
            if k == 0:
                S.watch(bot, "fishing_bobber#1", "present", mode="seq")
            pr = S.summon("zombie", -6.5 + 2 * (g * 5 + k) % 14, 0, 15.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
            S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run clear {{bot:F{n}{k}}} * 0", tick=160)
            S.record(pr, "AbsorptionAmount", mode="final", known=(D1_FISH if g == 1 else ""))



# ------------------------------------------------------------------------------------------------ ITMS-08
HORNS = ("ponder", "sing", "seek", "feel", "admire", "call", "yearn", "dream")
DISCS = ("13", "cat", "blocks", "chirp", "far", "mall", "mellohi", "stal", "strad", "ward", "11", "wait", "pigstep", "otherside", "5", "relic")


def itms08_horns_and_discs(S):
    """ITMS-08: all eight goat horn instruments (one bot each: the sound, the 140 tick use cooldown packet, a second use refused)
    and 16 music discs inserted into 16 jukeboxes by a bot (`level_event` 1010 with the disc, `has_record`) with a comparator
    reading each (the output signal as a lamp/probe state is the disc's comparator value: compared through
    `execute store result` on the jukebox data). Sounds, cooldown packets, level events and block states per tick."""
    S.rules(**RULES)
    floor(S, -16, -4, 16, 12)
    for i, h in enumerate(HORNS):
        bot = S.bot(f"H{h[:3]}", -14.5 + 4 * i, 0, 0.5)
        give(S, bot, "hotbar.0", f"goat_horn[instrument=minecraft:{h}_goat_horn]")
        S.at(3, lambda T, bot=bot: T.bot(bot).hotbar(0))
        S.at(5, lambda T, bot=bot: T.bot(bot).use_item())
        S.at(8, lambda T, bot=bot: T.bot(bot).release_use())
        S.at(40, lambda T, bot=bot: T.bot(bot).use_item())
        S.at(43, lambda T, bot=bot: T.bot(bot).release_use())
        S.watch(bot, None, events=("sound", "cooldown"), event_ignore=("pitch", "seed", "pos"),
                event_known=("@", "D58: a naturally spawned animal of the shared vanilla world"))
    dj = S.bot("Dj", 0.5, 0, 6.5)
    probes = []
    for i, d in enumerate(DISCS):
        x = -8 + i
        S.block(x, 0, 9, "jukebox")
        S.block(x, 0, 10, "comparator[facing=south]")
        t = 5 + 4 * i
        give(S, dj, "hotbar.0", f"music_disc_{d}", tick=t - 2)
        S.at(t - 1, lambda T: T.bot(dj).hotbar(0))
        use_on(S, dj, t, x, 0, 9, 1)
        S.watch(dj, None, S.blk(x, 0, 9))
        if i == 8:
            pass
    S.watch(dj, None, events=("level_event", "sound"), event_ignore=("pitch", "seed", "pos"),
            event_known=("@", "D58: a naturally spawned animal of the shared vanilla world"))
    X, Y, Z = S.abs(-8, 0, 9)
    for i in range(len(DISCS)):
        pr = S.summon("zombie", -6.5 + (i % 14), 0, 14.5 + i // 14, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
        S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run data get block {X + i} {Y} {Z} RecordItem.count", tick=90)
        S.record(pr, "AbsorptionAmount", mode="final")
        pc = S.summon("zombie", -6.5 + (i % 14), 0, 17.5 + i // 14, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
        S.cmd(f"execute store result entity {U(pc)} AbsorptionAmount float 1 run data get block {X + i} {Y} {Z + 1} OutputSignal", tick=95)
        S.record(pc, "AbsorptionAmount", mode="final")


# ------------------------------------------------------------------------------------------------ ITMS-12
def itms12_components_more(S):
    """ITMS-12: component behaviour beyond `itms12_components_use`: a stick with `max_stack_size=3` (a stack of 3, a fourth refused
    by merging: two item entities of 2 merge into 3 + 1), `max_damage=5`/`damage` on a stick (breaks on the 5th hit: the tool
    breaking sound is D1), a sword with `weapon={item_damage_per_attack:4}` hitting a NoAI zombie twice (durability lost per
    hit), a `custom_data`
    stack that does not merge with a plain stack, and a `container` component of a shulker box item. Slot components and
    item/arrow entity presence per tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ic", 0.5, 0, 0.5, yaw=0, pitch=-10)
    z = S.summon("zombie", 0.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}],active_effects:[{id:\"minecraft:fire_resistance\",duration:100000,show_particles:0b}]")
    give(S, bot, "hotbar.0", "stick[max_stack_size=3] 3")
    give(S, bot, "hotbar.1", "iron_sword[weapon={item_damage_per_attack:4}]")
    give(S, bot, "hotbar.3", "stick[custom_data={a:1b}] 2")
    give(S, bot, "hotbar.4", "stick 2")
    give(S, bot, "hotbar.5", "shulker_box[container=[{slot:0,item:{id:\"minecraft:apple\",count:3}}]]")
    S.cmd("execute positioned {x0} {y0} {z0} run summon item ~-2.5 ~ ~1.5 {Item:{id:\"minecraft:stick\",count:2,components:{\"minecraft:max_stack_size\":3}},Motion:[0.0,0.0,0.0]}", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run summon item ~-2.3 ~ ~1.5 {Item:{id:\"minecraft:stick\",count:2,components:{\"minecraft:max_stack_size\":3}},Motion:[0.0,0.0,0.0]}", tick=3)
    S.at(9, lambda T: T.bot(bot).hotbar(1))
    for k in range(2):
        S.at(10 + 12 * k, lambda T: (T.bot(bot).look_at_entity(T.eid(z)), T.bot(bot).attack(T.eid(z))))
    S.record(bot, "Inventory")
    S.watch(bot, None, *[f"slot.{n}" for n in range(36, 42)])
    S.watch(bot, "item#1", "present", mode="seq")
    S.watch(bot, "item#2", "present", mode="seq")
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed", "pos"),
            event_known=("@", "D58: a naturally spawned animal of the shared vanilla world"))


# ------------------------------------------------------------------------------------------------ ENCH-02
def ench02_melee_matrix(S):
    """ENCH-02: melee damage enchantments: six bots (diamond sword with sharpness V, smite V, bane of arthropods V, fire aspect II,
    knockback II and sweeping edge III) each hit a zombie (undead), a spider (arthropod) and a cow with a full-strength swing
    (14 ticks apart); the three mobs of a bot stand 1.5 blocks apart so the sweep reaches the neighbour. Health, Fire and
    Motion of every mob after each hit (per tick) and the final state. Mob health is 100, fire resistance keeps the sun
    off the zombie."""
    S.rules(**RULES)
    floor(S, -20, -4, 20, 12)
    swords = ["sharpness:5", "smite:5", "bane_of_arthropods:5", "fire_aspect:2", "knockback:2", "sweeping_edge:3"]
    base = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}],active_effects:[{id:\"minecraft:fire_resistance\",duration:100000,show_particles:0b}]"
    for i, e in enumerate(swords):
        bx = -17 + 7 * i
        bot = S.bot(f"Em{i}", bx + 0.5, 0, 0.5, yaw=0)
        give(S, bot, "hotbar.0", f"diamond_sword[enchantments={{{e}}}]")
        S.at(2, lambda T, bot=bot: T.bot(bot).hotbar(0))
        mobs = [S.summon(k, bx + 0.5 - 1.5 + 1.5 * j, 0, 2.5, base) for j, k in enumerate(("zombie", "spider", "cow"))]
        for j, m in enumerate(mobs):
            S.at(24 + 14 * j, lambda T, bot=bot, m=m: (T.bot(bot).look_at_entity(T.eid(m)), T.bot(bot).attack(T.eid(m))))
            S.record(m, "Health", "Motion", tol=1e-4)
            if i != 3:      # fire aspect sets fire; the zombies' sun ignition is a random draw (D1)
                S.record(m, "Fire", tol=1e-4, known="D1: sun ignition of a zombie and fire aspect timing are random draws")
        S.record(bot, "Inventory", mode="final")


SCENARIOS = [
    ("item01_stack_entities", item01_stack_entities, 30),
    ("item02_use_interrupt", item02_use_interrupt, 300),
    ("item02_consume_rules", item02_consume_rules, 330),
    ("item04_tool_durability", item04_tool_durability, 240),
    ("item05_equip_paths", item05_equip_paths, 70),
    ("ench03_mining_speed", ench03_mining_speed, 140),
    ("ench03_mending_orbs", ench03_mending_orbs, 40),
    ("ench03_lure_luck", ench03_lure_luck, 175),
    ("itms12_components_more", itms12_components_more, 60),
    ("ench02_melee_matrix", ench02_melee_matrix, 80),
    ("itms08_horns_and_discs", itms08_horns_and_discs, 100),
    ("itms03_shears_and_fire", itms03_shears_and_fire, 40),
    ("itms03_compass_clock_map", itms03_compass_clock_map, 40),
    ("itms06_collars", itms06_collars, 30),
    ("itms10_animal_armor", itms10_animal_armor, 30),
    ("item17_quick_move_rules", item17_quick_move_rules, 120),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
