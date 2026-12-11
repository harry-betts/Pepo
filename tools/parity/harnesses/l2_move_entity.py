"""Live L2 traces for the MOVE and ENTITY families (vanilla 26.3 server vs Pumpkin, bots). Pass B: every scenario compares
the whole trace, tick by tick, of what the server does to NoAI mobs, vehicles, items and bots: NBT (`Pos`, `Motion`,
`OnGround`, `fall_distance`, `Fire`, `Air`, `Health`, ...), the client-visible state the bots fold from the packets
(entity tracking, metadata, passengers) and the per-tick packet multisets (`set_passengers`, `entity_event`,
`damage_event`, `player_position`, ...). NoAI mobs keep `travel`, so their physics are deterministic; where vanilla draws
from `Entity.random` (item drop velocity, rocket lifetime, AI acquisition) the scenario says so and compares sequences,
`present` flags with a shift, or final values. Written without being run: the coordinator debugs. Machinery:
`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`,
`LIVE_DUMP=<file>`.

Scenario docstring heads name every row the scenario covers (`tools/parity/raise_l2.py` maps head -> rows)."""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
import live_lib as L  # noqa: E402
from proto import W  # noqa: E402

NAME = "l2_move_entity"
AREA = "L2 movement physics, vehicles, items, xp orbs, falls and entity tracking/damage/breeding (live, bot)"

RULES = dict(difficulty="normal", time=6000)
P = "PersistenceRequired:1b"
NOAI = P + ",NoAI:1b,Silent:1b,Rotation:[0f,0f]"
HELM = ',equipment:{head:{id:"minecraft:stone",count:1}}'      # no random sun burn at noon
BIG = NOAI + HELM + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'
ITEM = 'Item:{id:"minecraft:%s",count:1},PickupDelay:32767s'
TOL = 1e-6
START_FALL_FLYING = 6


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bn(S, bot), slot, item), tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def away(S, label="Aw", x=-7.5, z=-7.5, mode="survival"):
    """A bot that only keeps the scenario's chunks loaded and sees the entities."""
    return S.bot(label, x, 0, z, gamemode=mode)


def trace(S, h, *extra, tol=TOL):
    """Full per-tick physics trace of an entity."""
    S.record(h, "Pos", "Motion", "OnGround", *extra, tol=tol)


def jump_arc(vy0=0.42):
    vy, y, out = vy0, 0.0, []
    while True:
        y += vy
        vy = (vy - 0.08) * 0.98
        if y <= 0.0:
            out.append(0.0)
            return out
        out.append(y)


def fall_path(h0):
    """Player free-fall heights (offsets from the start, negative) per tick, client physics: vy = (vy - 0.08) * 0.98."""
    y, vy, out = 0.0, 0.0, []
    while y > -h0:
        vy = (vy - 0.08) * 0.98
        y += vy
        out.append(max(y, -h0))
    return out


# ================================================================================================ MOVE-01 / MOVE-15
def move01_fluids_columns_effects(S):
    """MOVE-01/MOVE-15/ENTITY-02: per tick Pos, Motion, OnGround, fall_distance, Air, Fire of NoAI pigs in: a stone floor
    channel of flowing water (push by the current), a 1x1 bubble column above soul sand (upwards drag) and above magma
    (downwards drag), a deep still-water pool (sinking, Air), lava, a levitation 30 ticks pig, a slow falling pig dropped
    from 12 blocks, a pig dropped onto a cobweb and into powder snow."""
    S.rules(**RULES)
    away(S)
    # flowing water: source at the west end of a 1-wide, walled channel on the floor
    S.fill(-7, 0, -6, 7, 1, -6, "stone")
    S.fill(-7, 0, -4, 7, 1, -4, "stone")
    S.block(-6, 0, -5, "water")
    flow = S.summon("pig", -3.5, 0, -4.5, NOAI, tick=1)
    # bubble columns: 1x1 shafts, floor block at the bottom, 6 high, filled with water
    cols = {}
    for name, floor_block, x in (("up", "soul_sand", -3), ("down", "magma_block", 0)):
        S.fill(x - 1, -1, 0, x + 1, 7, 2, "stone")
        S.fill(x, 0, 1, x, 6, 1, "water")
        S.block(x, -1, 1, floor_block)
        cols[name] = S.summon("pig", x + 0.5, 3, 1.5, NOAI, tick=3)
    # deep pool and lava pool
    S.fill(3, -5, 0, 6, -5, 3, "stone")
    S.fill(-1, -5, 5, 2, -5, 8, "stone")
    S.fill(3, -4, 0, 6, -1, 3, "water")
    S.fill(-1, -4, 5, 2, -1, 8, "lava")
    pool = S.summon("pig", 4.5, 5, 1.5, NOAI, tick=1)
    lava = S.summon("pig", 0.5, 3, 6.5, NOAI, tick=1)
    lev = S.summon("pig", 5.5, 0, 6.5, NOAI + ',active_effects:[{id:"minecraft:levitation",amplifier:1b,duration:30,show_particles:0b}]', tick=1)
    slow = S.summon("pig", -5.5, 12, 6.5, NOAI + ',active_effects:[{id:"minecraft:slow_falling",amplifier:0b,duration:200,show_particles:0b}]', tick=1)
    S.block(-6, 2, 9, "cobweb")
    S.block(-6, 1, 9, "cobweb")
    web = S.summon("pig", -5.5, 5, 9.5, NOAI, tick=1)
    S.block(-1, 0, 9, "powder_snow")
    S.block(-1, 1, 9, "powder_snow")
    snow = S.summon("pig", -0.5, 5, 9.5, NOAI, tick=1)
    for h in (flow, cols["up"], cols["down"], pool, lava, lev, slow, web, snow):
        trace(S, h, "fall_distance", "Air")
    S.record(lava, "Fire", "Health", tol=0.0)
    S.watch(S.bots[0][0], pool, "pos", tol=1e-3)
    S.watch(S.bots[0][0], flow, "pos", "motion", tol=1e-3)


# ================================================================================================ MOVE-02
def move02_steps_collision_push(S):
    """MOVE-02/ENTITY-02: collision resolution and stepping, full per-tick trace. NoAI pigs shoved along +x (Motion 0.5)
    into: a bottom slab (steps up, step height 0.6), a full block (blocks), a bottom stair (steps), a carpet, 3-layer snow,
    a fence (blocks, 1.5 high), a closed bottom trapdoor, a closed door and a cobweb; two overlapping NoAI pigs and a
    baby zombie overlapping a pig (entity-entity pushing)."""
    S.rules(**RULES)
    away(S)
    obst = ("stone_slab[type=bottom]", "stone", "oak_stairs[facing=east,half=bottom]", "white_carpet", "snow[layers=3]",
            "oak_fence", "oak_trapdoor[half=bottom,open=false,facing=north]", None, "cobweb")
    for i, o in enumerate(obst):
        z = -5 + 2 * i
        S.fill(-4, -1, z, 4, -1, z, "stone")
        if o is None:
            S.block(0, 0, z, "oak_door[facing=east,half=lower,hinge=left,open=false]")
            S.block(0, 1, z, "oak_door[facing=east,half=upper,hinge=left,open=false]")
        else:
            S.block(0, 0, z, o)
        p = S.summon("pig", -1.0, 0, z + 0.5, NOAI + ",Motion:[0.5d,0.0d,0.0d]", tick=1)
        trace(S, p)
    a = S.summon("pig", 3.5, 0, 14.5, NOAI)
    b = S.summon("pig", 3.9, 0, 14.5, NOAI)
    z = S.summon("zombie", -2.5, 0, 14.5, NOAI + HELM + ",IsBaby:1b")
    c = S.summon("pig", -2.3, 0, 14.5, NOAI)
    for h in (a, b, z, c):
        trace(S, h)


