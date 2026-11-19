"""Live L1 extra headline scenarios 3 (vanilla vs Pumpkin, bot): command suggestions (CMD-03d). Same scenario DSL as
live_items.py (`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
import live_lib as L  # noqa: E402

NAME = "live_l1_extra3"
AREA = "L1 extra live headline scenarios 3: command suggestions for time/place (live, bot)"

RULES = dict(difficulty="normal", time=6000)

SUGGEST = ["time set ", "time set n", "time of minecraft:overworld set ", "time query ",
           "time of minecraft:overworld query ", "place template minecraft:vil"]  # the full template list has 1514 ids in Pumpkin vs 1511 in vanilla (KNOWN_ISSUES)


def cmd03d_time_place_suggestions(S):
    """CMD-03d. An op bot asks for tab completions of `/time set <marker>`, `/time of <timeline> set|query`, `/time query
    <timeline>` and `/place template <id>`; the `command_suggestions` replies (transaction id, start, length, count, the 8
    alphabetically first texts, tooltip count) are compared per tick. Deterministic."""
    S.rules(**RULES)
    bot = S.bot("Sg", 0.5, 0, 0.5)
    S.cmd("op {bot:Sg}", tick=1)
    for i, text in enumerate(SUGGEST):
        S.at(5 + 3 * i, lambda T, text=text, i=i: T.bot(bot).suggest(text, 100 + i))
    S.watch(bot, None, "present", events=("command_suggestions",), event_shift=3)


SCENARIOS = [("cmd03d_time_place_suggestions", cmd03d_time_place_suggestions, 40)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
