"""Live L3 traces on a hardcore world (vanilla `hardcore=true`, Pumpkin `PARITY_HARDCORE`): difficulty lock and death to spectator.
Machinery and conventions as `live_l3_ent5.py`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import U, bn  # noqa: E402

NAME = "live_l3_ent6"
AREA = "L3 hardcore world: difficulty lock, hard damage scaling, death to spectator"
SERVER_PROPS = {"hardcore": "true"}
PUMPKIN_ENV = {"PARITY_HARDCORE": "true"}
P = "PersistenceRequired:1b,Silent:1b"


def cmb16_hardcore(S):
    """CMB-16 (hardcore): on a hardcore world the difficulty is hard: a `/damage 4 explosion` (scales always) costs 6 (x1.5) at tick 3, a `/difficulty easy`
    at tick 6 has no effect (hardcore locks the difficulty: the second hit at tick 15 still costs 6), and a lethal `/damage` at tick 20 kills the
    bot, which respawns (tick 30) as a spectator (`playerGameType` 3). Health, DeathTime and playerGameType every tick (D80 window)."""
    S.rules(time=6000, keep_inventory=False, respawn_radius=0)
    S.extent = (-16, -16, 16, 16)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    b = S.bot("Hh", 0.5, 0, 0.5)
    z = S.summon("zombie", 4.5, 0, 4.5, P + ',NoAI:1b,equipment:{head:{id:"minecraft:stone",count:1}}')
    n = bn(S, b)
    S.cmd("damage {bot:%s} 4 minecraft:explosion" % n, tick=3)
    S.cmd("difficulty easy", tick=6)
    S.cmd("effect give {bot:%s} instant_health 1 3 true" % n, tick=9)
    S.cmd("damage {bot:%s} 4 minecraft:explosion" % n, tick=15)
    S.cmd("damage {bot:%s} 100 minecraft:generic" % n, tick=20)
    S.at(30, lambda T: T.bot(b).respawn())
    # D80: vanilla removes the dead player entity at DeathTime 20, Pumpkin keeps it until the respawn
    S.record(b, "Health", "DeathTime", "playerGameType", tol=1e-4, window=(0, 22))
    S.record(b, "Health", "playerGameType", tol=1e-4, window=(34, 44))
    S.exclude(b, "Pos", "respawn point search draws from the level random")
    S.watch(b, None, "health", events=("damage_event", "game_event", "player_combat_kill"), event_self=True,
            event_known=('"event": 60', "D80: vanilla removes the dead player entity at DeathTime 20"))


def cmb15_hardcore_kill_credit(S):
    """CMB-15 (hardcore world): a bot hurt by a NoAI zombie at tick 19 (`/damage ... mob_attack by`) and killed by a source-less `/damage 100 generic` at tick 20 (the hit is one tick before the death and the zombie wears a helmet: see `cmb15_kill_credit_message` in live_l3_ent5, vanilla's player clock runs on wall time under `tick freeze`, so a 17 tick gap expires the credit in full runs):
    the death message (kill credit) and Health, as in the normal world scenario `cmb15_kill_credit_message`."""
    S.rules(time=6000, keep_inventory=False, respawn_radius=0)
    S.extent = (-16, -16, 16, 16)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    b = S.bot("Hk", 0.5, 0, 0.5)
    z = S.summon("zombie", 4.5, 0, 4.5, P + ",NoAI:1b")
    n = bn(S, b)
    S.cmd("damage {bot:%s} 1 minecraft:mob_attack by %s" % (n, U(z)), tick=19)
    S.cmd("damage {bot:%s} 100 minecraft:generic" % n, tick=20)
    S.watch(b, None, "health", events=("player_combat_kill",), event_self=True,
            event_known=('"event": 60', "D80: vanilla removes the dead player entity at DeathTime 20"))


SCENARIOS = [("cmb15_hardcore_kill_credit", cmb15_hardcore_kill_credit, 45), ("cmb16_hardcore", cmb16_hardcore, 45)]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
