"""Live L3 mob traces, set I (round 10): server-side ridden travel (pig, strider, happy ghast, nautilus: B53 / B79 / B102), the structure of the
ghast / blaze / breeze shooting cycles (B103) and the monument spawn rate (MOB-17d, statistical). Machinery and conventions as
`live_l3_mobs_g.py`; markers cite DEVIATIONS.md ids. `check_traces` holds the envelope checks that the per-tick compare cannot express (random start,
fixed structure)."""
import functools
import json
import os
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, KI_RANDOM, NIGHT, NOAI, P, bn, dash, floor, give, tough, watcher)  # noqa: E402,F401
from l2_common import U  # noqa: E402

NAME = "live_l3_mobs_i"
AREA = "L3 mob traces set I (round 10): ridden travel, ranged shooting structure, monument spawn rate (live, bot)"

SADDLE = 'equipment:{saddle:{id:"minecraft:saddle",count:1}}'   # 26.3 saddles are an equipment slot; the legacy `Saddle:1b` tag is ignored by vanilla's /summon (the first mob_steering fixture was unsaddled on vanilla)
D1 = "D1: random AI draw, the structure is compared by check_traces"



# ------------------------------------------------------------------------------------------------ B53 / B79 / B102 ridden travel
def _steer(S, ty, x, z, y, nbt, item, ticks_actions, known=None, owned=False, yaw_final=False):
    """One mount ridden by a bot that holds forward from tick 3. `ticks_actions` = [(tick, fn(T, bot))]. `owned`: the bot is made the mount's
    owner before it mounts (vanilla `TamableAnimal` is tame only with an `Owner`). `yaw_final`: the mount's yaw is compared at the end only (see
    `mob01i_nautilus_steered`)."""
    b = S.bot("St", x - 3.0, 0, z - 3.0)
    n = bn(S, b)
    m = S.summon(ty, x, y, z, f"{P},Silent:1b,{nbt}", label=f"sm_{ty}_{S.idx}")   # not NoAI: vanilla runs no travel (not even gravity) for a NoAI mob, ridden or not
    if item:
        S.cmd("item replace entity {bot:%s} weapon.mainhand with %s" % (n, item), tick=1)
    S.at(1, lambda T: T.bot(b).look(0.0, 20.0))
    if owned:
        S.cmd("data modify entity %s Owner set from entity {bot:%s} UUID" % (U(m), n), tick=1)
    S.cmd("ride {bot:%s} mount %s" % (n, U(m)), tick=1)      # before the mount's first AI tick (the pre-mount wander is a random draw)
    S.at(3, lambda T: T.bot(b).forward_input(True))
    for tk, fn in ticks_actions:
        S.at(tk, lambda T, fn=fn: fn(T, T.bot(b)))
    if yaw_final:
        S.record(m, "Pos", "Motion", "Rotation[1]", tol=1e-4, known=known)
        S.record(m, "Rotation[0]", mode="final", tol=1e-3, known=known)
    else:
        S.record(m, "Pos", "Motion", "Rotation", tol=1e-4, known=known)
    S.record(b, "Pos", "Rotation", tol=1e-4, known=known or "PROBE: rider position/rotation at the mount")
    return b, m


