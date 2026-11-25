"""Live L3 serverbound action matrix (vanilla 26.3 server vs Pumpkin, bots): CONN-09.

`conn09_action_matrix`: one bot performs, one action per few ticks, the serverbound actions of a normal client: hotbar change, block placement
(`use_item_on`), creative instant break (`player_action` start), a swing, an entity interaction (right-click on a no-AI pig), an attack on the
pig (damage, knockback), item use (eat an apple: start, release), swap hands, drop one item, drop the stack, sneak / sprint / jump input toggles
and a pick-block. Compared per tick (shift 1): the held slot, the placed / broken block states, the pig's health, the bot's food level,
inventory, and the packets the bot receives (`block_changed_ack`, `block_update`, `entity_event`, `set_player_inventory`, `container_set_slot`,
`hurt_animation`, `system_chat`)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, RawBot, W, rejoin, give  # noqa: E402

NAME = "live_l3_conn2"
AREA = "L3 serverbound action matrix (live, bot): CONN-09"
RULES = dict(difficulty="normal", time=6000)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b"


def conn09_action_matrix(S):
    """CONN-09: serverbound action matrix with one bot (see the module docstring)."""
    S.rules(**RULES)
    S.extent = (-16, -16, 16, 16)
    bot = S.bot("Am", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, RawBot, raw={"block_changed_ack": 0, "hurt_animation": 0}))
    pig = S.summon("pig", 2.5, 0, 0.5, NOAI)
    S.block(-2, 0, 2, "dirt")
    give(S, bot, "hotbar.0", "stone 8", tick=3)
    give(S, bot, "hotbar.1", "apple 3", tick=3)
    give(S, bot, "hotbar.2", "iron_sword", tick=3)
    S.cmd("effect give {bot:Am} hunger 30 5 true", tick=3)
    PLACE = S.abs(0, -1, 3)
    DIRT = S.abs(-2, 0, 2)
    S.at(5, lambda T: T.bot(bot).hotbar(0))
    S.at(7, lambda T: T.bot(bot).use_item_on(PLACE[0], PLACE[1], PLACE[2], face=1))
    S.at(9, lambda T: T.bot(bot).swing())
    S.cmd("gamemode creative {bot:Am}", tick=10)
    S.at(12, lambda T: T.bot(bot).dig(DIRT[0], DIRT[1], DIRT[2], face=1, status=0))
    S.cmd("gamemode survival {bot:Am}", tick=14)
    S.at(16, lambda T: T.bot(bot).hotbar(2))
    S.at(18, lambda T: (T.bot(bot).look_at_entity(T.eid(pig)), T.bot(bot).interact(T.eid(pig))))
    S.at(21, lambda T: (T.bot(bot).look_at_entity(T.eid(pig)), T.bot(bot).attack(T.eid(pig))))
    S.at(24, lambda T: T.bot(bot).hotbar(1))
    S.at(26, lambda T: T.bot(bot).use_item())
    S.at(30, lambda T: T.bot(bot).release_use())
    S.at(34, lambda T: T.bot(bot).swap_hands())
    S.at(37, lambda T: T.bot(bot).drop())
    S.at(40, lambda T: T.bot(bot).drop(stack=True))
    S.at(43, lambda T: T.bot(bot).sneak(True))
    S.at(46, lambda T: T.bot(bot).sneak(False))
    S.at(48, lambda T: T.bot(bot).sprint(True))
    S.at(51, lambda T: T.bot(bot).sprint(False))
    S.at(53, lambda T: T.bot(bot).jump_input(True))
    S.at(56, lambda T: T.bot(bot).jump_input(False))
    S.near_events = 24
    S.watch(bot, None, "held", S.blk(0, 0, 3), S.blk(-2, 0, 2), mode="shift", shift=1,
            events=("raw:block_changed_ack", "entity_event", "raw:hurt_animation", "system_chat"), event_shift=1)
    S.watch(bot, None, events=("set_player_inventory",), event_shift=1,
            event_known=("set_player_inventory", "D155: Pumpkin sends a `set_player_inventory` for the changed hotbar slot next to the container slot update; vanilla sends only the container slot"))
    S.watch(bot, None, events=("block_update",), event_shift=1,
            event_known=("block_update", "D156: Pumpkin repeats the neighbour `block_update` of a placed or broken block (extra copies of the same state); vanilla sends one per position"))
    S.watch(bot, None, events=("container_set_slot",), event_shift=1,
            event_known=('"state"', "D157: the container state id of `container_set_slot` is a running counter that starts at another value on Pumpkin (48 vs 2 after the give commands); the clients echo it back, only its continuity matters"))
    S.record(pig, "Health", mode="final")
    S.record(bot, "SelectedItemSlot", "foodLevel", "Inventory", mode="final")


SCENARIOS = [("conn09_action_matrix", conn09_action_matrix, 64)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
