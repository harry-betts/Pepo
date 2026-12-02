"""Live L3 mob traces, set M: ghast target acquisition from above (MOB-10a), breeze projectile deflection (MOB-10d)
(vanilla 26.3 server vs Pumpkin, bots). Machinery and conventions as `live_l3_mobs_j.py`; every marker cites a DEVIATIONS.md id."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_m"
AREA = "L3 mob traces set M: ghast targeting from above, breeze deflection (live, bot)"

from live_l3_mobs_j import (DRAGON, END, SND, _end_bot, _end_top, _portal_mask, probe, store)  # noqa: E402,F401
import math  # noqa: E402

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"


def mob10a_ghast_descend_target_stat(S):
    """MOB-10a. Six ghasts start 6 blocks above the floor, 16 blocks south of six survival bots (resistance IV). The ghast only targets a
    player within 4 blocks of height (`Ghast` hunt selector); 26.3 `RandomFloatAroundGoal` takes the first random point (the old push-down towards the ground only
    runs when every attempt fails, never for a ghast), so both servers random-walk in 3D. Compared per ghast: did it EVER acquire a target within 400 ticks."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -32, 48, 32)
    S.fill(-45, -1, -8, 45, -1, 30, "stone")
    for i, cx in enumerate(range(-40, 41, 16)):
        b = S.bot(f"Gd{i}", cx + 0.5, 0, 0.5, yaw=0)
        tough(S, [b], amp=4)
        g = S.summon("ghast", cx + 0.5, 6, 16.5, f"{P},{FACE}", label=f"gd{i}_{S.idx}")
        S.record(g, "@target", mode="ever", known=D1)


DEFLECT_KINDS = [
    ("arrow", "Motion:[0.0d,0.0d,0.6d],pickup:0b"),
    ("snowball", "Motion:[0.0d,0.0d,0.6d]"),
    ("egg", "Motion:[0.0d,0.0d,0.6d]"),
    ("wind_charge", "Motion:[0.0d,0.0d,0.6d]"),
]


def mob10d_breeze_deflects_projectiles(S):
    """MOB-10d. A NoAI breeze in each of four lanes is hit head-on by an arrow, a snowball, an egg and a wind charge (shot at tick 3, speed 0.6).
    Vanilla `Breeze.deflection`: everything except wind charges is deflected (`ProjectileDeflection.REVERSE`: motion * -0.5, yaw + 170..190,
    breeze.deflect sound) and does no damage; the wind charge hits (1 damage, burst). Compared: the breeze's Health, the projectile's `Motion`/`Pos`
    and presence (the yaw draw is random, so only position and motion are compared)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S)
    for i, (kind, nbt) in enumerate(DEFLECT_KINDS):
        x = -12 + 8 * i
        S.bot(f"Bd{i}", x + 0.5, 0, -6.5, yaw=0, gamemode="creative")
        br = S.summon("breeze", x + 0.5, 0, 6.5, f"{NOAI},Silent:1b,{FACE}", label=f"br{i}_{S.idx}")
        pr = S.summon(kind, x + 0.5, 1.0, 2.5, nbt, tick=3, label=f"pj{i}_{S.idx}")
        S.record(br, "Health", "Pos")
        S.record(pr, "Pos", "Motion", tol=1e-4)


# ================================================================================================ MOB-12 dragon (sitting phases, gateways, later kill)
def _sitting(S, name, bot_pos, time, label):
    """Landing approach (2) forced at tick 60: the dragon lands (3), then runs the sitting phases scanning (6) / attacking (7) / flaming (5) and
    takes off (4); with the bot `bot_pos` near the podium the scanning phase finds a player in range and switches to attacking, far away it
    times out. DATA_PHASE (shift 20: the landing tick differs by the approach path) and the dragon's position (tolerance 30, D1)."""
    S.rules(difficulty="normal", time=time)
    S.near_any = True
    bot = _end_bot(S, name, pos=bot_pos)
    S.cmd(f"effect give {{bot:{name}}} resistance infinite 4 true", tick=2)
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:2}}", tick=60)
    K = "D1: the approach path, the flaming/attacking choice and the circling draw from the dragon's Entity.random"
    S.watch(bot, "ender_dragon#1", "meta.DATA_PHASE", mode="shift", shift=20, known=K)
    S.watch(bot, "ender_dragon#1", "pos", mode="tick", tol=30.0, known=K)
    S.watch(bot, "area_effect_cloud#1", "present", mode="ever", known=K)


