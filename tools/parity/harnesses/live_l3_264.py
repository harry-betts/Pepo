"""Live traces for behaviour that is new in 26.4: the frostbite (attributes, its melee hit on a player, daylight) and hurting
projectiles removed far above the build limit. Same machinery and DSL as live_misc (`tools/parity/live_lib.py`)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_264"
AREA = "26.4 additions: frostbite, projectiles above the build limit (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"


def U(h):
    return L.hyphen(h.uuid)


def frostbite_attributes(S):
    """A NoAI frostbite: the attribute set a client is sent and its health."""
    S.rules(**RULES)
    bot = S.bot("Fa", 0.5, 0, 0.5, yaw=0)
    e = S.summon("frostbite", 0.5, 0, 4.5, NOAI + ",IsBaby:0b")
    S.record(e, "Health", mode="final")
    S.watch(bot, e, "attributes", mode="final")


def frostbite_hits_player(S):
    """A frostbite next to a survival player: the player's health and effects after its first melee hits."""
    S.rules(**{**RULES, "natural_health_regeneration": False})
    bot = S.bot("Fh", 0.5, 0, 0.5, yaw=0)
    S.summon("frostbite", 0.5, 0, 1.7, "PersistenceRequired:1b,Silent:1b,IsBaby:0b,CanPickUpLoot:0b,Rotation:[180f,0f]")
    S.watch(bot, None, "effects", mode="ever")


def hurting_projectiles_too_high(S):
    """`AbstractHurtingProjectile` far above the build limit is removed (small fireball, dragon fireball) or explodes (fireball,
    wither skull, wind charge); the same projectiles just below the threshold stay. Counts by type a few ticks after the summon."""
    S.rules(**{**RULES, "mob_griefing": False})
    S.bot("Fp", 0.5, 0, 0.5, yaw=0)
    probes = []
    types = ("fireball", "small_fireball", "dragon_fireball", "wither_skull", "wind_charge")
    for i, t in enumerate(types):
        S.cmd("summon minecraft:%s {x0} 400 {z0}" % t, tick=3 + 12 * i)
        p = S.summon("zombie", 2.5 + 2 * i, 0, 4.5, NOAI)
        S.cmd("execute positioned {x0} 400 {z0} store result entity %s AbsorptionAmount float 1 if entity @e[type=minecraft:%s,distance=..30]" % (U(p), t), tick=10 + 12 * i)
        S.record(p, "AbsorptionAmount", mode="final")


SCENARIOS = [
    ("frostbite_attributes", frostbite_attributes, 25),
    ("frostbite_hits_player", frostbite_hits_player, 90),
    ("hurting_projectiles_too_high", hurting_projectiles_too_high, 75),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