# ================================================================================================ MOVE-03
def move03_validation(S):
    """MOVE-03/PLAYER-02: server-side movement validation, every tick. Bot A walks 0.2 per tick into a stone wall and keeps
    reporting positions inside it ("moved wrongly": reset by a teleport); bot B walks, then reports a 14-block jump in
    one tick ("moved too quickly", teleport back) and walks on after the teleport confirm; bot C (creative, flying) moves
    1.0 per tick (accepted); bot D (survival) reports 0.5 upwards per tick in mid-air on_ground=false (accepted, no kick
    inside 80 ticks). Pos, OnGround, health (NBT) and the `player_position` packets (teleport id, pos) compared."""
    S.rules(**RULES)
    S.extent = (-48, -32, 48, 32)
    a = S.bot("Va", -6.5, 0, -6.5, yaw=-90)
    b = S.bot("Vb", -6.5, 0, -3.5, yaw=-90)
    c = S.bot("Vc", -6.5, 0, -0.5, yaw=-90, gamemode="creative")
    d = S.bot("Vd", -6.5, 0, 2.5, yaw=-90)
    S.fill(-3, 0, -7, -3, 2, -6, "stone")
    S.at(3, lambda T: T.bot(c).send("player_abilities", bytes([2])))       # flying on (creative may fly)

    def walk(h, z, t0, t1, speed=0.2):
        def f(T):
            X, Y, Z = S.abs(-6.5 + speed * (T.tick - t0 + 1), 0.0, z)
            T.bot(h).move(x=X, y=Y, z=Z, on_ground=True)
        S.every(t0, t1, f)

    # vanilla handles packets in its idle (frozen) ticks too: a teleport reply can arrive between the wall bot's walk packet and
    # its tick end and is kicked as a second position packet (tick 20, a timing race of the oracle); Pumpkin only handles packets
    # in ticks. The walk stops before that so the "moved wrongly" teleports are compared without the race.
    walk(a, -6.5, 3, 16)
    walk(b, -3.5, 3, 8)
    X, Y, Z = S.abs(-6.5 + 0.2 * 6, 0.0, -3.5)
    S.at(10, lambda T: T.bot(b).move(x=X + 14.0, y=Y, z=Z, on_ground=True))
    S.every(12, 22, lambda T: T.bot(b).move(x=T.bot(b).pos[0] + 0.2, y=T.bot(b).pos[1], z=T.bot(b).pos[2], on_ground=True))

    def fly(T):
        T.bot(c).move(x=T.bot(c).pos[0] + 1.0, y=T.bot(c).pos[1] + 0.1, z=T.bot(c).pos[2], on_ground=False)
    S.every(5, 20, fly)

    def up(T):
        T.bot(d).move(x=T.bot(d).pos[0], y=T.bot(d).pos[1] + 0.5, z=T.bot(d).pos[2], on_ground=False)
    S.every(5, 20, up)
    for h in (a, b, c, d):
        S.record(h, "Pos", "Health", tol=1e-3)
        S.record(h, "OnGround", tol=1e-3,
                 known="D59: one tick of the post-teleport phase of bot B (tick 14): vanilla handles the bot's packets in its idle frozen passes, so the confirm/walk packet order around the rejected jump differs from Pumpkin's in-tick handling (same race as the wall bot)" if h is b else "")
        S.watch(h, None, events=("player_position",))


# ================================================================================================ MOVE-04
def move04_sleep_dying_poses(S):
    """MOVE-04/PLAYER-07: pose metadata and shared flags every tick as the bot and an observer see them while the bot
    goes to bed at night (SLEEPING, bed position, rotation), is woken by `time set day` (STANDING) and is killed
    (DYING). Pos, Health and DeathTime of the bot (NBT) every tick."""
    S.rules(difficulty="normal", time=14000)
    bot = S.bot("Sl", 0.5, 0, 0.5, yaw=0)
    obs = S.bot("So", 3.5, 0, 0.5, yaw=90)
    S.block(1, 0, 2, "red_bed[facing=south,part=foot]")
    S.block(1, 0, 3, "red_bed[facing=south,part=head]")
    X, Y, Z = S.abs(1, 0, 3)
    S.at(4, lambda T: T.bot(bot).use_item_on(X, Y, Z, 1))
    S.cmd("time set day", tick=20)
    S.cmd("kill {bot:Sl}", tick=30)
    S.record(bot, "Pos", "Health", "DeathTime", tol=1e-4)
    S.watch(bot, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "meta.SLEEPING_POS_ID", "health",
            events=("player_position", "game_event", "player_combat_kill"), event_shift=1,
            event_ignore=("teleport",),
            event_known=("200.6875", "D60: vanilla 26.3 sends the sleep `player_position` twice in the tick the bot goes to bed in "
                         "some runs and once in others (same as l2_dimn dimn05_bed_sets_spawn; the trigger of the second is not "
                         "identified); the teleport ids are ignored because that second teleport shifts every later id"))
    S.watch(obs, bot, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "pos", tol=1e-3, events=("entity_event", "animate"),
            known="D58: vanilla's headless observer never sees the earlier-joined bot (no entity data at all, KNOWN_ISSUES effx04): only Pumpkin's view exists")


# ================================================================================================ MOVE-06
def move06_elytra_rocket_durability(S):
    """MOVE-06: a bot with an elytra glides (START_FALL_FLYING, airborne positions every tick), fires a firework rocket
    mid-flight and hits the ground. Compared every tick: Pos, the elytra's Damage in `equipment` (durability tick every
    20 gliding ticks), Health (fall/kinetic damage on landing, with 1 health lost per the vanilla rule), food, pose
    and flags as bot and observer see them, `entity_event` packets. The rocket's lifetime is a random draw
    (10 * (flight + 1) + nextInt(6) + nextInt(7)): its presence is compared with a 12 tick shift (D1)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    a = S.bot("Ey", 0.5, 0, 0.5, yaw=0)
    o = S.bot("Eo", 4.5, 0, 0.5, yaw=0)
    S.cmd("item replace entity {bot:Ey} armor.chest with elytra", tick=1)
    give(S, a, "hotbar.0", "firework_rocket[fireworks={flight_duration:1}]", tick=1)
    tx, ty, tz = S.abs(0.5, 30, 0.5)
    S.cmd(f"tp {{bot:Ey}} {tx} {ty} {tz} 0 20", tick=5)

    def place(T):
        T.bot(a).pos = (tx, ty, tz)

    def glide(T):
        c = T.bot(a)
        if T.tick == 9:
            c.send("player_command", W().varint(c.entity_id).varint(START_FALL_FLYING).varint(0).bytes())
        x, y, z = c.pos
        c.move(x=x, y=max(S.abs(0, 0, 0)[1], y - 0.5), z=z + 0.3, on_ground=(y - 0.5 <= S.abs(0, 0, 0)[1]))

    S.at(6, place)
    S.every(7, 8, lambda T: T.bot(a).move(x=tx, y=T.bot(a).pos[1] - 0.1, z=T.bot(a).pos[2], on_ground=False))
    S.every(9, 70, glide)
    S.at(30, lambda T: T.bot(a).use_item())
    known = "D1: KNOWN_ISSUES Round 31 move06: the glide speed follows the rocket lifetime (Entity.random draw), so the crash and respawn ticks differ"
    S.record(a, "Pos", tol=1e-3, known=known)
    S.record(a, "equipment", "Health", "foodLevel", known=known)
    S.watch(a, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "health", events=("entity_event", "damage_event"), known=known)
    S.watch(o, a, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "pos", tol=1e-3, known=known)
    S.watch(a, "firework_rocket#1", "present", mode="shift", shift=12, reason="D1: rocket lifetime is a random draw (10 * (flight + 1) + nextInt(6) + nextInt(7), up to 11 ticks apart)")


# ================================================================================================ MOVE-07
def move07_climbables(S):
    """MOVE-07: NoAI pigs dropped into climbable columns, per tick Pos, Motion, OnGround, fall_distance: twisting vines
    (plant + head), weeping vines hanging from a ceiling, cave vines (berries and none), a ladder under an open trapdoor
    and a vine on the side of a stone pillar next to a scaffolding column."""
    S.rules(**RULES)
    away(S)
    S.fill(-7, 0, 6, 7, 8, 6, "stone")                    # back wall
    # twisting vines on the floor
    for y in range(0, 4):
        S.block(-6, y, 5, "twisting_vines_plant")
    S.block(-6, 4, 5, "twisting_vines[age=25]")
    # weeping vines from a ceiling stone
    S.block(-3, 7, 5, "stone")
    for y in range(2, 7):
        S.block(-3, y, 5, "weeping_vines_plant")
    S.block(-3, 1, 5, "weeping_vines[age=25]")
    # cave vines
    S.block(0, 7, 5, "stone")
    for y in range(2, 7):
        S.block(0, y, 5, "cave_vines_plant[berries=false]")
    S.block(0, 1, 5, "cave_vines[age=25,berries=true]")
    # ladder with an open trapdoor above
    S.fill(3, 0, 5, 3, 5, 5, "ladder[facing=north]")
    S.block(3, 6, 5, "oak_trapdoor[half=bottom,open=true,facing=south]")
    # vine on the side of the back wall
    S.fill(6, 0, 5, 6, 6, 5, "vine[south=true]")
    ents = [S.summon("pig", x + 0.5, y, 5.5, NOAI, tick=1) for x, y in ((-6, 9), (-3, 7.5), (0, 7.5), (3, 8), (6, 8))]
    for e in ents:
        trace(S, e, "fall_distance")


# ================================================================================================ MOVE-08
def move08_boats(S):
    """MOVE-08/ENTITY-12: boats per tick (Pos, Motion, Rotation, OnGround, fall_distance): an oak boat on water pushed with
    Motion 0.3, an oak boat on packed ice (no water), a bamboo raft on land (ground friction), a chest boat carrying a
    NoAI zombie passenger (a pig refused by the one-passenger limit of chest boats via `/ride`); a boat the bot punches six
    times (break and drop, presence compared with `seq`). Passengers packets compared."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Bt", 0.5, 0, 14.5, yaw=180)
    S.fill(-8, -2, -2, 8, -2, 2, "stone")
    S.fill(-8, -1, -2, 8, -1, 2, "water")
    S.fill(-8, -1, 4, 8, -1, 5, "packed_ice")
    boat = S.summon("oak_boat", -6.5, -0.2, 0.5, "Motion:[0.3d,0.0d,0.0d],Rotation:[270f,0f]")
    ice = S.summon("oak_boat", -6.5, 0, 4.5, "Motion:[0.3d,0.0d,0.0d],Rotation:[270f,0f]")
    raft = S.summon("bamboo_raft", -6.5, 0, 8.5, "Motion:[0.3d,0.0d,0.0d],Rotation:[270f,0f]")
    chest = S.summon("oak_chest_boat", 4.5, -0.2, 0.5, 'Rotation:[270f,0f],Passengers:[{id:"minecraft:zombie",NoAI:1b,PersistenceRequired:1b,Silent:1b}]')
    extra = S.summon("pig", 4.5, 0, -1.5, NOAI)
    broken = S.summon("oak_boat", 0.5, 0, 11.5, "Rotation:[0f,0f]")
    S.cmd(f"ride {U(extra)} mount {U(chest)}", tick=3)
    S.cmd(f"ride {U(extra)} mount {U(chest)}", tick=4)
    for t in (8, 10, 12, 14, 16, 18):
        S.at(t, lambda T: (T.bot(bot).look_at_entity(T.eid(broken)), T.bot(bot).attack(T.eid(broken))))
    for h in (boat, ice, raft, chest, broken):
        S.record(h, "Pos", "Motion", "OnGround", "fall_distance", tol=TOL)
        S.record(h, "Rotation", tol=1e-3)
    S.watch(bot, None, events=("set_passengers", "entity_event", "take_item_entity"),
            event_known=("rabbit@", "D58: naturally spawned rabbits of the vanilla world hop at their own ticks; they are not scenario entities"))
    S.watch(bot, broken, "present", mode="shift", shift=1)
    S.watch(bot, "item#1", "present", mode="seq", reason="drop velocity is a random draw")


