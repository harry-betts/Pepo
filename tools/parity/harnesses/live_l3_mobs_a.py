"""Live L3 mob traces, round 5 set A (vanilla 26.3 server vs Pumpkin, bots): the hostile-family parts that `live_l2_mobs_a`
leaves out (parched arrows, enderman projectile dodging and rain, illusioner spells, ravager stun/roar/leaf breaking, witch
drinking). Machinery and conventions as `live_l2_mobs_a.py`; markers cite DEVIATIONS.md ids (D1 random outcomes)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, eq, floor, give, hit, lanes, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_a"
AREA = "L3 mob traces set A (round 5): parched, enderman dodge/rain, illusioner, ravager, witch (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"


def probe(S, label, x=-14.5):
    return S.summon("zombie", x, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"{label}_{S.idx}")


def mob02b_parched_arrows(S):
    """MOB-02b: tipped arrows. A parched with a bow shoots a bot (Weakness from the arrow, like the stray's Slowness and the
    bogged's Poison in `mob02a_02b_02c_02g_skeleton_shooters`): the bot's weakness effect appears and its health drops."""
    S.rules(difficulty="normal", time=NIGHT)
    cs = lanes(S, 2)
    bots = [S.bot(f"Pa{i}", cs[i] + 0.5, 0, 0.5, yaw=0) for i in range(2)]
    tough(S, bots)
    for i, kind in enumerate(("parched", "stray")):
        m = S.summon(kind, cs[i] + 0.5, 0, 9.5, f"{P},{FACE},equipment:{{{eq('mainhand', 'bow')}}}")
        S.record(m, "@target", mode="shift", shift=30)
        S.watch(bots[i], None, "health", mode="ever")
    S.watch(bots[0], None, "effects.weakness", mode="ever")
    S.watch(bots[1], None, "effects.slowness", mode="ever")
    S.watch(bots[0], None, "effects.slowness", mode="seq")      # never: parched arrows carry only Weakness


def mob05a_projectile_dodge(S):
    """MOB-05a: an enderman dodges projectiles: a summoned arrow and a thrown snowball (NoAI endermen) deal no damage and the
    enderman teleports (position `changed`, destination random: D1); a direct `/damage` (not a projectile) hurts it for the
    exact amount. Health every tick."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Dg")
    a = S.summon("enderman", -6.5, 0, 6.5, NOAI)
    S.summon("arrow", -6.5, 1.5, 3.5, "Motion:[0.0,0.0,1.5],pickup:0b", tick=3)
    S.record(a, "Health", window=(0, 18))
    S.record(a, "Pos", mode="changed", tol=2.0)
    b = S.summon("enderman", 0.5, 0, 6.5, NOAI)
    S.summon("snowball", 0.5, 1.5, 3.5, "Motion:[0.0,0.0,1.5]", tick=3)
    S.record(b, "Health", window=(0, 18))
    S.record(b, "Pos", mode="changed", tol=2.0)
    c = S.summon("enderman", 6.5, 0, 6.5, NOAI)
    S.cmd(f"damage {dash(c)} 4 minecraft:generic", tick=3)
    S.record(c, "Health")
    S.watch(w, None, events=("damage_event", "entity_event"), event_known=[("", D1)])


def mob05d_rain_damage(S):
    """MOB-05d: water damage. An enderman (NoAI) standing in the open during rain takes 1 damage per tick (it teleports away
    after a hit: random destination, D1), one under a roof does not."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    S.cmd("weather rain", tick=0)
    S.fill(5, 3, 2, 9, 3, 6, "stone")
    a = S.summon("enderman", -3.5, 0, 4.5, NOAI)
    b = S.summon("enderman", 7.5, 0, 4.5, NOAI)
    S.record(a, "Health", window=(0, 12))
    S.record(a, "Health", mode="seq", known=D1)
    S.record(b, "Health")


def _illusioner(difficulty):
    def build(S):
        S.rules(difficulty=difficulty, time=NIGHT)
        floor(S)
        b = S.bot("Il", 0.5, 0, 0.5, yaw=0)
        tough(S, [b], amp=4)
        m = S.summon("illusioner", 0.5, 0, 9.5, f"{P},{FACE},equipment:{{{eq('mainhand', 'bow')}}}")
        # mirror spell: invisibility on itself (not already invisible); blindness spell: only above regional difficulty 2 (hard)
        S.watch(b, None, "effects.blindness", mode="ever")
        S.record(m, "active_effects", mode="ever")
        S.record(m, "@target", mode="shift", shift=40)
    return build


mob06e_illusioner_normal = _illusioner("normal")
mob06e_illusioner_normal.__doc__ = """MOB-06e: an illusioner with a bow fights a bot on normal difficulty: it casts the mirror spell (invisibility on itself,
`active_effects` appears: the cast time depends on its random target acquisition, so the headline `ever`) but never the blindness
spell (the regional difficulty at the target is not above 2 on normal): the bot never gets blindness."""
mob06e_illusioner_hard = _illusioner("hard")
mob06e_illusioner_hard.__doc__ = """MOB-06e: the same fight on hard difficulty: the blindness spell blinds the bot (effect `ever`) and the mirror spell
makes the illusioner invisible (`active_effects` of the illusioner)."""


def mob06f_ravager_stun_roar(S):
    """MOB-06f: ravager stun and roar, deterministic. A NoAI ravager with StunTick 30 stands among a NoAI zombie and a NoAI
    vindicator: the stun counts down (StunTick/RoarTick/AttackTick every tick), ends with the roar sound and a 20 tick roar: at
    RoarTick 10 the zombie takes 6 damage and a strong knockback, the vindicator (illager) only the knockback; entity event 69
    (roar) and the sounds are compared per tick."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(-30, -1, -8, 30, -1, 40, "stone")
    w = watcher(S, 0.5, -6.5, "Rv")
    rv = S.summon("ravager", -8.5, 0, 3.5, f"{NOAI},StunTick:30")
    z = S.summon("zombie", -6.5, 0, 3.5, f"{NOAI},Health:20f")
    v = S.summon("vindicator", -10.5, 0, 3.5, NOAI)
    S.record(rv, "StunTick", "RoarTick", "AttackTick", "Pos", "Health", tol=1e-9)
    S.record(z, "Health", "Pos", "Motion", tol=1e-6)
    S.record(v, "Health", "Pos", "Motion", tol=1e-6)
    S.watch(w, rv, "pos", "present")
    S.watch(w, None, events=("entity_event", "damage_event", "sound"), event_ignore=("pitch", "seed"))


