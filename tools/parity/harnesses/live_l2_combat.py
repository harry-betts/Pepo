"""Live L2 combat traces (full per-tick traces, vanilla 26.3 server vs Pumpkin, bots): damage-by-difficulty matrix
(CMB-16), environmental damage (CMB-14: falls, drowning, cactus, lava, wither, poison, magma, suffocation), melee
weapon/enchantment matrix (PLAYER-05/ENCH-02) and arrow matrix (CMB-02, summoned arrows with fixed Motion, no bow draw).
Everything is compared every tick with tolerance 0 (no random draw is involved: no crits, no mob AI). Machinery:
`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l2_combat"
AREA = "L2 combat full traces: difficulty damage matrix, environmental damage, melee and arrow matrices (live, bot)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
BIG = NOAI + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bn(S, bot)}}} {slot} with {item}", tick=tick)


# ------------------------------------------------------------------------------------------------ CMB-16
DAMAGE_CASES = [          # (damage type, caused by the zombie?)
    ("minecraft:mob_attack", True),
    ("minecraft:mob_attack", False),
    ("minecraft:arrow", True),
    ("minecraft:explosion", False),
    ("minecraft:generic", False),
    ("minecraft:in_fire", False),
    ("minecraft:starve", False),
    ("minecraft:thorns", True),
]


def _difficulty(difficulty):
    def build(S):
        S.rules(difficulty=difficulty, **NIGHT)
        src = S.summon("zombie", 0.5, 0, 6.5, NOAI)
        u = L.hyphen(src.uuid)
        for i, (dtype, by) in enumerate(DAMAGE_CASES):
            x = -7 + 2 * i + 0.5
            b = S.bot(f"Dm{i}", x, 0, 0.5)
            tail = f" by {u}" if by else ""
            S.cmd(f"damage {{bot:Dm{i}}} 5 {dtype}{tail}", tick=3)
            S.cmd(f"damage {{bot:Dm{i}}} 4 {dtype}{tail}", tick=20)     # after the 10 tick invulnerability window
            S.record(b, "Health", "HurtTime", "AbsorptionAmount")
            S.watch(b, None, "health", events=("damage_event",), event_self=True)
    return build


cmb16_easy = _difficulty("easy")
cmb16_normal = _difficulty("normal")
cmb16_hard = _difficulty("hard")
cmb16_easy.__doc__ = ("CMB-16: `/damage` of 5 then 4 (tick 3 / 20) of mob_attack (by a zombie and sourceless), arrow, explosion, "
                      "generic, in_fire, starve and thorns on eight bots, difficulty EASY: Health, HurtTime and damage_event "
                      "per tick (difficulty scaling min(d/2+1, d) for scaling types, none for the rest).")
cmb16_normal.__doc__ = cmb16_easy.__doc__.replace("EASY", "NORMAL")
cmb16_hard.__doc__ = cmb16_easy.__doc__.replace("EASY", "HARD (x1.5 for scaling types)")


# ------------------------------------------------------------------------------------------------ CMB-14
def _arc(h):
    """Client free-fall heights above the landing point for a fall from `h` blocks (vy=(vy-0.08)*0.98), last = 0."""
    ys, y, vy = [], float(h), 0.0
    while y > 0:
        vy = (vy - 0.08) * 0.98
        y += vy
        ys.append(max(y, 0.0))
    return ys


FALLS = [   # (height, boots, floor block under the bot, extra setup)
    (3, None, None), (4, None, None), (8, None, None), (20, None, None),
    (8, "feather_falling", None), (20, "feather_falling", None),
    (20, None, "hay_block"), (20, None, "water"),
]


KI_WATER = "D2: KI live_l2_combat: vanilla applies fall damage when the landing packet is processed before the water-state update (client-driven landing in water); Pumpkin resets first"


def cmb14_fall_damage(S):
    """CMB-14 (falls): bots teleported to 3/4/8/20 blocks above the floor then moved along the client free-fall arc with
    on_ground=False and a final on_ground=True packet (server-side fall distance, no bot physics): plain, feather falling IV
    boots, hay bale (x0.2) and water landings. Health, fall_distance, HurtTime and damage_event every tick."""
    S.rules(difficulty="normal", **NIGHT)
    for i, (h, boots, floor) in enumerate(FALLS):
        cx = -7 + 2 * i
        b = S.bot(f"Fd{i}", cx + 0.5, 0, 0.5)
        if boots:
            give(S, b, "armor.feet", "iron_boots[enchantments={feather_falling:4}]")
        if floor == "hay_block":
            S.block(cx, -1, 0, "hay_block")
        if floor == "water":
            S.block(cx, 0, 0, "water")
            for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                S.fill(cx + dx, 0, dz, cx + dx, 1, dz, "stone")
        X, Y, Z = S.abs(cx + 0.5, 0, 0.5)
        S.cmd(f"tp {{bot:Fd{i}}} {X} {Y + h} {Z}", tick=2)
        arc = _arc(h)
        t0 = 6

        def mv(T, b=b, X=X, Y=Y, Z=Z, arc=arc, t0=t0):
            k = T.tick - t0
            if 0 <= k < len(arc):
                T.bot(b).move(x=X, y=Y + arc[k], z=Z, on_ground=(arc[k] == 0.0))
        S.every(t0, t0 + len(arc), mv)
        known = KI_WATER if floor == "water" else ""
        S.record(b, "fall_distance", tol=1e-6, known=known)   # Pumpkin keeps the fall distance as f32 (vanilla double)
        S.record(b, "Health", "HurtTime", known=known)
        S.watch(b, None, "health", events=("damage_event",), event_self=True, known=known)


def cmb14_env_damage(S):
    """CMB-14 (static environment): cactus in the bot's cell, lava for 6 ticks (lava damage + 15 s of burning), wither II
    (damage every 10 ticks), poison II (stops at half a heart), a magma block floor (hot floor) and a stone block in the
    head cell (in_wall): Health, Fire, HurtTime and damage_event every tick. Cactus/lava/stone are placed at tick 2 so the
    bots never spawn inside a block."""
    S.rules(difficulty="normal", **NIGHT)
    names = ["cactus", "lava", "wither", "poison", "magma", "wall"]
    for i, n in enumerate(names):
        cx = -6 + 2 * i
        b = S.bot(f"Ev{i}", cx + 0.5, 0, 0.5)
        X, Y, Z = S.abs(cx, 0, 0)
        if n == "cactus":
            S.block(cx, -1, 0, "sand")
            S.cmd(f"setblock {X} {Y} {Z} cactus", tick=2)
        elif n == "lava":
            S.cmd(f"setblock {X} {Y} {Z} lava", tick=2)
            S.cmd(f"setblock {X} {Y} {Z} air", tick=8)
        elif n == "wither":
            S.cmd(f"effect give {{bot:Ev{i}}} wither 5 2 true", tick=2)
        elif n == "poison":
            S.cmd(f"effect give {{bot:Ev{i}}} poison 6 1 true", tick=2)
        elif n == "magma":
            # placed at tick 8 (not at join): the bot's "client loaded" moment differs by a few ticks between the servers and a
            # still-loading player takes no damage on Pumpkin, which would shift the whole series
            S.cmd(f"setblock {X} {Y - 1} {Z} magma_block", tick=8)
        elif n == "wall":
            S.cmd(f"setblock {X} {Y + 1} {Z} stone", tick=2)
        S.record(b, "Health", "Fire", "HurtTime", "active_effects")
        S.watch(b, None, "health", events=("damage_event",), event_self=True)


def cmb14_drown(S):
    """CMB-14 (drowning): a bot with its head in an enclosed 2-high water column: Air drops by one per tick from 300, then
    drowning damage every second (Air resets to 0 -> -20 steps). Health, Air and damage_event every tick."""
    S.rules(difficulty="normal", **NIGHT)
    b = S.bot("Dr", 0.5, 0, 0.5)
    # the water is placed at tick 2 (not at setup): a bot standing in water at join drowns for a number of join-phase ticks that
    # differs between runs and servers (Air at tick 0 was 225..230), which shifted the whole series
    X, Y, Z = S.abs(0, 0, 0)
    S.cmd(f"fill {X} {Y} {Z} {X} {Y + 1} {Z} water", tick=2)
    for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        S.fill(dx, 0, dz, dx, 1, dz, "stone")
    S.record(b, "Health", "Air", "HurtTime")
    S.watch(b, None, "health", events=("damage_event",), event_self=True)


# ------------------------------------------------------------------------------------------------ PLAYER-05 / ENCH-02
MELEE = [   # (item, sprint)
    ("wooden_sword", False),
    ("iron_sword", False),
    ("netherite_sword", False),
    ("iron_sword[enchantments={sharpness:5}]", False),
    ("iron_sword[enchantments={knockback:2}]", False),
    ("iron_sword[enchantments={fire_aspect:1}]", False),
    ("iron_sword", True),
    (None, False),
]


def player05_melee_matrix(S):
    """PLAYER-05/ENCH-02: eight bots each hit their own 100 HP NoAI zombie twice (ticks 20 and 40, attack cooldown full;
    the second hit is outside the invulnerability window): wooden/iron/netherite sword, sharpness V, knockback II, fire
    aspect I, a sprint hit (sprint knockback, sprint reset) and a bare fist. Target Health, HurtTime, Fire, Motion and Pos
    every tick plus the observer's damage_event / hurt_animation / entity_event / animate packets."""
    S.rules(difficulty="hard", **NIGHT)
    obs = None
    for i, (item, sprint) in enumerate(MELEE):
        x = -7 + 2 * i + 0.5
        b = S.bot(f"Pm{i}", x, 0, 0.5, yaw=0)
        obs = obs or b
        z = S.summon("zombie", x, 0, 2.5, BIG)
        if item:
            give(S, b, "hotbar.0", item)
        if sprint:
            S.at(18, lambda T, b=b: T.bot(b).sprint(True))

        def hit(T, b=b, z=z):
            T.bot(b).look_at_entity(T.eid(z))
            T.bot(b).attack(T.eid(z))
        S.at(20, hit)
        S.at(40, hit)
        S.record(z, "Health", "HurtTime", "Fire", "Motion")
        S.record(z, "Pos", tol=1e-9)
    S.watch(obs, None, events=("damage_event", "hurt_animation", "entity_event", "animate"),
            known="D58: KI live_l2_combat: a stray vanilla rabbit (unlabelled entity) sends entity_event 1 near the lanes")


