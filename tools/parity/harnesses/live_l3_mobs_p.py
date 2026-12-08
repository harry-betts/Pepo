"""Live L3 mob traces, set P: strict scope completions for the MOB rows that were still L2 in the catalog (MOB-10a ghast, MOB-10d breeze,
MOB-17d monument spawn composition) (vanilla 26.3 server vs Pumpkin, bots). Machinery and conventions as `live_l3_mobs_n.py` / `_i.py`; every
marker cites a DEVIATIONS.md id (D1 = random AI draw, `Entity.random` not reproduced). Written code-only (never run when authored: 2026-12-06).
NOTE: `live_l3_mobs_k.py` already exists (creaking heart, MOB-15), so this set is named P.

Rows already L3 in the catalog (12a/c/d dragon, 15b, 16a, 18b/c, 24a/d, 25g, 30a/c/d) have their full-scope scenarios in
`live_l3_mobs_e/j/m/n`, `live_l2_mobs_b`; no new scenario is added for them here."""
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_p"
AREA = "L3 mob traces set P: ghast line of sight and reflected fireballs, breeze shoot distances, monument spawn composition (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"


def _uuid_ints(h):
    """`[I;a,b,c,d]` NBT of a handle's UUID (signed 32 bit ints)."""
    out = []
    for i in range(4):
        v = int(h.uuid[i * 8:(i + 1) * 8], 16)
        out.append(v - (1 << 32) if v >= 1 << 31 else v)
    return "[I;" + ",".join(str(x) for x in out) + "]"


# ================================================================================================ MOB-10a ghast
def mob10a_ghast_glass_no_los(S):
    """MOB-10a (line of sight): `Ghast$GhastShootFireballGoal` needs `hasLineOfSight(target)` (collider clip, glass blocks it) and the ghast hunt selector
    (`TargetingConditions`, mustSee) also needs sight, so a ghast in a glass chamber (z 8..28) never charges or shoots at a survival bot in the
    neighbouring chamber (z -3..6, glass wall at z 7). Strict on both servers: no fireball, no DATA_IS_CHARGING change, the bot's health stays."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S, z0=-4, z1=30)
    S.fill(-7, 0, -4, 7, 12, 29, "glass")
    S.fill(-6, 0, -3, 6, 12, 28, "air")
    S.fill(-6, 0, 7, 6, 12, 7, "glass")
    b = S.bot("Gg", 0.5, 0, 0.5, yaw=0)
    tough(S, [b], amp=4)
    g = S.summon("ghast", 0.5, 3, 16.5, f"{P},{FACE}", label=f"gg_{S.idx}")
    S.watch(b, "fireball#1", "present", mode="ever")
    S.watch(b, g, "meta.DATA_IS_CHARGING", mode="ever")
    S.watch(b, None, "health", mode="ever")
    S.record(g, "@target", mode="ever")


def mob10a_ghast_open_los(S):
    """MOB-10a (control for `mob10a_ghast_glass_no_los`): the same geometry without the glass wall, three ghasts so that at least one shoots
    within 400 ticks. The shot is a random-timed event (D1): `ever` of the fireball entity, the charging flag and the bot's damage."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S, z0=-4, z1=30)
    b = S.bot("Go", 0.5, 0, 0.5, yaw=0)
    tough(S, [b], amp=4)
    gs = [S.summon("ghast", -6.5 + 6.0 * i, 3, 16.5, f"{P},{FACE}", label=f"go{i}_{S.idx}") for i in range(3)]
    S.watch(b, "fireball#1", "present", mode="ever", known=D1)
    S.watch(b, gs[1], "meta.DATA_IS_CHARGING", mode="ever", known=D1)


