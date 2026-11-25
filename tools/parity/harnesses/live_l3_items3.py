"""Live L3 item scenarios 3 (vanilla 26.3 vs Pumpkin, bot): the rest of the ITEM-09 furnace / campfire / dispenser surface.
ITEM-09h xp awarded on any take of a furnace output (all stored recipe xp at once, then nothing), ITEM-09i food placed on
campfires (four slots, full, unlit, soul, creative, non-food rejected), ITEM-09k item pop-out positions (dropper and dispenser
in all six facings), ITEM-09l lit / unlit transitions of furnaces and the campfires (light emission itself is compared per
block state by `registry_blocks`)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_blocks2 as B  # noqa: E402

NAME = "live_l3_items3"
AREA = "L3 furnace xp, campfire food, dispenser pop-out, lit transitions (live, bot)"

RULES = B.RULES
EV = B.EV
give, use_on, click, hotbar, close, power, floor = B.give, B.use_on, B.click, B.hotbar, B.close, B.power, B.floor


def item09h_xp_on_take(S):
    """ITEM-09h: stored recipe xp is awarded in full when the output is taken, whatever the take (button 1 takes half of the stack,
    the remaining take awards nothing more): furnace holding 5 netherite scrap (2.0 xp per use, integral so no random roll) taken with a
    right click, then the rest with a left click; blast furnace taken by shift click; a smoker with output but no stored uses gives 0."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Xt", 0.5, 0, 0.5)
    S.block(1, 0, 3, 'furnace[facing=north,lit=false]{Items:[{Slot:2b,id:"minecraft:netherite_scrap",count:5}],'
                     'RecipesUsed:{"minecraft:netherite_scrap":5}}')
    S.block(-1, 0, 3, 'blast_furnace[facing=north,lit=false]{Items:[{Slot:2b,id:"minecraft:netherite_scrap",count:2}],'
                      'RecipesUsed:{"minecraft:netherite_scrap_from_blasting":2}}')
    S.block(3, 0, 3, 'smoker[facing=north,lit=false]{Items:[{Slot:2b,id:"minecraft:cooked_beef",count:3}]}')
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 6, 2, 1, 0)       # right click: takes half of the stack (3), awards all 10 xp
    click(S, bot, 7, 30, 0, 0)      # put the cursor stack into the inventory
    click(S, bot, 8, 2, 0, 0)       # take the remaining 2: nothing more to award
    click(S, bot, 9, 31, 0, 0)
    close(S, bot, 10)
    use_on(S, bot, 12, -1, 0, 3, 2)
    click(S, bot, 15, 2, 0, 1)      # shift click, 4 xp
    close(S, bot, 17)
    use_on(S, bot, 19, 3, 0, 3, 2)
    click(S, bot, 22, 2, 0, 1)      # output without stored recipes: no xp
    close(S, bot, 24)
    why = ("D1: the xp orbs are picked up in the order and on the tick their random spawn velocities give: the intermediate xp "
           "values per tick may differ, the total and the inventory are exact; the float progress follows the summation order")
    S.record(bot, "Inventory", "XpLevel", "XpTotal", mode="final")
    S.record(bot, "XpP", mode="final", tol=1e-6, reason=why)
    S.watch(bot, None, "xp", mode="final", tol=1e-6, reason=why)
    S.watch(bot, None, S.blk(1, 0, 3), S.blk(-1, 0, 3), S.blk(3, 0, 3), "slot.30", "slot.31", mode="final", **EV)