# ================================================================================================ MOVE-09
def move09_rails_carts(S):
    """MOVE-09/ENTITY-12: minecart physics per tick (Pos, Motion): a cart on a powered line up a slope, a moving cart
    hitting a resting one, a cart through a curve (south_east shape), a furnace minecart pushed with fuel and a chest
    minecart (cart variants carry their own NBT: furnace Fuel/PushX compared)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 64, 32)
    away(S, x=-7.5, z=-9.5)
    S.fill(-6, -1, 0, 6, -1, 0, "redstone_block")
    # rails need a floor: an unsupported rail breaks on the next neighbour update (one server before the other)
    for z in (3, 7, 8, 9, 10, 12, 14):
        S.fill(-6, -1, z, 6, -1, z, "stone")
    S.fill(4, 0, 0, 5, 0, 0, "stone")
    S.fill(-6, 0, 0, 2, 0, 0, "powered_rail[shape=east_west,powered=true]")
    S.block(3, 0, 0, "rail[shape=ascending_east]")
    S.block(4, 1, 0, "rail[shape=east_west]")
    S.block(5, 1, 0, "rail[shape=east_west]")
    S.fill(-6, 0, 3, 5, 0, 3, "rail[shape=east_west]")
    S.fill(2, 0, 7, 5, 0, 7, "rail[shape=east_west]")
    S.block(1, 0, 7, "rail[shape=south_east]")
    S.fill(1, 0, 8, 1, 0, 10, "rail[shape=north_south]")
    S.fill(-6, 0, 12, 6, 0, 12, "rail[shape=east_west]")
    S.fill(-6, 0, 14, 6, 0, 14, "rail[shape=east_west]")
    carts = [
        S.summon("minecart", -5.5, 0, 0.5, "Motion:[0.2d,0.0d,0.0d]"),
        S.summon("minecart", 1.5, 0, 3.5, ""),
        S.summon("minecart", -4.5, 0, 3.5, "Motion:[0.3d,0.0d,0.0d]"),
        S.summon("minecart", 4.5, 0, 7.5, "Motion:[-0.3d,0.0d,0.0d]"),
        S.summon("furnace_minecart", -5.5, 0, 12.5, "Fuel:200s,PushX:1.0d,PushZ:0.0d"),
        S.summon("chest_minecart", -5.5, 0, 14.5, "Motion:[0.25d,0.0d,0.0d]"),
    ]
    for c in carts:
        S.record(c, "Pos", "Motion", "OnGround", tol=1e-5)
    S.record(carts[4], "Fuel", "PushX", "PushZ", tol=1e-6)


# ================================================================================================ MOVE-10
def move10_passengers_leash(S):
    """MOVE-10/ENTITY-12: riding rules per tick. A zombie rides a pig that rides a boat on water (`/ride` chain, `set_passengers`
    packets by vehicle), the top passenger dismounts (`/ride dismount`: dismount position search), the boat is killed
    (passengers dropped); a pig leashed to a fence post is pushed away: elastic pull beyond 6 blocks and the break
    beyond 10 (lead item entity). Pos of all entities every tick (tol 1e-4), passengers packets compared."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Ms", 0.5, 0, -6.5, yaw=0)
    S.fill(-6, -2, 0, -1, -2, 5, "stone")
    S.fill(-6, -1, 0, -1, -1, 5, "water")
    boat = S.summon("oak_boat", -3.5, -0.2, 2.5, "")
    pig = S.summon("pig", -3.5, 0, 4.5, NOAI)
    zom = S.summon("zombie", -2.5, 0, 4.5, NOAI + HELM)
    S.cmd(f"ride {U(pig)} mount {U(boat)}", tick=3)
    S.cmd(f"ride {U(zom)} mount {U(pig)}", tick=4)
    S.cmd(f"ride {U(zom)} dismount", tick=12)
    S.cmd(f"kill {U(boat)}", tick=20)
    S.block(4, 0, 4, "oak_fence")
    X, Y, Z = S.abs(4, 0, 4)
    near = S.summon("pig", 9.5, 0, 4.5, NOAI + f",leash:[I;{X},{Y},{Z}],Motion:[0.0d,0.0d,0.0d]")
    far = S.summon("pig", 4.5, 0, 12.5, NOAI + f",leash:[I;{X},{Y},{Z}],Motion:[0.0d,0.0d,0.5d]")
    for h in (boat, pig, zom, near, far):
        S.record(h, "Pos", "Motion", tol=1e-4)
    S.watch(bot, None, events=("set_passengers", "take_item_entity"))
    S.watch(bot, far, "present", mode="shift", shift=1)
    S.watch(bot, "item#1", "present", mode="seq", reason="lead drop velocity is a random draw")


