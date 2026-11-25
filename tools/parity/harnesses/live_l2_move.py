"""Live L2 player-movement / food traces (PLAYER-03, MOVE-01, MOVE-04, MOVE-05): full per-tick comparison of what the
server does to a bot. Bots do no physics: where movement matters the scenario sends one client position per tick
(`Bot.move`), so the compared quantity is the server's reaction (health, food, saturation, exhaustion, pose metadata,
position corrections). Day, normal difficulty. `tools/parity/live_lib.py`, METHODS.md "Writing a live scenario";
`LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>` as for live_trace."""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
import live_lib as L  # noqa: E402
from proto import W  # noqa: E402

def U(h):
    return L.hyphen(h.uuid)


NAME = "live_l2_move"
AREA = "L2 player food/regeneration/starvation, swim and jump exhaustion, poses (swim, glide), surface walking (live, bot)"

RULES = dict(difficulty="normal", time=6000, natural_health_regeneration=True)
START_FALL_FLYING = 6     # ServerboundPlayerCommandPacket.Action ordinal (1/2 = start/stop sprinting, see Bot.sprint)


def player03_natural_regen_starvation(S):
    """PLAYER-03: natural regeneration and starvation of a standing bot at normal difficulty. 8 damage, then fast
    regeneration at food 20 with saturation; a 1 s Hunger 255 burns the saturation and a little food (food about 18:
    slow 80 tick regeneration); a 6 s Hunger 255 drives food to 0 (starvation damage every 80 ticks, normal difficulty
    stops at 1 health). Health, food, saturation and exhaustion compared every tick (NBT and client packets). Hunger and
    exhaustion are deterministic (no random draw)."""
    S.rules(**RULES)
    bot = S.bot("Rg", 0.5, 0, 0.5)
    S.cmd("damage {bot:Rg} 8 minecraft:generic", tick=1)
    S.cmd("effect give {bot:Rg} minecraft:hunger 1 255 true", tick=30)
    S.cmd("effect give {bot:Rg} minecraft:hunger 6 255 true", tick=120)
    S.record(bot, "Health", "foodLevel", "foodSaturationLevel")
    S.record(bot, "foodExhaustionLevel", tol=1e-4)
    S.watch(bot, None, "health", "food", "saturation")


def player03_exhaustion_actions(S):
    """PLAYER-03: exhaustion of player actions, every tick. A survival bot with an efficiency V diamond pickaxe attacks a 100 HP NoAI
    zombie (0.1 per attack), is hurt by `/damage` of the `mob_attack` type by the zombie (0.1), of `generic` (0.0) and `in_fire`
    (0.1), breaks a stone block (0.005 per broken block) and a dirt block, then a hunger effect adds its per-tick exhaustion
    (0.005 * (amplifier + 1)). Exhaustion, food, saturation and Health from the NBT and the client's packets."""
    S.rules(**RULES)
    bot = S.bot("Ex", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:100f,Rotation:[180f,0f],NoGravity:1b")
    S.block(2, 0, 0, "stone")
    S.block(3, 0, 0, "dirt")
    S.cmd("item replace entity {bot:Ex} hotbar.0 with diamond_pickaxe[enchantments={efficiency:5}]", tick=1)
    S.at(3, lambda T: T.bot(bot).hotbar(0))
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(z)), T.bot(bot).attack(T.eid(z))))
    S.cmd("damage {bot:Ex} 1 minecraft:mob_attack by %s" % U(z), tick=9)
    S.cmd("damage {bot:Ex} 1 minecraft:generic", tick=12)
    S.cmd("damage {bot:Ex} 1 minecraft:in_fire", tick=15)
    X, Y, Z = S.abs(2, 0, 0)
    S.at(18, lambda T: (T.bot(bot).dig(X, Y, Z, status=0), T.bot(bot).dig(X, Y, Z, status=2)))
    X2, Y2, Z2 = S.abs(3, 0, 0)
    S.at(21, lambda T: (T.bot(bot).dig(X2, Y2, Z2, status=0), T.bot(bot).dig(X2, Y2, Z2, status=2)))
    S.cmd("effect give {bot:Ex} minecraft:hunger 1 1 true", tick=24)
    S.record(bot, "foodExhaustionLevel", tol=1e-4)
    S.record(bot, "Health", "foodLevel", "foodSaturationLevel", tol=1e-4)
    S.watch(bot, None, "health", "food", "saturation", tol=1e-4)