# ------------------------------------------------------------------------------------------------ CMB-02
WEAPON = 'weapon:{id:"minecraft:bow",count:1,components:{"minecraft:enchantments":{%s}}}'
ARROWS = [   # (entity type, extra NBT, motion z)
    ("arrow", "", -2.0),
    ("arrow", WEAPON % '"minecraft:power":3', -2.0),
    ("arrow", WEAPON % '"minecraft:punch":2', -2.0),
    ("arrow", "Fire:100s", -2.0),
    ("arrow", WEAPON % '"minecraft:power":3,"minecraft:punch":2', -2.0),
    ("arrow", "damage:5.0d", -2.0),
    ("spectral_arrow", "", -2.0),
    ("arrow", "", -3.0),
]


def cmb02_bow_matrix(S):
    """CMB-02: bows cannot be drawn by the client bot, so arrows are summoned (tick 5, 4 blocks from the target) with fixed
    Motion and hit eight 100 HP NoAI zombies: plain, power III (weapon component), punch II, flame (Fire:100s), power III +
    punch II, damage 5.0, spectral arrow (glowing effect) and a speed-3 arrow (ceil(3 * 2) = 6). No crit (random bonus
    damage). Target Health/HurtTime/Fire/Motion/active_effects, arrow Pos/Motion/inGround every tick, and the observer's
    damage_event/hurt_animation/entity_event packets. Infinity only affects the pickup flag at shoot time, not reproduced
    here; the enchantment `weapon` component NBT path is an assumption of the 26.3 arrow format."""
    S.rules(difficulty="hard", **NIGHT)
    obs = S.bot("Bw", 0.5, 0, -6.5, yaw=0)
    for i, (etype, extra, mz) in enumerate(ARROWS):
        x = -7 + 2 * i + 0.5
        z = S.summon("zombie", x, 0, 2.5, BIG)
        nbt = f"Motion:[0.0d,0.0d,{mz}d],pickup:0b,crit:0b" + ("," + extra if extra else "")
        a = S.summon(etype, x, 0.9, 6.5, nbt, tick=5)
        S.record(z, "Health", "HurtTime", "Fire", "Motion", "active_effects")
        S.record(z, "Pos", tol=1e-9)
        S.record(a, "Pos", "Motion", "inGround", tol=1e-9)
    S.watch(obs, None, events=("damage_event", "hurt_animation", "entity_event"))