# ================================================================================================ MOVE-11
def move11_teleport_pearl(S):
    """MOVE-11/ENTITY-01: teleport mechanics per tick. `/tp` of a falling NoAI zombie (Motion and fall_distance kept or
    reset exactly like vanilla), of a boat with a passenger (passenger moves along), of a zombie with motion; the bot
    throws an ender pearl at a wall: pearl position and Motion each tick as the bot sees it, then the teleport (bot
    Pos, 5 fall damage, `player_position`). Pearl lands where the flight ends: compared every tick."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Tq", 0.5, 0, 0.5, yaw=0, pitch=-15)
    S.fill(-3, 0, 14, 3, 6, 14, "stone")
    give(S, bot, "hotbar.0", "ender_pearl 2")
    fall = S.summon("zombie", -4.5, 12, 6.5, NOAI + HELM, tick=1)
    boat = S.summon("oak_boat", 4.5, 0, 6.5, 'Passengers:[{id:"minecraft:pig",NoAI:1b,PersistenceRequired:1b}]', tick=1)
    mov = S.summon("zombie", 6.5, 0, 3.5, NOAI + HELM + ",Motion:[0.4d,0.0d,0.0d]", tick=1)
    P_ = "execute positioned {x0} {y0} {z0} run "
    S.cmd(P_ + f"tp {U(fall)} ~-4 ~5 ~6", tick=8)
    S.cmd(P_ + f"tp {U(boat)} ~5 ~ ~8", tick=10)
    S.cmd(P_ + f"tp {U(mov)} ~-5 ~ ~5", tick=4)
    S.at(3, lambda T: T.bot(bot).use_item())
    for h in (fall, boat, mov):
        S.record(h, "Pos", "Motion", "fall_distance", tol=1e-5)
    S.record(bot, "Health", "foodExhaustionLevel", tol=1e-4)
    S.record(bot, "Pos", tol=1e-4, known="D1: the thrown pearl's direction has the per-throw inaccuracy draw (`Projectile.shoot`, gaussian x0.0075): the pearl and the teleport destination differ in the last digits on every run")
    S.watch(bot, "ender_pearl#1", "present", tol=1e-4)
    S.watch(bot, "ender_pearl#1", "pos", "motion", tol=1e-4, known="D1: the thrown pearl's direction has the per-throw inaccuracy draw (`Projectile.shoot`, gaussian x0.0075): the pearl and the teleport destination differ in the last digits on every run")
    S.watch(bot, None, "health", events=("player_position", "damage_event", "sound"), event_ignore=("pitch",),
            event_known=("\"pos\": [", "D1: the teleport packet and its sound carry the random pearl landing spot (see the pearl)"))


# ================================================================================================ MOVE-13 / ENTITY-13
def move13_xp_orbs_mending_merge(S):
    """MOVE-13/ENTITY-13, MOVE-12g: experience orbs per tick. Orbs near the bot are pulled in (position and Motion every tick) and
    picked up; the bot's damaged mending helmet is repaired first (equipment Damage, XpTotal, `take_item_entity`);
    two orbs 0.3 apart 14 blocks away merge (Value sum, presence); an orb at Age 5990 despawns at 6000; a 100-xp orb
    dropped on the bot levels it up."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Xo", 0.5, 0, 0.5)
    S.cmd("item replace entity {bot:Xo} armor.head with iron_helmet[damage=50,enchantments={mending:1}]", tick=1)
    a = S.summon("experience_orb", 3.5, 0, 0.5, "Value:5s,Motion:[0.0d,0.0d,0.0d]", tick=2)
    b = S.summon("experience_orb", -2.5, 0, 2.5, "Value:20s,Motion:[0.0d,0.0d,0.0d]", tick=2)
    m1 = S.summon("experience_orb", 0.5, 0, 14.5, "Value:3s,Motion:[0.0d,0.0d,0.0d]", tick=2)
    m2 = S.summon("experience_orb", 0.8, 0, 14.5, "Value:4s,Motion:[0.0d,0.0d,0.0d]", tick=2)
    old = S.summon("experience_orb", -6.5, 0, 14.5, "Value:1s,Age:5990s,Motion:[0.0d,0.0d,0.0d]", tick=2)
    big = S.summon("experience_orb", 0.5, 1.5, 0.5, "Value:100s,Motion:[0.0d,0.0d,0.0d]", tick=60)
    for h in (a, b):
        S.record(h, "Pos", "Motion", tol=TOL)
    S.record(big, "Pos", tol=TOL)
    S.record(bot, "equipment", "XpTotal", "XpLevel", "XpP", tol=1e-5)
    S.watch(bot, None, "xp", events=("take_item_entity", "sound"), event_ignore=("pitch",))
    S.watch(bot, m1, "present", tol=1e-4)
    S.watch(bot, m1, "pos", tol=1e-4, known="D58: the vanilla headless bot simulates a still orb (the add packet carries no motion) for one tick of gravity before the first move packet (y 199.91 vs 200.0, KNOWN_ISSUES l2_move_entity round 3)")
    S.watch(bot, m2, "present", tol=1e-4)
    S.watch(bot, m2, "pos", tol=1e-4, known="D58: the vanilla headless bot simulates a still orb (the add packet carries no motion) for one tick of gravity before the first move packet (y 199.91 vs 200.0, KNOWN_ISSUES l2_move_entity round 3)")
    for h in (m1, m2):
        S.record(h, "Pos", "Motion", "Value", "Age", "NoGravity", "OnGround", tol=1e-5, known="D1: PROBE (round 8): per-tick state for root-causing")
    S.watch(bot, old, "present")


# ================================================================================================ MOVE-14
def move14_fall_reductions(S):
    """MOVE-14: fall damage reductions per tick (Health, Pos, fall_distance). NoAI zombies (stone helmets) dropped 10
    blocks onto: stone (full), water 2 deep (reset, none), a cobweb (reset), a slime block (bounce, none), a honey block
    (20 %), a hay bale (20 %), powder snow (none, reset), a bed (bounce 50 %), plus a 10 block fall with feather falling
    IV boots and with Slow Falling."""
    S.rules(**RULES)
    away(S)
    surf = (("stone", "stone"), ("water", None), ("cobweb", "cobweb"), ("slime", "slime_block"), ("honey", "honey_block"),
            ("hay", "hay_block"), ("snow", "powder_snow"), ("bed", "red_bed[facing=south,part=foot]"))
    for i, (kind, blk) in enumerate(surf):
        x = -7 + 2 * i
        if kind == "water":
            S.fill(x, -3, 1, x, -1, 1, "water")
            S.block(x, -4, 1, "stone")
        elif blk:
            S.block(x, -1, 1, blk)
        z = S.summon("zombie", x + 0.5, 10, 1.5, BIG.replace("Health:100f", "Health:20f").replace(
            'attributes:[{id:"minecraft:max_health",base:100d}]', 'attributes:[{id:"minecraft:max_health",base:20d}]'), tick=1)
        S.record(z, "Health", "Pos", "fall_distance", "OnGround", tol=1e-5)
    ff = S.summon("zombie", -7.5, 10, 6.5, NOAI + ',Health:20f,equipment:{head:{id:"minecraft:stone",count:1},feet:{id:"minecraft:iron_boots",count:1,components:{enchantments:{feather_falling:4}}}}', tick=1)
    sf = S.summon("zombie", -5.5, 10, 6.5, NOAI + HELM + ',Health:20f,active_effects:[{id:"minecraft:slow_falling",amplifier:0b,duration:200,show_particles:0b}]', tick=1)
    for h in (ff, sf):
        S.record(h, "Health", "Pos", "fall_distance", "OnGround", tol=1e-5)


