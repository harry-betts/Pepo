"""Live L3 entity traces, round 8 (vanilla 26.3 server vs Pumpkin): random-free mob AI chase triggered by a NoAI attacker mob (ENTITY-05 / ENTITY-08).
Machinery and conventions as `live_l3_ent4.py`; markers cite DEVIATIONS.md ids."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
import chunk_decode as CD  # noqa: E402
import client as _bot_client  # noqa: E402
_bot_client.BULK.difference_update({"level_chunk_with_light"})   # keep the raw payloads of chunk packets (decoded in check_traces)
from l2_common import PNOAI, U, bn  # noqa: E402

NAME = "live_l3_ent8"
AREA = "L3 entity traces round 8: NoAI-attacker triggered chase (ENTITY-05/08, B67/B68b)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
P = "PersistenceRequired:1b,Silent:1b"


def entity05_noai_attacker_chase(S):
    """ENTITY-05/ENTITY-08 (random-free trigger): the only player is a spectator (no target scan finds it; it stands 20 blocks away so that
    it sees the mobs: the harness gives Pumpkin's mobs the entity ids the vanilla bot saw, and `Mob.serverAiStep` selects goals only on the
    ticks where `tickCount + id` is even, so with unaligned ids either server started some mobs one tick, or without `WAKE` 21 ticks, apart;
    vanilla's own ids changed between runs). A NoAI cow with 1000 health (not invulnerable: invulnerable mobs are no valid hurt-by target; a
    cow, because zombies scan for iron golems, villagers and players by themselves) stands at the arena centre; at tick 3
    `/damage ... minecraft:magic by <cow>` hurts three zombies and a husk, so the hurt-by target goal sets the target at their first full goal
    tick. The mobs are `NoAI,OnGround:1b` until that tick (`data merge` right before the `/damage`, with a downward Motion so that the first
    physics tick keeps them on the ground: a first move by (0, 0, 0) is no vertical collision and clears `onGround` for a tick) and the damage
    type has no knockback: the first full goal tick finds the target, passes `MeleeAttackGoal`'s 20 tick `canUse` gate and paths from the
    ground, so the chase starts without an idle goal tick. With AI from tick 0 the gate had been taken at the first goal tick and opened
    again 20 ticks later; in the idle ticks between a random stroll (1 in 120 per tick, a seeded draw on vanilla) started on either server. A
    knocked-back or not grounded mob cannot path at its first goal tick and waits the 20 ticks as well. Positions, Health and `@target`
    every tick for 50 ticks: a straight chase, a chase around a 1x7 wall, a chase through a 1 wide gap, a chase up a 1 block step and a husk
    chase. Pathing is the A* result of the same start and goal, the speed is attribute driven."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-20, -1, -12, 20, -1, 24, "stone")
    S.bot("Hn", 0.5, 0, -10.5, yaw=0, gamemode="spectator")
    S.fill(3, 0, 8, 3, 3, 14, "stone")      # wall for the around-chase
    S.fill(-8, 0, 12, -4, 3, 12, "stone")   # wall with a gap
    S.block(-6, 0, 12, "air"); S.block(-6, 1, 12, "air")
    S.fill(8, 0, 6, 12, 0, 12, "stone")     # step block area
    golem = S.summon("cow", 0.5, 0, 1.5, P + ',NoAI:1b,attributes:[{id:"minecraft:max_health",base:1000.0d}],Health:1000.0f', label=f"hn_golem_{S.idx}")
    spec = [("zombie", 0.5, 6.5), ("zombie", 3.5, 16.5), ("husk", -6.5, 18.5), ("zombie", 10.5, 14.5)]
    for i, (ty, x, z) in enumerate(spec):
        h = S.summon(ty, x, 0, z, P + ',NoAI:1b,OnGround:1b,Rotation:[180f,0f],equipment:{head:{id:"minecraft:stone",count:1}}', label=f"hn_{ty}{i}_{S.idx}")
        S.cmd(f"data merge entity {U(h)} {{NoAI:0b,Motion:[0.0d,-0.0784d,0.0d]}}", tick=3)
        S.cmd(f"damage {U(h)} 0.1 minecraft:magic by {U(golem)}", tick=3)
        S.record(h, "Pos", "Health", "@target", tol=1e-4)


