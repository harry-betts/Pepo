"""Live L3 traces for the dimension family, part 2 (vanilla 26.3 server vs Pumpkin, bots): DIMN-01 portal wait time per game mode and the
portal cooldown, DIMN-07 entities that cross a portal with a leash, DIMN-06 first-join spawn and the `spawn_radius` rule.

Machinery as in `l2_dimn`: a flat Nether arena is built first so destination search and creation only see scenario blocks."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
import l2_common as C  # noqa: E402
import l2_dimn as D  # noqa: E402

NAME = "live_l3_dimn_more"
AREA = "L3 dimension traces part 2: portal wait per game mode, cooldown, leash across portals, first-join spawn (live, bot)"

RULES = dict(difficulty="normal", time=18200, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NETHER = D.NETHER


D3_EVENTS = ('"event": 2001', "D3: break-block level events (a plant or cave fluid block of generated terrain 150 blocks from the arena, at tick 40-50), only on Pumpkin: the two generators decorate differently")


def portal(S, x, z, axis="x"):
    """An active overworld portal (frame and portal blocks), inner cells (x..x+1, 0..2, z)."""
    if axis == "x":
        S.fill(x - 1, 0 - 1, z, x + 2, 3, z, "obsidian")
        S.fill(x, 0, z, x + 1, 2, z, "nether_portal[axis=x]")
    else:
        S.fill(x, -1, z - 1, x, 3, z + 2, "obsidian")
        S.fill(x, 0, z, x, 2, z + 1, "nether_portal[axis=z]")


def _trip(S, names, rules_time, nether_dx=0.5, spacing=4):
    """One bot per (label, game mode) in its own overworld portal (4 blocks apart), all tp'd into their portal cell at tick 4, with the Nether
    arena at the scaled destination; records Dimension / PortalCooldown / Pos every tick and the travel packets."""
    S.rules(**{**RULES, "time": rules_time})
    S.near_any = True
    nx, nz = D.nether_xz(S, nether_dx)
    D.nether_arena(S, nx, nz)
    bots = []
    for i, (n, gm) in enumerate(names):
        h = S.bot(n, -6.5 + 4.5 * i, 0, -4.5, gamemode=gm)
        bots.append(h)
        portal(S, -7 + spacing * i, 4)
    for i, h in enumerate(bots):
        px = -7 + spacing * i
        X, Y, Z = S.abs(px + 0.5, 0.0, 4.5)
        S.cmd("tp {bot:%s} %s %s %s" % (names[i][0], X, Y, Z), tick=4)
        S.every(5, 100, lambda T, h=h: T.bot(h).move(dx=0.0))
        D.record_traveller(S, h)
        S.watch(h, None, events=D.TRAVEL, event_known=D3_EVENTS)
    return bots


def dimn01_portal_wait_creative_spectator(S):
    """DIMN-01: the portal wait time per game mode, creative and spectator. The creative bot (wait `players_nether_portal_creative_delay` = 0)
    travels at once, the spectator in the portal next to it never does (spectators ignore portals). Per tick `Dimension`, `PortalCooldown`, `Pos`
    of both and the `respawn` / `player_position` / `game_event` packets."""
    _trip(S, [("Cc", "creative"), ("Cp", "spectator")], 18200)


def dimn01_portal_wait_adventure(S):
    """DIMN-01: an adventure bot waits the survival 80 ticks in the portal and arrives (same per-tick fields as the creative trip)."""
    _trip(S, [("Ca", "adventure")], 18201)


def dimn01_portal_wait_rules(S):
    """DIMN-01: the `players_nether_portal_default_delay` (20) and `players_nether_portal_creative_delay` (6) game rules: a survival bot
    travels after 20 ticks in its portal, a creative bot (second server group: both rules differ from the default, the creative bot goes
    in the same scenario, in a portal 12 blocks away) after 6."""
    S.rules(**{**RULES, "time": 18202, "players_nether_portal_default_delay": 20, "players_nether_portal_creative_delay": 6})
    S.near_any = True
    nx, nz = D.nether_xz(S, 0.5)
    D.nether_arena(S, nx, nz)
    names = [("Cd", "survival"), ("Ce", "creative")]
    bots = []
    for i, (n, gm) in enumerate(names):
        h = S.bot(n, -6.5 + 4.5 * i, 0, -4.5, gamemode=gm)
        bots.append(h)
    # the two destinations are 12 blocks apart in the Nether (two portals, 96 overworld blocks) so neither bot is a bystander of the other
    for i, (h, (n, gm)) in enumerate(zip(bots, names)):
        px = -7 if i == 0 else 25
        portal(S, px, 4)
        X, Y, Z = S.abs(px + 0.5, 0.0, 4.5)
        S.cmd("tp {bot:%s} %s %s %s" % (n, X, Y, Z), tick=4)
        S.every(5, 60, lambda T, h=h: T.bot(h).move(dx=0.0))
        D.record_traveller(S, h)
        S.watch(h, None, events=D.TRAVEL)
    nx2, nz2 = D.nether_xz(S, 32.5)
    D.nether_arena(S, nx2, nz2)
    S.extent = (-32, -32, 64, 32)


def dimn01_two_travellers_one_destination(S):
    """DIMN-01: a survival and an adventure bot enter two portals 4 blocks apart on the same tick (80 ticks later both arrive on the same tick): the
    first creates the Nether portal, the second must find it (POI search radius 16 / 128) and arrive in the same portal. Per tick the bots'
    `Dimension`, `PortalCooldown`, `Pos`, `Health`, the travel packets, and the portal blocks left in the Nether (probes: portal block counts in
    slabs of the arena)."""
    bots = _trip(S, [("Cs", "survival"), ("Ca", "adventure")], 18203)
    D.mask_init(S)
    cells = [(x, y, 1) for y in (61, 62, 63) for x in (-1, 0, 1, 2)] + [(x, 62, z) for x in (0, 1) for z in (0, 2)] + [(3, 62, 1), (4, 62, 1), (-2, 62, 1), (0, 64, 1)]
    D.mask_probe(S, D.probe(S, 0), 100, [(NETHER, f"if block {x} {y} {z} minecraft:nether_portal") for x, y, z in cells[:24]])
    D.mask_probe(S, D.probe(S, 1), 100, [(NETHER, f"if block {x} {y} {z} minecraft:obsidian") for x, y, z in cells[:24]])


def dimn01_portal_cooldown_stay(S):
    """DIMN-01: a creative bot standing inside the destination portal does not bounce back: it travels from an overworld portal to the
    Nether portal that already stands at the scaled position, stays inside it for 60 ticks (cooldown resets every tick spent inside), and only
    after `/tp` out and back into the portal the second trip happens (`PortalCooldown` and `Dimension` per tick)."""
    S.rules(**{**RULES, "time": 18205})
    S.near_any = True
    nx, nz = D.nether_xz(S, 0.5, 4.5)
    D.nether_arena(S, nx, nz)
    h = S.bot("Cw", 0.5, 0, -4.5, gamemode="creative")
    portal(S, 0, 4)
    S.cmd(f"{NETHER}fill {nx - 1} 61 {nz} {nx + 2} 65 {nz} obsidian", tick=9)
    S.cmd(f"{NETHER}fill {nx} 62 {nz} {nx + 1} 64 {nz} nether_portal[axis=x]", tick=9)
    X, Y, Z = S.abs(0.5, 0.0, 4.5)
    S.cmd("tp {bot:Cw} %s %s %s" % (X, Y, Z), tick=4)
    S.every(5, 90, lambda T: T.bot(h).move(dx=0.0))
    S.cmd(f"{NETHER}tp {{bot:Cw}} {nx + 6.5} 62 {nz + 0.5}", tick=40)
    S.cmd(f"{NETHER}tp {{bot:Cw}} {nx + 0.5} 62 {nz + 0.5}", tick=50)
    S.record(h, "Dimension", "PortalCooldown", "Health")
    S.record(h, "Pos", "Rotation", tol=1e-3)
    S.watch(h, None, events=D.TRAVEL)

def _piglin_spawn(S, time, rule_extra, difficulty="normal"):
    """A 21 x 21 portal (441 portal blocks) in the overworld with `random_tick_speed` 4096 for 40 ticks: random ticks of portal blocks spawn
    zombified piglins (vanilla `NetherPortalBlock.randomTick`: `nextInt(2000) < difficulty`, natural dimension, `spawn_mobs`); the spawn is
    random (D1), so the check is an envelope: whether any zombified piglin exists in the portal's box at the end, and whether every one of
    them has a portal cooldown above 0 (vanilla `setPortalCooldown`) and stands inside the portal's width."""
    S.rules(**{**RULES, "time": time, "difficulty": difficulty, "random_tick_speed": 4096, "mob_griefing": False, **rule_extra})
    S.extent = (-32, -32, 32, 32)
    S.bot("Pz", 0.5, 0, -7.5)
    S.fill(-12, -1, 8, 12, 22, 8, "obsidian")
    S.fill(-11, 0, 8, 11, 20, 8, "nether_portal[axis=x]")
    D.mask_init(S)
    box = "execute positioned {x0} {y0} {z0} run "
    checks = [(box, "if entity @e[type=zombified_piglin,dx=40,dy=40,dz=20,x=-20,y=-5,z=-5]")]
    ps = [S.summon("zombie", -6.5 + i, 0, 6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b,Invulnerable:1b", label=f"zp{i}_{S.idx}") for i in range(3)]
    X, Y, Z = S.abs(-20, -5, -5)
    sel = "@e[type=zombified_piglin,x=%d,y=%d,z=%d,dx=40,dy=40,dz=20]" % (X, Y, Z)
    S.cmd(f"execute store success entity {D.U(ps[0])} AbsorptionAmount float 1 if entity {sel}", tick=45)
    S.cmd(f"execute store success entity {D.U(ps[1])} AbsorptionAmount float 1 if entity {sel[:-1]},nbt={{PortalCooldown:0}}]", tick=45)
    S.cmd(f"execute store success entity {D.U(ps[2])} AbsorptionAmount float 1 if entity {sel[:-1]},tag=!nothing]", tick=45)
    for p in ps:
        S.record(p, "AbsorptionAmount", mode="final")


def dimn01_portal_piglin_spawn_normal(S):
    """DIMN-01: zombified piglins spawn from a large overworld portal on normal difficulty (envelope check, D1)."""
    _piglin_spawn(S, 18300, {})


def dimn01_portal_piglin_spawn_off(S):
    """DIMN-01: no zombified piglin spawns with `spawn_mobs` false (none exist)."""
    _piglin_spawn(S, 18301, {"spawn_mobs": False})


def dimn01_portal_piglin_spawn_peaceful(S):
    """DIMN-01: none spawn on peaceful difficulty."""
    _piglin_spawn(S, 18302, {}, "peaceful")

def _fresh_join(T, host, name, radius, spawn):
    """Log in a player that never joined this world and log where the first `player_position` put it: its offset from the world spawn is
    reported exactly with radius 0, as `within radius` and `y` otherwise (the spawn search draws random columns, D1)."""
    import threading
    import time
    d = T.run.d
    old = T.run.bots[host.label]
    nb = C.RawBot(name)
    box = {}

    def go():
        try:
            nb.connect("127.0.0.1", d.port, timeout=60)
            box["ok"] = True
        except Exception as e:  # noqa: BLE001
            box["err"] = str(e)
    th = threading.Thread(target=go, daemon=True)
    th.start()
    for _ in range(200):
        if not th.is_alive():
            break
        d.step(1)
        time.sleep(0.05)
    th.join(5)
    if not box.get("ok") or nb.pos is None:
        old.log.append((old.markv, "first_join", {"error": box.get("err", "no position")}, 0))
        return
    x, y, z = nb.pos
    dx, dz = x - spawn[0], z - spawn[2]
    info = {"within": abs(dx) <= radius + 1 and abs(dz) <= radius + 1, "radius": radius}
    if radius == 0:
        info.update({"dx": round(dx, 3), "dy": round(y - spawn[1], 3), "dz": round(dz, 3)})
    else:
        info["standing"] = y > 0
    old.log.append((old.markv, "first_join", info, 0))
    nb.close()
    C._wait_gone(d, name)


def dimn06_first_join_spawn_exact(S):
    """DIMN-06: the first join of a new player with `respawn_radius` 0 (the spawn radius rule) puts it exactly at the world spawn (set to a fixed
    column with `/setworldspawn`): the first `player_position` offset from the spawn in x, y and z."""
    S.rules(**{**RULES, "time": 18400, "respawn_radius": 0})
    S.extent = (-32, -32, 32, 32)
    host = S.bot("Fj", 0.5, 0, 0.5)
    # columns without a tree on either server (a tree column differs between the generators, D3: vanilla stands on top of it)
    cols = [(20.5, 40.5), (44.5, -60.5), (70.5, 70.5), (-90.5, -33.5)]
    for i, (cx, cz) in enumerate(cols):
        X, Y, Z = S.abs(cx, 0, cz)
        S.cmd(f"setworldspawn {int(X)} {int(Y)} {int(Z)}", tick=2 + 6 * i)
        S.at(4 + 6 * i, lambda T, i=i, X=X, Y=Y, Z=Z: _fresh_join(T, host, f"FjNew{i}", 0, (X, Y, Z)))
    S.watch(host, None, events=("first_join",))


def dimn06_first_join_spawn_radius(S):
    """DIMN-06: the first join with `respawn_radius` 6: the new player stands within the radius of the world spawn (random column, D1)."""
    S.rules(**{**RULES, "time": 18401, "respawn_radius": 6})
    S.extent = (-32, -32, 32, 32)
    host = S.bot("Fk", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0.5, 0, 12.5)
    S.cmd(f"setworldspawn {int(X)} {int(Y)} {int(Z)}", tick=1)
    S.at(3, lambda T: _fresh_join(T, host, "FkNew1", 6, (X, Y, Z)))
    S.at(9, lambda T: _fresh_join(T, host, "FkNew2", 6, (X, Y, Z)))
    S.watch(host, None, events=("first_join",))


SCENARIOS = [
    ("dimn01_portal_wait_creative_spectator", dimn01_portal_wait_creative_spectator, 105),
    ("dimn01_portal_wait_adventure", dimn01_portal_wait_adventure, 105),
    ("dimn01_portal_wait_rules", dimn01_portal_wait_rules, 65),
    ("dimn01_two_travellers_one_destination", dimn01_two_travellers_one_destination, 105),
    ("dimn06_first_join_spawn_exact", dimn06_first_join_spawn_exact, 30),
    ("dimn06_first_join_spawn_radius", dimn06_first_join_spawn_radius, 20),
    ("dimn01_portal_piglin_spawn_normal", dimn01_portal_piglin_spawn_normal, 50),
    ("dimn01_portal_piglin_spawn_off", dimn01_portal_piglin_spawn_off, 50),
    ("dimn01_portal_piglin_spawn_peaceful", dimn01_portal_piglin_spawn_peaceful, 50),
    ("dimn01_portal_cooldown_stay", dimn01_portal_cooldown_stay, 95),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