def _jump_arc(boost_level):
    """Offsets above the take-off height per tick of a vanilla jump with Jump Boost `boost_level` (0 = none): vy0 =
    0.42 + 0.1 * level, then y += vy; vy = (vy - 0.08) * 0.98, until back at or below the ground."""
    vy, y, out = 0.42 + 0.1 * boost_level, 0.0, []
    while True:
        y += vy
        vy = (vy - 0.08) * 0.98
        if y <= 0.0:
            out.append(0.0)
            return out
        out.append(y)


def move05_swim_jumpboost_hunger(S):
    """MOVE-05, PLAYER-03: exhaustion from movement. A bot with Jump Boost II sprints on the floor (0.1 exhaustion per metre),
    sprint-jumps twice (0.2 each, the server detects the jump from the client's airborne position packet), walks into a
    5x7 pool (4 deep, surface at floor level), sprint-swims at the surface (horizontal distance only) and then fully
    submerged (full 3D distance, 0.01 per cm), then climbs out. Food, saturation, exhaustion (NBT and client) and Pos
    are compared every tick; the circle swim is only a client path, the server may correct positions (Pos compared)."""
    S.rules(**RULES)
    S.fill(2, -5, -4, 8, -1, 4, "stone")                  # solid box under and around the pool, then the water
    S.fill(3, -4, -3, 7, -1, 3, "water")
    bot = S.bot("Sw", -6.5, 0, 0.5, yaw=-90)
    S.cmd("effect give {bot:Sw} minecraft:jump_boost 60 1 true", tick=1)
    S.cmd("effect give {bot:Sw} minecraft:saturation 1 0 true", tick=1)
    arc = _jump_arc(2)

    def start(T):
        b = T.bot(bot)
        b.forward_input(True)
        b.sprint(True)

    def run_floor(T):               # ticks 3..22: sprint along +x at 0.28 per tick
        b = T.bot(bot)
        X, Y, Z = S.abs(-6.5 + 0.28 * (T.tick - 2), 0.0, 0.5)
        b.move(x=X, y=Y, z=Z)

    def jump(first):
        def fn(T):
            b = T.bot(bot)
            i = T.tick - first
            if i == 0:
                b.jump_input(True)
            if i == 1:
                b.jump_input(False)
            h = arc[min(i, len(arc) - 1)]
            _, Y, Z = S.abs(0, h, 0.5)
            b.move(x=b.pos[0] + 0.28, y=Y, z=Z, on_ground=(h == 0.0))
        return fn

    def enter_pool(T):              # ticks 31..40: x 0.0 -> 3.6 approx, sinking to the surface swim height
        b = T.bot(bot)
        k = T.tick - J
        x = b.pos[0] + 0.28
        y = max(-0.6, -0.06 * k)
        _, Y, Z = S.abs(0, y, 0.5)
        b.move(x=x, y=Y, z=Z, on_ground=False)

    def swim_surface(T):            # ticks 41..80: circle of radius 1.5 around (5.5, 0.5) at the surface
        b = T.bot(bot)
        a = 0.12 * (T.tick - J - 10)
        X, Y, Z = S.abs(5.5 - 1.5 * math.cos(a), -0.6, 0.5 + 1.5 * math.sin(a))
        b.move(x=X, y=Y, z=Z, on_ground=False)

    def swim_deep(T):               # ticks 81..120: same circle fully submerged (eyes under water), descending then level
        b = T.bot(bot)
        a = 0.12 * (T.tick - J - 50)
        y = max(-2.5, -0.6 - 0.1 * (T.tick - J - 50))
        X, Y, Z = S.abs(5.5 - 1.5 * math.cos(a), y, 0.5 + 1.5 * math.sin(a))
        b.move(x=X, y=Y, z=Z, on_ground=False)

    def climb_out(T):               # ticks 121..130: rise to the surface and back onto the floor
        b = T.bot(bot)
        x, y, z = b.pos
        y = min(0.0, y + 0.3)
        b.move(x=x - 0.28, y=y, z=z, on_ground=False)

    # the jump is ~17 ticks of +0.28 x each, the floor run 20 ticks: the pool edge (x 2.5) is crossed after the jump,
    # so the timeline is shifted by the arc length; ticks: floor 3..22, jump 23..J, pool entry, surface, deep, out
    J = 22 + len(arc)
    S.at(2, start)
    S.every(3, 22, run_floor)
    S.every(23, J, jump(23))
    S.every(J + 1, J + 10, enter_pool)
    S.every(J + 11, J + 50, swim_surface)
    S.every(J + 51, J + 90, swim_deep)
    S.every(J + 91, J + 100, climb_out)
    S.record(bot, "foodLevel", "foodSaturationLevel", "Health")
    S.record(bot, "foodExhaustionLevel", tol=1e-4, window=(0, 99),
             reason="first submerged-swim tick: vanilla counts the horizontal distance one more packet (eye-in-fluid state lag), 3 cm")
    S.record(bot, "foodExhaustionLevel", tol=4e-4, window=(100, 150), known="D62: one submerged-swim move counted 3D one packet early")
    S.record(bot, "Pos", tol=1e-3)
    S.watch(bot, None, "food", "saturation", "health")
    S.watch(bot, None, "pos", tol=1e-3, mode="final")
    S.watch(bot, None, "effects.jump_boost", mode="seq")
    S.watch(bot, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID")


def move04_poses_swim_glide(S):
    """MOVE-04: poses. Bot A sprints along a floor and into a pool (5x7, 4 deep) and sprint-swims: STANDING, then
    SWIMMING (pose metadata, shared flags with the sprinting/swimming bits, eye height follows the pose) and back to
    STANDING after the stop. Bot B (elytra) is placed 12 blocks up, sends airborne positions and START_FALL_FLYING:
    FALL_FLYING pose, then lands (the server stops gliding on the ground). Pose and flags are compared every tick as
    the bots see themselves (`watch(bot, None, ...)`) and as a second observer sees the other bot (a third bot)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(2, -5, -4, 8, -1, 4, "stone")
    S.fill(3, -4, -3, 7, -1, 3, "water")
    a = S.bot("Pa", -6.5, 0, 0.5, yaw=-90)
    b = S.bot("Pb", -6.5, 0, -5.5, yaw=-90)
    o = S.bot("Po", -7.5, 0, -2.5, yaw=-90)               # observer
    S.cmd("item replace entity {bot:Pb} armor.chest with elytra", tick=1)
    tx, ty, tz = S.abs(-6.5, 20, -5.5)
    S.cmd(f"tp {{bot:Pb}} {tx} {ty} {tz} -90 0", tick=30)  # console tp is absolute

    def a_start(T):
        T.bot(a).forward_input(True)
        T.bot(a).sprint(True)

    def a_run(T):                  # ticks 3..24: sprint to the pool edge and in (x -6.5 .. +3.3, sinking from tick 18)
        c = T.bot(a)
        k = T.tick - 2
        y = 0.0 if T.tick < 18 else max(-0.9, -0.1 * (T.tick - 17))
        X, Y, Z = S.abs(-6.5 + 0.45 * k, y, 0.5)
        c.move(x=X, y=Y, z=Z, on_ground=(y == 0.0))

    def a_swim(T):                 # ticks 25..70: sprint-swim at the surface in a circle
        c = T.bot(a)
        t = 0.12 * (T.tick - 24)
        X, Y, Z = S.abs(5.5 - 1.5 * math.cos(t), -0.7, 0.5 + 1.5 * math.sin(t))
        c.move(x=X, y=Y, z=Z, on_ground=False)

    def a_stop(T):
        T.bot(a).sprint(False)
        T.bot(a).forward_input(False)

    def b_glide(T):
        c = T.bot(b)
        if T.tick == 33:
            c.send("player_command", W().varint(c.entity_id).varint(START_FALL_FLYING).varint(0).bytes())
        x, y, z = c.pos
        c.move(x=x + 0.6, y=y - 0.25, z=z, on_ground=False)

    S.at(2, a_start)
    S.every(3, 24, a_run)
    S.every(25, 70, a_swim)
    S.at(71, a_stop)
    S.every(72, 80, lambda T: T.bot(a).move(x=T.bot(a).pos[0], y=min(0.0, T.bot(a).pos[1] + 0.3), z=T.bot(a).pos[2], on_ground=False))
    def b_place(T):                # the client position is set by hand (do not rely on the teleport packet being folded)
        T.bot(b).pos = (tx, ty, tz)

    S.at(30, b_place)
    S.every(31, 32, lambda T: T.bot(b).move(x=T.bot(b).pos[0], y=T.bot(b).pos[1] - 0.1, z=T.bot(b).pos[2], on_ground=False))
    S.every(33, 70, b_glide)
    S.record(a, "Pos", tol=1e-3)
    S.record(b, "Pos", tol=1e-3)
    S.watch(a, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "health", "food", "saturation")
    S.watch(b, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "health")
    # the observer's first sighting of a bot: Pumpkin sends the join-time spawn position at tick 0, vanilla shows the
    # first position at the first tracker update (tick 3 / 30), so the windows start there
    S.watch(o, a, "meta.DATA_POSE", tol=1e-3)
    S.watch(o, a, "meta.DATA_SHARED_FLAGS_ID", known="D61: sprint flag reaches observers one tick early", window=(1, 90))
    S.watch(o, a, "pos", tol=1e-3, window=(3, 90))
    S.watch(o, b, "meta.DATA_POSE", known="D61: fall-flying pose reaches observers one tick late", window=(1, 90))
    S.watch(o, b, "meta.DATA_SHARED_FLAGS_ID", "pos", tol=1e-3, window=(30, 90))


def move04_spin_attack(S):
    """MOVE-04: the spin attack pose (riptide). An observer joins first, then a bot standing in water with a riptide II trident uses the item and
    releases it after 15 ticks: the server launches it (spin attack flag in the living-entity flags and the SPIN_ATTACK pose for 20 ticks, a velocity
    packet to the bot, the trident loses one durability, a riptide sound) and the spin hits a NoAI zombie standing in front of it. The pose and the
    flags depend on the spin ending at the zombie hit (D2); the parts that depend on the player's own movement (the bot's position and
    motion, the spin hit on the zombie and the trident's second durability point) are client driven on Pumpkin (D2: vanilla's server moves the bot
    itself and hits in the release tick, the headless bot sends no positions) and carry that marker."""
    S.rules(**RULES)
    S.fill(-1, 0, -1, 1, 0, 1, "water")
    o = S.bot("Ro", -5.5, 0, 0.5, yaw=-90)
    a = S.bot("Rp", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 2.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b,Health:100f,Rotation:[180f,0f]", tick=1)
    S.cmd('item replace entity {bot:Rp} hotbar.0 with trident[enchantments={riptide:2}]', tick=1)
    S.at(3, lambda T: T.bot(a).hotbar(0))
    S.at(5, lambda T: T.bot(a).use_item())
    S.at(20, lambda T: T.bot(a).release_use())
    K = ("D2: client-authoritative movement: vanilla's server moves the bot itself through the spin and hits the zombie in the release tick (health 12.128), "
         "Pumpkin's player movement is client driven and the headless bot sends no positions")
    S.record(a, "Pos", "equipment", tol=1e-3, known=K)
    S.record(z, "Health", "Pos", "Motion", tol=1e-3, known=K)
    K2 = ("D2: vanilla's spin attack ends in the release tick when it hits the zombie (`checkAutoSpinAttack` clears `autoSpinAttackTicks`), so its flags and pose never "
          "show the 20 tick spin; Pumpkin does not move the bot server side and keeps the 20 ticks (see `move04_spin_attack_free` for the unobstructed spin, exact)")
    S.watch(a, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "meta.DATA_LIVING_ENTITY_FLAGS", "health", known=K2)
    S.watch(a, None, "motion", known=K)
    S.watch(o, a, "meta.DATA_POSE", "meta.DATA_LIVING_ENTITY_FLAGS", "meta.DATA_SHARED_FLAGS_ID", tol=1e-3, known=K2)
    S.watch(o, z, "pos", "motion", "health", tol=1e-3, known=K)


def move04_spin_attack_free(S):
    """MOVE-04: the unobstructed spin attack. An observer joins first, then a bot in water with a riptide II trident releases it after 15 ticks with nothing
    in the way: the spin attack flag (living flags 4) and the SPIN_ATTACK pose for 20 ticks, the trident's durability, the bot's own and the
    observer's view every tick. The bot's own movement is client driven (D2), only its position and motion carry that marker."""
    S.rules(**RULES)
    S.fill(-1, 0, -1, 1, 0, 1, "water")
    o = S.bot("Fo", -5.5, 0, 0.5, yaw=-90)
    a = S.bot("Fp", 0.5, 0, 0.5, yaw=0)
    S.cmd('item replace entity {bot:Fp} hotbar.0 with trident[enchantments={riptide:2}]', tick=1)
    S.at(3, lambda T: T.bot(a).hotbar(0))
    S.at(5, lambda T: T.bot(a).use_item())
    S.at(20, lambda T: T.bot(a).release_use())
    K = "D2: client-authoritative movement: vanilla's server moves the bot itself through the spin, Pumpkin's player movement is client driven"
    S.record(a, "Pos", tol=1e-3, known=K)
    S.record(a, "equipment", tol=1e-3)
    S.watch(a, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "meta.DATA_LIVING_ENTITY_FLAGS", "health")
    S.watch(a, None, "motion", known=K)
    S.watch(o, a, "meta.DATA_POSE", "meta.DATA_LIVING_ENTITY_FLAGS", "meta.DATA_SHARED_FLAGS_ID", tol=1e-3)


FLOORS = ("ice", "soul_sand", "honey_block", "slime_block", "cobweb")


def move01_friction_surfaces(S):
    """MOVE-01: a bot per lane walks 20 ticks at a fixed client speed of 0.2 per tick along +x over ice, soul sand, honey
    block, slime block, and through a 2-high cobweb corridor (stone floor). The client does the physics, so the server's
    own reaction is compared: Pos/OnGround of every lane bot every tick, plus the positions another bot (the follower
    at the lane start) is sent for each of them (including corrections the server broadcasts)."""
    S.rules(**RULES)
    watcher = S.bot("Fw", -7.5, 0, -7.5, yaw=-90)
    bots = []
    for i, fl in enumerate(FLOORS):
        z = -4 + 3 * i
        if fl == "cobweb":
            S.fill(-7, -1, z, 7, -1, z, "stone")
            S.fill(-3, 0, z, 3, 1, z, "cobweb")
        else:
            S.fill(-7, -1, z, 7, -1, z, fl)
        bots.append((S.bot(f"L{i}", -6.5, 0, z + 0.5, yaw=-90), z))

    def start(T):
        for h, _ in bots:
            T.bot(h).forward_input(True)

    def walk(T):
        for h, z in bots:
            X, Y, Z = S.abs(-6.5 + 0.2 * (T.tick - 2), 0.0, z + 0.5)
            T.bot(h).move(x=X, y=Y, z=Z, on_ground=True)

    S.at(2, start)
    S.every(3, 22, walk)
    S.at(23, lambda T: [T.bot(h).forward_input(False) for h, _ in bots])
    for i, (h, _) in enumerate(bots):
        S.record(h, "Pos", tol=1e-3)
        if FLOORS[i] == "soul_sand":
            # the bot claims y=0 on the 14/16 high soul sand (0.125 above it): vanilla's own server-side tick drops it
            # and toggles OnGround every tick; Pumpkin takes the client's onGround (client-authoritative movement)
            S.record(h, "OnGround", known="D63: client-authoritative onGround (floating over soul sand)")
        else:
            S.record(h, "OnGround")
        S.watch(watcher, h, "pos", tol=1e-3)
        S.watch(h, None, "pos", tol=1e-3, mode="final")


SCENARIOS = [
    ("player03_natural_regen_starvation", player03_natural_regen_starvation, 300),
    ("player03_exhaustion_actions", player03_exhaustion_actions, 50),
    ("move05_swim_jumpboost_hunger", move05_swim_jumpboost_hunger, 150),
    ("move04_poses_swim_glide", move04_poses_swim_glide, 90),
    ("move04_spin_attack", move04_spin_attack, 60),
    ("move04_spin_attack_free", move04_spin_attack_free, 60),
    ("move01_friction_surfaces", move01_friction_surfaces, 30),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