def mob12a_sitting_scan_player_near(S):
    """MOB-12a: sitting scanning / attacking with a player in range (see `_sitting`)."""
    _sitting(S, "Dn", "6.5 70 6.5", 18117, "near")


def mob12a_sitting_scan_player_far(S):
    """MOB-12a: sitting scanning with nobody in range (see `_sitting`)."""
    _sitting(S, "Df", "0.5 100 60.5", 18118, "far")


def _gateway_mask(T, p):
    """Bit i = an end gateway block at the ring position i (vanilla `spawnNewGateway`: floor(96 * cos/sin(2 * (-pi + pi/20 * i))), y 75)."""
    checks = []
    for i in range(20):
        a = 2.0 * (-math.pi + 0.15707963267948966 * i)
        checks.append(f"if block {math.floor(96.0 * math.cos(a))} 75 {math.floor(96.0 * math.sin(a))} minecraft:end_gateway")
    res = T.run.d.feedback_many([END + "execute " + c for c in checks])
    mask = sum(1 << k for k, lines in enumerate(res) if any("passed" in l.lower() for l in lines))
    T.cmd(f"data merge entity {dash(p)} {{AbsorptionAmount:{mask}.0f}}")


def mob12c_dragon_death_gateway(S):
    """MOB-12c: the first kill spawns one end gateway; its ring position (one of 20) is fixed by the world seed (vanilla `Util.shuffle` with
    `createThreadLocalInstance(seed)`, last element) so it is compared exactly: bit mask of the 20 ring positions probed at tick 390."""
    S.rules(difficulty="normal", time=18119)
    S.near_any = True
    bot = S.bot("Dg", 0.5, 0, 0.5, gamemode="creative")
    S.cmd(f"{END}tp {{bot:Dg}} 0.5 100 0.5", tick=3)
    p = probe(S, 2)
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:10}}", tick=90)
    S.cmd(f"{END}tp {DRAGON} 0.5 100.0 0.5", tick=91)
    S.cmd(f"{END}damage {DRAGON} 1000 minecraft:player_attack by {{bot:Dg}}", tick=100)
    S.at(395, lambda T: _gateway_mask(T, p))
    S.record(p, "AbsorptionAmount", mode="final")


