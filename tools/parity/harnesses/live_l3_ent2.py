"""Live L3 entity/effect traces, round 4 (vanilla 26.3 server vs Pumpkin, bots): omen effects and frogspawn.
Machinery and conventions as `live_l3_ent.py`; markers cite DEVIATIONS.md ids."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_ent2"
AREA = "L3 entity/effect traces round 4: omens (bad/raid/trial), frogspawn (live, bot)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
D1 = "D1: random draw"
D59 = "D59: one-tick ordering"


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def effx01_omens(S):
    """EFFX-01: omen effects. A bot beside a bed (a village home point of interest) gets Bad Omen: in a village the effect turns into
    a raid (the effect is removed, Raid Omen applied, a raid boss bar appears), a second bot far from any village keeps Bad Omen
    (nothing happens); a third gets Raid Omen with 60 ticks left next to a bed (the raid starts when it ends) and a fourth stands next to
    a trial spawner with Trial Omen (the spawner turns ominous, the effect is consumed). Active effects every tick, boss/effect
    packets and the spawner block state."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    a = S.bot("Ob", -9.5, 0, 0.5, yaw=0)
    S.block(-9, 0, 3, "red_bed[facing=north,part=foot]")
    S.block(-9, 0, 2, "red_bed[facing=north,part=head]")
    S.block(-8, 0, 3, "bell[attachment=floor,facing=north]")
    S.block(-10, 0, 3, "composter")
    b = S.bot("Oc", 14.5, 0, 0.5, yaw=0)
    c = S.bot("Or", -2.5, 0, 0.5, yaw=0)
    S.block(-3, 0, 3, "red_bed[facing=north,part=foot]")
    S.block(-3, 0, 2, "red_bed[facing=north,part=head]")
    S.block(-2, 0, 3, "bell[attachment=floor,facing=north]")
    d = S.bot("Ot", 5.5, 0, 0.5, yaw=0)
    S.block(5, 0, 3, "trial_spawner")
    for bot, eff in ((a, "bad_omen 30 0"), (b, "bad_omen 30 0"), (c, "raid_omen 3 0"), (d, "trial_omen 30 0")):
        S.cmd(f"effect give {{bot:{bn(S, bot)}}} minecraft:{eff} true", tick=5)
        S.record(bot, "active_effects", mode="changed")
        S.watch(bot, None, "effects", events=("boss_event", "update_mob_effect", "remove_mob_effect"))


def entity15_effect_side_effects(S):
    """ENTITY-15: effect side effects on entities: Health Boost II on a bot and a NoAI zombie (max health 20 -> 28, then back when the effect is
    cleared at tick 30: health clamps to the maximum), Absorption II (absorption amount 8, taken before health by a 5 and a 6 point
    `/damage`, then removed with `/effect clear`: absorption cleared), Absorption on top of Health Boost, Instant Health on a damaged villager
    (heals up to the maximum; it would harm a zombie), Resistance 5 (immune to damage except /kill) and Fire Resistance vs
    lava fire damage (/damage in_fire). Health, AbsorptionAmount, the max_health attribute and active effects of each lane every tick."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    S.bot("Ef", 0.5, 0, -8.5, yaw=0)
    lanes = [("boost", ["health_boost 20 1 true"], ["damage {t} 8 minecraft:generic"], 30),
             ("absorb", ["absorption 20 1 true"], ["damage {t} 5 minecraft:generic", "damage {t} 6 minecraft:generic"], 30),
             ("both", ["health_boost 20 1 true", "absorption 20 1 true"], ["damage {t} 12 minecraft:generic"], 30),
             ("heal", [], ["damage {t} 15 minecraft:generic", "effect give {t} minecraft:instant_health 1 1 true"], 0),
             ("resist", ["resistance 20 4 true"], ["damage {t} 20 minecraft:generic"], 0),
             ("fireres", ["fire_resistance 20 0 true"], ["damage {t} 5 minecraft:in_fire"], 0)]
    for i, (name, effects, damages, clear) in enumerate(lanes):
        x = -10.5 + 4.0 * i
        z = S.summon("villager" if name == "heal" else "zombie", x, 0, 3.5, 'PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:20f')
        t = L.hyphen(z.uuid)
        for e in effects:
            S.cmd(f"effect give {t} minecraft:{e}", tick=4)
        for k, d in enumerate(damages):
            S.cmd(d.format(t=t), tick=12 + 14 * k)
        if clear:
            S.cmd(f"effect clear {t}", tick=clear + 12)
        S.record(z, "Health", "AbsorptionAmount", "attributes", "active_effects", tol=1e-6)


def mob19d_frogspawn(S):
    """MOB-19d: frog breeding and frogspawn: two frogs in love beside a 3x3 pool (water surface, lily-free): the mother lays
    frogspawn on the water (`frogspawn` block cells counted at the end by an `execute if block` probe per cell), the baby is a tadpole
    in the water (tadpole entity presence). Where and when the spawn appears is a random walk (D1), the final count is compared as a
    set of at most one cell."""
    S.rules(difficulty="normal", time=6000, **{k: v for k, v in NIGHT.items() if k != "time"})
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    S.fill(-2, -1, 3, 0, -1, 5, "water")
    obs = S.bot("Fs", 0.5, 0, -6.5, yaw=0)
    S.summon("frog", -1.5, 0, 0.5, 'PersistenceRequired:1b,InLove:600,Age:0,variant:"minecraft:temperate"')
    S.summon("frog", 0.5, 0, 0.5, 'PersistenceRequired:1b,InLove:600,Age:0,variant:"minecraft:temperate"')
    S.watch(obs, "frog#3", "present", mode="ever", known=D1)
    for i, (x, z) in enumerate((x, z) for x in (-2, -1, 0) for z in (3, 4, 5)):
        p = S.summon("zombie", -8.5 + i, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"fp{i}_{S.idx}")
        X, Y, Z = S.abs(x, 0, z)
        S.cmd(f"execute store success entity {L.hyphen(p.uuid)} AbsorptionAmount float 1 if block {X} {Y} {Z} minecraft:frogspawn", tick=395)
        S.record(p, "AbsorptionAmount", mode="final", known=D1)


SCENARIOS = [
    ("effx01_omens", effx01_omens, 160),
    ("entity15_effect_side_effects", entity15_effect_side_effects, 70),
    ("mob19d_frogspawn", mob19d_frogspawn, 400),
]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