# ------------------------------------------------------------------------------------------------ CMB-10a / CMB-12
PROJ = (("arrow", "pickup:0b,crit:0b"), ("spectral_arrow", "pickup:0b,crit:0b"), ("snowball", ""), ("egg", ""),
        ("splash_potion", 'Item:{id:"minecraft:splash_potion",count:1,components:{potion_contents:{potion:"minecraft:water"}}}'),
        ("experience_bottle", ""))


def cmb12_projectile_physics(S):
    """CMB-12: projectile physics core, summoned with fixed Motion (no random inaccuracy), NBT Pos/Motion/inGround every tick
    at tolerance 1e-9: free flight (gravity 0.05 arrows / 0.03 throwables / 0.07 bottle / 0.05 potion, drag 0.99), flight into
    a 3 deep water pool (water drag 0.6 arrows / 0.8 throwables, sinking) and flight into an obsidian wall (arrow sticks with
    inGround and the shake timer, throwables vanish; removal tick). Six kinds per setup, three setups."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.bot("Pf", 0.5, 0, -7.5, yaw=0)
    S.fill(-10, -1, -2, 10, -1, 19, "stone")
    S.fill(-10, 0, 15, 10, 6, 15, "obsidian")
    # a closed 3 deep water pool (walls and floor: no water spills over the rim, so no flow current at the edge)
    S.fill(-10, -4, 19, 10, 0, 31, "stone")
    S.fill(-9, -3, 20, 9, -1, 30, "water")
    S.fill(-9, 0, 20, 9, 0, 30, "air")
    for i, (kind, extra) in enumerate(PROJ):
        x = -5 + 2 * i + 0.5
        a = S.summon(kind, x, 1.5, 0.5, "Motion:[0.0d,0.3d,0.6d]" + ("," + extra if extra else ""), tick=2)     # free flight
        S.record(a, "Pos", "Motion", "inGround", tol=1e-9)
        a = S.summon(kind, x, 3.5, 24.5, "Motion:[0.0d,-0.2d,0.05d]" + ("," + extra if extra else ""), tick=2)  # into the pool
        S.record(a, "Pos", "Motion", "inGround", tol=1e-9)
        a = S.summon(kind, x, 3.5, 8.5, "Motion:[0.0d,0.0d,1.0d]" + ("," + extra if extra else ""), tick=2)     # into the wall
        S.record(a, "Pos", "Motion", "inGround", tol=1e-9)


def cmb10a_fireball_flight(S):
    """CMB-10a: fireball flight and impact timing: large fireballs with `acceleration_power` 0.1 / 0.0 / 0.05 and Motion
    0.2 / 0.5 / 0 fly toward an obsidian wall (power 1 explosion that destroys nothing): NBT Pos/Motion every tick until the
    impact removes them (impact tick), the observer's presence/position/motion view and the `explode` packet's center and radius
    (the destroyed-block list and knockback are random-free here: obsidian). A small fireball (0.3 gravity-free flight) and a
    dragon fireball fly the same lane."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    obs = S.bot("Fb", 0.5, 0, -8.5, yaw=0)
    S.fill(-9, -1, -2, 9, -1, 20, "stone")
    S.fill(-9, 0, 14, 9, 6, 14, "obsidian")
    cases = (("fireball", "ExplosionPower:1b,Motion:[0.0d,0.0d,0.2d],acceleration_power:0.1d"),
             ("fireball", "ExplosionPower:1b,Motion:[0.0d,0.0d,0.5d],acceleration_power:0.0d"),
             ("fireball", "ExplosionPower:1b,Motion:[0.0d,0.0d,0.0d],acceleration_power:0.05d"),
             ("small_fireball", "Motion:[0.0d,0.0d,0.5d],acceleration_power:0.1d"),
             ("dragon_fireball", "Motion:[0.0d,0.0d,0.5d],acceleration_power:0.1d"))
    for i, (kind, nbt) in enumerate(cases):
        x = -6 + 3 * i + 0.5
        h = S.summon(kind, x, 1.5, 2.5, nbt, tick=2)
        S.record(h, "Pos", "Motion", tol=1e-9)
        S.watch(obs, h, "present", "pos", "motion", tol=1e-4, mode="shift", shift=1,
                known="D58: the vanilla bot's per-tick view of a fresh projectile races between the add packet and the first tracker pass (KNOWN_ISSUES entity11), the NBT rows above are exact")
    S.watch(obs, None, events=("explode",), event_ignore=("rest", "blocks", "pos"), event_shift=1)


SCENARIOS = [
    ("cmb16_easy", cmb16_easy, 40),
    ("cmb16_normal", cmb16_normal, 40),
    ("cmb16_hard", cmb16_hard, 40),
    ("cmb14_fall_damage", cmb14_fall_damage, 45),
    ("cmb14_env_damage", cmb14_env_damage, 110),
    ("cmb14_drown", cmb14_drown, 345),
    ("player05_melee_matrix", player05_melee_matrix, 60),
    ("cmb02_bow_matrix", cmb02_bow_matrix, 25),
    ("cmb12_projectile_physics", cmb12_projectile_physics, 60),
    ("cmb10a_fireball_flight", cmb10a_fireball_flight, 60),
]


def _floor(build):
    """Bots outside the 17x17 arena floor (the cmb12/cmb10a observers) hover over air while vanilla joins them in real time and
    vanilla kicks a floating player after 80 ticks ("flying"): every scenario gets a 49x49 stone floor first (a scenario's own
    fills come later and override it)."""
    import functools

    @functools.wraps(build)
    def f(S):
        S.fill(-24, -1, -24, 24, -1, 24, "stone")
        return build(S)
    return f


SCENARIOS = [(n, _floor(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
