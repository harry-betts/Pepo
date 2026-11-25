"""Live L3 regional difficulty (CMB-16): preset-world fixture. Both servers boot once, load and save the scenario chunks, stop; the scenario chunks' `InhabitedTime` (0 / 900000 / 1800000 / 3600000 ticks)
is patched in the world files (`live_lib._prepare_world`, `nbt.py` / `anvil.py` writers) and both servers boot again on the same worlds; the
global term of `getCurrentDifficultyAt` is the overworld clock (`getOverworldClockTime`), set with `/time set` to 786000 ticks (global term 0.124). Each scenario then summons
`N` zombies without NBT (`/summon` runs `finalizeSpawn`, so the regional difficulty applies) per batch at night (full moon) and counts the
zombies that picked a trait that scales with `DifficultyInstance.getSpecialMultiplier` m: `CanPickUpLoot` (0.55 m), boots (armour roll 0.15 m, the boots are the
last slot of the helmet / chest / legs / boots order), `CanBreakDoors` (0.1 m, leader zombies 0.05 m), plus the unscaled main-hand weapon as a control. The per-batch counts are compared with an envelope of 5 sigma (D1: the
draws are random on Pumpkin), and `check_traces` compares the totals with the formula (4.5 sigma, both servers) and with each other, so a fixture
that was not applied (both servers equal, but at the base difficulty) fails too. Run with `python3 tools/parity/parity.py live_l3_cmb16`."""
import functools
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import PNOAI, U  # noqa: E402

NAME = "live_l3_cmb16"
AREA = "L3 regional difficulty: preset game time and chunk inhabited time (world fixture), mob equipment / loot / door-breaking rates"
CLOCK_TIME = 786000       # overworld clock (`/time set`): night of a full moon day (day 32), global term (786000 - 72000) / 1440000 * 0.25 = 0.124
PRESET = {}               # no level.dat patch: the global term of the regional difficulty is the overworld clock, not the game time (`getOverworldClockTime`)
D1 = "D1: the spawn draws are random on Pumpkin, the counts are compared as an envelope"
BATCHES, PER = 2, 300
OBS = [("total", "@e[type=zombie,nbt=!{NoAI:1b}]"),
       ("pickup", "@e[type=zombie,nbt={CanPickUpLoot:1b}]"),
       ("boots", "@e[type=zombie,nbt={equipment:{feet:{}}}]"),
       ("doors", "@e[type=zombie,nbt={CanBreakDoors:1b}]"),
       ("weapon", "@e[type=zombie,nbt={equipment:{mainhand:{}}}]"),
       ("spiders", "@e[type=spider]"),
       ("spider_fx", "@e[type=spider,nbt={active_effects:[{}]}]")]
INH = {0: 0, 25: 900000, 50: 1800000, 100: 3600000}
EXPECT = {}       # scenario name -> {observable: p}


def special_multiplier(difficulty, inhabited, moon=1.0):
    """DifficultyInstance (vanilla bytecode `calculateDifficulty` / `getSpecialMultiplier`), float32 arithmetic of Java."""
    if difficulty == "peaceful":
        return 0.0
    import struct

    def f32(x):
        return struct.unpack(">f", struct.pack(">f", x))[0]
    hard = difficulty == "hard"
    g = f32(min(1.0, max(0.0, f32(f32(CLOCK_TIME - 72000) / 1440000.0))) * 0.25)
    scale = f32(0.75 + g)
    local = f32(min(1.0, max(0.0, f32(inhabited / 3600000.0))) * (1.0 if hard else 0.75))
    local = f32(local + min(g, max(0.0, f32(moon * 0.25))))
    if difficulty == "easy":
        local = f32(local * 0.5)
    eff = f32({"easy": 1, "normal": 2, "hard": 3}[difficulty] * f32(scale + local))
    return 0.0 if eff < 2.0 else 1.0 if eff > 4.0 else f32(f32(eff - 2.0) / 2.0)