def mob10a_ghast_reflect_rules(S):
    """MOB-10a (`Ghast.isReflectedFireball`, `hurtServer` 1000): lane A: a bot (creative) punches a stationary large fireball at tick 5 (deflect: owner :=
    the player, motion along the bot's look) towards a NoAI ghast 10 blocks ahead: the reflected fireball kills the ghast (1000 damage) on both servers.
    Lane B (x +14): a large fireball OWNED BY ANOTHER GHAST flies at a second NoAI ghast: the damage is the normal 6 (the causing entity is not a
    player), so the ghast survives with less health and no 1000 damage (Pumpkin matched ANY `fireball` damage type before 2026-12-06). Health and presence are strict
    per tick (`Health` of both ghasts, the fireballs' `Pos`/`Motion` tolerance 1e-4)."""
    S.rules(difficulty="normal", time=DAY, spawn_mobs=False, spawn_monsters=False, mob_griefing=False)
    S.extent = (-32, -32, 32, 32)
    floor(S, z0=-8, z1=24)
    b = S.bot("Gr", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    ga = S.summon("ghast", 0.5, 0, 12.5, f"{NOAI},{FACE}", label=f"gra_{S.idx}")
    fa = S.summon("fireball", 0.5, 1.1, 2.5, "Motion:[0.0d,0.0d,0.0d],ExplosionPower:1b", label=f"fra_{S.idx}")
    hit(S, b, fa, 5)
    S.record(ga, "Health", mode="tick")
    S.record(fa, "Pos", "Motion", tol=1e-4)
    S.watch(b, ga, "present")
    owner = S.summon("ghast", 14.5, 0, -6.5, f"{NOAI},{FACE}", label=f"grb0_{S.idx}")
    gb = S.summon("ghast", 14.5, 0, 12.5, f"{NOAI},{FACE}", label=f"grb_{S.idx}")
    fb = S.summon("fireball", 14.5, 1.1, 2.5, f"Motion:[0.0d,0.0d,0.5d],ExplosionPower:1b,Owner:{_uuid_ints(owner)}", tick=3, label=f"frb_{S.idx}")
    S.record(gb, "Health", mode="tick")
    S.record(fb, "Pos", tol=1e-4)
    S.watch(b, gb, "present")


# ================================================================================================ MOB-10d breeze
def mob10d_breeze_shoot_distances(S):
    """MOB-10d (`BreezeAi` shoot / long jump conditions): four breezes face a survival bot with resistance IV at 6 blocks (in the 4..16 shoot band), 12 blocks, 20
    blocks (beyond the `distanceToSqr < 256` shoot limit; it may long-jump closer, D1) and one breeze faces a CREATIVE bot (never targets).
    `breeze_wind_charge` presence is compared `ever` over 400 ticks: strict for the creative lane (never) and the 6 / 12 block lanes, D1 for the far lane."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-40, -32, 40, 32)
    S.fill(-38, -1, -8, 38, -1, 30, "stone")
    for i, (dist, mode, strict) in enumerate([(6.5, "survival", True), (12.5, "survival", True), (20.5, "survival", False), (8.5, "creative", True)]):
        cx = -30 + 20 * i
        S.fill(cx - 9, 0, -4, cx - 9, 8, 26, "stone")
        S.fill(cx + 9, 0, -4, cx + 9, 8, 26, "stone")
        S.fill(cx - 9, 0, -4, cx + 9, 8, -4, "stone")
        S.fill(cx - 9, 0, 26, cx + 9, 8, 26, "stone")
        b = S.bot(f"Bz{i}", cx + 0.5, 0, 0.5, yaw=0, gamemode=mode)
        if mode == "survival":
            tough(S, [b], amp=4)
        S.summon("breeze", cx + 0.5, 0, dist, f"{P},{FACE}", label=f"bz{i}_{S.idx}")
        S.watch(b, "breeze_wind_charge#1", "present", mode="ever", known="" if strict else D1)


# ================================================================================================ MOB-17d monument
def _monument_locator(S, name):
    def go(T):
        d = T.run.d
        f = Path(d.root).parent / "mob17d_monument.json"
        lines = d.feedback("locate structure minecraft:monument")
        T.run.notes.append(f"{d.side} locate monument: {lines}")
        m = re.search(r"\[(-?\d+), (?:~|-?\d+), (-?\d+)\]", " ".join(lines))
        mine = (int(m.group(1)), int(m.group(2))) if m else None
        pos = mine
        if d.side == "vanilla":
            if mine:
                f.write_text(json.dumps({"x": mine[0], "z": mine[1]}))
        elif f.exists():
            j = json.loads(f.read_text())
            pos = (j["x"], j["z"])
        if pos is None:
            T.run.notes.append("monument not located: bot stays at the scenario origin")
            return
        T.run.mon = pos
        T.cmd("tp {bot:%s} %d 50.0 %d" % (name, pos[0], pos[1]))
    return go


def mob17d_monument_composition(S):
    """MOB-17d (composition): as `live_l3_mobs_i.mob17d_monument_spawn_rate` (creative bot in the monument that `/locate` finds on seed 12345, 3000 night
    ticks, monsters on) but the NATURAL spawns are checked for kind and place: `Guardian.checkGuardianSpawnRules` + the monument's `StructureSpawnOverride`
    (monster category, guardians only) mean that every guardian added after tick 300 stays within the monument's 58 x 58 box (all within 70 blocks of
    their common median on BOTH servers, medians within 40 blocks of each other) and NO elder guardian is added naturally: elders only come from the
    structure (`OceanMonumentPieces$OceanMonumentPiece.spawnElder`: the two wing rooms and the penthouse, 3 per monument), so each side may see at most 3
    distinct elders. The add TIME of a structure elder is not a natural-spawn signal: vanilla (2026-12-08 run) first sent the wing-room elder at
    tick 451, already moved off its generated spot (624.5, 42, -1828.5) (late chunk send / tracking on the cold-generated monument), the same elder
    Pumpkin sent at tick 4. `check_traces` also prints both sides' adds."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=True, spawn_monsters=True)
    S.near_any = True
    bot = S.bot("Mc", 0.5, 0, 0.5, gamemode="creative")
    S.at(1, _monument_locator(S, bn(S, bot)))
    S.watch(bot, "guardian#1", "present", mode="ever")


