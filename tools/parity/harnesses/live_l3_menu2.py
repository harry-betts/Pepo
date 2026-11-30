"""Live L3 menu scenarios 2 (vanilla 26.3 vs Pumpkin, bot): MENU-06g container viewer counting beyond `live_misc3.m3_chest_viewers`
(double chests opened from both halves, a spectator that is not counted, barrels, shulker boxes, 5-tick close recheck)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_blocks2 as B  # noqa: E402

NAME = "live_l3_menu2"
AREA = "L3 container viewer counting (live, bot)"

RULES = B.RULES
use_on, floor = B.use_on, B.floor
give, click, close = B.give, B.click, B.close


def menu06g_viewers(S):
    """MENU-06g: (a) a double chest (left half at x 2, right at x 3): bot A opens the left half at tick 3, bot B the right half at tick 8,
    a spectator C the left half at tick 12 (a spectator is not a viewer); A closes at 16, B at 20, C at 24. The block events (viewer
    count 1 -> 2 -> 1 -> 0, one per half) and the open / close sounds reach an observer; (b) a barrel and a shulker box opened and closed by
    bot A (open state / animation events). Block states and events per tick."""
    S.rules(**RULES)
    floor(S)
    a = S.bot("Va", 0.5, 0, 0.5)
    b = S.bot("Vb", 1.5, 0, 0.5)
    c = S.bot("Vc", 2.5, 0, 0.5, gamemode="spectator")
    o = S.bot("Vo", 5.5, 0, 0.5, gamemode="creative")
    S.block(2, 0, 3, "chest[facing=north,type=left]")
    S.block(3, 0, 3, "chest[facing=north,type=right]")
    S.block(-2, 0, 3, "barrel[facing=up]")
    S.block(-3, 0, 5, "shulker_box[facing=up]")
    use_on(S, a, 3, 2, 0, 3)
    use_on(S, b, 8, 3, 0, 3)
    use_on(S, c, 12, 2, 0, 3)
    S.at(16, lambda T: T.bot(a).close_container())
    S.at(20, lambda T: T.bot(b).close_container())
    S.at(24, lambda T: T.bot(c).close_container())
    use_on(S, a, 30, -2, 0, 3)
    S.at(36, lambda T: T.bot(a).close_container())
    use_on(S, a, 40, -3, 0, 5)
    S.at(46, lambda T: T.bot(a).close_container())
    S.watch(o, None, events=("block_event", "sound"), event_ignore=("pitch",), event_shift=1)
    for p in ((2, 0, 3), (3, 0, 3), (-2, 0, 3), (-3, 0, 5)):
        S.watch(o, None, S.blk(*p))


def menu05_cartography_table(S):
    """MENU-05 (cartography table): two empty maps used by the bot become filled maps with saved data. (1) map + paper in the table gives a
    scale-up copy (`map_post_processing` scale: the taken result is a new map), (2) the second map + glass pane gives a locked copy,
    (3) the locked map + paper gives NO result (vanilla `CartographyTableMenu.setupResultSlot`: paper needs an unlocked map below scale 4,
    `MapItem.getSavedData` of the taken copy is locked), (4) a `filled_map` whose id has no saved data gives no result. Compared: the
    `container_set_slot` packets (result slot 2 and the inputs) and the final inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ct", 0.5, 0, 0.5)
    S.block(2, 0, 2, "cartography_table")
    give(S, bot, "hotbar.0", "map")
    give(S, bot, "hotbar.1", "map")
    give(S, bot, "hotbar.2", "paper 4")
    give(S, bot, "hotbar.3", "glass_pane 4")
    give(S, bot, "hotbar.4", "filled_map[map_id=77]")
    S.at(3, lambda T: T.bot(bot).hotbar(0))
    S.at(4, lambda T: T.bot(bot).use_item())
    S.at(5, lambda T: T.bot(bot).hotbar(1))
    S.at(6, lambda T: T.bot(bot).use_item())
    use_on(S, bot, 8, 2, 0, 2)
    for tick, slot in ((10, 30), (11, 0), (12, 32), (13, 1),       # map 0 + paper: scale result
                       (14, 2), (15, 29),                           # take it into the last inventory slot
                       (16, 31), (17, 0), (18, 1), (19, 33), (20, 1),  # map 1 + glass pane (swapped in): lock result
                       (21, 2), (22, 28),                           # take the locked copy
                       (24, 28), (25, 0), (26, 33), (27, 1),        # locked map + paper: no result
                       (28, 27), (29, 0), (30, 31),                 # park the glass panes, remove the locked map again
                       (31, 34), (32, 0)):                          # a map id without saved data + paper: no result
        click(S, bot, tick, slot)
    close(S, bot, 35)
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.36", "slot.37", events=("container_set_slot", "set_player_inventory"), event_ignore=("state",))


SCENARIOS = [
    ("menu06g_viewers", menu06g_viewers, 60),
    ("menu05_cartography_table", menu05_cartography_table, 42),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
