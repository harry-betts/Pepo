"""Live L1 extra headline scenarios (vanilla vs Pumpkin, bot): furnace XP orbs with a fractional recipe XP (ITEM-09g),
recipe book place_recipe into a crafting grid (ITEM-18), waypoint track packets for two bots (NET-09). Same scenario DSL
as live_items.py (`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`.
Not written: ITMS-11f (durability advancement): there is no way to grant or define an advancement from a scenario
(no data pack hook in the live harness) and the bot decoder has no `update_advancements` decoder."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
import live_lib as L  # noqa: E402

NAME = "live_l1_extra"
AREA = "L1 extra live headline scenarios: furnace XP (fractional), recipe book place_recipe, waypoints (live, bot)"

RULES = dict(difficulty="normal", time=6000)


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def click(S, bot, tick, slot, button=0, mode=0):
    S.at(tick, lambda T: T.bot(bot).container_click(slot, button, mode))


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: T.bot(bot).use_item_on(X, Y, Z, face))


def floor(S, x0=-8, z0=-8, x1=8, z1=8):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def item09g_furnace_xp_orbs(S):
    """ITEM-09g: a furnace holding 5 iron ingots in the output slot and `RecipesUsed` = 5 uses of the raw iron smelting
    recipe (0.7 xp each = 3.5): the bot shift-clicks the output out, which awards floor(3.5) plus a 50% chance of one more
    point (vanilla `ExperienceOrb`/`AbstractFurnaceBlockEntity.createExperience`: random draw not reproduced by Pumpkin), so
    the bot's final xp is compared with tolerance 1 point (`XpTotal`, client `xp`). The inventory (5 ingots) is exact."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Fx", 0.5, 0, 0.5)
    S.block(1, 0, 3, 'furnace[facing=north,lit=false]{Items:[{Slot:2b,id:"minecraft:iron_ingot",count:5}],'
                     'RecipesUsed:{"minecraft:iron_ingot_from_smelting_raw_iron":5}}')
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 6, 2, 0, 1)      # output -> inventory, awards the stored recipe xp
    S.at(40, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", mode="final")
    S.record(bot, "XpTotal", "XpLevel", mode="final", tol=1.0,
             reason="D1: fractional recipe xp: floor or floor+1, random draw", known="D1: random draw (floor or floor+1 of the fractional recipe xp)")
    S.watch(bot, None, "xp", mode="final", tol=1.0, reason="D1: fractional recipe xp: floor or floor+1, random draw", known="D1: random draw (floor or floor+1 of the fractional recipe xp)")
    S.watch(bot, None, "slot.30", "slot.31", "slot.32", "slot.33", "slot.34", "slot.35", mode="final")


def _sweep(S, bot_h, tick0, container_shift, per_tick=8, total=2600):
    """Sweep place_recipe over every display id (display ids are positional in recipe_book_add, whose full decode is not
    worth it here; with only logs in the inventory and only the planks recipe unlocked the sweep places exactly one recipe;
    ids past the last display are not sent). Spread over ticks: vanilla kicks for packet spam."""
    def batch(first):
        def go(T):
            from proto import W
            b = T.bot(bot_h)
            cid = b.open_container_id()
            for i in range(first, min(first + per_tick, total)):
                if i != b.unlocked_display_id():   # 26.4 vanilla kicks for a display id past the end of its list
                    continue
                b.send("place_recipe", W().varint(cid).varint(i).bool(container_shift).bytes())
        return go
    n = 0
    for first in range(0, total, per_tick):
        S.at(tick0 + n, batch(first))
        n += 1
    return tick0 + n


def item18_recipe_book_place(S):
    """ITEM-18/MENU-03: the bot opens a crafting table holding 10 oak logs in the inventory with only the oak planks recipe
    unlocked and sends `place_recipe` for display ids 0..2599 (the sweep makes the positional id assignment irrelevant: only
    the planks recipe can be placed). First a normal place (one log into grid slot 1), then it is cleared by closing, then a
    shift place (`use_max_items`: the whole stack distributed). Compared: crafting grid / result slots of the open menu and
    the final inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Rp", 0.5, 0, 0.5)
    S.block(1, 0, 3, "crafting_table")
    S.cmd("recipe take {bot:%s} *" % _name(S, bot), tick=1)
    S.cmd("recipe give {bot:%s} minecraft:oak_planks" % _name(S, bot), tick=2)
    give(S, bot, "hotbar.0", "oak_log 10", tick=2)
    use_on(S, bot, 6, 1, 0, 3, 2)
    t = _sweep(S, bot, 10, False)
    S.at(t + 3, lambda T: T.bot(bot).close_container())
    use_on(S, bot, t + 7, 1, 0, 3, 2)
    t2 = _sweep(S, bot, t + 11, True)
    S.at(t2 + 3, lambda T: T.bot(bot).container_click(0, 0, 1))      # shift-click the result: crafts planks
    S.at(t2 + 7, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, *[f"slot.{n}" for n in range(0, 10)], mode="final")
    S.watch(bot, None, *[f"slot.{n}" for n in range(0, 10)], mode="seq", window=(335, 345))


def item18_recipe_book_settings(S):
    """ITEM-18: the recipe book's filter state. The bot (only the oak planks recipe unlocked) sends `recipe_book_change_settings`
    for three book types (crafting: open + filtering; furnace: closed + filtering; blast furnace: open, not filtering), leaves and
    joins again: the `recipeBook` save data (the eight open / filtering flags, known and to-be-displayed recipes) and the bytes of
    the `recipe_book_settings` packet of the second join are compared."""
    import l2_common as C
    from proto import W
    S.rules(time=6100, difficulty="normal")   # own server run: the bot leaves and joins again
    floor(S)
    bot = S.bot("Rq", 0.5, 0, 0.5)
    S.cmd("recipe take {bot:%s} *" % _name(S, bot), tick=1)
    S.cmd("recipe give {bot:%s} minecraft:oak_planks" % _name(S, bot), tick=2)
    for t, (book, is_open, filtering) in zip((4, 6, 8), ((0, True, True), (1, False, True), (2, True, False))):
        S.at(t, lambda T, a=(book, is_open, filtering): T.bot(bot).send("recipe_book_change_settings", W().varint(a[0]).bool(a[1]).bool(a[2]).bytes()))
    S.at(12, lambda T: C.rejoin(T, bot, C.RawBot, raw={"recipe_book_settings": 0}))
    S.record(bot, "recipeBook", mode="final")
    S.watch(bot, None, events=("raw:recipe_book_settings",), event_shift=2)


def net09_waypoint_two_bots(S):
    """NET-09: two bots 12 blocks apart (one walks 2 blocks half way): the decoded `waypoint` packets each bot receives
    (op, id, style, color; the payload tail `rest` is ignored) compared as event multisets with a wide timing shift, so
    only the packet count and kinds matter."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Wa", -6.5, 0, 0.5)
    b = S.bot("Wb", 5.5, 0, 0.5)

    def walk(T):
        c = T.bot(b)
        x, y, z = c.pos
        c.move(x=x + 0.25, y=y, z=z, on_ground=True)
    S.every(10, 18, walk, step=1)
    for h in (a, b):
        S.watch(h, None, "present", events=("waypoint",), event_ignore=("rest",))


SCENARIOS = [
    ("item09g_furnace_xp_orbs", item09g_furnace_xp_orbs, 45),
    ("item18_recipe_book_place", item18_recipe_book_place, 700),
    ("item18_recipe_book_settings", item18_recipe_book_settings, 20),
    ("net09_waypoint_two_bots", net09_waypoint_two_bots, 40),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
