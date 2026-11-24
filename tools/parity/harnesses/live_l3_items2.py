"""Live L3 item / menu scenarios 2 (vanilla 26.3 vs Pumpkin, bot): the copper golem half of MENU-07d. Kept out of `live_misc3` (a 35th
scenario there shifted the world tick alignment of `m3_time_progress` by one tick between the two servers in a full run, passing alone)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_misc3 as M3  # noqa: E402

NAME = "live_l3_items2"
AREA = "L3 item / menu hand-over scenarios (live, bot)"


def menu07d_copper_golem_handover(S):
    """MENU-07d (copper golem): a NoAI copper golem holding a diamond in its main hand is clicked by a bot with an empty hand: the golem
    throws the item toward the player (`BehaviorUtils.throwItem`) and its hand is empty. The golem's equipment, the item entity (presence
    and item metadata per tick; its velocity is a random draw, D1) and the bot's inventory are compared."""
    S.rules(**M3.RULES)
    bot = S.bot("Cg", 0.5, 0, 0.5)
    g = S.summon("copper_golem", 0.5, 0, 2.5, M3.NOAI + ',equipment:{mainhand:{id:"minecraft:diamond",count:1}}')
    M3.at_entity(S, bot, 4, g)
    S.record(g, "equipment", mode="final")
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, "item#1", "present", "meta.DATA_ITEM", mode="tick")
    S.watch(bot, g, "equipment.mainhand", mode="tick")


SCENARIOS = [
    ("menu07d_copper_golem_handover", menu07d_copper_golem_handover, 16),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