def move14_player_fall(S):
    """MOVE-14/MOVE-05: a survival bot reports a 12-block free fall (client physics, every tick on_ground=false) and the
    landing; one bot lands in water 2 deep and one with Feather Falling IV boots. Health, fall_distance, food exhaustion
    (NBT every tick) and client health packets, damage events and hurt sounds are compared."""
    S.rules(**RULES)
    S.fill(2, -3, 2, 4, -1, 4, "water")
    S.fill(2, -4, 2, 4, -4, 4, "stone")
    arc = fall_path(12.0)
    bots = []
    for i, (kind, x, z) in enumerate((("plain", 0.5, 0.5), ("water", 3.5, 3.5), ("ff", -3.5, 0.5))):
        b = S.bot(f"Pf{i}", x, 0, z)
        bots.append((b, kind, x, z))
        S.cmd("tp {bot:Pf%d} %s %s %s" % ((i,) + S.abs(x, 12, z)), tick=3)
        if kind == "ff":
            S.cmd("item replace entity {bot:Pf%d} armor.feet with iron_boots[enchantments={feather_falling:4}]" % i, tick=1)

    def sync(T):
        for b, kind, x, z in bots:
            T.bot(b).pos = S.abs(x, 12, z)

    def step(k):
        def f(T):
            for b, kind, x, z in bots:
                floor = -2.0 if kind == "water" else 0.0
                y = max(12.0 + arc[min(k, len(arc) - 1)], floor)
                X, Y, Z = S.abs(x, y, z)
                T.bot(b).move(x=X, y=Y, z=Z, on_ground=(y == floor and kind != "water"))
        return f
    S.at(4, sync)
    for k in range(len(arc) + 3):
        S.at(5 + k, step(k))
    for b, kind, x, z in bots:
        S.record(b, "Health", "foodExhaustionLevel", "Pos", tol=1e-4)
        S.record(b, "fall_distance", tol=1e-4,
                 known="D2: client-authoritative movement: the water bot reports a position 0.111 above the pool surface (y +0.0 over a source block surface at -0.111), Pumpkin trusts the reported position and sees no water (fall distance 12 kept), vanilla resets it there (`checkFallDamage` is the same code on both; the vanilla server's own simulated position differs, cause not isolated)" if kind == "water" else "")
        S.watch(b, None, "health", "food", events=("damage_event", "hurt_animation", "sound"), event_ignore=("pitch",),
                event_known=("cow@", "D58: naturally spawned cows of the vanilla world fall at the scenario's tick; they are not scenario entities"))


# ================================================================================================ MOVE-12b / MOVE-12d
def move12b_items_in_fluids(S):
    """MOVE-12b: item entities per tick (Pos, Motion, OnGround, Age, Fire, presence): a stone dropped into water 3 deep
    (sinks/drifts), into flowing water (current), into lava (Fire, destroyed by the burn), over a soul-sand bubble column
    (rises), and a netherite ingot in lava (fire resistant)."""
    S.rules(**RULES)
    bot = away(S)
    S.fill(-6, -5, 0, -4, -5, 2, "stone")      # floors: without them the items fall out of the pools into terrain
    S.fill(-1, -5, 0, 1, -5, 2, "stone")
    S.fill(-6, -4, 0, -4, -1, 2, "water")
    S.fill(-1, -4, 0, 1, -1, 2, "lava")
    S.fill(3, -1, 0, 5, 3, 2, "stone")
    S.fill(4, 0, 1, 4, 6, 1, "water")
    S.block(4, -1, 1, "soul_sand")
    S.fill(-7, 0, 6, 1, 0, 6, "stone")
    S.fill(-7, 0, 4, 1, 0, 4, "stone")
    S.block(-7, 0, 5, "water")
    S.fill(-7, -1, 4, 1, -1, 6, "stone")
    its = [S.summon("item", -4.5, 1, 1.5, ITEM % "stone"),
           S.summon("item", 0.5, 1, 1.5, ITEM % "dirt"),
           S.summon("item", 4.5, 3, 1.5, ITEM % "cobblestone"),
           S.summon("item", -5.5, 0.2, 5.5, ITEM % "stone"),
           S.summon("item", -0.5, 1, 1.5, 'Item:{id:"minecraft:netherite_ingot",count:1},PickupDelay:32767s')]
    for it in its:
        S.record(it, "Pos", "Motion", "OnGround", "Age", "Fire", tol=1e-5)
        S.watch(bot, it, "present")


def move12d_hopper_catch(S):
    """MOVE-12d: hoppers pulling items, per tick. Three hoppers (over chests): an item dropped 1.2 blocks above the first, 3 blocks
    above the second (it falls into the suction box), 1.2 above the third. Compared every tick: the items' Pos, Motion,
    Age and `present` (the pick-up tick; Pumpkin pulled one tick early, KNOWN_ISSUES 18 c)."""
    S.rules(**RULES)
    bot = away(S)
    for i in range(3):
        x = -4 + 4 * i
        S.block(x, 0, 1, "hopper[facing=down]")
        S.block(x, -1, 1, "chest")
    it = [S.summon("item", -3.5, 1.2, 1.5, ITEM % "stone"),
          S.summon("item", 0.5, 3.0, 1.5, ITEM % "dirt"),
          S.summon("item", 4.5, 1.2, 1.5, ITEM % "sand")]
    for h in it:
        S.record(h, "Pos", "Motion", "Age", tol=1e-5)
        S.watch(bot, h, "present")


# ================================================================================================ ENTITY-01
def entity01_tracking_lifecycle(S):
    """ENTITY-01/ENTITY-16: entity tracking and lifecycle packets per tick as the bot sees them. A pig 80 blocks away
    (outside tracking and view range) is teleported next to the bot at tick 8 (add_entity with position, metadata) and
    back at tick 20 (remove_entities); a cow gets `/data merge` of flags and name (entity data), a zombie is killed
    (death animation event, removal after 20 ticks); a tagged entity count probe is left out."""
    S.rules(**RULES)
    S.extent = (-32, -32, 96, 32)
    bot = S.bot("Tr", 0.5, 0, 0.5)
    far = S.summon("pig", 80.5, 0, 0.5, NOAI)
    cow = S.summon("cow", -3.5, 0, 3.5, NOAI, tick=2)
    zom = S.summon("zombie", 3.5, 0, 3.5, NOAI + HELM, tick=2)
    S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run tp {U(far)} ~4 ~ ~4", tick=8)
    S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run tp {U(far)} ~80 ~ ~", tick=20)
    S.cmd(f'data merge entity {U(cow)} {{CustomName:\'"Moo"\',CustomNameVisible:1b,Glowing:1b}}', tick=6)
    S.cmd(f"kill {U(zom)}", tick=12)
    S.record(far, "Pos", tol=1e-4)
    S.record(zom, "Health", "DeathTime")
    S.watch(bot, far, "present", "pos", "meta.DATA_SHARED_FLAGS_ID", tol=1e-4)
    S.watch(bot, cow, "present", "meta.DATA_CUSTOM_NAME", "meta.DATA_CUSTOM_NAME_VISIBLE", "meta.DATA_SHARED_FLAGS_ID")
    S.watch(bot, zom, "present", "meta.DATA_HEALTH_ID", events=("add_entity", "remove_entities", "set_entity_data", "entity_event"),
            event_ignore=("pos",),
            event_known=("pig@", "D58: a naturally spawned pig of the vanilla world (random spawn, far away) reaches the bot"))


# ================================================================================================ ENTITY-03
def entity03_damage_knockback_death(S):
    """ENTITY-03: living-entity damage per tick (Health, HurtTime, DeathTime, Motion, Pos, Fire). Zombies with helmets
    take `/damage` of generic 3, then 2 inside the 10-tick invulnerability window (only the excess applies), 2 after the
    window; a `mob_attack by` hit (knockback Motion and Pos on the following ticks), an on_fire hit (Fire), a magic hit
    (bypasses armour) on a 20 armour target and a lethal hit (death animation, DeathTime, removal at 20). damage_event,
    hurt_animation and entity_event packets compared every tick."""
    S.rules(**RULES)
    bot = S.bot("Dm", 0.5, 0, -4.5, yaw=0)
    src = S.summon("zombie", 0.5, 0, 8.5, BIG)
    zs = []
    for i in range(7):
        zs.append(S.summon("zombie", -6.5 + 2 * i, 0, 3.5, BIG if i != 6 else NOAI + HELM + ",Health:5f"))
    S.cmd(f"damage {U(zs[0])} 3 minecraft:generic", tick=3)
    S.cmd(f"damage {U(zs[0])} 2 minecraft:generic", tick=5)
    S.cmd(f"damage {U(zs[0])} 2 minecraft:generic", tick=15)
    S.cmd(f"damage {U(zs[1])} 4 minecraft:mob_attack by {U(src)}", tick=3)
    S.cmd(f"damage {U(zs[2])} 4 minecraft:on_fire", tick=3)
    S.cmd(f"attribute {U(zs[3])} minecraft:armor base set 20", tick=1)
    S.cmd(f"damage {U(zs[3])} 4 minecraft:generic", tick=3)
    S.cmd(f"damage {U(zs[4])} 4 minecraft:magic", tick=3)
    S.cmd(f"damage {U(zs[5])} 4 minecraft:fall", tick=3)
    S.cmd(f"damage {U(zs[6])} 10 minecraft:generic", tick=3)
    for z in zs:
        S.record(z, "Health", "HurtTime", "DeathTime", "Motion", "Pos", "Fire", tol=1e-5)
        S.watch(bot, z, "present", "meta.DATA_HEALTH_ID", "pos", tol=1e-4)
    S.watch(bot, None, events=("damage_event", "hurt_animation", "entity_event", "sound"), event_ignore=("pitch",))


