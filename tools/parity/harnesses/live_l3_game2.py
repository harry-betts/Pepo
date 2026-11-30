"""Live L3 traces, game family 2 (vanilla 26.3 server vs Pumpkin, bot): GAME-13 dialog click-action handling.

The bot answers a dialog the way the vanilla client does: `custom_click_action` packets (identifier + optional network NBT) for
`dynamic/custom` buttons, and `chat_command` for `run_command` buttons. Vanilla only logs a custom click action (no player-visible
effect); a malformed identifier is a decode error that drops the connection. Liveness after every packet is observed through
`system_chat` of a command run afterwards."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402

NAME = "live_l3_game2"
AREA = "L3 dialog click actions (live, bot)"
SERVER_PROPS = {"broadcast-console-to-ops": "false"}
RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)


def _nbt_compound_int(key, v):
    return b"\x0a" + b"\x03" + len(key).to_bytes(2, "big") + key.encode() + v.to_bytes(4, "big", signed=True) + b"\x00"


def _nbt_string(s):
    return b"\x08" + len(s).to_bytes(2, "big") + s.encode()


def _click(ident, payload=None):
    w = C.W().string(ident)
    if payload is None:
        return w.bool(False).bytes()
    return w.bool(True).raw(payload).bytes()


def game13_click_actions(S):
    """GAME-13: a `dynamic/custom` dialog is shown to an operator bot; the bot sends `custom_click_action` with no payload, a compound
    payload, a string payload, an int payload, an empty compound, a 3000 byte string payload, ids in other namespaces, and the
    `run_command` equivalent as `chat_command` (an allowed `say`, a denied-by-syntax command, `/dialog clear`). After each phase a
    `say` shows the connection still works. Packets compared per tick: `show_dialog`, `clear_dialog`, `system_chat`."""
    S.rules(**RULES)
    S.extent = (-16, -16, 16, 16)
    bot = S.bot("Gd", 0.5, 0, 0.5)
    S.cmd("op {bot:Gd}", tick=1)
    S.cmd('dialog show {bot:Gd} {type:"minecraft:notice",title:"Hello",body:{type:"minecraft:plain_message",contents:"Body"},'
          'action:{label:"Go",action:{type:"minecraft:dynamic/custom",id:"pump:go"}}}', tick=3)
    sends = [
        ("custom_click_action", _click("pump:go")),
        ("custom_click_action", _click("pump:go", _nbt_compound_int("a", 7))),
        ("custom_click_action", _click("pump:go", _nbt_string("text"))),
        ("custom_click_action", _click("pump:go", b"\x03" + (5).to_bytes(4, "big"))),
        ("custom_click_action", _click("pump:go", b"\x0a\x00")),
        ("custom_click_action", _click("pump:go", _nbt_string("x" * 3000))),
        ("custom_click_action", _click("other:thing")),
        ("custom_click_action", _click("nonamespace")),
        ("chat_command", C.W().string("say after custom").bytes()),
        ("chat_command", C.W().string("say run_command via dialog").bytes()),
        ("chat_command", C.W().string("no_such_command_here").bytes()),
        ("chat_command", C.W().string("dialog clear @s").bytes()),
        ("custom_click_action", _click("pump:go")),   # after the dialog was cleared
        ("chat_command", C.W().string("say still alive").bytes()),
    ]
    for i, (name, data) in enumerate(sends):
        S.at(5 + i, lambda T, n=name, d=data: T.bot(bot).send(n, d))
    S.watch(bot, None, events=("system_chat", "show_dialog", "clear_dialog"),
            event_known=("commands.op.success", "D113: Pumpkin always relays console feedback (here the `/op` of the bot) to operators; the vanilla server runs with broadcast-console-to-ops=false"))
    S.ticks_override = 5 + len(sends) + 4


SCENARIOS = [
    ("game13_click_actions", game13_click_actions, 30),
]


def run(lab, fresh=False, show=8):
    return C.L.run_corpus(lab, sys.modules[__name__], fresh, show)