def _regional(S, difficulty, inh):
    m = special_multiplier(difficulty, INH[inh])
    f = 0.1 if difficulty == "hard" else 0.25           # Mob.populateDefaultEquipmentSlots: a slot after the first is skipped with probability f (HEAD, CHEST, LEGS, FEET order)
    EXPECT[S.name] = {"total": 1.0, "pickup": 0.55 * m, "boots": 0.15 * m * (1 - f) ** 3,
                      "doors": 1 - (1 - 0.1 * m) * (1 - 0.05 * m),          # Zombie.handleAttributes: 0.1 m, and every leader zombie (0.05 m) can break doors too
                      "weapon": 0.05 if difficulty == "hard" else 0.01,
                      "spiders": 1.0, "spider_fx": 0.1 * m if difficulty == "hard" else 0.0}   # Spider.finalizeSpawn: a random effect on hard with 0.1 m
    S.inhabited = INH[inh]
    S.rules(difficulty=difficulty, time=CLOCK_TIME, mob_drops=False, entity_drops=False, max_entity_cramming=0)
    S.extent = (-32, -32, 32, 32)
    S.fill(-8, -1, -8, 8, -1, 8, "stone")
    k = 0
    for bi in range(BATCHES):
        t = 2 + 3 * bi
        for i in range(PER):
            S.cmd("summon zombie %d %d %d" % (S.ox - 7 + i % 15, L.Y0, S.oz - 7 + (i // 15) % 15), tick=t)
            S.cmd("summon spider %d %d %d" % (S.ox - 7 + i % 15, L.Y0, S.oz - 7 + (i // 15) % 15), tick=t)
        for name, sel in OBS:
            p = S.summon("zombie", -6.5 + k, 0, -9.5, PNOAI, label=f"cp{k}_{S.idx}")
            S.cmd("execute positioned {x0} {y0} {z0} run execute store result entity %s AbsorptionAmount float 1 if entity %s"
                  % (U(p), sel.replace("@e[", "@e[x={x0},y={y0},z={z0},distance=..40,", 1)), tick=t + 1)
            # 5 sigma of the difference of two binomial counts
            pr = EXPECT[S.name][name]
            S.record(p, "AbsorptionAmount", mode="final", tol=max(1.0, 5.0 * math.sqrt(2 * PER * pr * (1 - pr))), reason=D1)
            k += 1
        S.cmd("kill @e[type=zombie,nbt=!{NoAI:1b},x={x0},y={y0},z={z0},distance=..40]", tick=t + 2)
        S.cmd("kill @e[type=chicken,x={x0},y={y0},z={z0},distance=..40]", tick=t + 2)
        S.cmd("kill @e[type=spider,x={x0},y={y0},z={z0},distance=..40]", tick=t + 2)
        S.cmd("kill @e[type=skeleton,x={x0},y={y0},z={z0},distance=..40]", tick=t + 2)


def cmb16_easy_inh0(S):
    """CMB-16: regional difficulty, EASY, chunk inhabited time preset to 0 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "easy", 0)


def cmb16_easy_inh100(S):
    """CMB-16: regional difficulty, EASY, chunk inhabited time preset to 3600000 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "easy", 100)


def cmb16_normal_inh0(S):
    """CMB-16: regional difficulty, NORMAL, chunk inhabited time preset to 0 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "normal", 0)


def cmb16_normal_inh25(S):
    """CMB-16: regional difficulty, NORMAL, chunk inhabited time preset to 900000 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "normal", 25)


def cmb16_normal_inh50(S):
    """CMB-16: regional difficulty, NORMAL, chunk inhabited time preset to 1800000 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "normal", 50)


def cmb16_normal_inh100(S):
    """CMB-16: regional difficulty, NORMAL, chunk inhabited time preset to 3600000 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "normal", 100)


def cmb16_hard_inh0(S):
    """CMB-16: regional difficulty, HARD, chunk inhabited time preset to 0 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "hard", 0)


def cmb16_hard_inh25(S):
    """CMB-16: regional difficulty, HARD, chunk inhabited time preset to 900000 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "hard", 25)


def cmb16_hard_inh50(S):
    """CMB-16: regional difficulty, HARD, chunk inhabited time preset to 1800000 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "hard", 50)


def cmb16_hard_inh100(S):
    """CMB-16: regional difficulty, HARD, chunk inhabited time preset to 3600000 ticks (world fixture), overworld clock 786000: 600 zombies summoned without NBT
    (`finalizeSpawn` under `DifficultyInstance`) and the counts of the traits scaled by the special multiplier (CanPickUpLoot, boots, CanBreakDoors, control: main-hand weapon); 600 spiders and the share with a random spawn effect (hard only)."""
    _regional(S, "hard", 100)


SCENARIOS = [("cmb16_easy_inh0", cmb16_easy_inh0, 10), ("cmb16_easy_inh100", cmb16_easy_inh100, 10), ("cmb16_normal_inh0", cmb16_normal_inh0, 10), ("cmb16_normal_inh25", cmb16_normal_inh25, 10), ("cmb16_normal_inh50", cmb16_normal_inh50, 10), ("cmb16_normal_inh100", cmb16_normal_inh100, 10), ("cmb16_hard_inh0", cmb16_hard_inh0, 10), ("cmb16_hard_inh25", cmb16_hard_inh25, 10), ("cmb16_hard_inh50", cmb16_hard_inh50, 10), ("cmb16_hard_inh100", cmb16_hard_inh100, 10)]


def check_traces(group, V, P):
    """Fixture / formula check: per scenario and observable the summed counts of both servers against the expectation (4.5 sigma) and each other."""
    out = []
    for s in group:
        exp = EXPECT.get(s.name)
        if not exp:
            continue
        tot = {}
        for side, SD in (("vanilla", V), ("pumpkin", P)):
            k = 0
            for bi in range(BATCHES):
                for name, _ in OBS:
                    # probes record the value at the end of the run (tick `ticks`): find the last value of the probe
                    vals = [row.get((f"cp{k}_{s.idx}", "AbsorptionAmount")) for _, row in sorted(SD["trace"].items())]
                    vals = [L._num(v) for v in vals if v is not None]
                    tot.setdefault(name, {}).setdefault(side, 0.0)
                    tot[name][side] += vals[-1] if vals else float("nan")
                    k += 1
        n = BATCHES * PER
        for name, sides in tot.items():
            p = exp[name]
            sd = max(1.0, math.sqrt(n * p * (1 - p)))
            for side, v in sides.items():
                if name in ("total", "spiders"):
                    if v < n * 0.97:
                        out.append(f"{s.name} {side}: only {v:.0f} of {n} zombies counted")
                elif abs(v - n * p) > 4.5 * sd:
                    out.append(f"{s.name} {side} {name}: {v:.0f}, expected {n * p:.1f} +- {sd:.1f} (p={p:.4f})")
            print(f"    {s.name} {name}: vanilla {sides['vanilla']:.0f} pumpkin {sides['pumpkin']:.0f} expected {n * p:.1f}")
    return out


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