# ================================================================================================ ENTITY-04 / ENTITY-15
def entity04_attributes_effects(S):
    """ENTITY-04/ENTITY-15: attribute modifiers and effect side effects every tick. On a NoAI zombie and on the bot:
    `/attribute` base set, modifiers with add_value, add_multiplied_base and add_multiplied_total (their stacking
    order), modifier removal, max_health shrink clamping Health, speed II, slowness III, health boost and absorption
    (AbsorptionAmount, max health, update_attributes packets), strength/weakness (attack damage). Client attribute and
    effect maps (`attributes`, `effects`), Health and AbsorptionAmount compared per tick."""
    S.rules(**RULES)
    bot = S.bot("At", 0.5, 0, 0.5)
    z = S.summon("zombie", 0.5, 0, 4.5, NOAI + HELM + ",Health:20f")
    u = U(z)
    S.cmd(f"attribute {u} minecraft:armor modifier add parity:a 4 add_value", tick=2)
    S.cmd(f"attribute {u} minecraft:armor modifier add parity:b 0.5 add_multiplied_base", tick=3)
    S.cmd(f"attribute {u} minecraft:armor modifier add parity:c 1 add_multiplied_total", tick=4)
    S.cmd(f"attribute {u} minecraft:armor modifier remove parity:b", tick=6)
    S.cmd(f"attribute {u} minecraft:max_health base set 8", tick=8)
    S.cmd(f"effect give {u} minecraft:health_boost 30 1 true", tick=10)
    S.cmd(f"effect give {u} minecraft:absorption 30 2 true", tick=11)
    S.cmd(f"effect give {u} minecraft:weakness 30 0 true", tick=12)
    S.cmd(f"effect clear {u} minecraft:health_boost", tick=16)
    for t, e in ((2, "speed 30 1"), (4, "slowness 30 2"), (6, "health_boost 30 1"), (8, "absorption 30 1"),
                 (10, "strength 30 0"), (12, "resistance 30 1"), (14, "jump_boost 30 1")):
        S.cmd("effect give {bot:At} minecraft:%s true" % e, tick=t)
    S.cmd("attribute {bot:At} minecraft:movement_speed modifier add parity:m 0.5 add_multiplied_total", tick=16)
    S.cmd("effect clear {bot:At}", tick=22)
    S.record(z, "Health", "AbsorptionAmount", tol=1e-5)
    S.record(bot, "Health", "AbsorptionAmount", tol=1e-5)
    S.watch(bot, z, "attributes", "effects", "meta.DATA_HEALTH_ID")
    S.watch(bot, None, "health", "attributes", "effects", events=("update_attributes",))


# ================================================================================================ ENTITY-05 / ENTITY-08
def entity05_08_chase_around_wall(S):
    """ENTITY-05/ENTITY-08: mob AI around an obstacle. At night a zombie and a skeleton 8 blocks from a resistant survival
    bot, a 7 block wide wall between them: the targeting (`@target` sequence, acquisition interval is a random draw: shift
    25), the path around the wall (final position within 0.6) and the first hits (bot health sequence and damage packets,
    shift 25). Random AI outcomes are noted as KI live_l2_mobs_a, like the MOB-01/02 lanes."""
    S.rules(difficulty="normal", time=18000)
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bots = []
    for i, (kind, x) in enumerate((("zombie", -8), ("skeleton", 8))):
        b = S.bot(f"Ch{i}", x + 0.5, 0, 0.5, yaw=0)
        S.cmd("effect give {bot:Ch%d} resistance 120 2 true" % i, tick=1)
        S.fill(x - 3, 0, 4, x + 3, 2, 4, "stone")
        m = S.summon(kind, x + 0.5, 0, 9.5, P + ",Rotation:[180f,0f]")
        S.record(m, "@target", mode="shift", shift=25,
                 known=("D1: KI live_l2_mobs_a: the skeleton cannot see either bot behind the wall; it acquires a target only after its "
                        "random stroll brings a bot into sight (vanilla tick 188, Pumpkin tick 50..70: Entity.random not reproduced)")
                 if kind == "skeleton" else "")
        S.record(m, "Pos", mode="final", tol=0.6, known="D1: KI live_l2_mobs_a: random AI outcome (Entity.random not reproduced)")
        S.watch(b, None, "health", mode="shift", shift=25, events=("damage_event", "hurt_animation"), event_shift=25, event_self=True,
                known="D1: KI live_l2_mobs_a: random AI outcome (the hit ticks follow the mob's path timing and target acquisition draws, Entity.random not reproduced)")
        bots.append(b)


# ================================================================================================ ENTITY-07
def entity07_feed_breed_baby(S):
    """ENTITY-07: feeding and breeding per tick. The bot feeds two adjacent NoAI cows wheat (InLove 600 set, item
    consumed, heart event), the pair breeds when both are in love and close (baby spawns, parents' InLove reset, Age 6000,
    xp orb); a sheep fed the wrong item is not affected; a baby cow fed wheat ages faster (Age). InLove, Age, ForcedAge,
    the bot's inventory every tick; the baby's presence with a 3 tick shift, `entity_event` hearts compared as events."""
    S.rules(difficulty="peaceful", time=6000)
    bot = S.bot("Fd", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "wheat 8")
    c1 = S.summon("cow", -0.5, 0, 2.5, NOAI)
    c2 = S.summon("cow", 1.5, 0, 2.5, NOAI)
    sh = S.summon("sheep", 4.5, 0, 2.5, NOAI)
    baby = S.summon("cow", -4.5, 0, 2.5, NOAI + ",Age:-24000")

    def feed(tick, h):
        S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(h)), T.bot(bot).interact(T.eid(h))))
    feed(4, c1)
    feed(6, c2)
    S.at(8, lambda T: T.bot(bot).hotbar(1))
    give(S, bot, "hotbar.1", "carrot 2", tick=1)
    feed(10, sh)
    S.at(11, lambda T: T.bot(bot).hotbar(0))
    feed(12, baby)
    for h in (c1, c2, sh, baby):
        S.record(h, "InLove", "Age", "ForcedAge", mode="tick")
    S.record(bot, "Inventory", mode="tick")
    S.watch(bot, None, "slot.36", "slot.37", events=("entity_event", "take_item_entity", "level_event"))
    S.watch(bot, "cow#1", "present", mode="shift", shift=3, reason="the baby spawns when the breed goal finishes")