def item09i_campfire_food(S):
    """ITEM-09i: food placed on campfires with a right click: four different foods fill the four slots of a campfire, a fifth is
    refused (the stack stays in the hand), a stick and a block are not accepted as food; an unlit campfire and a soul campfire accept
    food too; a creative bot does not lose the item. Compared: block states, slot contents and the container / block entity packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Cf", 0.5, 0, -0.5, yaw=0)
    cr = S.bot("Cc", 3.5, 0, -0.5, yaw=0, gamemode="creative")
    S.block(0, 0, 3, 'campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]')
    S.block(-2, 0, 3, 'campfire[facing=north,lit=false,signal_fire=false,waterlogged=false]')
    S.block(-4, 0, 3, 'soul_campfire[facing=north,lit=true,waterlogged=false]')
    S.block(4, 0, 3, 'campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]')
    for i, it in enumerate(("beef 1", "porkchop 1", "potato 1", "chicken 1", "cod 2", "stick 1", "mutton 1")):
        give(S, bot, f"hotbar.{i}", it)
    give(S, cr, "hotbar.0", "beef 4")
    t = 3
    for slot in range(7):
        hotbar(S, bot, t, slot)
        use_on(S, bot, t + 1, 0, 0, 3)
        t += 2
    hotbar(S, bot, t, 0)
    use_on(S, bot, t + 1, 0, 0, 3)  # the hand is empty again after the first beef: nothing
    hotbar(S, bot, 3, 0)
    use_on(S, cr, 4, 4, 0, 3)
    use_on(S, cr, 5, 4, 0, 3)
    # unlit and soul campfires (mutton, hotbar 6 only reaches the first campfire): use the first slot items again
    give(S, bot, "hotbar.8", "beef 2", tick=t + 2)
    hotbar(S, bot, t + 3, 8)
    use_on(S, bot, t + 4, -2, 0, 3)
    use_on(S, bot, t + 5, -4, 0, 3)
    S.record(bot, "Inventory", mode="final")
    S.record(cr, "Inventory", mode="final")
    S.watch(bot, None, S.blk(0, 0, 3), S.blk(-2, 0, 3), S.blk(-4, 0, 3), "held", mode="final", **EV)
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", "slot.41", "slot.42", "slot.44", mode="final")
    S.watch(cr, None, S.blk(4, 0, 3), "slot.36", mode="final", **EV)
    S.watch(bot, None, mode="seq", events=("block_entity_data", "sound"), event_ignore=("state",),
            event_known=[("pumpkin at tick 1:", "D72: the initial update tag of a block entity set at scenario setup arrives as a separate packet at tick 1 (vanilla: inside the chunk packet at tick 0)")])


def item09k_dispense_positions(S):
    """ITEM-09k: a dropper and a dispenser (stone) in each of the six facings are powered one after the other; the ejected item entity
    appears at the spawn tick (power tick + 3) exactly where vanilla puts it (block centre + 0.7 in the facing direction, 0.3 lower when horizontal,
    clamped down for up / down; the drift afterwards is a random velocity, D1), and an item entity exists afterwards."""
    S.rules(**RULES)
    floor(S, -10, -6, 12, 10)
    bot = S.bot("Dp", 0.5, 0, -4.5)
    facings = ("north", "south", "east", "west", "up", "down")
    n = 0
    for kind in ("dropper", "dispenser"):
        for i, f in enumerate(facings):
            x = -5 + 2 * i
            z = 2 if kind == "dropper" else 6
            S.block(x, 2, z, f'{kind}[facing={f},triggered=false]{{Items:[{{Slot:0b,id:"minecraft:stone",count:1}}]}}')
            power(S, 3 + 3 * n, x, 3, z)
            n += 1
    for k in range(1, n + 1):
        S.watch(bot, f"item#{k}", "present", mode="final")
        vert = k % 6 in (5, 0)      # up / down: the first tracker update (random spread velocity, D1) lands in the spawn tick
        S.watch(bot, f"item#{k}", "pos", mode="tick", window=(3 * k + 3, 3 * k + 3), tol=0.25 if vert else 0.0,
                reason="D1: random spread velocity of the first tick" if vert else "")
    for i in range(6):
        S.watch(bot, None, S.blk(-5 + 2 * i, 2, 2), S.blk(-5 + 2 * i, 2, 6), mode="final")


def item09l_lit_transitions(S):
    """ITEM-09l: lit state of the light sources: a furnace whose fuel runs out turns unlit, an unlit furnace with fuel and input lights
    (blast furnace and smoker likewise), campfires keep their lit state; the emitted light follows from the state
    (`registry_blocks` compares the light emission of every block state)."""
    S.rules(**RULES)
    floor(S)

    def late(S, x, y, z, state):         # placed at tick 2 so that both servers show the same initial and changed states
        power(S, 2, x, y, z, state)

    bot = S.bot("Lt", 0.5, 0, -1.5)
    late(S, -4, 0, 3, 'furnace[facing=north,lit=true]{Items:[{Slot:0b,id:"minecraft:raw_iron",count:1}],'
                      'cooking_time_spent:0,cooking_total_time:200,lit_time_remaining:3,lit_total_time:1600}')
    late(S, -2, 0, 3, 'furnace[facing=north,lit=false]{Items:[{Slot:0b,id:"minecraft:raw_iron",count:1},{Slot:1b,id:"minecraft:coal",count:1}]}')
    late(S, 0, 0, 3, 'blast_furnace[facing=north,lit=false]{Items:[{Slot:0b,id:"minecraft:raw_iron",count:1},{Slot:1b,id:"minecraft:coal",count:1}]}')
    late(S, 2, 0, 3, 'smoker[facing=north,lit=false]{Items:[{Slot:0b,id:"minecraft:beef",count:1},{Slot:1b,id:"minecraft:coal",count:1}]}')
    late(S, 4, 0, 3, 'smoker[facing=north,lit=true]{Items:[{Slot:0b,id:"minecraft:beef",count:1}],cooking_time_spent:0,'
                     'cooking_total_time:100,lit_time_remaining:4,lit_total_time:1600}')
    late(S, -4, 0, 5, 'furnace[facing=north,lit=false]{Items:[{Slot:1b,id:"minecraft:coal",count:1}]}')   # fuel but no input: stays off
    late(S, -2, 0, 5, 'campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]')
    late(S, 0, 0, 5, 'soul_campfire[facing=north,lit=true,waterlogged=false]')
    late(S, 2, 0, 5, 'campfire[facing=north,lit=true,signal_fire=true,waterlogged=false]')
    for x, z in ((-4, 3), (-2, 3), (0, 3), (2, 3), (4, 3), (-4, 5)):
        S.watch(bot, None, S.blk(x, 0, z), mode="seq", shift=1, **EV)   # the setup blocks of a scenario reach Pumpkin one tick later (D72)
    for x, z in ((-2, 5), (0, 5), (2, 5)):      # static campfires: the final state (the first packet timing is a setup artefact)
        S.watch(bot, None, S.blk(x, 0, z), mode="final", **EV)


SCENARIOS = [
    ("item09h_xp_on_take", item09h_xp_on_take, 28),
    ("item09i_campfire_food", item09i_campfire_food, 40),
    ("item09k_dispense_positions", item09k_dispense_positions, 60),
    ("item09l_lit_transitions", item09l_lit_transitions, 30),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