def mob20d_pig_steered(S):
    """MOB-20d (B53 / B79): a saddled pig with a carrot on a stick, ridden by a bot that holds forward from tick 3 and turns at tick 30 (yaw 90, pitch
    -10: the pig takes yaw and half the pitch every tick, `Pig.tickRidden`) and stops at tick 50. Pos / Motion / Rotation of the pig every tick."""
    S.rules(difficulty="normal", time=DAY, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    b, m = _steer(S, "pig", -10.0, -8.0, 0.0, SADDLE, "carrot_on_a_stick",
                  [(30, lambda T, b: b.look(90.0, -10.0)), (50, lambda T, b: b.forward_input(False))],
                  known="D240: a pig ridden by a player is client controlled on vanilla (the server takes the reported position) and server simulated on Pumpkin")
    # a pig steered by a player is client controlled on vanilla (`Entity.isControlledByLocalInstance`: the server runs no `travel` and takes the position of the
    # rider's `ServerboundMoveVehiclePacket`); the bot plays the client and reports a straight walk of 0.1 blocks per tick from tick 4 (the vanilla client's
    # own prediction is not reproducible by a bot): both servers must hold exactly the reported positions
    S.at(20, lambda T: T.bot(b).use_item())            # right click with the carrot on a stick: the server boosts the pig (`CarrotOnAStick.use`) and hurts the stick by 7
    S.watch(b, None, "slot.36", mode="seq")
    S.watch(b, m, "meta.DATA_BOOST_TIME", mode="ever")      # the drawn total (140..980) is a D1 random draw: only that it is synced is compared
    X, Y, Z = S.abs(-10.0, 0.0, -8.0)
    for k in range(4, 60):
        S.at(k, lambda T, k=k: T.bot(b).move_vehicle(X, Y, Z + 0.1 * (k - 3), 0.0, 0.0, True))


def mob09d_strider_steered(S):
    """MOB-09d (B53 / B79 / B102): a saddled strider on a lava pool with a warped fungus on a stick, ridden by a bot that holds forward from tick 3
    (`Strider.getRiddenSpeed` 0.55 x speed, walking on lava: no fall) and turns at tick 30."""
    S.rules(difficulty="normal", time=DAY, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    S.fill(0, -1, 10, 12, -1, 24, "lava")
    _steer(S, "strider", 2.5, 12.0, 0.0, SADDLE, "warped_fungus_on_a_stick",
           [(30, lambda T, b: b.look(90.0, 0.0)), (50, lambda T, b: b.forward_input(False))],
           known="D251: a strider ridden by a player is client controlled on vanilla (server takes the reported position) and server simulated on Pumpkin (D240 class)")


def mob10c_happy_ghast_steered(S):
    """MOB-10c (B53 / B79 / B102): a happy ghast with a harness ridden by a bot that holds forward from tick 3 (flight input along the rider's pitch,
    `HappyGhast.getRiddenInput` x 3.9 x flying speed, yaw follows 8 percent per tick, pitch x 0.5), looks down at tick 30, jumps from tick 40 and
    stops at tick 50. Pos / Motion / Rotation of the ghast every tick."""
    S.rules(difficulty="normal", time=DAY, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    _steer(S, "happy_ghast", 14.0, -8.0, 3.0, 'equipment:{body:{id:"minecraft:blue_harness",count:1}}', None,
           [(30, lambda T, b: b.look(90.0, 25.0)), (40, lambda T, b: b.jump_input(True)), (50, lambda T, b: (b.forward_input(False), b.jump_input(False)))],
           known="D251: a happy ghast ridden by a player is client controlled on vanilla (server takes the reported position) and server simulated on Pumpkin (D240 class)")


def mob21e_camel_dash(S):
    """MOB-21e (B53): a saddled tame camel ridden by a bot that holds forward from tick 3 and charges the jump bar from tick 30 to 42 (START /
    STOP_RIDING_JUMP at power 100): the camel's Pos / Motion / Rotation every tick (the camel is a horse-family mount: Pumpkin takes its position from the
    client's vehicle move packets, D2, vanilla simulates `travelRidden` from the rider's input)."""
    S.rules(difficulty="normal", time=DAY, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    b, m = _steer(S, "camel", 24.0, -8.0, 0.0, SADDLE + ',Tame:1b',  None,
                  [(30, lambda T, b: (b.jump_input(True), b.riding_jump(True))), (42, lambda T, b: (b.jump_input(False), b.riding_jump(False, 100)))])
    S.watch(b, m, "meta.DASH", "meta.LAST_POSE_CHANGE_TICK", "meta.DATA_POSE", mode="seq")        # the dash flag and the pose clock the dash sets on the server


def mob01i_nautilus_steered(S):
    """MOB-01i (B102): a saddled nautilus in a water pool, owned by the bot that rides it, holds forward from tick 3 and looks down at tick 30. A
    nautilus is tame only with an `Owner` (`TamableAnimal.readAdditionalSaveData`; a `Tame:1b` tag is ignored) and uses its saddle only while tame
    (`AbstractNautilus.canUseSlot`): the first fixture had no owner, so the nautilus was not controlled on vanilla and swam by its own AI (a random
    draw). A controlled nautilus is client authoritative on a dedicated server: `tickRidden` turns it (yaw half way to the rider's per tick, half the
    rider's pitch) and `travelRidden` zeroes its motion; the position comes from the rider's vehicle packets (the bot sends none).
    Pos / Motion / pitch every tick, the yaw at the end: the stepped vanilla server keeps ticking an entity with a player passenger while the
    tick is frozen (`TickRateManager.isEntityFrozen`; the agent's player step only holds the players), about 7 passes per harness tick, so its
    yaw closes the half-way steps to the rider's within one harness tick and Pumpkin's, ticked once per step, within several."""
    S.rules(difficulty="normal", time=DAY, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    S.fill(-20, 0, -20, 0, 8, 0, "water")
    _steer(S, "nautilus", -10.0, -10.0, 3.0, SADDLE, None,
           [(30, lambda T, b: b.look(90.0, 30.0)), (50, lambda T, b: b.forward_input(False))], owned=True, yaw_final=True)


# ------------------------------------------------------------------------------------------------ MOB-17d
def mob17d_monument_spawn_rate(S):
    """MOB-17d (statistical). A creative bot stands in the middle of the ocean monument that `/locate` finds on seed 12345 (the vanilla run stores the
    coordinates, the Pumpkin run reuses them) for 3000 night ticks with monsters on. `check_traces` counts the guardians (and elder guardians) the bot
    sees being added after tick 300 (the monument's own generated ones are added before) on both servers: natural spawning in the monument's
    bounding box (`StructureSpawnOverride`, category monster) should give the same order of magnitude."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=True, spawn_monsters=True)
    S.near_any = True
    bot = S.bot("Mr", 0.5, 0, 0.5, gamemode="creative")
    name = bn(S, bot)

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
        T.cmd("tp {bot:%s} %d 50.0 %d" % (name, pos[0], pos[1]))

    S.at(1, go)
    S.watch(bot, "guardian#1", "present", mode="ever")


# ------------------------------------------------------------------------------------------------ MOB-10a/b/d
RANGED = [("ghast", 6, 16.5, -12), ("blaze", 0, 9.5, 0), ("breeze", 0, 8.5, 12)]


def mob10_shooting_structure(S):
    """MOB-10a / MOB-10b / MOB-10d (B103). A ghast, a blaze and a breeze each shoot at a survival bot (resistance IV) for 420 ticks. The start of every
    cycle is a random draw (target scan, `Entity.random`), so the per-tick compare is replaced by `check_traces`: the ghast's DATA_IS_CHARGING
    window against its fireball spawn, the blaze's volley (fireballs per volley and gap) and the breeze's pose against its wind charge spawn, taken
    from the bot's packet log on both servers."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S, z1=30)
    for i, (kind, y, z, cx) in enumerate(RANGED):
        b = S.bot(f"Rs{i}", cx + 0.5, 0, 0.5, yaw=0)
        tough(S, [b], amp=4)
        S.summon(kind, cx + 0.5, y, z, f"{P},{FACE}")
        S.watch(b, None, "health", mode="ever", known=KI_RANDOM)


def mob10a_ghast_probe(S):
    """MOB-10a: one ghast (y 6 above the bot's floor, 16 blocks south of a survival bot with resistance IV), `Pos` and `@target` per tick for 200 ticks
    (D1: the first target acquisition and the random float goal are random draws). Used to find out WHY the first fireball comes at a different tick
    (the ghast only targets a player within 4 blocks of height; `GhastShootFireballGoal` also needs `hasLineOfSight`)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S, z1=30)
    b = S.bot("Rg", 0.5, 0, 0.5, yaw=0)
    tough(S, [b], amp=4)
    m = S.summon("ghast", 0.5, 6, 16.5, f"{P},{FACE}")
    S.record(m, "@target", "Pos", known=D1)
    S.watch(b, m, "meta.DATA_IS_CHARGING", known=D1)
    S.watch(b, "fireball#1", "present", mode="ever", known=D1)


GHAST_LANES = [-24, -12, 0, 12, 24]


def mob10a_ghast_shot_statistics(S):
    """MOB-10a (statistical, D1 / D182). Five ghasts (3 blocks above the floor, so inside the 4 block target band at the start) 16 blocks south of five
    survival bots with resistance IV, 12 blocks apart, for 600 ticks. Target choice and the random float goal are random draws, so `check_traces`
    compares the STRUCTURE (see `_ghast_structure`: a charge window of at least 9 ticks before every shot, shots of one ghast at least 20 ticks apart) and the fireball COUNT over the
    run with a tolerance (default +-50 percent of the vanilla count, `GHAST_TOL`: vanilla ghasts drop their target and drift out of the 4 block band more than Pumpkin's, 36 against 46 fireballs in the first run)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S, z1=30)
    for i, cx in enumerate(GHAST_LANES):
        b = S.bot(f"Rt{i}", cx + 0.5, 0, 0.5, yaw=0)
        tough(S, [b], amp=4)
        S.summon("ghast", cx + 0.5, 3, 16.5, f"{P},{FACE}")
        S.watch(b, None, "health", mode="ever", known=D1)


def mob10d_breeze_brain_probe(S):
    """MOB-10d (B103): a single breeze against a survival bot (resistance IV), the breeze's `@target`, `Pos` and persisted `Brain` memories compared per tick
    for 160 ticks. The first target acquisition is a random draw (sensor start delay), so the diffs are marked D1; the point is the sequence of
    BREEZE_JUMP / BREEZE_SHOOT memories after the first cycle (Inhale, LongJump, Shoot, LongJump ...) on both servers."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    floor(S, z1=30)
    b = S.bot("Bp", 0.5, 0, 0.5, yaw=0)
    tough(S, [b], amp=4)
    m = S.summon("breeze", 0.5, 0, 8.5, f"{P},{FACE}")
    S.record(m, "@target", "Pos", "Brain", known=D1)
    S.watch(b, m, "meta.DATA_POSE", known=D1)
    S.watch(b, "breeze_wind_charge#1", "present", mode="ever", known=D1)


def _events(packets, prefix, types, keys, scen=None):
    """-> {type: {entity id: {"add": tick, "meta": [(tick, key, value)]}}} for the entity types in `types` as the bots named `prefix...` saw them."""
    out = {t: {} for t in types}
    for botname, log in packets.items():
        if not botname.startswith(prefix):
            continue
        for t, n, d, _ in log:
            if d is None or "_error" in d:
                continue
            if n == "add_entity" and d["type"] in out:
                if scen is not None and not _near(d, scen):
                    continue
                info = out[d["type"]].setdefault(d["entity"], {"add": t, "meta": [], "adds": [], "bots": {}})
                info["adds"].append(t)
                info["bots"].setdefault(botname, {"adds": [], "meta": []})["adds"].append(t)
            elif n == "set_entity_data":
                for tt in out.values():
                    if d["entity"] in tt:
                        for k, v in d["values"].items():
                            if k in keys:
                                tt[d["entity"]]["meta"].append((t, k, v))
                                tt[d["entity"]]["bots"].setdefault(botname, {"adds": [], "meta": []})["meta"].append((t, k, v))
    return out


def _owned_adds(packets, prefix, typ, scen, owners):
    """-> {owner entity id: [tick]} of the `typ` projectiles the bots named `prefix...` saw, by the owner id of the add_entity packet (`data`). The tick is the
    earliest add over all bots. A projectile is the scenario's when its owner is one of `owners`; `_near` is NOT asked (a ghast drifts further than 44 blocks
    from the origin, and a bot that starts tracking the fireball in flight sees it late)."""
    first = {}
    for botname, log in packets.items():
        if not botname.startswith(prefix):
            continue
        for t, n, d, _ in log:
            if n == "add_entity" and d and "_error" not in d and d["type"] == typ and d.get("data") in owners and t <= scen.ticks:
                key = (d["data"], d["entity"])
                first[key] = min(t, first.get(key, t))
    out = {o: [] for o in owners}
    for (owner, _), t in first.items():
        out[owner].append(t)
    return {o: sorted(v) for o, v in out.items()}


def _charge_windows(info):
    """[(on, off)] of DATA_IS_CHARGING for one ghast, taken per bot in packet order (merging the bots' logs and sorting by value turned a bot that started
    tracking in the tick of a shot into a false `on`). A window whose start came with the bot's add_entity (state at tracking start, real start unknown) or that
    spans a re-add is left out."""
    wins = set()
    for st in info["bots"].values():
        on = None
        for t, k, v in st["meta"]:                 # packet order of this bot
            if k != "DATA_IS_CHARGING":
                continue
            if v and on is None:
                on = t
            elif not v and on is not None:
                if on not in st["adds"] and not any(on < a <= t for a in st["adds"]):
                    wins.add((on, t))
                on = None
    return sorted(wins)


def _near(d, scen):
    """The add_entity packet is inside the scenario's own area (other scenarios of the server run have other origins)."""
    px, py, pz = d["pos"]
    return abs(px - scen.ox) <= 44 and abs(pz - scen.oz) <= 44


def _first_adds(packets, prefix, typ, scen=None):
    """Ticks at which the bots named `prefix...` saw an entity of type `typ` appear (de-duplicated by entity id)."""
    seen, ticks = set(), []
    for botname, log in packets.items():
        if not botname.startswith(prefix):
            continue
        for t, n, d, _ in log:
            if n == "add_entity" and d and d["type"] == typ and d["entity"] not in seen:
                if scen is not None and not _near(d, scen):
                    continue
                seen.add(d["entity"])
                if scen is None or t <= scen.ticks:
                    ticks.append(t)
    return sorted(ticks)


def _dedupe_changes(meta, key):
    """[(tick, value)] of `key` with consecutive repeats of the same value removed (several bots see the same entity; Pumpkin also resends the default)."""
    seq = sorted((t, v) for t, k, v in meta if k == key)
    out = []
    for t, v in seq:
        if out and out[-1][1] == v:
            continue
        out.append((t, v))
    return out


def _ghast_structure(name, side, ents, fireballs, ticks=420, owned=None):
    """Structure of the ghast cycle (`Ghast$GhastShootFireballGoal`): `chargeTime` goes up by one per tick while the target is within 64 blocks AND in line of
    sight, down by one (while positive) when it is not; DATA_IS_CHARGING is `chargeTime > 10`; the fireball spawns at chargeTime 20 (`chargeTime` -> -40);
    `start()` (a new target after the old one was lost) puts `chargeTime` back to 0 and `stop()` clears the flag. What follows from that and is checked:
      * a charging window that ends in a shot is at least 9 ticks long (11 -> 20; longer when the sight line was broken in between);
      * two shots of one ghast are at least 20 ticks apart (0 -> 20 after a restart; exactly 60 while the target is held and visible);
      * the flag does not come back sooner than 11 ticks after a shot (0 -> 11).
    A window may also end without a shot (sight line or target lost), and a ghast may shoot while no bot tracks it."""
    out = []
    all_offs = []
    lengths = []
    for eid, info in ents.items():
        wins = _charge_windows(info)
        all_offs += [off for _, off in wins]
        shots = owned.get(eid, []) if owned is not None else fireballs
        for on, off in wins:
            if not any(abs(shot - off) <= 1 for shot in shots):
                continue          # ended without a shot of this ghast
            lengths.append(off - on)
            if off - on < 8:
                out.append(f"{name}: {side} ghast#{eid} charging window {on}..{off} before a shot is {off - on} ticks (chargeTime 11 -> 20 takes at least 9)")
            nxt = next((o for o, _ in wins if o > off), None)
            if nxt is not None and nxt - off < 10:
                out.append(f"{name}: {side} ghast#{eid} charges again at {nxt}, {nxt - off} ticks after the shot at {off} (chargeTime 0 -> 11 takes at least 11)")
        if owned is not None or len(ents) == 1:
            prompt = sorted({off for _, off in wins if any(abs(shot - off) <= 1 for shot in shots)})   # shots whose tick is exact (seen at the window end)
            for a, b in zip(prompt, prompt[1:]):
                if b - a < 19:
                    out.append(f"{name}: {side} ghast#{eid} shots {a} and {b} are {b - a} ticks apart (chargeTime 0 -> 20 after a restart means >= 20)")
            if len(shots) > ticks // 20 + 1:
                out.append(f"{name}: {side} ghast#{eid} shot {len(shots)} fireballs in {ticks} ticks (at most {ticks // 20 + 1} fit)")
    print(f"    {side} charging windows that end in a shot: {len(lengths)}, lengths {sorted(set(lengths))}")
    # a shot belongs to SOME ghast the bots track: its tick is the end of that ghast's charging window (the bots only see the ghasts in their tracking range,
    # so shots of ghasts whose flag the bot did not see cannot be matched)
    unmatched = [shot for shot in fireballs if not any(abs(shot - off) <= 2 for off in all_offs)]
    if unmatched and ents:
        print(f"    {side} shots without a visible charge window end: {unmatched[:12]} (windows seen: {len(all_offs)})")
        # D1: a ghast that drifts out of the bot's tracking range keeps shooting while its flag is no longer seen, so only "no shot matches any window" fails
        if len(unmatched) == len(fireballs) and all_offs:
            out.append(f"{name}: {side} none of the {len(fireballs)} fireballs is at the end of a charging window")
    return out


def _blaze_structure(name, side, ents, shots):
    """Structure of `Blaze$BlazeAttackGoal`: attackStep 1 charges for 60 ticks (blaze charged flag on, DATA_FLAGS_ID bit 0), steps 2..4 shoot ONE small
    fireball each, 6 ticks apart, step 5 waits 100 ticks and clears the flag: a volley is 3 fireballs at +0/+6/+12, the next volley starts
    6 + 100 + 60 = 166 ticks after the third fireball."""
    out = []
    volleys, cur = [], []
    for t in shots:
        if cur and t - cur[-1] > 6 + 1:
            volleys.append(cur)
            cur = []
        cur.append(t)
    if cur:
        volleys.append(cur)
    print(f"    {side} blaze volleys (small fireball ticks): {volleys}")
    for i, v in enumerate(volleys):
        last = i == len(volleys) - 1
        if len(v) != 3 and not (last and len(v) < 3):
            out.append(f"{name}: {side} blaze volley {i} has {len(v)} fireballs {v} (expected 3 at 6 tick spacing)")
        elif any(abs((b - a) - 6) > 1 for a, b in zip(v, v[1:])):
            out.append(f"{name}: {side} blaze volley {i} spacing {[b - a for a, b in zip(v, v[1:])]} (expected 6)")
    for a, b in zip(volleys, volleys[1:]):
        gap = b[0] - a[-1]
        if len(a) == 3 and not 164 <= gap <= 190:
            out.append(f"{name}: {side} blaze volleys {a[-1]} -> {b[0]}: gap {gap} (expected 166 + target loss time)")
    for eid, info in ents.items():
        fl = _dedupe_changes(info["meta"], "DATA_FLAGS_ID")
        print(f"    {side} blaze#{eid} charged flag changes: {fl}")
        ons = [t for t, v in fl if isinstance(v, int) and v & 1]
        for v in volleys:
            if len(v) >= 1 and not any(0 <= v[0] - on <= 62 for on in ons):
                out.append(f"{name}: {side} blaze volley at {v} has no charged flag set in the 62 ticks before it ({fl})")
    return out


def check_traces(group, V, P_):
    out = []
    for s in group:
        if s.name == "mob17d_monument_spawn_rate":
            counts = {}
            for side, SD in (("vanilla", V), ("pumpkin", P_)):
                late, early = 0, 0
                for typ in ("guardian", "elder_guardian"):
                    for t in _first_adds(SD["packets"], "Mr", typ):
                        if t >= 300:
                            late += 1
                        else:
                            early += 1
                counts[side] = (early, late)
            print(f"    monument guardians seen (before tick 300 / after): vanilla {counts['vanilla']}, pumpkin {counts['pumpkin']}")
            for side, SD in (("vanilla", V), ("pumpkin", P_)):      # triage aid: where and when each guardian appeared
                seen, rows = set(), []
                for _bot, log in SD["packets"].items():
                    if not _bot.startswith("Mr"):
                        continue
                    for t, n, d, _ in log:
                        if n == "add_entity" and d and d["type"] in ("guardian", "elder_guardian") and d["entity"] not in seen:
                            seen.add(d["entity"])
                            rows.append((t, d["type"][:1], tuple(round(c) for c in d["pos"])))
                print(f"    {side} guardian adds (tick, type, pos): {sorted(rows)}")
            ev, lv = counts["vanilla"]
            ep, lp = counts["pumpkin"]
            if lv < 5:
                out.append(f"{s.name}: vanilla saw only {lv} natural guardians (the fixture did not spawn: monument not located?)")
            elif lp < 0.6 * lv:
                out.append(f"{s.name}: pumpkin saw {lp} natural guardian spawns against {lv} on vanilla (below 60 percent)")
        elif s.name == "mob10a_ghast_shot_statistics":
            counts = {}
            for side, SD in (("vanilla", V), ("pumpkin", P_)):
                ev = _events(SD["packets"], "Rt", ["ghast"], ("DATA_IS_CHARGING",), s)
                owned = _owned_adds(SD["packets"], "Rt", "fireball", s, set(ev["ghast"]))
                shots = sorted(t for v in owned.values() for t in v)
                if not shots:          # no owner id in the add_entity packets: fall back to the position filter
                    owned, shots = None, _first_adds(SD["packets"], "Rt", "fireball", s)
                counts[side] = len(shots)
                print(f"    {side} ghast fireballs in the run: {len(shots)} at {shots}")
                for eid, info in ev["ghast"].items():
                    print(f"    {side} ghast#{eid} charging windows: {_charge_windows(info)[:14]}, shots {(owned or {}).get(eid, '?')}")
                out += _ghast_structure(s.name, side, ev["ghast"], shots, ticks=s.ticks, owned=owned)
            tol = float(os.environ.get("GHAST_TOL", "0.5"))
            cv, cp = counts["vanilla"], counts["pumpkin"]
            if cv < 3:
                out.append(f"{s.name}: vanilla ghasts shot only {cv} fireballs (fixture failed?)")
            elif abs(cp - cv) > tol * cv:
                out.append(f"{s.name}: fireball counts differ by more than {tol * 100:.0f} percent: vanilla {cv}, pumpkin {cp}")
        elif s.name == "mob10_shooting_structure":
            res = {}
            for side, SD in (("vanilla", V), ("pumpkin", P_)):
                ev = _events(SD["packets"], "Rs", ["ghast", "blaze", "breeze"], ("DATA_IS_CHARGING", "DATA_POSE", "DATA_FLAGS_ID"), s)
                for typ, ents in ev.items():
                    for eid, info in ents.items():
                        meta = [(t, k, v) for t, k, v in info["meta"] if typ == "blaze" or k != "DATA_FLAGS_ID"]
                        print(f"    {side} {typ}#{eid} added {info['add']}: {meta[:40]}")
                shots = {typ: _first_adds(SD["packets"], "Rs", typ, s) for typ in ("fireball", "small_fireball", "breeze_wind_charge")}
                for typ, ticks in shots.items():
                    print(f"    {side} {typ} spawn ticks: {ticks}")
                owned = _owned_adds(SD["packets"], "Rs", "fireball", s, set(ev["ghast"]))
                if any(owned.values()):
                    shots["fireball"] = sorted(t for v in owned.values() for t in v)
                    print(f"    {side} fireball spawn ticks by owner id: {shots['fireball']}")
                else:
                    owned = None
                res[side] = (ev, shots)
                out += _ghast_structure(s.name, side, ev["ghast"], shots["fireball"], ticks=s.ticks, owned=owned)
                out += _blaze_structure(s.name, side, ev["blaze"], shots["small_fireball"])
            # D1 (DEVIATIONS D1 / D182): the first shot of every cycle follows a random target acquisition, so only the structure above is exact; the
            # shot COUNT over the run must be of the same order (at least one cycle on each server, never more than the cadence allows)
            for typ, name in (("fireball", "ghast"), ("small_fireball", "blaze")):
                nv, np_ = len(res["vanilla"][1][typ]), len(res["pumpkin"][1][typ])
                print(f"    {name} projectiles over the run: vanilla {nv}, pumpkin {np_}")
                if nv and not np_:
                    out.append(f"{s.name}: pumpkin {name} never shot (vanilla {nv})")
    return out


SCENARIOS = [
    ("mob20d_pig_steered", mob20d_pig_steered, 70),
    ("mob09d_strider_steered", mob09d_strider_steered, 70),
    ("mob10c_happy_ghast_steered", mob10c_happy_ghast_steered, 70),
    ("mob21e_camel_dash", mob21e_camel_dash, 70),
    ("mob01i_nautilus_steered", mob01i_nautilus_steered, 70),
    ("mob17d_monument_spawn_rate", mob17d_monument_spawn_rate, 3000),
    ("mob10_shooting_structure", mob10_shooting_structure, 420),
    ("mob10d_breeze_brain_probe", mob10d_breeze_brain_probe, 160),
    ("mob10a_ghast_probe", mob10a_ghast_probe, 200),
    ("mob10a_ghast_shot_statistics", mob10a_ghast_shot_statistics, 600),
]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