def mob12c_dragon_death_xp_later_kill(S):
    """MOB-12c: a LATER kill (the first dragon `kill`ed at tick 110, the respawn ritual of `mob12d_dragon_respawn_ritual` brings dragon #2) drops 500
    experience (`tickDeath`: `hasPreviouslyKilledDragon` -> 500, not 12000). Dragon #2 is killed with a `player_attack` hit at tick 1100; a survival
    bot (resistance IV) beside the podium takes the orbs: its experience at the end is compared (`final`), the orb presence (`ever`) and the
    first orb's value (shift)."""
    S.rules(difficulty="normal", time=18120)
    S.near_any = True
    bot = S.bot("Dl", 0.5, 0, 0.5, gamemode="creative")
    S.cmd(f"{END}tp {{bot:Dl}} 0.5 80 24.5", tick=1)
    S.at(100, lambda T: setattr(T.run, "ytop", _end_top(T)))
    S.cmd(f"{END}kill @e[type=minecraft:ender_dragon]", tick=110)

    def crystals(T):
        y = getattr(T.run, "ytop", None)
        if y is None:
            return
        T.cmd(END + "setblock 0 %d 0 minecraft:air" % (y + 1))
        for dx, dz in ((3, 0), (-3, 0), (0, 3), (0, -3)):
            T.cmd(END + "summon end_crystal %s %d %s {ShowBottom:0b}" % (dx + 0.5, y - 2, dz + 0.5))
        T.cmd(END + "tp {bot:Dl} 0.5 %s 2.5" % (y + 2.5))
        T.cmd("item replace entity {bot:Dl} hotbar.0 with minecraft:end_crystal")

    def place(T):
        y = getattr(T.run, "ytop", None)
        if y is not None:
            T.bot(bot).hotbar(0)
            T.bot(bot).use_item_on(0, y, 0, 1)

    S.at(300, crystals)
    S.at(306, place)
    S.cmd(f"{END}tp {{bot:Dl}} 30.5 90 0.5", tick=320)
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:10}}", tick=1090)
    S.cmd(f"{END}tp {DRAGON} 0.5 100.0 0.5", tick=1091)
    S.cmd(f"{END}damage {DRAGON} 1000 minecraft:player_attack by {{bot:Dl}}", tick=1100)
    S.cmd("effect give {bot:Dl} resistance infinite 4 true", tick=1110)
    S.cmd("gamemode survival {bot:Dl}", tick=1118)
    S.cmd(f"{END}tp {{bot:Dl}} 6.5 70 0.5", tick=1120)
    S.watch(bot, None, "xp", mode="final",
            known="D1: which of the orbs (random scatter) reach the bot within the run decides its total; the death animation spawns 500 points in both")
    S.watch(bot, "experience_orb#1", "present", mode="ever")


def mob12c_dragon_death_advancement_stat(S):
    """MOB-12c: the killing `player_attack` hit of a bot (vanilla `LivingEntity.die` -> `awardKillScore`, `CriteriaTriggers.PLAYER_KILLED_ENTITY`)
    grants `minecraft:end/kill_dragon` and counts the `minecraft.killed:minecraft.ender_dragon` statistic. Two probe husks receive the advancement state (0/1,
    read back with the `advancements` selector at tick 390) and the scoreboard value of the kill criterion (`final`)."""
    S.rules(difficulty="normal", time=18121)
    S.near_any = True
    bot = S.bot("Dk", 0.5, 0, 0.5, gamemode="creative")
    S.cmd("scoreboard objectives add parity_kd minecraft.killed:minecraft.ender_dragon", tick=1)
    S.cmd(f"{END}tp {{bot:Dk}} 0.5 100 0.5", tick=3)
    p1 = probe(S, 4)
    p2 = probe(S, 5)
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:10}}", tick=90)
    S.cmd(f"{END}tp {DRAGON} 0.5 100.0 0.5", tick=91)
    S.cmd(f"{END}damage {DRAGON} 1000 minecraft:player_attack by {{bot:Dk}}", tick=100)
    store(S, p1, "execute if entity @a[advancements={minecraft:end/kill_dragon=true}]", 390)
    store(S, p2, "scoreboard players get Dk parity_kd", 390)
    S.record(p1, "AbsorptionAmount", mode="final")
    S.record(p2, "AbsorptionAmount", mode="final")


SCENARIOS = [
    ("mob10a_ghast_descend_target_stat", mob10a_ghast_descend_target_stat, 400),
    ("mob10d_breeze_deflects_projectiles", mob10d_breeze_deflects_projectiles, 60),
    ("mob12a_sitting_scan_player_near", mob12a_sitting_scan_player_near, 700),
    ("mob12a_sitting_scan_player_far", mob12a_sitting_scan_player_far, 700),
    ("mob12c_dragon_death_gateway", mob12c_dragon_death_gateway, 420),
    ("mob12c_dragon_death_xp_later_kill", mob12c_dragon_death_xp_later_kill, 1520),
    ("mob12c_dragon_death_advancement_stat", mob12c_dragon_death_advancement_stat, 420),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