def _adds(packets, prefix, typ):
    seen, rows = set(), []
    for botname, log in packets.items():
        if not botname.startswith(prefix):
            continue
        for t, n, d, _ in log:
            if n == "add_entity" and d and d.get("type") == typ and d["entity"] not in seen:
                seen.add(d["entity"])
                rows.append((t, tuple(d["pos"])))
    return sorted(rows)


def check_traces(group, V, P_):
    out = []
    for s in group:
        if s.name != "mob17d_monument_composition":
            continue
        med = {}
        for side, SD in (("vanilla", V), ("pumpkin", P_)):
            g = [(t, p) for t, p in _adds(SD["packets"], "Mc", "guardian") if t >= 300]
            e = _adds(SD["packets"], "Mc", "elder_guardian")
            late = [(t, p) for t, p in e if t >= 300]
            print(f"    {side}: natural guardians after tick 300: {len(g)}, elder guardians: {len(e)} ({len(late)} first sent after tick 300)")
            if len(e) > 3:
                out.append(f"{s.name}: {side} saw {len(e)} distinct elder guardians (a monument places 3; the rest are not in the monument's spawn "
                           f"override) {e[:5]}")
            if not g:
                out.append(f"{s.name}: {side} saw no natural guardian after tick 300 (monument not located or no spawns)")
                continue
            xs = sorted(p[0] for _, p in g)
            zs = sorted(p[2] for _, p in g)
            mx, mz = xs[len(xs) // 2], zs[len(zs) // 2]
            med[side] = (mx, mz)
            far = [p for _, p in g if abs(p[0] - mx) > 70 or abs(p[2] - mz) > 70]
            if far:
                out.append(f"{s.name}: {side} guardians spawned far from the monument ({len(far)} beyond 70 blocks of {mx:.0f},{mz:.0f}) {far[:3]}")
        if len(med) == 2 and (abs(med["vanilla"][0] - med["pumpkin"][0]) > 40 or abs(med["vanilla"][1] - med["pumpkin"][1]) > 40):
            out.append(f"{s.name}: guardian clusters differ: vanilla {med['vanilla']}, pumpkin {med['pumpkin']}")
    return out


SCENARIOS = [
    ("mob10a_ghast_glass_no_los", mob10a_ghast_glass_no_los, 400),
    ("mob10a_ghast_open_los", mob10a_ghast_open_los, 400),
    ("mob10a_ghast_reflect_rules", mob10a_ghast_reflect_rules, 80),
    ("mob10d_breeze_shoot_distances", mob10d_breeze_shoot_distances, 400),
    ("mob17d_monument_composition", mob17d_monument_composition, 3000),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