MONSTERS = ["zombie", "zombie_villager", "skeleton", "spider", "creeper", "enderman", "slime", "witch", "husk", "drowned"]
LS = (1500, 2500, 3000)       # sample ticks of the two-player local cap
LDZ = 100                     # the second bot's distance (z) from the first
GY = -136                     # natural terrain level (absolute y 64), see live_l3_spawn
D1 = "D1: natural spawn counts are random draws on both servers, check_traces compares the cap envelope"


def entity06g_local_cap_two_players(S):
    """ENTITY-06g/06h/06i (local mob cap, two players): two creative bots 100 blocks apart on natural terrain at night (spawn_mobs / spawn_monsters on, 3050 ticks).
    The local cap (`LocalMobCapCalculator`: 70 monsters per player, counted over the chunks within 8 chunks of that player) and the global cap (70 x spawnable chunks /
    289, the union of both players' chunks, about 395 chunks, so about 95) are exercised together. Per sample tick the monsters (10 types) within 128 blocks of
    each bot and within 190 blocks of the midpoint are counted by probes; `check_traces` compares both servers' totals (tolerance 35 percent) and checks the
    envelope: each bot's neighbourhood holds at most the local cap plus one pack, the union stays between the single player cap and the two player global cap."""
    S.rules(difficulty="normal", time=18000, spawn_mobs=True, spawn_monsters=True, max_entity_cramming=0)
    S.extent = (-140, -140, 140, 140 + LDZ)
    for dz in (0, LDZ):
        S.fill(-8, GY - 1, dz - 8, 8, GY - 1, dz + 8, "stone")
        S.fill(-8, GY, dz - 8, 8, GY + 8, dz + 8, "air")
    S.bot("La", 0.5, GY, 0.5, gamemode="creative")
    S.bot("Lb", 0.5, GY, LDZ + 0.5, gamemode="creative")
    k = 0
    for t0 in LS:
        for region, (dz, r) in enumerate(((0, 128), (LDZ, 128), (LDZ / 2, 190))):
            for t in MONSTERS:
                p = S.summon("zombie", -6.5 + k % 14, 0, -9.5 - k // 14, PNOAI, label=f"lc{k}_{S.idx}")
                sel = "@e[type=%s,distance=..%d,nbt=!{NoAI:1b}]" % (t, r)
                S.cmd("execute positioned {x0} 64 {z0} positioned ~ ~ ~%s run execute store result entity %s AbsorptionAmount float 1 if entity %s" % (dz, U(p), sel), tick=t0)
                S.record(p, "AbsorptionAmount", mode="final", known=D1)
                k += 1


def net05_chunk_light_payloads(S):
    """NET-05 (chunk and light payloads): a structure over several chunk sections (a 17x17 stone floor, a 40-block palette column through 4 sections, water, lava, glass, leaves,
    torches, glowstone, a chest with items, a sign, a hopper, a furnace) is built before the bot joins; the bot is teleported 200 blocks away at tick 2 and back at tick
    12 so that both servers send the chunks around it again in their final state. `check_traces` decodes the last `level_chunk_with_light` of every chunk around the origin
    (`chunk_decode.py`) and compares the heightmaps, every block and biome cell of every section (global ids, so palette order and bit width do not count), the
    non-empty block and fluid counts, every block entity (type, position, and its client tag or the absence of one: the chest, hopper and furnace carry none), and the
    sky and block light masks and arrays (D255: only the light layers vanilla sends)."""
    S.rules(difficulty="peaceful", time=6000)
    S.extent = (-48, -48, 48, 48)
    S.fill(-16, -1, -16, 16, -1, 16, "stone")
    pal = ["stone", "dirt", "oak_planks", "glass", "gold_block", "iron_block", "sand", "gravel", "oak_log", "birch_log", "cobblestone", "bricks", "glowstone", "sea_lantern",
           "white_wool", "red_wool", "blue_wool", "obsidian", "netherrack", "end_stone", "purpur_block", "quartz_block", "prismarine", "terracotta", "coal_block", "lapis_block",
           "redstone_block", "emerald_block", "diamond_block", "bookshelf", "melon", "pumpkin", "hay_block", "slime_block", "honey_block", "tnt", "clay", "snow_block", "ice", "packed_ice"]
    for i, b in enumerate(pal):
        S.block(-14 + i % 20, 3 + i // 20 * 16, -14 + i // 20, b)
        S.block(-14 + i % 20, 40 + i // 20, -13, b)
    S.fill(-9, 0, -9, -3, 4, -3, "glass")         # a closed glass tank: flowing water would show the (timing dependent) spread step of the chunk resend
    S.fill(-8, 0, -8, -4, 3, -4, "water")
    S.fill(4, 0, 4, 6, 1, 6, "lava")
    S.fill(-2, 0, 6, 2, 5, 6, "glass")
    S.fill(6, 0, -6, 9, 4, -3, "oak_leaves[persistent=true]")
    S.block(0, 0, 0, "torch")
    S.block(2, 0, 0, "wall_torch[facing=east]")
    S.block(0, 12, 0, "glowstone")
    S.block(-3, 0, 3, 'chest[facing=north]{Items:[{Slot:0b,id:"minecraft:stone",count:3}]}')
    S.block(3, 0, 3, 'oak_sign[rotation=4]{front_text:{messages:[\'"abc"\',\'""\',\'""\',\'""\']}}')
    S.block(5, 0, 3, "hopper")
    S.block(7, 0, 3, "furnace[facing=north]")
    S.fill(-16, 5, 8, 16, 5, 16, "stone")     # a roof strip: shadowed sky light
    b = S.bot("Nc", 0.5, 0, 0.5, gamemode="creative")
    far = S.abs(200.5, 0, 0.5)
    home = S.abs(0.5, 0, 0.5)
    S.cmd("tp {bot:%s} %s %s %s" % (bn(S, b), far[0], far[1], far[2]), tick=2)
    S.cmd("tp {bot:%s} %s %s %s" % (bn(S, b), home[0], home[1], home[2]), tick=12)


SCENARIOS = [("entity05_noai_attacker_chase", entity05_noai_attacker_chase, 50), ("entity06g_local_cap_two_players", entity06g_local_cap_two_players, 3050),
             ("net05_chunk_light_payloads", net05_chunk_light_payloads, 40)]


def _counts(SD, s):
    tr = SD["trace"]
    out, k = {}, 0
    for t0 in LS:
        row = []
        for _region in range(3):
            tot = 0.0
            for _t in MONSTERS:
                v = tr.get(t0 + 1, {}).get((f"lc{k}_{s.idx}", "AbsorptionAmount"))
                try:
                    tot += float(L._num(v))
                except (TypeError, ValueError):
                    tot += float("nan")
                k += 1
            row.append(tot)
        out[t0] = row
    return out


def _chunks(SD, s):
    """{(cx, cz): decoded last chunk packet} of the scenario's bot, only the chunks within 2 chunks of the origin."""
    h = s.bots[0][0]
    out = {}
    for _m, name, _d, raw in SD["packets"].get(h.label, []):
        if name == "level_chunk_with_light" and isinstance(raw, str):
            c = CD.decode(bytes.fromhex(raw))
            if abs(c["x"] - (s.ox >> 4)) <= 1 and abs(c["z"] - (s.oz >> 4)) <= 1:
                out[(c["x"], c["z"])] = c
    return out


FIXTURE_SECTION = (L.Y0 - 1 + 64) // 16   # the first section holding the fixture (the world starts at y = -64)


def _light_of(c, key):
    """{light section index: array} of "sky" / "block": the arrays follow the set bits of the mask in order."""
    mask = c[key + "_mask"]
    bits = [i for i in range(mask.bit_length()) if (mask >> i) & 1]
    return dict(zip(bits, c[key]))


def _height(longs, column, bits=9):
    """The heightmap value of a column (z * 16 + x) in the packed long array (no entry spans two longs)."""
    per = 64 // bits
    return (longs[column // per] >> ((column % per) * bits)) & ((1 << bits) - 1)


def _chunk_diff(a, b, ox=0, oz=0):
    """Only the sections of the fixture and above: the natural terrain below is the world generator's rows (WORLD, BIOM) compared elsewhere."""
    out = []
    # the columns of the fixture (floor of +-16 blocks around the origin) inside this chunk: natural terrain elsewhere is not compared
    cols = [z * 16 + x for z in range(16) for x in range(16)
            if abs((a["x"] << 4) + x - ox) <= 16 and abs((a["z"] << 4) + z - oz) <= 16]
    if set(a["heightmaps"]) != set(b["heightmaps"]):
        out.append("heightmap kinds %s vs %s" % (sorted(a["heightmaps"]), sorted(b["heightmaps"])))
    for kind in sorted(set(a["heightmaps"]) & set(b["heightmaps"])):
        bad = [c for c in cols if _height(a["heightmaps"][kind], c) != _height(b["heightmaps"][kind], c)]
        if bad:
            out.append("heightmap %s: %d of %d fixture columns differ, first column %d vanilla %d pumpkin %d" % (
                kind, len(bad), len(cols), bad[0], _height(a["heightmaps"][kind], bad[0]), _height(b["heightmaps"][kind], bad[0])))
    if len(a["sections"]) != len(b["sections"]):
        out.append("section count %d vs %d" % (len(a["sections"]), len(b["sections"])))
    for i, (x, y) in enumerate(zip(a["sections"], b["sections"])):
        if i < FIXTURE_SECTION:
            continue
        for key in ("nonempty", "fluids"):
            if x[key] != y[key]:
                out.append("section %d %s count %d vs %d" % (i, key, x[key], y[key]))
        for key in ("blocks", "biomes"):
            bad = [j for j in range(len(x[key])) if x[key][j] != y[key][j]]
            if bad:
                j = bad[0]
                out.append("section %d %s: %d cells differ, first cell %d vanilla id %d pumpkin id %d" % (i, key, len(bad), j, x[key][j], y[key][j]))
    # every block entity of the fixture, also those without client data (chest, hopper, furnace: listed with no tag)
    ka = sorted((e for e in a["block_entities"] if e["y"] >= L.Y0 - 1), key=lambda e: (e["x"], e["y"], e["z"]))
    kb = sorted((e for e in b["block_entities"] if e["y"] >= L.Y0 - 1), key=lambda e: (e["x"], e["y"], e["z"]))
    if ka != kb:
        out.append("block entities vanilla %s pumpkin %s" % (ka, kb))
    for key in ("sky", "block"):
        la, lb = _light_of(a, key), _light_of(b, key)
        la = {i: v for i, v in la.items() if i > FIXTURE_SECTION}
        lb = {i: v for i, v in lb.items() if i > FIXTURE_SECTION}
        # D255: Pumpkin also sends the (uniform) layers above the content that vanilla does not keep, so only the layers vanilla has are compared
        if set(la) - set(lb):
            out.append("%s light sections only vanilla has: %s" % (key, sorted(set(la) - set(lb))))
        bad = [i for i in sorted(set(la) & set(lb)) if la[i] != lb[i]]
        if bad:
            out.append("%s light: arrays of the light sections %s differ" % (key, bad))
    return out


def check_traces(group, V, P):
    out = []
    for s in group:
        if "chunk_light" in s.name:
            cv, cp = _chunks(V, s), _chunks(P, s)
            print("    chunk packets around the origin: vanilla %d pumpkin %d" % (len(cv), len(cp)))
            if set(cv) != set(cp):
                out.append(f"{s.name}: chunks vanilla {sorted(set(cv) - set(cp))} / pumpkin {sorted(set(cp) - set(cv))} only")
            if not cv:
                out.append(f"{s.name}: no chunk packet decoded on vanilla")
            for k in sorted(set(cv) & set(cp)):
                for d in _chunk_diff(cv[k], cp[k], s.ox, s.oz):
                    out.append(f"{s.name} chunk {k}: {d}")
            continue
        if "local_cap" not in s.name:
            continue
        cv, cp = _counts(V, s), _counts(P, s)
        print("    tick: monsters near bot A / bot B / union (190 around the midpoint): vanilla | pumpkin")
        for t0 in LS:
            print(f"    {t0:5d}: {cv[t0]} | {cp[t0]}")
        for side, cc in (("vanilla", cv), ("pumpkin", cp)):
            for t0 in LS[1:]:
                a, b, u = cc[t0]
                if a > 78 or b > 78:
                    out.append(f"{s.name} tick {t0}: {side} local cap exceeded: {a:.0f} near A, {b:.0f} near B (cap 70 plus a pack)")
                if not 60 <= u <= 105:
                    out.append(f"{s.name} tick {t0}: {side} union {u:.0f}, expected the saturated global cap of about 95")
                if u < max(a, b):
                    out.append(f"{s.name} tick {t0}: {side} union {u:.0f} below a single neighbourhood")
        for t0 in LS[1:]:
            for i, nm in enumerate(("A", "B", "union")):
                a, b = cv[t0][i], cp[t0][i]
                if abs(a - b) > max(10.0, 0.35 * max(a, b)):
                    out.append(f"{s.name} tick {t0}: monsters near {nm} vanilla {a:.0f} vs pumpkin {b:.0f}")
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