# ================================================================================================ ENTITY-09
def entity09_villager_trade_flow(S):
    """ENTITY-09: villager trading per tick. A NoAI farmer with two offers (emerald -> 2 bread, 3 uses left, xp 3;
    2 emeralds -> sword, 0 uses left) is opened by the bot, the first trade selected (`select_trade`) and bought twice,
    the exhausted second trade is refused. Bot inventory, villager Xp, Offers (uses, demand, xp), VillagerData and
    `container_set_slot` of the menu compared every tick."""
    S.rules(**RULES)
    bot = S.bot("Vt", 0.5, 0, 0.5)
    v = S.summon("villager", 0.5, 0, 2.5, NOAI + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:0,'
                 'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},maxUses:3,uses:0,xp:3,'
                 'priceMultiplier:0.05f,demand:0,specialPrice:0},{buy:{id:"minecraft:emerald",count:2},sell:{id:"minecraft:iron_sword",count:1},'
                 'maxUses:1,uses:1,xp:5,priceMultiplier:0.05f,demand:0,specialPrice:0}]}')
    give(S, bot, "hotbar.0", "emerald 6")
    S.at(3, lambda T: (T.bot(bot).look_at_entity(T.eid(v)), T.bot(bot).interact(T.eid(v))))
    S.at(6, lambda T: T.bot(bot).send("select_trade", W().varint(0).bytes()))
    S.at(8, lambda T: T.bot(bot).container_click(2, 0, 1))
    S.at(10, lambda T: T.bot(bot).send("select_trade", W().varint(0).bytes()))
    S.at(12, lambda T: T.bot(bot).container_click(2, 0, 1))
    S.at(14, lambda T: T.bot(bot).send("select_trade", W().varint(1).bytes()))
    S.at(16, lambda T: T.bot(bot).container_click(2, 0, 1))
    S.at(18, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", tol=0.0)
    S.record(bot, "XpTotal", mode="shift", shift=1, reason="the trade orb has a random spawn velocity (vanilla draws it too) and has to drift 0.45 blocks into the pickup box: the pickup tick varies by one",
             known="D1: the trade reward is `3 + random.nextInt(4)` per trade (a world random draw), so the amount differs between runs/servers")
    S.record(v, "Xp", "Offers", "VillagerData", tol=0.0)
    S.watch(bot, "experience_orb#1", "pos", "present", mode="tick", known="D1: PROBE (round 8): per-tick state for root-causing")
    S.watch(bot, "experience_orb#2", "pos", "present", mode="tick", known="D1: PROBE (round 8): per-tick state for root-causing")
    S.record(bot, "Pos", "XpTotal", mode="tick", known="D1: PROBE (round 8): per-tick state for root-causing")
    S.watch(bot, None, "slot.36", "slot.37", events=("sound", "entity_event"), event_ignore=("pitch",))
    S.watch(bot, None, "xp", mode="shift", shift=1, known="D1: the trade reward is `3 + random.nextInt(4)` per trade (a world random draw), so the amount differs between runs/servers")


# ================================================================================================ ENTITY-10
def entity10_boss_bars_and_skulls(S):
    """ENTITY-10/GAME-10: a wither (Invul 0, full health) and a bot: `boss_event` packets (add with name/colour/overlay/
    flags, progress updates as the wither is hurt by `/damage`, remove when it dies), skull entities present, and the
    wither's Health every tick. The wither is NoAI (no skull draws) so Health, bar progress and removal are exact."""
    S.rules(difficulty="normal", time=18000)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Wb", 0.5, 0, 0.5, yaw=0)
    w = S.summon("wither", 0.5, 0, 12.5, NOAI + ",Invul:0,Health:300f")
    S.cmd(f"damage {U(w)} 60 minecraft:generic", tick=5)
    S.cmd(f"damage {U(w)} 100 minecraft:generic", tick=20)
    S.cmd(f"damage {U(w)} 1000 minecraft:generic", tick=40)
    S.record(w, "Health", "DeathTime", tol=1e-4)
    S.watch(bot, w, "present", "meta.DATA_HEALTH_ID", events=("boss_event", "entity_event"))


# ================================================================================================ ENTITY-11
def entity11_projectile_trajectories(S):
    """ENTITY-11: projectile flight per tick as the bot sees it (position and motion every tick, tolerance 1e-4): arrows,
    snowballs, eggs, ender pearls, a thrown splash potion and an experience bottle summoned with fixed Motion in open
    air (gravity, drag), and into a stone wall and the floor (stuck arrow `inGround`, snowball burst, removal ticks)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Pj", 0.5, 0, -6.5, yaw=0)
    S.fill(-8, 0, 12, 8, 6, 12, "stone")
    spec = (("arrow", "Motion:[0.0d,0.4d,1.8d],pickup:0b"), ("snowball", "Motion:[0.0d,0.3d,1.2d]"),
            ("egg", "Motion:[0.0d,0.3d,1.2d]"), ("ender_pearl", "Motion:[0.0d,0.3d,1.2d]"),
            ("splash_potion", 'Motion:[0.0d,0.3d,1.0d],Item:{id:"minecraft:splash_potion",count:1,components:{potion_contents:{potion:"minecraft:water"}}}'),
            ("experience_bottle", "Motion:[0.0d,0.3d,1.0d]"), ("arrow", "Motion:[0.0d,0.0d,0.4d],pickup:0b"))
    for i, (kind, nbt) in enumerate(spec):
        x = -6 + 2 * i
        h = S.summon(kind, x + 0.5, 1.5, -0.5, nbt, tick=2, label=f"pj{i}_{S.idx}")
        S.watch(bot, h, "present", mode="shift", shift=1)
        S.watch(bot, h, "pos", "motion", tol=1e-4, mode="shift", shift=1,
                known="D58: vanilla's frozen-tick oracle races between the add packet and the first `sendChanges` (whether the bot folds the spawn sample into the first move differs per entity and run: r9/r10/r11), so the change sequence is not reproducible")
    S.watch(bot, None, events=("level_event", "sound", "entity_event"), event_ignore=("pitch",), event_shift=1,
            event_known=("entity.arrow.hit", "D46: vanilla plays sounds within 16 blocks only (the arrow lands 26 blocks from the bot); Pumpkin's chunk broadcast reaches further"))


# ================================================================================================ ENTITY-12
def entity12_vehicle_tracking(S):
    """ENTITY-12/MOVE-10: vehicle entity packets. A boat pushed across water and a minecart on a rail with a NoAI villager
    passenger: `set_passengers` (vehicle label, passengers labels), position/rotation syncs, `set_entity_motion` and the
    passenger's tracked position every tick as the observer bot sees them; then the bot boards a second boat (`interact`)
    and reports `paddle_boat` input every tick (the boat's server-side motion and tracked position follow it)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Vh", 0.5, 0, 0.5, yaw=0)
    S.fill(-6, -2, 3, 6, -2, 8, "stone")
    S.fill(-6, -1, 3, 6, -1, 8, "water")
    S.fill(-6, -1, 10, 6, -1, 10, "redstone_block")
    S.fill(-6, 0, 10, 6, 0, 10, "powered_rail[shape=east_west,powered=true]")
    b1 = S.summon("oak_boat", -4.5, -0.2, 4.5, "Motion:[0.2d,0.0d,0.0d]")
    b2 = S.summon("oak_boat", 3.5, -0.2, 6.5, "")
    cart = S.summon("minecart", -5.5, 0, 10.5, 'Motion:[0.2d,0.0d,0.0d],Passengers:[{id:"minecraft:villager",NoAI:1b,PersistenceRequired:1b,Silent:1b}]')
    S.at(4, lambda T: T.bot(bot).move(x=S.abs(3.5, 0, 3.0)[0], y=S.abs(0, 0, 0)[1], z=S.abs(0, 0, 3.0)[2]))
    S.at(6, lambda T: T.bot(bot).interact(T.eid(b2)))
    for t in range(8, 20):
        S.at(t, lambda T: T.bot(bot).send("paddle_boat", bytes([1, 0])))
    for h in (b1, b2, cart):
        S.record(h, "Pos", "Motion", tol=1e-4)
        S.watch(bot, h, "pos", "motion", "yaw", tol=1e-4, known="D58: vanilla's frozen-tick oracle: the bot's view of a vehicle skips one tracker update at a varying tick between runs (r21/r22 skip tick 3 and tick 1 of the same boat), while Pumpkin's every-tick series is stable and the server-side Pos/Motion rows agree exactly")
    S.watch(bot, None, events=("set_passengers", "set_entity_motion"),
            event_known=("set_entity_motion", "D58: vanilla's frozen-tick oracle: the bot's view of a vehicle skips one tracker update at a varying tick between runs (r21/r22 skip tick 3 and tick 1 of the same boat), while Pumpkin's every-tick series is stable and the server-side Pos/Motion rows agree exactly"))


# ================================================================================================ ENTITY-17
def entity17_tame_follow_teleport(S):
    """ENTITY-17: ownership and commanded sitting. The taming roll is a random draw, so the wolves are summoned owned: an
    owned wolf sits and stands by the owner's interaction, a stranger's wolf ignores it, an owned sitting wolf with AI stays
    put while the owner walks 9 and 18 blocks away (accepted moves). Sitting, Owner, Pos every tick; wolf metadata (flags)
    and tracked position as seen by the bot."""
    S.rules(**RULES)
    S.extent = (-32, -32, 64, 32)
    bot = S.bot("Tw", 0.5, 0, 0.5)
    o = ",Owner:[I;%s]" % _ints(bot)
    sit = S.summon("wolf", 2.5, 0, 2.5, NOAI + o)
    far = S.summon("wolf", 0.5, 0, 2.5, P + o + ",Sitting:1b")
    stray = S.summon("wolf", -3.5, 0, 2.5, NOAI)
    S.at(3, lambda T: T.bot(bot).interact(T.eid(sit)))
    S.at(8, lambda T: T.bot(bot).interact(T.eid(sit)))
    S.at(13, lambda T: T.bot(bot).interact(T.eid(stray)))
    S.at(20, lambda T: T.bot(bot).move(x=S.abs(9.5, 0, 0.5)[0], y=S.abs(0, 0, 0)[1], z=S.abs(0, 0, 0.5)[2]))
    S.at(29, lambda T: T.bot(bot).move(x=S.abs(18.5, 0, 0.5)[0], y=S.abs(0, 0, 0)[1], z=S.abs(0, 0, 0.5)[2]))
    for h in (sit, far, stray):
        S.record(h, "Sitting", "Owner", "Pos", tol=1e-3)
        S.watch(bot, h, "meta.DATA_FLAGS_ID", "pos", tol=1e-3)


def _ints(h):
    out = []
    for i in range(0, 32, 8):
        v = int(h.uuid[i:i + 8], 16)
        out.append(str(v - (1 << 32) if v >= 1 << 31 else v))
    return ",".join(out)


# ================================================================================================ ENTITY-18
def entity18_hanging_support(S):
    """ENTITY-18: hanging entities per tick. Two item frames and a glow item frame on a wall: the bot rotates a frame
    four times (ItemRotation per click), a frame whose support block is removed (`setblock air` at tick 12) pops off with
    its item (item entity, frame removal) while the others stay. `Facing`, `ItemRotation`, `Item`, `Pos` of the frames, entity tracking and metadata packets
    compared every tick."""
    S.rules(**RULES)
    bot = S.bot("Hg", 0.5, 0, 0.5, yaw=0)
    S.fill(-5, 0, 3, 5, 3, 3, "stone")
    f1 = S.summon("item_frame", -1.5, 1.5, 2.96875, 'Facing:2b,Item:{id:"minecraft:diamond",count:1}')
    f2 = S.summon("glow_item_frame", 1.5, 1.5, 2.96875, 'Facing:2b,Item:{id:"minecraft:stick",count:1}')
    f3 = S.summon("item_frame", -3.5, 1.5, 2.96875, 'Facing:2b,Item:{id:"minecraft:apple",count:1}')
    for t in (3, 5, 7, 9):
        S.at(t, lambda T: T.bot(bot).interact(T.eid(f1)))
    S.cmd("setblock %d %d %d air" % S.abs(-4, 1, 3), tick=12)
    for h in (f1, f2, f3):
        S.record(h, "Facing", "ItemRotation", "Item", "Pos", tol=1e-4)
    for h in (f1, f2, f3):
        S.watch(bot, h, "present", "pos", "meta.DATA_ITEM", "meta.DATA_ROTATION", tol=1e-4)
    S.watch(bot, "item#1", "present", mode="seq", reason="drop velocity is a random draw")


# ================================================================================================ ENTITY-19
def entity19_stands_displays_tick(S):
    """ENTITY-19: armor stand and display entity updates per tick. Bot right-clicks an armor stand twice (helmet then
    swap), punches it twice quickly (break: drop and removal); a text display gets `/data merge` of text and billboard on
    successive ticks, a block display of transformation with interpolation (`start_interpolation`), an interaction entity
    is punched (attack/interaction NBT). NBT and entity metadata every tick."""
    S.rules(**RULES)
    bot = S.bot("Ds", 0.5, 0, 0.5, yaw=0)
    a = S.summon("armor_stand", 0.5, 0, 2.5, "ShowArms:1b,Rotation:[180f,0f],Pose:{Head:[10f,20f,30f]}")
    t = S.summon("text_display", -3.5, 1, 3.5, 'text:"hi",billboard:"center"')
    d = S.summon("block_display", 3.5, 1, 3.5, 'block_state:{Name:"minecraft:stone"}')
    i = S.summon("interaction", 5.5, 0, 3.5, "width:1.0f,height:1.0f,response:1b")
    give(S, bot, "hotbar.0", "iron_helmet")
    give(S, bot, "weapon.offhand", "carved_pumpkin")
    S.at(3, lambda T: T.bot(bot).interact(T.eid(a)))
    S.at(5, lambda T: T.bot(bot).interact(T.eid(a)))
    S.at(10, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(12, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(8, lambda T: T.bot(bot).attack(T.eid(i)))
    S.cmd(f"data merge entity {U(t)} {{text:\"bye\",billboard:\"fixed\",line_width:80}}", tick=6)
    S.cmd(f"data merge entity {U(d)} {{transformation:{{left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f],"
          f"translation:[0f,1f,0f],scale:[2f,2f,2f]}},interpolation_duration:10,start_interpolation:0}}", tick=7)
    S.record(a, "equipment", "ShowArms", "Pose", "Pos", tol=1e-4)
    S.record(t, "text", "billboard", "line_width")
    S.record(d, "transformation", "interpolation_duration", "start_interpolation")
    S.record(i, "interaction", "response")
    S.record(i, "attack", known="D58: `attack.timestamp` is the game time of the punch: the two servers are 5 game ticks apart after their different join/warm-up phases (the player uuid in the same tag is compared by the interaction rows)")
    S.record(bot, "Inventory", "equipment")
    S.watch(bot, a, "present", "equipment.5", "equipment.4", "meta.DATA_CLIENT_FLAGS")
    S.watch(bot, t, "meta.DATA_TEXT_ID", "meta.DATA_BILLBOARD_RENDER_CONSTRAINTS_ID")
    S.watch(bot, d, "meta.DATA_SCALE_ID", "meta.DATA_TRANSLATION_ID", "meta.DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID",
            "meta.DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID")


SCENARIOS = [
    ("move01_fluids_columns_effects", move01_fluids_columns_effects, 70),
    ("move02_steps_collision_push", move02_steps_collision_push, 30),
    ("move03_validation", move03_validation, 40),
    ("move04_sleep_dying_poses", move04_sleep_dying_poses, 40),
    ("move06_elytra_rocket_durability", move06_elytra_rocket_durability, 75),
    ("move07_climbables", move07_climbables, 80),
    ("move08_boats", move08_boats, 50),
    ("move09_rails_carts", move09_rails_carts, 60),
    ("move10_passengers_leash", move10_passengers_leash, 45),
    ("move11_teleport_pearl", move11_teleport_pearl, 50),
    ("move12b_items_in_fluids", move12b_items_in_fluids, 50),
    ("move12d_hopper_catch", move12d_hopper_catch, 40),
    ("move13_xp_orbs_mending_merge", move13_xp_orbs_mending_merge, 90),
    ("move14_fall_reductions", move14_fall_reductions, 50),
    ("move14_player_fall", move14_player_fall, 45),
    ("entity01_tracking_lifecycle", entity01_tracking_lifecycle, 40),
    ("entity03_damage_knockback_death", entity03_damage_knockback_death, 40),
    ("entity04_attributes_effects", entity04_attributes_effects, 30),
    ("entity05_08_chase_around_wall", entity05_08_chase_around_wall, 200),
    ("entity07_feed_breed_baby", entity07_feed_breed_baby, 80),
    ("entity09_villager_trade_flow", entity09_villager_trade_flow, 24),
    ("entity10_boss_bars_and_skulls", entity10_boss_bars_and_skulls, 60),
    ("entity11_projectile_trajectories", entity11_projectile_trajectories, 50),
    ("entity12_vehicle_tracking", entity12_vehicle_tracking, 30),
    ("entity17_tame_follow_teleport", entity17_tame_follow_teleport, 50),
    ("entity18_hanging_support", entity18_hanging_support, 24),
    ("entity19_stands_displays_tick", entity19_stands_displays_tick, 20),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
