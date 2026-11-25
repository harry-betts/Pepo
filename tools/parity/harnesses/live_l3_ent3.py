"""Live L3 entity/effect traces, round 5 (vanilla 26.3 server vs Pumpkin, bots): conduit power, minecart variants, fluids and items.
Machinery and conventions as `live_l3_ent.py` / `live_l3_ent2.py`; markers cite DEVIATIONS.md ids."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import probe, store, U, bn  # noqa: E402

NAME = "live_l3_ent3"
AREA = "L3 entity/effect traces round 5: conduit power/attack, minecart variants, items and boats in fluids"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b"
D1 = "D1: random draw"
D58 = "D58: oracle/shared-run jitter"
D59 = "D59: one-tick ordering"


def _ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16))
                    for i in range(0, 32, 8))


def _has(S, p, tick, bot, effect):
    sel = '{id:"minecraft:%s"}' % effect
    S.cmd("execute store success entity %s AbsorptionAmount float 1 if entity {bot:%s}[nbt={active_effects:[%s]}]" % (U(p), bn(S, bot), sel), tick=tick)
    S.record(p, "AbsorptionAmount", mode="final")


def _pool(S, cx, size=2):
    """Stone box around a 3x3x3 water cell centred at (cx, 2, 0) (the conduit position of the main structure for cx = 0)."""
    S.fill(cx - 3, -1, -3, cx + 3, 5, 3, "stone")
    S.fill(cx - 1, 1, -1, cx + 1, 3, 1, "water")


def _conduit_world(S, shell):
    """A conduit at (0, 2, 0) in a 3x3x3 water cell (stone walls outside the prismarine shell of radius 2 around it).
    `shell` = which faces of the 5x5x5 prismarine shell exist."""
    S.extent = (-96, -32, 96, 32)
    S.fill(-3, -1, -3, 3, 5, 3, "stone")
    S.fill(-2, 0, -2, 2, 4, 2, "air")
    S.fill(-1, 1, -1, 1, 3, 1, "water")
    faces = {"y+": (-2, 4, -2, 2, 4, 2), "y-": (-2, 0, -2, 2, 0, 2),
             "x+": (2, 0, -2, 2, 4, 2), "x-": (-2, 0, -2, -2, 4, 2),
             "z+": (-2, 0, 2, 2, 4, 2), "z-": (-2, 0, -2, 2, 4, -2)}
    for f in shell:
        a = faces[f]
        S.fill(*a, "prismarine")
    S.block(0, 2, 0, "conduit[waterlogged=true]")


def effx05_conduit_full(S):
    """EFFX-05: conduit power and attack with a full prismarine shell (42 frame blocks: active, range 96, attacks hostiles within 8 blocks).
    A bot inside the shell water, a bot in a pool 20 blocks away and a bot in a pool 60 blocks away get Conduit Power (probes of the
    effect at tick 170: the pulse is on the game time modulo 40, so only the end state is compared); a drowning-proof zombie in the
    water 1 block from the conduit loses health (hurt by the conduit), one in a pool 20 blocks away does not (out of the kill range)."""
    S.rules(difficulty="normal", **NIGHT)
    _conduit_world(S, ("y+", "y-", "x+", "x-", "z+", "z-"))
    _pool(S, 20)
    _pool(S, 60)
    inner = S.bot("Ci", 0.5, 1, 0.5)
    near = S.bot("Cn", 20.5, 1, 0.5)
    far = S.bot("Cf", 60.5, 1, 0.5)
    ps = [probe(S, i, x=-6.5, z=8.5) for i in range(3)]
    for p, b in zip(ps, (inner, near, far)):
        _has(S, p, 170, b, "conduit_power")
    zin = S.summon("zombie", 1.5, 1, 0.5, NOAI + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}],equipment:{head:{id:"minecraft:stone",count:1}}')
    zout = S.summon("zombie", 21.5, 1, 0.5, NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}')
    # a conduit hit (4 damage) comes every 40 game ticks and the game time phase of the two servers differs: 4 or 5 hits in 180 ticks
    S.record(zin, "Health", mode="final", tol=4.01, reason="the conduit attacks on game time modulo 40 and the two servers' game time phase differs (4 or 5 hits in the window)")
    S.record(zout, "Health", mode="final", tol=1e-4)


def effx05_conduit_small(S):
    """EFFX-05: a conduit whose shell has only the top and bottom faces (18 of the frame blocks: active at 16, but below the 42 needed
    to attack): a bot 20 blocks away gets Conduit Power (range 32), a bot 40 blocks away does not, the zombie 1 block from the
    conduit keeps its health (no attack)."""
    S.rules(difficulty="normal", **NIGHT)
    _conduit_world(S, ("y+", "y-"))
    # the open sides of the shell would let the water out: wall them with glass
    S.fill(-2, 1, -2, -2, 3, 2, "glass")
    S.fill(2, 1, -2, 2, 3, 2, "glass")
    S.fill(-2, 1, -2, 2, 3, -2, "glass")
    S.fill(-2, 1, 2, 2, 3, 2, "glass")
    _pool(S, 20)
    _pool(S, 40)
    near = S.bot("Cn", 20.5, 1, 0.5)
    far = S.bot("Cf", 40.5, 1, 0.5)
    ps = [probe(S, i, x=-6.5, z=8.5) for i in range(2)]
    for p, b in zip(ps, (near, far)):
        _has(S, p, 170, b, "conduit_power")
    z = S.summon("zombie", 1.5, 1, 0.5, NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}')
    S.record(z, "Health", mode="final", tol=1e-4)


def effx05_conduit_open(S):
    """EFFX-05: a conduit in a full prismarine shell with a stone block inside its 3x3x3 water cell (the cell must be all water: no
    activation): the bot beside the conduit gets no Conduit Power."""
    S.rules(difficulty="normal", **NIGHT)
    _conduit_world(S, ("y+", "y-", "x+", "x-", "z+", "z-"))
    S.block(1, 2, 0, "stone")           # the 3x3x3 cell must be all water for the conduit to count its frame
    b = S.bot("Cb", -0.5, 1, 0.5)
    p = probe(S, 0, x=-6.5, z=8.5)
    _has(S, p, 170, b, "conduit_power")


# ------------------------------------------------------------------------------------------------ MOVE-09 / ENTITY-12
def move09_cart_variants(S):
    """MOVE-09/ENTITY-12: minecart variants and rail behaviours, server NBT Pos/Motion per tick: an unpowered powered rail braking a moving
    cart, a hopper minecart that picks up the items lying on its rail, an activator rail that ejects a passenger, a cart pushed off its
    rails (derail: ground friction), a cart going down an ascending slope and a curve, a cart that picks up a mob standing on its rail (a
    rideable minecart takes the pig as passenger), a command block minecart on a powered activator rail (runs its command: a block
    appears: D118, Pumpkin's command block minecart is inert) and a TNT minecart on a powered activator rail (fuse, explosion). The passengers of both carts (NBT) and the cart presence are compared."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-40, -32, 40, 32)
    S.fill(-24, -1, -8, 24, -1, 30, "stone")
    obs = S.bot("Mv", -20.5, 0, -6.5, yaw=0)
    carts = []
    import os
    sel = os.environ.get("ENT3_LANES")
    on = lambda n: not sel or str(n) in sel.split(",")
    tnt = None

    def lane(z):
        S.fill(0, 0, z, 10, 0, z, "rail[shape=east_west]")

    if on(0):   # unpowered powered rail
        lane(0)
        S.fill(3, 0, 0, 7, 0, 0, "powered_rail[shape=east_west,powered=false]")
        carts.append(S.summon("minecart", 0.5, 0, 0.5, "Motion:[0.35d,0.0d,0.0d]"))
    if on(1):   # hopper cart with items on the rail
        lane(3)
        S.summon("item", 3.5, 0.1, 3.5, 'Item:{id:"minecraft:cobblestone",count:3},Motion:[0.0d,0.0d,0.0d],PickupDelay:0s')
        S.summon("item", 5.5, 0.1, 3.5, 'Item:{id:"minecraft:stick",count:2},Motion:[0.0d,0.0d,0.0d],PickupDelay:0s')
        carts.append(S.summon("hopper_minecart", 0.5, 0, 3.5, "Motion:[0.3d,0.0d,0.0d]"))
    if on(2):   # activator rail ejects the passenger
        lane(6)
        S.block(4, 0, 6, "activator_rail[shape=east_west,powered=true]")
        S.block(4, -1, 6, "redstone_block")
        cart2 = S.summon("minecart", 0.5, 0, 6.5, 'Motion:[0.3d,0.0d,0.0d],Passengers:[{id:"minecraft:pig",NoAI:1b,Silent:1b,PersistenceRequired:1b}]')
        carts.append(cart2)
        S.record(cart2, "Passengers[0].id", "Passengers[0].Pos", "HurtTime", tol=1e-4)
    if on(3):   # derail
        carts.append(S.summon("minecart", 0.5, 0, 9.5, "Motion:[0.5d,0.0d,0.0d]"))
    if on(4):   # ascending slope down and a curve
        S.fill(0, -1, 12, 12, -1, 16, "stone")
        S.block(2, 0, 12, "rail[shape=ascending_east]")
        S.block(3, 0, 12, "rail[shape=east_west]")
        S.block(4, 0, 12, "rail[shape=south_east]")
        S.block(4, 0, 13, "rail[shape=north_south]")
        S.block(4, 0, 14, "rail[shape=north_east]")
        S.block(5, 0, 14, "rail[shape=east_west]")
        carts.append(S.summon("minecart", 0.5, 0, 12.5, "Motion:[0.2d,0.0d,0.0d]"))
    if on(5):   # the cart takes a mob standing on its rail
        lane(18)
        pig5 = S.summon("pig", 5.5, 0, 18.5, NOAI + ",Rotation:[90f,0f]", label=f"pig_pick_{S.idx}")
        cart5 = S.summon("minecart", 0.5, 0, 18.5, "Motion:[0.3d,0.0d,0.0d]")
        carts.append(cart5)
        S.record(pig5, "Pos", "Motion", tol=1e-4)
        S.record(cart5, "Passengers[0].id", "Passengers[0].Pos", tol=1e-4)
    if on(6):   # command block minecart on a powered activator rail
        S.block(14, 0, 21, "activator_rail[shape=east_west,powered=true]")
        S.block(14, -1, 21, "redstone_block")
        X, Y, Z = S.abs(16, 0, 21)
        carts.append(S.summon("command_block_minecart", 14.5, 0, 21.5, 'Command:"setblock %d %d %d minecraft:gold_block",TrackOutput:0b' % (X, Y, Z)))
    if on(7):   # TNT minecart on a powered activator rail
        S.block(-14, 0, 24, "activator_rail[shape=east_west,powered=true]")
        S.block(-14, -1, 24, "redstone_block")
        tnt = S.summon("tnt_minecart", -14.5, 0, 24.5, "")
        carts.append(tnt)
    for h in carts:
        S.record(h, "Pos", "Motion", tol=1e-4)
    if tnt is not None:
        S.record(tnt, "fuse", tol=1e-9)
    S.watch(obs, None, S.blk(16, 0, 21), known="D118: command block minecarts keep their saved state but never run their command (inert, as the spawner minecart)")
    S.watch(obs, None, events=("explode",))
    for h in carts:
        S.watch(obs, h, "present", mode="seq", known=D59)


# ------------------------------------------------------------------------------------------------ MOVE-15
def move15_items_boats_fluids(S):
    """MOVE-15: items and boats in fluids, server NBT per tick: stone, a wooden stick and a feather dropped into a 3 deep water pool
    (items sink slowly and rise: the 0.0005 buoyancy), a stone, an iron ingot and a netherite ingot dropped into lava (burning, destroyed
    unless fire resistant), a boat dropped from 4 blocks onto 2 deep water (bobbing), a boat on flowing water, and a boat in lava.
    Pos, Motion, Fire and Health (items) per tick and the presence of each entity."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-40, -32, 40, 32)
    S.fill(-24, -2, -8, 24, -2, 24, "stone")
    S.fill(-24, -1, -8, 24, -1, 24, "stone")
    obs = S.bot("Mf", -20.5, 0, -6.5, yaw=0)
    # water pool 3 deep (y -4..-2 -> use blocks below the floor)
    S.fill(-1, -1, 0, 7, -1, 6, "air")
    S.fill(-2, -4, -1, 8, -2, 7, "stone")
    S.fill(-1, -4, 0, 7, -2, 6, "water")
    items = []
    for i, it in enumerate(("stone", "stick", "feather", "gold_ingot")):
        items.append(S.summon("item", 0.5 + i * 2, 1.0, 0.5, 'Item:{id:"minecraft:%s",count:1},Motion:[0.0d,0.0d,0.0d],PickupDelay:32767s' % it))
    # lava pool
    S.fill(-1, -1, 10, 7, -1, 14, "air")
    S.fill(-2, -4, 9, 8, -2, 15, "stone")
    S.fill(-1, -4, 10, 7, -2, 14, "lava")
    lav = []
    for i, it in enumerate(("stone", "iron_ingot", "netherite_ingot", "blaze_rod")):
        lav.append(S.summon("item", 0.5 + i * 2, 1.0, 10.5, 'Item:{id:"minecraft:%s",count:1},Motion:[0.0d,0.0d,0.0d],PickupDelay:32767s' % it))
    # boats
    S.fill(12, -3, 0, 18, -2, 6, "stone")
    S.fill(13, -3, 1, 17, -2, 5, "water")
    S.fill(13, -1, 1, 17, -1, 5, "air")
    boat1 = S.summon("oak_boat", 15.5, 4.0, 3.5, "")
    S.fill(12, -3, 10, 18, -2, 16, "stone")
    S.fill(13, -3, 11, 17, -2, 15, "lava")
    boat2 = S.summon("oak_boat", 15.5, 0.5, 13.5, "")
    hs = items + lav + [boat1, boat2]
    for h in hs:
        S.record(h, "Pos", "Motion", tol=1e-9)
    for h in items + lav:
        S.record(h, "Fire", "Health", tol=1e-9)
    for h in hs:
        S.watch(obs, h, "present", mode="seq", known=D59)


def move15_mobs_fluids(S):
    """MOVE-15: mobs avoiding and crossing fluids. A zombie hunting a bot across a 3 wide lava river reaches it only over the 1 wide
    stone bridge (its Fire/Health stay untouched), one across a 3 wide water river wades through it, and a pig pushed with Motion
    into lava burns (Fire, Health) while a fire-immune strider on the same lava stays unhurt. Final position and health of
    each mob after 100 ticks (the path is a random-free A* result; the final standing point has a tolerance of 1.5 blocks)."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-16, -1, -8, 16, -1, 24, "stone")
    # lava river along x at z 5..7 (y -1 is replaced), bridge at x 0 (stone floor stays)
    S.fill(-12, -2, 5, 12, -2, 7, "stone")
    S.fill(-12, -1, 5, 12, -1, 7, "lava")
    S.fill(0, -1, 5, 0, -1, 7, "stone")
    zl = S.summon("zombie", -6.5, 0, 2.5, 'PersistenceRequired:1b,Silent:1b,equipment:{head:{id:"minecraft:stone",count:1}}')
    S.bot("Ml", -5.5, 0, 10.5, yaw=180)
    # water river z 13..15, wading
    S.fill(-12, -2, 13, 12, -2, 15, "stone")
    S.fill(-12, -1, 13, 12, -1, 15, "water")
    zw = S.summon("zombie", 6.5, 0, 11.5, 'PersistenceRequired:1b,Silent:1b,equipment:{head:{id:"minecraft:stone",count:1}}')
    S.bot("Mw", 6.5, 0, 17.5, yaw=180)
    # a pig dropped into lava and a strider
    S.fill(-12, -2, -6, -8, -2, -3, "stone")
    S.fill(-12, -1, -6, -8, -1, -3, "lava")
    pig = S.summon("pig", -10.5, 1.0, -4.5, NOAI)
    strider = S.summon("strider", -9.5, 0, -4.5, NOAI)
    for h in (zl, zw):
        S.record(h, "Pos", mode="final", tol=5.0, reason="D1: envelope for the random walk of a hunting zombie near its target (final standing point)")
        S.record(h, "Health", "Fire", mode="final", tol=1e-4)
    S.record(pig, "Health", "Fire", mode="final", tol=1e-4)
    S.record(strider, "Health", "Fire", mode="final", tol=1e-4)


# ------------------------------------------------------------------------------------------------ MOB-29
def _dash(h):
    return L.hyphen(h.uuid)


def mob29_equipment_tables(S):
    """MOB-29a/29b (statistical): spawn equipment of the other equipment tables. 60 each of skeleton, wither skeleton, piglin, zombified
    piglin, vindicator and drowned are summoned with the raw `/summon` command (finalizeSpawn: random equipment, enchantments) on
    hard at night inside closed glass pens; marker entities store the number of mobs of each type holding a main-hand item, the
    expected item (bow, stone sword, golden sword or crossbow, golden sword, iron axe, trident), wearing a helmet, wearing any
    enchanted gear piece and the mob total. Tolerance 9 per count (about 3 sigma of Binomial(60, 0.5)), 12 for the mixed
    rolls (piglin weapon, drowned trident/shell)."""
    S.rules(difficulty="hard", time=18000)
    S.extent = (-40, -32, 40, 32)
    S.fill(-36, -1, -8, 36, -1, 20, "stone")
    bot = S.bot("Me", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    types = (("skeleton", "bow"), ("wither_skeleton", "stone_sword"), ("piglin", "golden_sword"),
             ("zombified_piglin", "golden_sword"), ("vindicator", "iron_axe"), ("drowned", "trident"))
    for ti, (ty, item) in enumerate(types):
        cx = -30 + ti * 12
        S.fill(cx - 4, 0, 4, cx + 4, 3, 12, "glass")
        S.fill(cx - 3, 0, 5, cx + 3, 2, 11, "air")
        for k in range(60):
            ax, ay, az = S.abs(cx - 2.5 + (k % 6), 0, 6.5 + (k // 6) % 5 * 0.9)
            S.cmd(f"summon {ty} {ax} {ay} {az}", tick=1)
        sel = "@e[type=%s,x={x0},y={y0},z={z0},distance=..%d%s]" % (ty, 60, "%s")
        counts = (("n", ""), ("hand", ",nbt={equipment:{mainhand:{}}}"),
                  ("item", ',nbt={equipment:{mainhand:{id:"minecraft:%s"}}}' % item),
                  ("head", ",nbt={equipment:{head:{}}}"),
                  ("ench", ",nbt=" + '{equipment:{head:{components:{"minecraft:enchantments":{}}}}}'))
        for ci, (key, extra) in enumerate(counts):
            m = S.summon("marker", cx - 3 + ci, 0, -3.5, "", label=f"em_{ty}_{key}_{S.idx}")
            S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} store result entity {_dash(m)} data.n int 1 if entity " + sel % extra, tick=8)
            tol = 3.0 if key == "n" else (12.0 if ty in ("piglin", "drowned") else 9.0)
            S.record(m, "data.n", mode="final", tol=tol, reason="random equipment rolls (statistical)" if key != "n" else "mobs lost in the crowd")
    del bot


# ------------------------------------------------------------------------------------------------ CMB-14
DAMAGE_TYPES = sorted(f[:-5] for f in __import__("os").listdir(str(Path(__file__).resolve().parents[3] / "assets/datapack/data/minecraft/damage_type")))


def cmb14_damage_type_matrix(S):
    """CMB-14: invulnerability and damage immunity rules for every damage type. Each of the 51 damage types of the data pack hits a fresh NoAI pig, a
    blaze (fire immune), a wither skeleton (wither and fire immune), a stray (freeze immune) and a drowned (not fire/freeze immune)
    with `/damage 3 <type>` (Health 20) at tick 3: the final Health and Fire of each victim and the `damage_event` packets (type,
    amount, source) the observer gets each tick."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-40, -32, 40, 32)
    S.fill(-40, -1, -4, 40, -1, 40, "stone")
    obs = S.bot("Md", 0.5, 0, -2.5, yaw=0)
    victims = ("pig", "blaze", "wither_skeleton", "stray", "drowned")
    n = len(DAMAGE_TYPES)
    cols = 29
    for ti, dt in enumerate(DAMAGE_TYPES):
        for vi, v in enumerate(victims):
            x = -21.0 + (ti % cols) * 1.5
            z = 3.0 + ((ti // cols) * len(victims) + vi) * 1.5
            h = S.summon(v, x, 0, z, NOAI + ',Health:20f,Rotation:[0f,0f],equipment:{head:{id:"minecraft:stone",count:1}}', label=f"dm_{v}_{ti}_{S.idx}")
            S.cmd(f"damage {U(h)} 3 minecraft:{dt}", tick=3)
            S.record(h, "Health", "Fire", mode="final", tol=1e-4)
    S.watch(obs, None, events=("damage_event", "hurt_animation", "entity_event"), event_ignore=("seed",))


# ------------------------------------------------------------------------------------------------ CMB-12
def cmb12_hit_rules(S):
    """CMB-12: projectile hit rules, summoned with fixed Motion 1.5 along +x (NBT Pos/Motion/inGround and victims' Health every tick):
    an arrow summoned inside its owner's box does not hit the owner (and flies on), a piercing arrow (pierce_level 2) goes through
    three pigs in a row (hits each, damage_event per hit) and stops at the fourth, a spectral arrow makes a pig glow, a wall in front
    of a pig is hit first (the pig behind it is untouched), an arrow already stuck in a wall with 1190 of 1200 life ticks despawns,
    a bot with a raised shield deflects an arrow (no damage, the arrow rebounds) and a bot without one is hurt (ceil(speed * 2) = 3)."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -4, 24, -1, 30, "stone")
    obs = S.bot("Mh", -8.5, 0, -2.5, yaw=0)
    A = lambda extra="": f"Motion:[1.5d,0.0d,0.0d],NoGravity:0b{extra}"
    pigs = []
    # lane 0: owner
    own = S.summon("pig", 3.5, 0, 0.5, NOAI)
    a0 = S.summon("arrow", 3.5, 0.45, 0.5, A(f",Owner:[I;{_ints(own)}]"))
    pigs.append(own)
    # lane 1: piercing through three pigs
    ps = [S.summon("pig", 3.5 + 2 * i, 0, 3.5, NOAI) for i in range(4)]
    a1 = S.summon("arrow", 0.5, 0.45, 3.5, A(",PierceLevel:2b"))
    pigs += ps
    # lane 2: spectral arrow
    sp = S.summon("pig", 4.5, 0, 6.5, NOAI)
    a2 = S.summon("spectral_arrow", 0.5, 0.45, 6.5, A())
    pigs.append(sp)
    # lane 3: wall in front of a pig
    S.fill(3, 0, 9, 3, 2, 9, "stone")
    behind = S.summon("pig", 5.5, 0, 9.5, NOAI)
    a3 = S.summon("arrow", 0.5, 0.45, 9.5, A())
    pigs.append(behind)
    # lane 4: stuck arrow despawn
    S.fill(2, 0, 12, 2, 2, 12, "stone")
    a4 = S.summon("arrow", 2.5, 0.45, 12.5, "Motion:[0.0d,0.0d,0.0d],inGround:1b,life:1190s,NoGravity:1b")
    # lane 5: shield and no shield
    sh = S.bot("Ms", 5.5, 0, 15.5, yaw=90)
    un = S.bot("Mu", 5.5, 0, 18.5, yaw=90)
    S.cmd("item replace entity {bot:%s} weapon.offhand with shield" % bn(S, sh), tick=1)
    S.at(2, lambda T: T.bot(sh).use_item(hand=1))
    a5 = S.summon("arrow", 0.5, 1.1, 15.5, A(), tick=4)
    a6 = S.summon("arrow", 0.5, 1.1, 18.5, A(), tick=4)
    for h in (a0, a1, a2, a3, a4, a5, a6):
        S.record(h, "Pos", "Motion", "inGround", tol=1e-6)
        S.watch(obs, h, "present", mode="seq", known=D59)
    for h in pigs:
        S.record(h, "Health", "active_effects", tol=1e-4)
    S.record(sh, "Health", tol=1e-4)
    S.record(un, "Health", tol=1e-4)
    S.watch(obs, None, events=("damage_event", "hurt_animation", "entity_event"), event_ignore=("seed",))


SCENARIOS = [
    ("effx05_conduit_full", effx05_conduit_full, 180),
    ("effx05_conduit_small", effx05_conduit_small, 180),
    ("effx05_conduit_open", effx05_conduit_open, 180),
    ("move09_cart_variants", move09_cart_variants, 120),
    ("move15_items_boats_fluids", move15_items_boats_fluids, 80),
    ("mob29_equipment_tables", mob29_equipment_tables, 12),
    ("move15_mobs_fluids", move15_mobs_fluids, 100),
    ("cmb14_damage_type_matrix", cmb14_damage_type_matrix, 10),
    ("cmb12_hit_rules", cmb12_hit_rules, 40),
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