def _ravager_ai(griefing):
    def build(S):
        S.rules(difficulty="normal", time=NIGHT, mob_griefing=griefing)
        S.fill(-30, -1, -8, 60, -1, 40, "stone")
        w = watcher(S, 0.5, -6.5, "Rw")
        # (b) a bot blocking with a shield (offhand) is attacked by a ravager in a closed pen: the block stuns it (event 39) or
        # knocks the bot back (random half: D1); a stunned ravager roars after the stun (event 69)
        sb = S.bot("Sh", 14.5, 0, 0.5, yaw=0)
        for (x0, z0, x1, z1) in ((11, -3, 18, -3), (11, -3, 11, 14), (18, -3, 18, 14), (11, 14, 18, 14)):
            S.fill(x0, 0, z0, x1, 4, z1, "stone")
        tough(S, [sb], amp=4)
        S.cmd("item replace entity {bot:%s} weapon.offhand with shield" % bn(S, sb), tick=1)
        S.at(3, lambda T: T.bot(sb).use_item(hand=1))
        r2 = S.summon("ravager", 14.5, 0, 8.5, f"{P},{FACE}")
        S.record(r2, "StunTick", mode="ever", known=D1)
        S.record(r2, "RoarTick", mode="ever", known=D1)
        S.record(r2, "AttackTick", mode="ever")
        S.record(r2, "@target", mode="shift", shift=40)
        S.watch(w, None, events=("entity_event",), event_shift=3, event_known=[("", D1)])
    return build


mob06f_ravager_shield = _ravager_ai(True)
mob06f_ravager_shield.__doc__ = """MOB-06f: an AI ravager attacks a bot blocking with a shield in a closed pen: the block stuns it (entity event 39, StunTick) or
knocks the bot back (a coin flip: D1), a stunned ravager roars after the stun (event 69, RoarTick); attack events (4) with a
3 tick shift (target acquisition is random). Leaf breaking is ported (`Ravager.aiStep`, `mobGriefing`) but the vanilla pathfinder
treats leaves as blocked, so no deterministic way to make a ravager press against them was found: not compared."""


def mob06h_witch_drinks(S):
    """MOB-06h: witch potion drinking. A witch (NoAI is not used: drinking is part of its aiStep) at 10 health drinks a healing
    potion within a few seconds (5 %% per tick: D1 timing): headline `ever` for the drinking flag (DATA_USING_ITEM) and
    for a health rise; a witch standing in water drinks water breathing, a burning one fire resistance (effects `ever`)."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Wd")
    a = S.summon("witch", -6.5, 0, 4.5, f"{P},{FACE},Health:6f")
    S.watch(w, a, "meta.DATA_USING_ITEM", mode="ever", known=D1)
    S.record(a, "Health", mode="changed", known=D1)
    S.fill(-1, -1, 3, 1, -1, 6, "water")
    S.fill(-1, 0, 3, 1, 1, 6, "water")
    b = S.summon("witch", 0.5, 0, 4.5, f"{P},{FACE}")
    S.record(b, "active_effects", mode="ever", known=D1)
    c = S.summon("witch", 6.5, 0, 4.5, f"{P},{FACE},Fire:400s")
    S.record(c, "active_effects", mode="ever", known=D1)


SCENARIOS = [
    ("mob02b_parched_arrows", mob02b_parched_arrows, 200),
    ("mob05a_projectile_dodge", mob05a_projectile_dodge, 30),
    ("mob05d_rain_damage", mob05d_rain_damage, 40),
    ("mob06e_illusioner_normal", mob06e_illusioner_normal, 300),
    ("mob06e_illusioner_hard", mob06e_illusioner_hard, 300),
    ("mob06f_ravager_stun_roar", mob06f_ravager_stun_roar, 70),
    ("mob06f_ravager_shield", mob06f_ravager_shield, 260),
    ("mob06h_witch_drinks", mob06h_witch_drinks, 200),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
