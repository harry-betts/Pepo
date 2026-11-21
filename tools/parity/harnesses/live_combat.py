"""Live combat smoke traces (pass A, L1): melee cooldown/crit/sweep/hurt time/kill credit/reach, shield, bow, crossbow,
trident, thrown items, fishing, death handling, difficulty scaling, ranged/component enchantments. One bot per scenario
(two for the shield-disable case) against NoAI targets on a vanilla 26.3 server and on Pumpkin (`tools/parity/live_lib.py`,
METHODS.md "Writing a live scenario"). Night (no zombie sun burn), hard difficulty (`/damage` scaling).
`LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>` as for live_trace."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_combat"
AREA = "player combat, ranged weapons, death and enchantment effects (live vanilla server vs Pumpkin, bot)"

RULES = dict(difficulty="hard", time=18000)
KI_ORDER = "D59: KI live_trace: player tick order"
KI_PHYS = "D2: KI live_trace: server-side player physics"
KI_TRACK = "D56: KI live_trace: entity tracker cadence"
KI_HURTYAW = "D52: KI live_trace: hurt_animation yaw"
KI_SAVE = "B8: KI live_trace: player equipment saved twice"

TARGET = "PersistenceRequired:1b,NoAI:1b,Rotation:[180f,0f]"


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bot.label[:-len(str(S.idx))]}}} {slot} with {item}", tick=tick)


def uuid_ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16)) for i in range(0, 32, 8))


def _jump_arc():
    ys, y, vy = [], 0.0, 0.42
    while True:
        y += vy
        vy = (vy - 0.08) * 0.98
        if y <= 0:
            return ys
        ys.append(y)


def melee_cooldown(S):
    """CMB-01a/01e/PLAYER-05/ENTITY-03: full-strength iron sword hit (tick 2), a second hit inside the 10-tick
    invulnerability window (tick 6, ignored: lower damage), a late hit (tick 30), and a partially charged hit on a second
    zombie 4 ticks after an attack (attack strength scale). Damage, HurtTime and knockback are deterministic."""
    S.rules(**RULES)
    bot = S.bot("Mc", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, TARGET)
    b = S.summon("zombie", 3.5, 0, 2.5, TARGET)
    give(S, bot, "hotbar.0", "iron_sword")
    S.at(2, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(13, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(26, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(30, lambda T: T.bot(bot).attack(T.eid(b)))
    S.record(a, "Health", "HurtTime")
    S.record(b, "Health", "HurtTime")
    S.record(a, "Motion", "Pos")
    S.watch(bot, None, events=("damage_event", "animate"))
    S.watch(bot, a, "meta.DATA_HEALTH_ID")


def melee_crit(S):
    """CMB-01b: the bot jumps (move packets along the jump arc, server-side fall distance) and attacks while falling:
    critical hit (x1.5, `animate` CRITICAL_HIT, crit sound). A grounded hit on a second zombie is not critical."""
    S.rules(**RULES)
    # a pillar touching the bot's box: vanilla's floating check (`noBlocksAround`) runs on wall-clock connection
    # ticks while the harness steps slowly, so a free jump would be kicked for flying
    S.fill(-1, 0, 0, -1, 2, 0, "stone")
    bot = S.bot("Cr", 0.34, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.34, 0, 2.5, TARGET)
    b = S.summon("zombie", -2.5, 0, 2.5, TARGET)
    give(S, bot, "hotbar.0", "iron_sword")
    arc = _jump_arc()
    X, Y, Z = S.abs(0.34, 0, 0.5)

    def mv(T):
        i = T.tick - 2
        y = arc[i] if 0 <= i < len(arc) else 0.0
        T.bot(bot).move(x=X, y=Y + y, z=Z, on_ground=not (0 <= i < len(arc)))
    S.every(2, 2 + len(arc) + 1, mv)
    S.at(2 + 8, lambda T: T.bot(bot).attack(T.eid(a)))          # falling half of the arc
    S.at(40, lambda T: T.bot(bot).attack(T.eid(b)))
    S.record(a, "Health", "HurtTime")
    S.record(b, "Health", "HurtTime")
    S.watch(bot, None, events=("animate", "damage_event"))
    S.watch(bot, None, events=("sound",), event_ignore=("pitch",))


def melee_sweep(S):
    """CMB-01c: grounded full-strength sword hit with a second zombie next to the target: sweep damage on the neighbour,
    sweep particles and sound. An axe hit (no sweep) on a third pair."""
    S.rules(**RULES)
    bot = S.bot("Sw", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, TARGET)
    b = S.summon("zombie", 1.4, 0, 2.9, TARGET)
    give(S, bot, "hotbar.0", "iron_sword")
    S.at(2, lambda T: T.bot(bot).attack(T.eid(a)))
    S.record(a, "Health")
    S.record(b, "Health", "HurtTime")
    S.watch(bot, None, events=("level_particles",), event_ignore=("pos",))
    S.watch(bot, None, events=("sound",), event_ignore=("pitch",))


def melee_kill_reach(S):
    """CMB-01f/01g/ENTITY-01: a 1-health zombie killed by the bot (death, DeathTime, removal, xp orbs only on a player
    kill), a zombie 4.5 blocks away (inside the 3+3 interaction buffer: hit) and one 7 blocks away (rejected)."""
    S.rules(**RULES)
    bot = S.bot("Kr", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, TARGET + ",Health:1f")
    near = S.summon("zombie", 4.5, 0, 2.5, TARGET)
    far = S.summon("zombie", -6.5, 0, 3.5, TARGET)
    give(S, bot, "hotbar.0", "iron_sword")
    S.at(2, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(20, lambda T: T.bot(bot).attack(T.eid(near)))
    S.at(40, lambda T: T.bot(bot).attack(T.eid(far)))
    S.record(a, "Health", "DeathTime")
    S.record(near, "Health")
    S.record(far, "Health")
    S.watch(bot, a, "present")
    S.watch(bot, "experience_orb#1", "present", mode="seq", reason="orb split and motion are random draws")
    S.watch(bot, None, events=("entity_event",))


def shield_block(S):
    """CMB-07/CMB-01d: bot A raises a shield (offhand) facing +z; an arrow from the front is blocked after the 5-tick
    block delay (no damage, shield durability, block sound), then bot B hits A with an axe (blocked, shield disabled:
    cooldown packet)."""
    S.rules(**RULES)
    # the observer b joins FIRST (debug25: vanilla does not tell a later joiner about earlier stationary bots)
    b = S.bot("Sb", 1.1, 0, 1.6, yaw=150)
    a = S.bot("Sa", 0.5, 0, 0.5, yaw=0)
    give(S, a, "weapon.offhand", "shield")
    give(S, b, "hotbar.0", "iron_axe")
    S.at(2, lambda T: T.bot(a).use_item(hand=1))
    arrow = S.summon("arrow", -1.5, 1.2, 8.5, "pickup:0b,crit:0b,Motion:[0.25d,0.03d,-1.0d]", tick=10)
    S.at(40, lambda T: T.bot(b).attack(T.bot(a).entity_id))
    S.record(a, "Health", "equipment")
    S.record(arrow, "Pos", "Motion", tol=1e-9)
    S.watch(a, None, "health", events=("cooldown", "damage_event"))
    S.watch(b, a, "meta.DATA_LIVING_ENTITY_FLAGS")
    S.watch(a, None, events=("sound",), event_ignore=("pitch",))


def bow_shot(S):
    """CMB-02/ENCH-04: full draw (25 ticks) of a plain bow and of an infinity+flame+power bow at NoAI zombies 10 blocks
    ahead. Arrow consumed (plain) / kept (infinity), target hurt, set on fire (flame). The arrow's initial direction has
    a Gaussian inaccuracy and a full-draw crit adds a random bonus: damage is compared within 5."""
    S.rules(**RULES)
    bot = S.bot("Bw", 0.5, 0, 0.5, yaw=0)
    z1 = S.summon("zombie", 0.5, 0, 10.5, TARGET)
    z2 = S.summon("zombie", 6.5, 0, 10.5, TARGET)
    give(S, bot, "hotbar.0", "bow")
    give(S, bot, "hotbar.1", "bow[enchantments={infinity:1,flame:1,power:5}]")
    give(S, bot, "hotbar.8", "arrow 16")
    S.at(2, lambda T: T.bot(bot).use_item())
    S.at(28, lambda T: T.bot(bot).release_use())
    S.at(40, lambda T: (T.bot(bot).hotbar(1), T.bot(bot).look_at(*S.abs(6.5, 1.0, 10.5))))
    S.at(42, lambda T: T.bot(bot).use_item())
    S.at(68, lambda T: T.bot(bot).release_use())
    S.record(bot, "Inventory", "SelectedItemSlot")
    S.record(z1, "Health", tol=5, mode="final")
    S.record(z2, "Health", tol=8, mode="final")
    S.record(z2, "HasVisualFire", mode="seq")
    S.record(z2, "Fire", mode="final", tol=20)
    S.watch(bot, None, "slot.44", "slot.36", "slot.37")
    S.watch(bot, "arrow#1", "present", mode="seq", reason="flight time depends on the inaccuracy draw")


def crossbow_shot(S):
    """CMB-03/ENCH-04: crossbow charged by holding use for 26 ticks (charge 25), `charged_projectiles` component, then
    fired; a multishot+quick charge III crossbow (10-tick charge) fires three arrows."""
    S.rules(**RULES)
    bot = S.bot("Xb", 0.5, 0, 0.5, yaw=0)
    S.summon("zombie", 0.5, 0, 12.5, TARGET)
    give(S, bot, "hotbar.0", "crossbow")
    give(S, bot, "hotbar.1", "crossbow[enchantments={multishot:1,quick_charge:3}]")
    give(S, bot, "hotbar.8", "arrow 16")
    S.at(2, lambda T: T.bot(bot).use_item())
    S.at(30, lambda T: T.bot(bot).release_use())
    S.at(34, lambda T: T.bot(bot).use_item())
    S.at(40, lambda T: T.bot(bot).hotbar(1))
    S.at(42, lambda T: T.bot(bot).use_item())
    S.at(55, lambda T: T.bot(bot).release_use())
    S.at(58, lambda T: T.bot(bot).use_item())
    S.record(bot, "Inventory")
    # slot changes land one tick apart (vanilla handles packets at the end of the tick); the enchantment map order of slot 37
    # is a hash order of vanilla's holders (debug16: not compared by index)
    S.watch(bot, None, "slot.36", "slot.44", mode="shift", shift=1)
    for i in (1, 2, 3, 4):
        S.watch(bot, f"arrow#{i}", "present", mode="seq", reason="flight time depends on the inaccuracy draw")


def trident_throw(S):
    """CMB-04/ENCH-04: a loyalty III trident thrown (use held 12 ticks) at a NoAI zombie 6 blocks ahead: 8 damage,
    trident returns to the bot and is picked up."""
    S.rules(**RULES)
    bot = S.bot("Tr", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 6.5, TARGET)
    give(S, bot, "hotbar.0", "trident[enchantments={loyalty:3}]")
    S.at(2, lambda T: T.bot(bot).look_at(*S.abs(0.5, 1.0, 6.5)))
    S.at(3, lambda T: T.bot(bot).use_item())
    S.at(16, lambda T: T.bot(bot).release_use())
    S.record(z, "Health", mode="seq")
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, "trident#1", "present", mode="seq", reason="throw inaccuracy draw")
    S.watch(bot, None, "slot.36", mode="seq")


def thrown_items(S):
    """CMB-09: summoned snowball into a NoAI blaze (3 damage), and an ender pearl owned by the bot dropped next to it:
    the bot is teleported to the landing point and takes 5 damage."""
    S.rules(**RULES)
    bot = S.bot("Th", 0.5, 0, 0.5, yaw=0)
    bl = S.summon("blaze", 0.5, 0, 5.5, TARGET)
    S.summon("snowball", 0.5, 1.0, 8.5, "Motion:[0.0d,0.0d,-1.0d]", tick=2)
    S.summon("ender_pearl", 3.5, 3, 3.5, f"Owner:[I;{uuid_ints(bot)}],Motion:[0.0d,-0.3d,0.0d]", tick=4)
    S.record(bl, "Health", "HurtTime")
    S.record(bot, "Health", mode="shift", shift=1)
    S.record(bot, "Pos", mode="final")
    S.watch(bot, None, "health", mode="shift", shift=1, events=("damage_event",))


def fishing(S):
    """CMB-11: cast a fishing rod (bobber entity), retrieve it after it landed on the floor (rod takes 2 damage for a
    grounded bobber) and cast/retrieve again in the air quickly (no damage)."""
    S.rules(**RULES)
    bot = S.bot("Fi", 0.5, 0, 0.5, yaw=0, pitch=-30)
    give(S, bot, "hotbar.0", "fishing_rod")
    S.at(2, lambda T: T.bot(bot).use_item())
    S.at(50, lambda T: T.bot(bot).use_item())
    S.record(bot, "Inventory", mode="seq")
    S.watch(bot, "fishing_bobber#1", "present", mode="seq", reason="cast velocity is a random draw")


def death_drops(S):
    """CMB-15/PLAYER-07/ENCH-05: `/kill` of a bot holding stone and a vanishing-curse sword with 30 levels: death event,
    stone dropped as an item entity, the cursed sword vanishes, xp orbs dropped (7 x level, max 100), respawn on request
    with full health and an empty inventory."""
    S.rules(**RULES)
    bot = S.bot("De", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "stone 5")
    give(S, bot, "hotbar.1", "iron_sword[enchantments={vanishing_curse:1}]")
    S.cmd("xp set {bot:De} 30 levels", tick=1)
    S.cmd("kill {bot:De}", tick=4)
    S.at(20, lambda T: T.bot(bot).respawn())
    S.record(bot, "Health", "Inventory", "XpLevel", "DeathTime")
    S.exclude(bot, "Pos", "respawn point search draws from the level random")
    S.watch(bot, None, "health", events=("player_combat_kill",))
    S.watch(bot, "item#1", "present", mode="seq", reason="drop motion is a random draw")
    S.watch(bot, "item#2", "present", mode="seq", reason="drop motion is a random draw")
    S.watch(bot, "experience_orb#1", "present", mode="seq", reason="orb motion is a random draw")


def difficulty_damage(S):
    """CMB-16: `/damage` with a damage type that always scales (explosion: x1.5 on hard) and one that never does
    (generic); and with protection IV armour (ENCH-10 damage_protection) on a second bot."""
    S.rules(**RULES)
    bot = S.bot("Df", 0.5, 0, 0.5)
    pb = S.bot("Dp", 3.5, 0, 0.5)
    give(S, pb, "armor.chest", "iron_chestplate[enchantments={protection:4}]")
    S.cmd("damage {bot:Df} 4 minecraft:explosion", tick=2)
    S.cmd("damage {bot:Df} 3 minecraft:generic", tick=25)
    S.cmd("damage {bot:Dp} 8 minecraft:mob_attack", tick=2)
    S.record(bot, "Health", mode="shift", shift=1)
    S.record(pb, "Health", mode="shift", shift=1)
    S.watch(bot, None, "health", mode="shift", shift=1, events=("damage_event",))


def enchanted_melee(S):
    """ENCH-10: post_attack/damage effects from melee enchantments: fire aspect II (target set on fire for 160 ticks),
    knockback II (stronger knockback), smite V on a zombie (+12.5)."""
    S.rules(**RULES)
    bot = S.bot("En", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, TARGET)
    b = S.summon("zombie", 3.5, 0, 2.5, TARGET + ",Health:40f,attributes:[{id:\"minecraft:max_health\",base:40d}]")
    give(S, bot, "hotbar.0", "iron_sword[enchantments={fire_aspect:2,knockback:2}]")
    give(S, bot, "hotbar.1", "iron_sword[enchantments={smite:5}]")
    S.at(2, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(20, lambda T: T.bot(bot).hotbar(1))
    S.at(40, lambda T: T.bot(bot).attack(T.eid(b)))
    S.record(a, "Health", "Fire", "Motion", "HasVisualFire")
    S.record(b, "Health")


def frost_walker(S):
    """ENCH-10 location_changed: a bot with frost walker II boots walks (client positions, on ground) over a water
    pool: frosted ice is placed around it (block updates)."""
    S.rules(**RULES)
    S.fill(-6, -2, 2, 6, -2, 8, "stone")        # floor: no water flowing off the pool (debug16)
    S.fill(-6, -1, 2, 6, -1, 8, "water")
    bot = S.bot("Fw", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "armor.feet", "iron_boots[enchantments={frost_walker:2}]")
    X, Y, Z = S.abs(0.5, 0, 0.5)
    S.every(5, 30, lambda T: T.bot(bot).move(x=X, y=Y, z=Z + 0.2 * (T.tick - 4), on_ground=True))
    # the updates arrive as section_blocks_update (far-away terrain noise arrives as block_update): watch the client's view of
    # the blocks around the walked path instead (scenario fix, debug16)
    S.watch(bot, bot, *[S.blk(x, y, z) for x in range(-3, 4) for z in range(2, 8) for y in (-1,)], mode="final",
            known="D1: frosted ice ages and melts by random block ticks (age 0-3 and the melt tick are random draws): the final cell state at the end of the run differs")


def bed_sleep(S):
    """PLAYER-07/MOVE-04: at night the bot uses a bed: sleeping pose, sleeping position metadata, respawn point set."""
    S.rules(**RULES)
    S.block(0, 0, 2, "red_bed[part=foot,facing=south]")
    S.block(0, 0, 3, "red_bed[part=head,facing=south]")
    bot = S.bot("Be", 0.5, 0, 0.5, yaw=0)
    X, Y, Z = S.abs(0, 0, 2)
    S.at(3, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 0.5, 0.5))))
    S.record(bot, "respawn", "SleepTimer", mode="seq")
    S.watch(bot, bot, "meta.DATA_POSE", mode="seq")


def mace_smash(S):
    """CMB-05/ENCH-02: a bot falls ~5 blocks (client positions, not on ground) and hits a NoAI zombie with a mace (smash
    bonus damage); the bot lands again afterwards so it is never left airborne."""
    S.rules(**RULES)
    bot = S.bot("Ma", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, TARGET + ",Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}]")
    give(S, bot, "hotbar.0", "mace")
    X, Y, Z = S.abs(0.5, 5, 0.5)
    S.every(3, 12, lambda T: T.bot(bot).move(x=X, y=Y - 0.25 * (T.tick - 3), z=Z, on_ground=False))
    S.at(13, lambda T: T.bot(bot).attack(T.eid(a)))
    # land again so the bot is never left airborne (vanilla and Pumpkin both kick for flying)
    S.at(15, lambda T: T.bot(bot).move(x=X, y=Y - 5.0, z=Z, on_ground=True))
    S.record(a, "Health", mode="final")


def spear_lunge(S):
    """CMB-06/ENCH-02 lunge: a lunge II iron spear jabs a NoAI zombie 3 blocks away (attack, damage by weapon), then is
    used (charge attack) while held."""
    S.rules(**RULES)
    bot = S.bot("Sp", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, TARGET + ",Health:60f,attributes:[{id:\"minecraft:max_health\",base:60d}]")
    give(S, bot, "hotbar.0", "iron_spear[enchantments={lunge:2}]")
    S.at(3, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(20, lambda T: T.bot(bot).use_item())
    S.at(45, lambda T: T.bot(bot).release_use())
    S.record(a, "Health", mode="final")
    

def wind_charges(S):
    """CMB-10e/10d, CMB-13: a wind charge and a breeze wind charge fly into the bot (knockback/velocity packets, burst
    particles, projectile removed)."""
    S.rules(**RULES)
    bot = S.bot("Wc", 0.5, 0, 0.5, yaw=0)
    S.summon("wind_charge", 0.5, 1.0, 5.5, "Motion:[0.0d,0.0d,-0.5d]", tick=2)
    S.summon("breeze_wind_charge", 0.5, 1.0, 12.5, "Motion:[0.0d,0.0d,-0.5d]", tick=2)
    S.record(bot, "Health", mode="final")
    S.watch(bot, None, "motion", mode="ever", reason="knockback velocity packet seen")


def fire_projectiles(S):
    """CMB-10b/10f/10c: a small fireball (fire charge) hits a NoAI zombie (5 damage, burning), a dragon fireball lands
    on the floor (area effect cloud with instant damage)."""
    S.rules(**RULES)
    bot = S.bot("Fp", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 5.5, TARGET)
    S.summon("small_fireball", 0.5, 1.0, 9.5, "Motion:[0.0d,0.0d,-0.5d]", tick=2)
    S.summon("dragon_fireball", -4.5, 3.0, 4.5, "Motion:[0.0d,-0.5d,0.0d]", tick=2)
    S.record(z, "Health", mode="final")
    S.watch(bot, "area_effect_cloud#1", "present", mode="ever")


def firework_damage(S):
    """CMB-10g, ITMS-07: a firework rocket with a large ball explosion detonates beside a NoAI zombie (explosion damage)."""
    S.rules(**RULES)
    bot = S.bot("Fw2", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 4.5, TARGET)
    S.summon("firework_rocket", 0.5, 1.0, 4.5,
             "LifeTime:2,FireworksItem:{id:\"minecraft:firework_rocket\",count:1,components:{\"minecraft:fireworks\":"
             "{explosions:[{shape:\"large_ball\",colors:[I;255]}]}}}", tick=2)
    S.record(z, "Health", mode="final")


def projectile_redirect(S):
    """CMB-10i: the bot punches a fireball flying at it (owner redirected to the bot, motion reversed)."""
    S.rules(**RULES)
    bot = S.bot("Pr", 0.5, 0, 0.5, yaw=0)
    f = S.summon("fireball", 0.5, 1.0, 4.5, "Motion:[0.0d,0.0d,-0.05d]", tick=2)
    S.at(6, lambda T: T.bot(bot).attack(T.eid(f)))
    S.record(f, "Motion", mode="final", tol=0.5)


def effect_attributes(S):
    """EFFX-03: attribute effects on a bot (speed, slowness, strength, jump boost, resistance, health boost, luck): effect
    packets and active effect state, health boost max health."""
    S.rules(**RULES)
    bot = S.bot("Ea", 0.5, 0, 0.5, yaw=0)
    for i, e in enumerate(("speed 30 1", "slowness 30 0", "strength 30 2", "jump_boost 30 1", "resistance 30 0",
                           "health_boost 30 1", "luck 30 0", "slow_falling 30 0")):
        S.cmd(f"effect give {{bot:Ea}} minecraft:{e} true", tick=2 + i)
    S.cmd("effect clear {bot:Ea} minecraft:speed", tick=20)
    S.record(bot, "Health", mode="final")
    for n in ("speed", "slowness", "strength", "jump_boost", "health_boost", "luck"):
        S.watch(bot, None, f"effects.{n}", mode="ever")


def effect_sensory(S):
    """EFFX-04: invisibility, glowing, night vision, blindness, darkness, nausea, fire resistance, water breathing on a
    bot and on a NoAI zombie (effect state, glowing/invisible entity flags)."""
    S.rules(**RULES)
    bot = S.bot("Es", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 3.5, TARGET)
    for i, e in enumerate(("invisibility", "glowing", "night_vision", "blindness", "darkness", "nausea",
                           "fire_resistance", "water_breathing")):
        S.cmd(f"effect give {{bot:Es}} minecraft:{e} 30 0 true", tick=2 + i)
    S.cmd("effect give @e[type=zombie,x={x0},y={y0},z={z0},distance=..8] minecraft:glowing 30 0 true", tick=3)
    S.cmd("effect give @e[type=zombie,x={x0},y={y0},z={z0},distance=..8] minecraft:invisibility 30 0 true", tick=4)
    for n in ("invisibility", "glowing", "night_vision", "blindness", "darkness", "nausea"):
        S.watch(bot, None, f"effects.{n}", mode="ever")
    S.watch(bot, z, "meta.DATA_SHARED_FLAGS_ID", mode="final")


def enchant_loot(S):
    """ENCH-05/09 (deterministic part): a binding-curse helmet and an enchanted book given to a bot end up in the
    armour slot and inventory with their enchantment components (random enchant_randomly loot is not compared)."""
    S.rules(**RULES)
    bot = S.bot("El", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "armor.head", "iron_helmet[enchantments={binding_curse:1}]")
    give(S, bot, "hotbar.1", "enchanted_book[stored_enchantments={sharpness:3}]")
    S.record(bot, "Inventory", mode="final")


SCENARIOS = [
    ("melee_cooldown", melee_cooldown, 40),
    ("melee_crit", melee_crit, 45),
    ("melee_sweep", melee_sweep, 20),
    ("melee_kill_reach", melee_kill_reach, 50),
    ("shield_block", shield_block, 50),
    ("bow_shot", bow_shot, 90),
    ("crossbow_shot", crossbow_shot, 80),
    ("trident_throw", trident_throw, 90),
    ("thrown_items", thrown_items, 40),
    ("fishing", fishing, 60),
    ("death_drops", death_drops, 40),
    ("difficulty_damage", difficulty_damage, 40),
    ("enchanted_melee", enchanted_melee, 50),
    ("frost_walker", frost_walker, 35),
    ("bed_sleep", bed_sleep, 20),
    ("mace_smash", mace_smash, 30),
    ("spear_lunge", spear_lunge, 60),
    ("wind_charges", wind_charges, 40),
    ("fire_projectiles", fire_projectiles, 40),
    ("firework_damage", firework_damage, 20),
    ("projectile_redirect", projectile_redirect, 20),
    ("effect_attributes", effect_attributes, 40),
    ("effect_sensory", effect_sensory, 30),
    ("enchant_loot", enchant_loot, 10),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
