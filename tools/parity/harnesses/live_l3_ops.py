"""Live L3 traces for CMD-05 (command chains, `/reload`) (vanilla 26.3 server vs Pumpkin, bots).

`cmd05_chain_limit`: the `max_command_sequence_length` game rule on plain `/execute` chains (no function involved): a fork over N tagged
armor stands and a chain of nested `execute run` with the limit at its default, at 20, 8 and 3; each run's effect is read back as a score.
`cmd05_reload_packets`: an operator bot runs `/reload`; the messages and the packets the client gets in the following ticks (commands tree,
tags, recipes, advancements) are compared per tick."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L  # noqa: E402

NAME = "live_l3_ops"
AREA = "L3 command chain limits and reload (live, bot)"

# the vanilla console's own `tick step` feedback would reach the operator bot as `chat.type.admin` every tick
SERVER_PROPS = {"broadcast-console-to-ops": "false"}
RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b,Rotation:[180f,0f]"


def U(h):
    return L.hyphen(h.uuid)


def cmd05_chain_limit(S):
    """CMD-05: command chain limits without functions. 12 tagged markers; `execute as @e[tag=t] run scoreboard players add #c lim 1` and a
    chain of 6 nested `execute run` ending in the same add, at `max_command_sequence_length` 65536 (default), 20, 8 and 3 (a limit hit
    fails the whole command chain): the score after each run (stored in probes) and each command's own result."""
    S.rules(**{**RULES, "max_command_sequence_length": 65536})
    S.extent = (-32, -32, 32, 32)
    S.bot("Pl", 0.5, 0, 0.5)
    for i in range(12):
        S.summon("marker", -5.5 + i, 0, 3.5, 'Tags:["t"]')
    S.cmd("scoreboard objectives add lim dummy", tick=1)
    ps = [S.summon("zombie", -6.5 + i % 14, 0, 6.5 + i // 14, NOAI + ",Invulnerable:1b", label=f"dp{i}_{S.idx}") for i in range(42)]
    plan = []
    nest = "execute run " * 5 + "scoreboard players add #c lim 1"
    for limit in (65536, 20, 8, 3):
        plan += [f"gamerule max_command_sequence_length {limit}", "scoreboard players set #c lim 0",
                 "execute as @e[tag=t] run scoreboard players add #c lim 1", "scoreboard players get #c lim", "scoreboard players set #c lim 0",
                 nest, "scoreboard players get #c lim", "scoreboard players set #c lim 0",
                 "execute as @e[tag=t] at @s run execute as @s run scoreboard players add #c lim 1", "scoreboard players get #c lim"]
    plan.append("gamerule max_command_sequence_length 65536")
    for i, c in enumerate(plan):
        S.cmd(f"execute store result entity {U(ps[i])} AbsorptionAmount float 1 run {c}", tick=3 + i)
        S.record(ps[i], "AbsorptionAmount", mode="final")


def cmd05_reload_packets(S):
    """CMD-05: `/reload` by an operator bot: the chat feedback and the packets of the next 40 ticks (`commands`, `update_tags`, `update_recipes`,
    `update_advancements`, `recipe_book_add`/`remove`), per tick with a shift of 3 ticks (the reload completes on a later server tick)."""
    S.rules(**{**RULES, "time": 18001})
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Pr", 0.5, 0, 0.5)
    S.cmd("op {bot:Pr}", tick=1)
    S.at(4, lambda T: T.bot(bot).send("chat_command", C.W().string("reload").bytes()))
    S.watch(bot, None, events=("system_chat", "commands", "update_tags", "update_recipes", "update_advancements", "recipe_book_add", "recipe_book_remove"),
            event_shift=3,
            event_known=("commands.op.success", "D113: Pumpkin always relays console feedback (here the `/op` of the bot) to operators"))


SCENARIOS = [
    ("cmd05_chain_limit", cmd05_chain_limit, 3 + 40 + 3),
    ("cmd05_reload_packets", cmd05_reload_packets, 50),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
