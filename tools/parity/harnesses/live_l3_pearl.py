"""Live L3 ender pearl chunk loading (CMB-09): a pearl owned by a player keeps the chunks around it loaded while it flies (vanilla
`ThrownEnderpearl.tick`: `ServerPlayer.registerAndUpdateEnderPearlTicket` places a radius 2 `ENDER_PEARL` ticket with a 40 tick timeout whenever
the timer ran out or the pearl entered another chunk). A pearl is summoned 160 blocks from the bot in a chunk that is force-loaded only until the pearl has flown a few ticks (`forceload remove` three ticks later, after the pearl's first tick placed its ticket), with a fixed horizontal `Motion`, so it crosses several chunks that no player or ticket of the
scenario holds. Pos and Motion of the pearl are compared every tick (a pearl that stops in an unloaded chunk shows as a missing entity or a frozen
position), once with the owner staying at the origin (`cmb09_pearl_chunk_loading`) and once with the owner teleported 4000 blocks away two ticks after the summon
(`cmb09_pearl_owner_away`).
Run with `python3 tools/parity/parity.py live_l3_pearl`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import bn  # noqa: E402

NAME = "live_l3_pearl"
AREA = "L3 ender pearl chunk loading: a flying pearl keeps its chunks loaded (owner present / away / no owner)"


def _ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16)) for i in range(0, 32, 8))


SUMMON = 12


def _pearl(S, owner_away=False, owner=True):
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-16, -16, 16, 16)
    S.fill(-8, -1, -8, 8, -1, 8, "stone")
    bot = S.bot("Pc", 0.5, 0, 0.5, gamemode="creative")
    zfar = 160
    X, Y, Z = S.abs(0.5, 30.0, zfar + 0.5)
    S.cmd("forceload add %d %d" % (X, Z), tick=0)
    tag = "Owner:[I;%s]," % _ints(bot) if owner else ""
    p = S.summon("ender_pearl", 0.5, 30.0, zfar + 0.5, tag + "Motion:[0.0d,0.3d,1.2d]", tick=SUMMON, label=f"pc_{S.idx}")
    S.cmd("forceload remove %d %d" % (X, Z), tick=SUMMON + 3)   # after the pearl ticked: its first tick places the ticket
    if owner_away:
        S.cmd("tp {bot:%s} ~4000 ~ ~" % bn(S, bot), tick=SUMMON + 2)
    S.record(p, "Pos", "Motion", tol=1e-6, window=(SUMMON + 1, SUMMON + 70))
    S.record(bot, "Pos", tol=1e-4, window=(0, SUMMON + 1) if owner_away else (0, SUMMON + 70))


def cmb09_pearl_chunk_loading(S):
    """CMB-09 pearl chunk loading: owner at the origin, pearl crosses unloaded chunks 160 blocks away."""
    _pearl(S)


def cmb09_pearl_owner_away(S):
    """CMB-09 pearl chunk loading: the owner leaves for 4000 blocks away two ticks after the summon; the pearl still keeps its chunks loaded."""
    _pearl(S, owner_away=True)


SCENARIOS = [("cmb09_pearl_chunk_loading", cmb09_pearl_chunk_loading, 85), ("cmb09_pearl_owner_away", cmb09_pearl_owner_away, 85)]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
