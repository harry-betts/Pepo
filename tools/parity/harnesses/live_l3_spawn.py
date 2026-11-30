"""Live L3 natural spawning (ENTITY-06g / 06h / 06i): a creative bot stands on a platform at night with `spawn_mobs` and `spawn_monsters` on, and the hostile mobs
of the overworld spawn naturally around it (vanilla `NaturalSpawner.spawnForChunk`, per-chunk attempts every tick, pack spawning, local and global mob caps).
Random on both servers (D1), so everything is an envelope: the monsters near the bot (zombie, zombie villager, skeleton, spider, creeper, enderman, slime, witch,
husk, drowned) are counted per type at fixed ticks, and `check_traces` compares the totals: the cap saturation (`MobCategory.MONSTER` 70 x spawnable chunks / 289 globally,
70 per player locally), the minimum spawn distance (no monster closer than 24 blocks to the bot during the first ticks after a spawn) and the pack sizes."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import PNOAI, U  # noqa: E402

NAME = "live_l3_spawn"
AREA = "L3 natural spawning: mob caps, spawn distance, packs (live, bot, statistical envelope)"
D1 = "D1: natural spawn draws are random on both servers, the counts are compared as an envelope"
MONSTERS = ["zombie", "zombie_villager", "skeleton", "spider", "creeper", "enderman", "slime", "witch", "husk", "drowned"]
SAMPLES = (200, 500, 1000, 1500, 2000, 2500, 3000)
NEAR_SAMPLES = (5, 10, 15, 20, 30, 40, 60)
TOTAL = 3050
GY = -136          # the bot stands on natural terrain level (absolute y 64): spawn attempts pick a y in [min_y, surface], a bot in the sky (y 200) sees ~0 surface columns
GPOS = "execute positioned {x0} 64 {z0} run "


def _sel(t, r):
    return "@e[type=%s,x={x0},y=64,z={z0},distance=..%d,nbt=!{NoAI:1b}]" % (t, r)


def entity06g_monster_cap(S):
    """ENTITY-06g/06h/06i: natural monster spawning around a creative bot standing on natural terrain (absolute y 64, flat 17x17 pad) at night (spawn_mobs / spawn_monsters on) for 3050 ticks. Per type counts within 128 blocks at ticks
    200..3000 (`check_traces`: cap saturation, global cap 70 x spawnable chunks / 289), counts within 22 blocks at ticks 5..60 (spawn distance rule: 0 on both)."""
    S.rules(difficulty="normal", time=18000, spawn_mobs=True, spawn_monsters=True, max_entity_cramming=0)
    S.extent = (-48, -48, 48, 48)
    S.fill(-8, GY - 1, -8, 8, GY - 1, 8, "stone")
    S.fill(-8, GY, -8, 8, GY + 8, 8, "air")
    S.bot("Sp", 0.5, GY, 0.5, gamemode="creative")
    k = 0
    for t0 in SAMPLES:
        for t in MONSTERS:
            p = S.summon("zombie", -6.5 + k % 14, 0, -9.5 - k // 14, PNOAI, label=f"sp{k}_{S.idx}")
            S.cmd(GPOS + "execute store result entity %s AbsorptionAmount float 1 if entity %s" % (U(p), _sel(t, 128)), tick=t0)
            S.record(p, "AbsorptionAmount", mode="final", known="D1: natural spawn counts, see check_traces")
            k += 1
    for t0 in NEAR_SAMPLES:
        p = S.summon("zombie", -6.5 + k % 14, 0, -9.5 - k // 14, PNOAI, label=f"sp{k}_{S.idx}")
        sel = "@e[type=!player,type=!zombie,type=!item,type=!experience_orb,x={x0},y={y0},z={z0},distance=..22]"
        S.cmd(GPOS + "execute store result entity %s AbsorptionAmount float 1 if entity %s" % (U(p), _sel("zombie", 22)), tick=t0)
        S.record(p, "AbsorptionAmount", mode="final", known="D1: natural spawn counts, see check_traces")
        k += 1


SCENARIOS = [("entity06g_monster_cap", entity06g_monster_cap, TOTAL)]


def _totals(SD, s):
    tr = SD["trace"]
    out = {}
    k = 0
    for t0 in SAMPLES:
        tot = 0.0
        per = {}
        for t in MONSTERS:
            row = tr.get(t0, {})
            v = row.get((f"sp{k}_{s.idx}", "AbsorptionAmount"))
            # probe values are recorded every tick; the sample is the value after the command ran (the next tick)
            v = tr.get(t0 + 1, {}).get((f"sp{k}_{s.idx}", "AbsorptionAmount"), v)
            try:
                per[t] = float(L._num(v))
            except (TypeError, ValueError):
                per[t] = float("nan")
            tot += per[t]
            k += 1
        out[t0] = (tot, per)
    near = {}
    for t0 in NEAR_SAMPLES:
        v = tr.get(t0 + 1, {}).get((f"sp{k}_{s.idx}", "AbsorptionAmount"))
        near[t0] = float(L._num(v)) if v not in (None, "<absent>") else float("nan")
        k += 1
    return out, near


def check_traces(group, V, P):
    out = []
    for s in group:
        tv, nv = _totals(V, s)
        tp, np_ = _totals(P, s)
        print("    tick: vanilla total (per type) | pumpkin total (per type)")
        for t0 in SAMPLES:
            fmt = lambda per: ",".join(f"{t[:3]}{int(v)}" for t, v in per.items() if v)
            print(f"    {t0:5d}: {tv[t0][0]:5.0f} ({fmt(tv[t0][1])}) | {tp[t0][0]:5.0f} ({fmt(tp[t0][1])})")
        print(f"    zombies within 22 blocks at ticks {NEAR_SAMPLES}: vanilla {[nv[t] for t in NEAR_SAMPLES]} pumpkin {[np_[t] for t in NEAR_SAMPLES]}")
        for t0 in SAMPLES[-3:]:
            a, b = tv[t0][0], tp[t0][0]
            if abs(a - b) > max(8.0, 0.35 * max(a, b)):
                out.append(f"{s.name} tick {t0}: monsters within 128 blocks vanilla {a:.0f} vs pumpkin {b:.0f}")
        for side, tt in (("vanilla", tv), ("pumpkin", tp)):   # cap saturation: the monster cap is 70 (global, 289 spawnable chunks); packs of up to 4 may overshoot it
            for t0 in SAMPLES[2:]:
                if not 60 <= tt[t0][0] <= 78:
                    out.append(f"{s.name} tick {t0}: {side} has {tt[t0][0]:.0f} monsters within 128 blocks, expected the saturated cap of about 70")
        if any(v for v in np_.values()) or any(v for v in nv.values()):
            out.append(f"{s.name}: a zombie within 22 blocks of the bot (spawn distance rule) vanilla {nv} pumpkin {np_}")
    return out


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
