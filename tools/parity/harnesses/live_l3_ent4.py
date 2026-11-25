"""Live L3 entity traces, round 6 (vanilla 26.3 server vs Pumpkin, bots): mob loot with looting (statistical).
Machinery and conventions as `live_l3_ent3.py`; markers cite DEVIATIONS.md ids."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import probe, U, bn  # noqa: E402

NAME = "live_l3_ent4"
AREA = "L3 entity traces round 6: mob loot with and without looting (statistical sums)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:0b"
LOOT = (("cow", ("beef", "leather")), ("pig", ("porkchop",)), ("sheep", ("mutton",)), ("chicken", ("chicken", "feather")),
        ("skeleton", ("bone", "arrow")), ("zombie", ("rotten_flesh",)), ("creeper", ("gunpowder",)),
        ("spider", ("string", "spider_eye")), ("blaze", ("blaze_rod",)), ("witch", ("glowstone_dust", "sugar", "stick")))
N = 40


def mob29e_loot_sums(S):
    """MOB-29e: mob loot with looting (statistical). 40 mobs of each of cow, pig, sheep, chicken, skeleton, zombie, creeper, spider,
    blaze and witch stand 3 blocks apart in two groups (a bot with a Looting III sword kills the first, one with a plain sword the
    second; `/damage ... by` the bot, so the killer's weapon decides) and the summed item counts per item id are stored in probe
    markers with a scoreboard (`execute as <items> run scoreboard players operation`). Tolerance of the sums: 25 percent of
    the expected mean plus 6 (about 4 sigma of the difference of two Binomial/uniform sums)."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-40, -40, 40, 40)
    S.fill(-38, -1, -38, 38, -1, 38, "stone")
    obj = f"l{S.idx}"
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
    killer = {1: S.bot("Lk", 0.5, 0, 0.5, yaw=0), 0: S.bot("Lp", 2.5, 0, 0.5, yaw=0)}
    S.cmd("item replace entity {bot:%s} weapon.mainhand with diamond_sword[enchantments={looting:3}]" % bn(S, killer[1]), tick=1)
    S.cmd("item replace entity {bot:%s} weapon.mainhand with diamond_sword" % bn(S, killer[0]), tick=1)
    k = 0
    for ti, (ty, items) in enumerate(LOOT):
        for lvl in (1, 0):
            for i in range(N):
                x = -33 + ti * 6.5 + (i % 2) * 3.0
                z = (-30 if lvl else 6) + (i // 2) * 1.5
                h = S.summon(ty, x, 0, z, NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}', label=f"ll_{ty}_{lvl}_{i}_{S.idx}")
                S.cmd(f"damage {U(h)} 1000 minecraft:player_attack by {{bot:{bn(S, killer[lvl])}}}", tick=4)
    sel = "@e[type=item,x={x0},y={y0},z={z0},dx=%d,dy=3,dz=%d%s]"
    for ti, (ty, items) in enumerate(LOOT):
        for lvl in (1, 0):
            for it in items:
                x0 = -33 + ti * 6.5 - 1
                z0 = (-30 if lvl else 6) - 1
                s = ("@e[type=item,x={x0},y={y0},z={z0},dx=0,dy=0,dz=0]")
                # relative selection box: use positioned
                box = "@e[type=item,dx=%d,dy=4,dz=%d,nbt={Item:{id:\"minecraft:%s\"}}]" % (6, 30, it)
                pre = "execute positioned {x0} {y0} {z0} positioned ~%.1f ~-1 ~%.1f run " % (x0, z0)
                S.cmd(pre + "execute as %s store result score @s %s run data get entity @s Item.count" % (box, obj), tick=15)
                S.cmd(pre + "execute as %s run scoreboard players operation #s_%s_%d_%s %s += @s %s" % (box, ty, lvl, it, obj, obj), tick=16)
                p = probe(S, k, x=-6.5, z=36.5)
                k += 1
                S.cmd("execute store result entity %s AbsorptionAmount float 1 run scoreboard players get #s_%s_%d_%s %s" % (U(p), ty, lvl, it, obj), tick=17)
                S.record(p, "AbsorptionAmount", mode="final", tol=0.25 * N * 1.0 + 6.0, reason="statistical sum of drops (looting adds 0..3 per kill)")


def _types():
    import os
    d = str(Path(__file__).resolve().parents[3] / "assets/datapack/data/minecraft/damage_type")
    return sorted(f[:-5] for f in os.listdir(d) if f[:-5] not in ("generic_kill", "out_of_world", "outside_border"))


def _cmb16(diff):
    def f(S):
        S.rules(difficulty=diff, **NIGHT)
        S.extent = (-16, -16, 16, 16)
        S.fill(-12, -1, -12, 12, -1, 12, "stone")
        bot = S.bot("Dm", 0.5, 0, 0.5, yaw=0)
        z = S.summon("zombie", 4.5, 0, 4.5, NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}')
        n = bn(S, bot)
        for i, t in enumerate(_types()):
            S.cmd(f"damage {{bot:{n}}} 6 minecraft:{t} by {U(z)}", tick=4 + 12 * i)
            S.cmd(f"effect give {{bot:{n}}} instant_health 1 3 true", tick=10 + 12 * i)
            S.cmd(f"effect clear {{bot:{n}}}", tick=12 + 12 * i)
            S.cmd(f"clear {{bot:{n}}}", tick=12 + 12 * i)
        S.record(bot, "Health", "Fire", tol=1e-4)
        S.watch(bot, None, "health", events=("damage_event",), event_self=True)
    f.__doc__ = ("CMB-16: difficulty scaling of damage, %s. Every damage type of the data pack except generic_kill, out_of_world and outside_border "
                 "hits a survival bot for 6 points with a zombie as the attacker (`/damage ... by`), 12 ticks apart, the bot is healed in between: Health, Fire "
                 "every tick and the damage_event packets (scaling `when_caused_by_living_non_player` and `always`: easy min(x/2+1, x), hard x*1.5)." % diff)
    return f


cmb16_difficulty_easy = _cmb16("easy")
cmb16_difficulty_normal = _cmb16("normal")
cmb16_difficulty_hard = _cmb16("hard")


SCENARIOS = [("mob29e_loot_sums", mob29e_loot_sums, 20)] + [(f"cmb16_difficulty_{d}", globals()[f"cmb16_difficulty_{d}"], 4 + 12 * 50 + 12) for d in ("easy", "normal", "hard")]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
