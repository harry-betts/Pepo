"""Live L3 serverbound validation, part 2 (vanilla 26.3 server vs Pumpkin, bots): CONN-09. NEVER RUN YET (written code-only, see VERIFY_BACKLOG.md).

Each scenario is one abusive input and the reaction compared as the disconnect text and tick (vanilla `ServerGamePacketListenerImpl`):
  * `conn09_illegal_command`   `chat_command` with a section sign / control character / DEL: `tryHandleChat` kicks with
                               `multiplayer.disconnect.illegal_characters` for commands too (a clean command from a second bot is answered).
  * `conn09_illegal_chat`      the same for a `chat` packet (already implemented: regression guard).
  * `conn09_attack_self`       `interact` attack on the bot's own entity id: `multiplayer.disconnect.invalid_entity_attacked`.
  * `conn09_huge_move`         a position beyond +-3.0E7 (finite): vanilla clamps it (`clampHorizontal`/`clampVertical`) and treats it as a normal
                               too-far move (rubber band, no kick); compared as the final position and the `player_position` packets.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, RawBot, W, rejoin  # noqa: E402

NAME = "live_l3_conn5"
AREA = "L3 serverbound validation part 2 (live, bot): CONN-09"
RULES = dict(difficulty="normal", time=6000)


def _one_kick(S, name, packet, body, bot_x):
    S.rules(**RULES)
    bot = S.bot(name, bot_x, 0, 0.5)
    ok = S.bot(name[:1] + "k", bot_x + 4, 0, 0.5)

    def bad(T):
        b = T.bot(bot)
        C.tolerant(b)
        b.send(packet, body)
    S.at(4, bad)
    S.at(4, lambda T: T.bot(ok).send("chat_command", W().string("list").bytes()))
    S.watch(bot, None, events=("disconnect",), event_shift=1)
    S.watch(ok, None, events=("system_chat",),
            event_known=("system_chat", "D49: KNOWN_ISSUES CONN-01: max players (`/list` header) is configuration: vanilla 50, Pumpkin 1000"))


def conn09_illegal_command(S):
    """CONN-09. Illegal characters in a chat command kick (section sign)."""
    _one_kick(S, "Ic", "chat_command", W().string("say hi §c").bytes(), 0.5)


def conn09_illegal_command_ctrl(S):
    """CONN-09. A control character (0x07) in a chat command kicks."""
    _one_kick(S, "Ix", "chat_command", W().string("say a\x07b").bytes(), 0.5)


def conn09_illegal_chat(S):
    """CONN-09. Illegal characters in a chat message kick (regression guard for the implemented path)."""
    S.rules(**RULES)
    bot = S.bot("Il", 0.5, 0, 0.5)

    def bad(T):
        b = T.bot(bot)
        C.tolerant(b)
        b.send("chat", W().string("hello §k").i64(0).i64(0).bool(False).varint(0).raw(b"\x00\x00\x00").u8(0).bytes())
    S.at(4, bad)
    S.watch(bot, None, events=("disconnect",), event_shift=1)


def conn09_attack_self(S):
    """CONN-09. Attacking the own entity id kicks with `invalid_entity_attacked`."""
    S.rules(**RULES)
    bot = S.bot("As", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, RawBot))
    S.at(4, lambda T: (C.tolerant(T.bot(bot)), T.bot(bot).attack(T.eid(bot))))
    S.watch(bot, None, events=("disconnect",), event_shift=1)


def conn09_huge_move(S):
    """CONN-09. A finite but absurd position (1.0E10) is clamped by the server and answered like a too-far move, no kick."""
    S.rules(**RULES)
    bot = S.bot("Hm", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, RawBot, raw={"player_position": 0}))

    def far(T):
        b = T.bot(bot)
        C.tolerant(b)
        b.send("move_player_pos", W().f64(1.0e10).f64(0.0).f64(0.0).u8(1).bytes())
    S.at(4, far)
    S.record(bot, "Pos", tol=1e-3, mode="final")
    S.watch(bot, None, events=("disconnect", "raw:player_position"))


SCENARIOS = [
    ("conn09_illegal_command", conn09_illegal_command, 12),
    ("conn09_illegal_command_ctrl", conn09_illegal_command_ctrl, 12),
    ("conn09_illegal_chat", conn09_illegal_chat, 12),
    ("conn09_attack_self", conn09_attack_self, 12),
    ("conn09_huge_move", conn09_huge_move, 14),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
