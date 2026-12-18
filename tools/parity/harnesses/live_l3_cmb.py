"""Live L3 combat traces (full per-tick traces, vanilla 26.3 server vs Pumpkin, bots): the scenarios the L3 audit
(docs/parity/L3_BLOCKERS.md, family CMB) asked for beyond the smoke scenarios of live_combat.py / live_l2_combat.py:
attack-strength scaling, crit conditions, sweep matrix, axe vs shield, hurt-time window, kill credit, reach matrix, bow draw,
arrow pickup states and ricochet/pierce/despawn, crossbow states, trident states, mace smash matrix, spear matrix, shield
matrix per damage type, armor durability / totem / elytra / turtle helmet, splash/lingering potency by distance, thrown
pearls and snowballs, wind charge knockback and block triggers, fire charge / fireball matrix, firework damage matrix,
projectile redirection, fishing, knockback matrix, explosion and piston impulses, death messages and drops, peaceful rules
and starvation by difficulty.
Setups are deterministic (NoAI husks/zombies with fixed UUIDs, summoned projectiles with fixed Motion, `/damage`, sentinel
game rules for isolation); every random draw that remains (projectile inaccuracy, explosion rays, fishing, xp bottle values)
is tolerated with a `known="Dn: ..."` marker citing docs/parity/DEVIATIONS.md. Machinery: `tools/parity/live_lib.py`;
`LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`. NOT RUN when written (code-only round): NBT key names of the
26.3 projectile entities (`item`, `life`, `PierceLevel`, `DealtDamage`) are assumptions to check on the first run."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_cmb"
AREA = "L3 combat full traces: melee/ranged/shield/armor/projectile/death matrices (live, bot)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
BIG = NOAI + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'


def big_kbres(r):
    """100 HP NoAI mob with knockback resistance `r`."""
    return (NOAI + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d},'
            '{id:"minecraft:knockback_resistance",base:%sd}]' % r)
EVT = ("damage_event", "hurt_animation", "entity_event", "animate")

D1 = "D1: random draw (projectile inaccuracy / explosion rays / fishing / xp value)"
D2 = "D2: client-authoritative movement/knockback of the bot"
D58 = "D58: oracle/shared-run jitter"
D59 = "D59: one-tick ordering"


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bn(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def hit(S, bot, tick, target):
    def f(T):
        T.bot(bot).look_at_entity(T.eid(target))
        T.bot(bot).attack(T.eid(target))
    S.at(tick, f)


def lane(i, n, spacing=2.0):
    return (i - (n - 1) / 2.0) * spacing + 0.5


def uuid_ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16))
                    for i in range(0, 32, 8))


def _arc(h):
    """Client free-fall heights above the landing point for a fall from `h` blocks (vy=(vy-0.08)*0.98), last = 0."""
    ys, y, vy = [], float(h), 0.0
    while y > 0:
        vy = (vy - 0.08) * 0.98
        y += vy
        ys.append(max(y, 0.0))
    return ys


def fall_arc(S, bot, cx, h, t_tp=2, t0=6):
    """Teleports the bot `h` blocks up at `t_tp`, then moves it along the free-fall arc from tick `t0` (server-side fall
    distance, on_ground False until the last packet). Returns the arc."""
    X, Y, Z = S.abs(cx, 0, 0.5)
    S.cmd(f"tp {{bot:{bn(S, bot)}}} {X} {Y + h} {Z}", tick=t_tp)
    arc = _arc(h)

    def mv(T, arc=arc):
        k = T.tick - t0
        if 0 <= k < len(arc):
            T.bot(bot).move(x=X, y=Y + arc[k], z=Z, on_ground=(arc[k] == 0.0))
    S.every(t0, t0 + len(arc), mv)
    return arc


# ------------------------------------------------------------------------------------------------ CMB-01a
def cmb01a_cooldown_scaling(S):
    """CMB-01a: attack strength scaling: six bots each hit zombie A with an iron sword (tick 10, full strength, resets the
    attack ticker) and then a second 100 HP zombie B `d` ticks later (d = 1, 3, 5, 8, 12, 16: damage scaled by
    0.2 + ((d + 0.5) / 12.5)^2 * 0.8 and no sweep/knockback bonus below 0.9). B is outside A's sweep box. Target Health and
    HurtTime every tick plus damage_event/animate/entity_event for the observer."""
    S.rules(difficulty="normal", **NIGHT)
    ds = (1, 3, 5, 8, 12, 16)
    obs = None
    for i, d in enumerate(ds):
        cx = lane(i, len(ds), 4)
        b = S.bot(f"Cs{i}", cx, 0, 0.5, yaw=0)
        obs = obs or b
        a = S.summon("zombie", cx - 1.0, 0, 2.5, BIG)
        z = S.summon("zombie", cx + 1.0, 0, 2.5, BIG)
        give(S, b, "hotbar.0", "iron_sword")
        hit(S, b, 10, a)
        hit(S, b, 10 + d, z)
        S.record(a, "Health", "HurtTime")
        S.record(z, "Health", "HurtTime", "Motion")
    S.watch(obs, None, events=EVT)


# ------------------------------------------------------------------------------------------------ CMB-01b
def cmb01b_crit_conditions(S):
    """CMB-01b: critical hit conditions: a full-strength sword hit while falling (x1.5, crit animation), a grounded hit,
    a falling hit while sprinting (no crit), with blindness (no crit), a falling hit a tick after another hit (strength too
    low: no crit), a falling sharpness V hit and a falling bare-fist hit (x1.5 of 1). The bot is teleported 2.5 blocks up and
    moved along the client free-fall arc (on_ground False) so fall distance is server-side; target 100 HP NoAI zombie.
    Target Health/HurtTime every tick, observer animate/damage_event/sound (pitch ignored)."""
    S.rules(difficulty="normal", **NIGHT)
    kinds = ["fall", "ground", "sprint", "blind", "partial", "sharp", "fist"]
    obs = None
    for i, k in enumerate(kinds):
        cx = lane(i, len(kinds), 3)
        b = S.bot(f"Cr{i}", cx, 0, 0.5, yaw=0)
        obs = obs or b
        a = S.summon("zombie", cx, 0, 1.8, BIG)
        item = {"sharp": "iron_sword[enchantments={sharpness:5}]", "fist": None}.get(k, "iron_sword")
        if item:
            give(S, b, "hotbar.0", item)
        if k != "ground":
            fall_arc(S, b, cx, 2.5)
        if k == "sprint":
            S.at(4, lambda T, b=b: T.bot(b).sprint(True))
        if k == "blind":
            S.cmd(f"effect give {{bot:Cr{i}}} minecraft:blindness 30 0 true", tick=3)
        if k == "partial":
            a2 = S.summon("zombie", cx + 1.2, 0, 1.8, BIG)
            hit(S, b, 7, a2)
            hit(S, b, 9, a)
            S.record(a2, "Health", "HurtTime")
        else:
            hit(S, b, 9 if k != "ground" else 12, a)
        S.record(a, "Health", "HurtTime", "Motion")
    S.watch(obs, None, events=EVT)
    S.watch(obs, None, events=("sound",), event_ignore=("pitch", "seed"))


# ------------------------------------------------------------------------------------------------ CMB-01c
def cmb01c_sweep_matrix(S):
    """CMB-01c: sweeping attack: iron sword full hit with a neighbour 1.0 block from the target (swept: 1 damage + sweeping
    edge share, knockback, sweep particles), a neighbour 2.0 away (outside the 1.0 inflated box), sweeping edge III, an axe
    (no sweep), a sprint hit (knockback bonus: no sweep), sharpness III and a bare fist. Target and neighbour Health,
    HurtTime and Motion every tick; observer damage_event/sound/level_particles (positions ignored)."""
    S.rules(difficulty="normal", **NIGHT)
    cases = [("iron_sword", 1.0, False), ("iron_sword", 2.0, False), ("iron_sword[enchantments={sweeping_edge:3}]", 1.0, False),
             ("iron_axe", 1.0, False), ("iron_sword", 1.0, True), ("iron_sword[enchantments={sharpness:3}]", 1.0, False),
             (None, 1.0, False)]
    obs = None
    for i, (item, off, sprint) in enumerate(cases):
        cx = lane(i, len(cases), 4)
        b = S.bot(f"Sw{i}", cx, 0, 0.5, yaw=0)
        obs = obs or b
        a = S.summon("zombie", cx, 0, 2.5, BIG)
        n = S.summon("zombie", cx + off, 0, 2.5, BIG)
        if item:
            give(S, b, "hotbar.0", item)
        if sprint:
            S.at(8, lambda T, b=b: T.bot(b).sprint(True))
        hit(S, b, 10, a)
        S.record(a, "Health", "HurtTime", "Motion")
        S.record(n, "Health", "HurtTime", "Motion")
    S.watch(obs, None, events=("damage_event", "entity_event", "animate"))
    S.watch(obs, None, events=("sound", "level_particles"), event_ignore=("pitch", "seed", "pos"))


# ------------------------------------------------------------------------------------------------ CMB-01d
def cmb01d_axe_shield(S):
    """CMB-01d: axe vs shield: four pairs (attacker joins first; defender raises an offhand shield facing the attacker, held):
    iron axe on a raised shield (blocked, shield disabled: cooldown packet, a second axe hit 30 ticks later goes through),
    iron sword on a raised shield (blocked, no disabling), iron axe on a lowered shield (full damage) and iron axe on a
    shield-holder facing away (angle check: damage). Defender Health and equipment (shield durability) every tick, own
    health/cooldown/damage_event packets and block sounds (pitch ignored)."""
    S.rules(difficulty="normal", **NIGHT)
    cases = [("iron_axe", True, 0), ("iron_sword", True, 0), ("iron_axe", False, 0), ("iron_axe", True, 180)]
    atts, defs = [], []
    for i, (w, up, yaw) in enumerate(cases):
        cx = lane(i, len(cases), 4)
        a = S.bot(f"Aa{i}", cx + 0.6, 0, 1.6, yaw=150)
        give(S, a, "hotbar.0", w)
        atts.append(a)
    for i, (w, up, yaw) in enumerate(cases):
        cx = lane(i, len(cases), 4)
        d = S.bot(f"Ad{i}", cx, 0, 0.5, yaw=yaw)
        give(S, d, "weapon.offhand", "shield")
        if up:
            S.at(2, lambda T, d=d: T.bot(d).use_item(hand=1))
        defs.append(d)
        S.at(40, lambda T, a=atts[i], d=d: T.bot(a).attack(T.bot(d).entity_id))
        S.at(70, lambda T, a=atts[i], d=d: T.bot(a).attack(T.bot(d).entity_id))
        S.record(d, "Health", "equipment")
        S.watch(d, None, "health", events=("cooldown",))
        S.watch(d, None, events=("damage_event",), event_self=True, event_ignore=("cause", "direct"))   # vanilla never announces earlier bots to later joiners: the attacker is "?id" there
        S.watch(d, None, events=("sound",), event_ignore=("pitch", "seed"))


# ------------------------------------------------------------------------------------------------ CMB-01k
def cmb01k_player_knockback_velocity(S):
    """CMB-01k (D2): a bot hits another bot with its fist (tick 40) and with a sprint hit (tick 70, knockback bonus): the `set_entity_motion` packets
    the victim receives for itself (the knockback velocity after the server tick order: vanilla sends 0.275 / -0.218 for the plain hit) and its Health."""
    S.rules(difficulty="normal", **NIGHT)
    cx = lane(0, 1, 4)
    a = S.bot("Kn0", cx + 0.6, 0, 1.6, yaw=150)
    d = S.bot("Kd0", cx, 0, 0.5, yaw=0)
    S.at(40, lambda T: T.bot(a).attack(T.bot(d).entity_id))
    S.at(70, lambda T: (T.bot(a).sprint(True), T.bot(a).attack(T.bot(d).entity_id)))
    S.record(d, "Health")
    S.watch(d, None, events=("set_entity_motion",), event_self=True)


# ------------------------------------------------------------------------------------------------ CMB-01e
def cmb01e_hurt_time_window(S):
    """CMB-01e: damage immunity frames: a wooden sword hit (tick 20) followed by a hotbar switch to a netherite sword and a
    second hit `d` ticks later (d = 4, 8, 11, 14, 18): inside the 10-tick window only the damage above the first hit applies
    (and none when the second is not stronger), after it the full second hit. Target Health and HurtTime every tick,
    damage_event/hurt_animation of the observer."""
    S.rules(difficulty="normal", **NIGHT)
    ds = (4, 8, 11, 14, 18)
    obs = None
    for i, d in enumerate(ds):
        cx = lane(i, len(ds), 3)
        b = S.bot(f"Hw{i}", cx, 0, 0.5, yaw=0)
        obs = obs or b
        z = S.summon("zombie", cx, 0, 2.5, BIG)
        give(S, b, "hotbar.0", "wooden_sword")
        give(S, b, "hotbar.1", "netherite_sword")
        hit(S, b, 20, z)
        S.at(21, lambda T, b=b: T.bot(b).hotbar(1))
        hit(S, b, 20 + d, z)
        S.record(z, "Health", "HurtTime", "Motion")
    S.watch(obs, None, events=("damage_event", "hurt_animation", "entity_event"), event_ignore=("cause", "direct"))   # bot labels of the attackers differ between the two id plans


# ------------------------------------------------------------------------------------------------ CMB-01f
def cmb01f_kill_credit(S):
    """CMB-01f: kill credit chain: a 1 HP zombie killed by the bot's sword (xp orbs, bot gets 5 points), killed by `/kill` (no
    credit, no xp), killed by `/damage ... player_attack by <bot>` (credit, xp) and killed by `/damage ... mob_attack by`
    a husk (no player credit, no xp). Zombie Health/DeathTime every tick; bot XpTotal and Score after the orbs arrived;
    entity_event of the first bot. Item drops and orb motion are random (not compared)."""
    S.rules(difficulty="normal", **NIGHT)
    obs = None
    for i in range(4):
        cx = lane(i, 4, 6)
        b = S.bot(f"Kc{i}", cx, 0, 0.5, yaw=0)
        obs = obs or b
        z = S.summon("zombie", cx, 0, 2.5, NOAI + ",Health:1f,Invulnerable:0b")
        give(S, b, "hotbar.0", "iron_sword")
        if i == 0:
            hit(S, b, 5, z)
        elif i == 1:
            S.cmd(f"kill {U(z)}", tick=5)
        elif i == 2:
            S.cmd(f"damage {U(z)} 5 minecraft:player_attack by {{bot:Kc{i}}}", tick=5)
        else:
            h = S.summon("husk", cx + 2.0, 0, 2.5, NOAI)
            S.cmd(f"damage {U(z)} 5 minecraft:mob_attack by {U(h)}", tick=5)
        S.record(z, "Health", "DeathTime")
        S.record(b, "XpTotal", "XpLevel", "Score", mode="final")
    S.watch(obs, None, events=("entity_event",))


# ------------------------------------------------------------------------------------------------ CMB-01g
def cmb01g_reach_matrix(S):
    """CMB-01g: melee reach: eight bots attack a 100 HP NoAI zombie whose centre is 2.5, 3.5, 4.0, 4.2, 4.3, 4.4, 4.6 and 6.0
    blocks ahead (server interaction range check from the eye to the hitbox: hit or ignored). Target Health/HurtTime
    every tick."""
    S.rules(difficulty="normal", **NIGHT)
    ds = (2.5, 3.5, 4.0, 4.2, 4.3, 4.4, 4.6, 6.0)
    for i, d in enumerate(ds):
        cx = lane(i, len(ds), 3)
        b = S.bot(f"Rc{i}", cx, 0, 0.5, yaw=0)
        z = S.summon("zombie", cx, 0, 0.5 + d, BIG)
        give(S, b, "hotbar.0", "iron_sword")
        hit(S, b, 8, z)
        S.record(z, "Health", "HurtTime")


# ------------------------------------------------------------------------------------------------ CMB-02
def cmb02_bow_draw(S):
    """CMB-02: bow draw power and ammunition rules by the bot: a 2-tick draw (below the 0.1 threshold: no arrow, nothing
    consumed), a 15-tick draw and a 26-tick full draw of a plain bow (spectral arrow in slot 7 is picked before the arrow in
    slot 8), an infinity bow (arrow kept) and a power V / punch II / flame bow. Bot Inventory (arrow counts, bow Damage)
    every tick; the zombie 10 blocks ahead and the arrows' flight are random (projectile inaccuracy draw, D1)."""
    S.rules(difficulty="normal", **NIGHT)
    bot = S.bot("Bd", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 10.5, BIG)
    S.fill(-6, 0, 14, 7, 4, 14, "stone")
    give(S, bot, "hotbar.0", "bow")
    give(S, bot, "hotbar.1", "bow[enchantments={infinity:1}]")
    give(S, bot, "hotbar.2", "bow[enchantments={power:5}]")
    give(S, bot, "hotbar.7", "spectral_arrow 4")
    give(S, bot, "hotbar.8", "arrow 12")
    plan = [(2, 4, 0), (10, 25, 0), (40, 66, 0), (72, 98, 1), (105, 131, 2)]
    for t_use, t_rel, slot in plan:
        if t_use > 10 and t_use != 40:
            S.at(t_use - 1, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        S.at(t_use, lambda T: T.bot(bot).use_item())
        S.at(t_rel, lambda T: T.bot(bot).release_use())
    S.record(bot, "Inventory", "SelectedItemSlot")
    S.record(z, "Health", mode="final", tol=100, known=D1)
    S.record(z, "Fire", mode="final", tol=100, known=D1)
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.43", "slot.44", mode="shift", shift=1)


def cmb02_arrow_pickup(S):
    """CMB-02: arrow pickup states: an arrow shot into the floor beside the bot (stuck after the 7-tick shake) with
    pickup ALLOWED (survival bot takes it: take_item_entity, inventory +1), DISALLOWED (stays), CREATIVE_ONLY (survival: stays;
    creative bot: taken), and ALLOWED for a creative bot (picked but nothing added). Bot Inventory, `take_item_entity` events
    and the arrow's presence every tick."""
    S.rules(difficulty="normal", **NIGHT)
    cases = [("survival", 1), ("survival", 0), ("survival", 2), ("creative", 2), ("creative", 1)]
    for i, (gm, pickup) in enumerate(cases):
        cx = lane(i, len(cases), 4)
        b = S.bot(f"Ap{i}", cx, 0, 0.5, gamemode=gm)
        a = S.summon("arrow", cx, 2.0, 1.4, f"Motion:[0.0d,-1.0d,0.0d],pickup:{pickup}b,crit:0b", tick=3)
        S.record(b, "Inventory")
        S.record(a, "Pos", "inGround", "pickup", tol=1e-9)
        S.watch(b, a, "present")
        S.watch(b, None, events=("take_item_entity",), event_ignore=("collector",))   # vanilla never announces earlier-joined bots to later ones ("?id")


def cmb02_arrow_states(S):
    """CMB-02: arrow flight states with fixed Motion: an arrow into an invulnerable zombie (deflected: ricochet motion), a
    piercing arrow (PierceLevel 2) through two zombies in a line, a tipped poison arrow (effect applied), and an arrow
    stuck in the floor with `life` 1195 (despawns 5 ticks later). Target Health/HurtTime/active_effects, arrow
    Pos/Motion/inGround/life every tick, observer damage_event/hurt_animation/entity_event."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Bs", 0.5, 0, -6.5, yaw=0)
    tipped = ('item:{id:"minecraft:tipped_arrow",count:1,components:{"minecraft:potion_contents":'
              '{potion:"minecraft:poison"}}}')
    for i in range(4):
        x = lane(i, 4, 3)
        base = "pickup:0b,crit:0b"
        if i == 0:
            z = S.summon("zombie", x, 0, 2.5, BIG + ",Invulnerable:1b")
            a = S.summon("arrow", x, 0.9, 6.5, "Motion:[0.0d,0.0d,-2.0d]," + base, tick=5)
        elif i == 1:
            z = S.summon("zombie", x, 0, 2.5, BIG)
            z2 = S.summon("zombie", x, 0, 1.2, BIG)
            a = S.summon("arrow", x, 0.9, 6.5, "Motion:[0.0d,0.0d,-2.0d],PierceLevel:2b," + base, tick=5)
            S.record(z2, "Health", "HurtTime", "Motion")
        elif i == 2:
            z = S.summon("zombie", x, 0, 2.5, BIG)
            a = S.summon("arrow", x, 0.9, 6.5, "Motion:[0.0d,0.0d,-2.0d]," + tipped + "," + base, tick=5)
        else:
            z = S.summon("zombie", x, 0, 8.5, BIG)
            a = S.summon("arrow", x, 2.0, 2.5, "Motion:[0.0d,-1.0d,0.0d],life:1195s," + base, tick=5)
        S.record(z, "Health", "HurtTime", "Fire", "Motion", "active_effects")
        S.record(a, "Pos", "Motion", "inGround", "life", tol=1e-9)
        S.watch(obs, a, "present")
    S.watch(obs, None, events=("damage_event", "hurt_animation", "entity_event"))


# ------------------------------------------------------------------------------------------------ CMB-03
def cmb03_crossbow_states(S):
    """CMB-03: crossbow loading: a plain crossbow (25-tick charge, `charged_projectiles` component, loaded state kept, fired by
    a second use), quick charge III (10 ticks), piercing III, multishot I (three projectiles), a firework rocket loaded from
    the offhand (rocket shot) and an early release at 8 ticks (not loaded). Bot Inventory (consumption, charged component,
    durability) every distinct value and the slot packets; the projectile flights are random (inaccuracy draw, D1)."""
    S.rules(difficulty="normal", **NIGHT)
    bot = S.bot("Xs", 0.5, 0, 0.5, yaw=0)
    S.fill(-16, 0, 20, 17, 6, 20, "stone")
    items = ["crossbow", "crossbow[enchantments={quick_charge:3}]", "crossbow[enchantments={piercing:3}]",
             "crossbow[enchantments={multishot:1}]", "crossbow", "crossbow"]
    charges = [25, 10, 25, 25, 25, 25]
    for k, it in enumerate(items):
        give(S, bot, f"hotbar.{k}", it)
    give(S, bot, "hotbar.8", "arrow 40")
    for k, c in enumerate(charges):
        t = 10 + k * 45
        S.at(t - 1, lambda T, k=k: T.bot(bot).hotbar(k))
        if k == 4:
            S.cmd("item replace entity {bot:Xs} weapon.offhand with firework_rocket 3", tick=t - 3)
        if k == 5:
            S.cmd("item replace entity {bot:Xs} weapon.offhand with air", tick=t - 3)
            S.at(t, lambda T: T.bot(bot).use_item())
            S.at(t + 8, lambda T: T.bot(bot).release_use())
            t += 12
        S.at(t, lambda T: T.bot(bot).use_item())
        S.at(t + c + 2, lambda T: T.bot(bot).release_use())
        S.at(t + c + 6, lambda T: T.bot(bot).use_item())
    S.record(bot, "Inventory", mode="seq")
    S.watch(bot, None, *[f"slot.{36 + k}" for k in range(6)], "slot.45", mode="seq")
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed"), known=D1)


# ------------------------------------------------------------------------------------------------ CMB-04
def cmb04_trident_states(S):
    """CMB-04: thrown tridents summoned with fixed Motion (owner = the bot): a plain trident into a zombie (8 damage, stays), a
    loyalty III trident (returns to the owner and is picked up), impaling V against a land cod (sensitive to impaling:
    +2.5 per level) and against a zombie (no bonus), and a trident into an invulnerable zombie (ricochet). Target
    Health/HurtTime, trident Pos/Motion/DealtDamage every tick; bot Inventory at the end."""
    S.rules(difficulty="normal", **NIGHT)
    bot = S.bot("Td", 0.5, 0, -6.5, yaw=0)
    own = f"Owner:[I;{uuid_ints(bot)}]"

    def tri(comps):
        return 'item:{id:"minecraft:trident",count:1,components:{' + comps + '}}'
    cases = [("zombie", "", ""), ("zombie", "", '"minecraft:enchantments":{"minecraft:loyalty":3}'),
             ("cod", "", '"minecraft:enchantments":{"minecraft:impaling":5}'),
             ("zombie", "", '"minecraft:enchantments":{"minecraft:impaling":5}'),
             ("zombie", ",Invulnerable:1b", "")]
    for i, (et, extra, comps) in enumerate(cases):
        x = lane(i, len(cases), 3)
        z = S.summon(et, x, 0, 2.5, BIG + extra)
        t = S.summon("trident", x, 0.9, 6.5, f"Motion:[0.0d,0.0d,-2.5d],{own},DealtDamage:0b,{tri(comps)}", tick=5)
        S.record(z, "Health", "HurtTime")
        S.record(t, "Pos", "Motion", "DealtDamage", tol=1e-9)
        S.watch(bot, t, "present")
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, events=("damage_event", "take_item_entity"))


# ------------------------------------------------------------------------------------------------ CMB-05
def cmb05_mace_matrix(S):
    """CMB-05: mace smash matrix: a bot drops `h` blocks (client positions with on_ground False, server-side fall distance)
    and hits a 100 HP zombie below (the 5 block case has a bystander zombie in the smash's wind burst range, Motion compared): 1 block (no smash below 1.5), 2, 5.5 and 12 blocks (4 per block for 3, then 2 up to 8, then
    1), density V at 5 blocks (+0.5 per block per level), breach IV against an armored zombie (armor ignored) and a plain mace
    against the same armor. Target Health/HurtTime and bot Health/fall_distance every tick (fall damage is cancelled
    by the smash)."""
    S.rules(difficulty="normal", **NIGHT)
    cases = [(1.0, "mace", False), (2.0, "mace", False), (5.5, "mace", False), (12.0, "mace", False),
             (5.5, "mace[enchantments={density:5}]", False), (5.5, "mace[enchantments={breach:4}]", True),
             (5.5, "mace", True), (6.5, "mace", False)]
    obs = None
    for i, (drop, item, armor) in enumerate(cases):
        cx = lane(i, len(cases), 3)
        b = S.bot(f"Mm{i}", cx, 0, 0.5, yaw=0)
        obs = obs or b
        z = S.summon("zombie", cx, 0, 2.0, BIG)
        give(S, b, "hotbar.0", item)
        if armor:
            for slot, it in (("head", "diamond_helmet"), ("chest", "diamond_chestplate"), ("legs", "diamond_leggings"),
                             ("feet", "diamond_boots")):
                S.cmd(f"item replace entity {U(z)} armor.{slot} with {it}", tick=1)
        X, Y, Z = S.abs(cx, 0, 0.5)
        n = max(1, int(drop / 0.4 + 0.999))
        S.cmd(f"tp {{bot:Mm{i}}} {X} {Y + drop + 1.0} {Z}", tick=2)
        t0 = 5

        def mv(T, b=b, X=X, Y=Y, Z=Z, drop=drop, n=n, t0=t0):
            k = T.tick - t0
            if 0 <= k < n:
                T.bot(b).move(x=X, y=Y + 1.0 + drop * (1 - (k + 1) / n), z=Z, on_ground=False)
        S.every(t0, t0 + n, mv)
        S.at(t0 + n + 1, lambda T, b=b, z=z: (T.bot(b).look_at_entity(T.eid(z)), T.bot(b).attack(T.eid(z))))
        S.at(t0 + n + 4, lambda T, b=b, X=X, Y=Y, Z=Z: T.bot(b).move(x=X, y=Y, z=Z, on_ground=True))
        if drop == 6.5:     # (drops of exactly 5.0 sat on the `fallDistance > 5` edge of the double knockback: f32 accumulation, so 5.5/6.5) the smash's wind burst pushes a bystander 2 blocks from the target
            nb = S.summon("zombie", cx - 1.2, 0, 3.6, BIG)
            S.record(nb, "Motion", "Health", "HurtTime")
        S.record(z, "HurtTime")
        S.record(z, "Health", tol=1e-4, reason="D82: melee damage is computed in f64 and rounded once to f32 (vanilla rounds each float step): 1 ULP of the f32 health")
        S.record(b, "Health", known=D2)
        S.record(b, "fall_distance", tol=1e-5, known=D2)
    S.watch(obs, None, events=("damage_event", "animate"))


# ------------------------------------------------------------------------------------------------ CMB-06
def cmb06_spear_matrix(S):
    """CMB-06: spear matrix: wooden, stone, copper, iron, golden, diamond and netherite spears jab (attack packet at tick 20,
    full strength) a 100 HP zombie 2 blocks ahead, then stab again with the spear jab action (player_action 9) at tick 45:
    damage per material, cooldown, durability (bot Inventory at the end). Target Health/HurtTime/Motion every tick."""
    S.rules(difficulty="normal", **NIGHT)
    mats = ["wooden", "stone", "copper", "iron", "golden", "diamond", "netherite"]
    obs = None
    for i, m in enumerate(mats):
        cx = lane(i, len(mats), 2)
        b = S.bot(f"Sj{i}", cx, 0, 0.5, yaw=0)
        obs = obs or b
        z = S.summon("zombie", cx, 0, 2.5, BIG)
        give(S, b, "hotbar.0", f"{m}_spear")
        hit(S, b, 20, z)
        S.at(45, lambda T, b=b, z=z: (T.bot(b).look_at_entity(T.eid(z)), T.bot(b).player_action(9)))
        S.record(z, "Health", "HurtTime", "Motion")
        S.record(b, "Inventory", mode="final")
    S.watch(obs, None, events=("damage_event", "animate"))   # (no entity_event: natural rabbits of the vanilla terrain reach the observer, D58)


# ------------------------------------------------------------------------------------------------ CMB-07
def cmb07_shield_matrix(S):
    """CMB-07: shield by damage type: eight bots hold a raised offhand shield facing +z; at tick 20 and 45 they take 7 from
    a mob_attack by a zombie in front (blocked, shield damage 1 + 7), by a zombie behind (angle: full damage), an arrow
    by the front zombie (blocked), an explosion at the front position (blocked), fall (bypasses the shield), generic
    (no position: not blocked), magic (bypasses) and a 2 damage mob_attack (blocked, below 3: no shield damage; red banner
    pattern shield). Health, equipment (shield durability) every tick, own damage_event/cooldown/sound packets."""
    S.rules(difficulty="normal", **NIGHT)
    kinds = ["mob_front", "mob_back", "arrow_front", "explosion_front", "fall", "generic", "magic", "mob_light"]
    for i, k in enumerate(kinds):
        cx = lane(i, len(kinds), 3)
        b = S.bot(f"Sm{i}", cx, 0, 0.5, yaw=0)
        shield = "shield[base_color=\"red\"]" if k == "mob_light" else "shield"
        give(S, b, "weapon.offhand", shield)
        S.at(2, lambda T, b=b: T.bot(b).use_item(hand=1))
        front = S.summon("zombie", cx, 0, 4.5, NOAI + ",Invulnerable:1b")
        back = S.summon("zombie", cx, 0, -3.5, NOAI + ",Invulnerable:1b") if k == "mob_back" else None
        X, Y, Z = S.abs(cx, 0, 4.5)
        cmds = {"mob_front": f"minecraft:mob_attack by {U(front)}", "mob_back": f"minecraft:mob_attack by {U(back) if back else ''}",
                "arrow_front": f"minecraft:arrow by {U(front)}", "explosion_front": f"minecraft:explosion at {X} {Y} {Z}",
                "fall": "minecraft:fall", "generic": "minecraft:generic", "magic": "minecraft:magic",
                "mob_light": f"minecraft:mob_attack by {U(front)}"}
        amount = 2 if k == "mob_light" else 7
        S.cmd(f"damage {{bot:Sm{i}}} {amount} {cmds[k]}", tick=20)
        S.cmd(f"damage {{bot:Sm{i}}} {amount} {cmds[k]}", tick=45)
        S.record(b, "Health", "equipment")
        if k in ("mob_front", "mob_light"):      # the blocked melee attacker (an invulnerable NoAI zombie) is not pushed back on vanilla either
            S.record(front, "Motion")
        S.watch(b, None, "health", events=("cooldown",))
        S.watch(b, None, events=("damage_event",), event_self=True)
        S.watch(b, None, events=("sound",), event_ignore=("pitch", "seed"),
                event_known=("block.stone.step", "D2: the footstep of a bot that vanilla's own tick moved after the knockback; Pumpkin does not run the player's movement"))


# ------------------------------------------------------------------------------------------------ CMB-08
def cmb08_armor_durability(S):
    """CMB-08: armor in combat: full iron armor hit by 8 mob_attack damage three times (every piece loses max(1, 8/4)), the
    same hit by fall (bypasses armor: no durability loss), explosion and in_fire, an elytra in the chest slot hit by mob_attack
    (elytra takes the durability), a totem of undying in the offhand against a lethal generic hit (resurrection: health 1, regeneration
    II, absorption II, fire resistance, totem consumed), the same without a totem (death, keep inventory), and a
    turtle helmet (water breathing effect applied on land). Health, AbsorptionAmount, equipment, active_effects every tick; own
    damage_event packets and player_combat_kill."""
    S.rules(difficulty="normal", **NIGHT)
    kinds = ["mob", "fall", "explosion", "fire", "elytra", "totem", "nototem", "turtle"]
    for i, k in enumerate(kinds):
        cx = lane(i, len(kinds), 2)
        b = S.bot(f"Ad{i}", cx, 0, 0.5, yaw=0)
        if k in ("mob", "fall", "explosion", "fire"):
            for slot, it in (("head", "iron_helmet"), ("chest", "iron_chestplate"), ("legs", "iron_leggings"), ("feet", "iron_boots")):
                give(S, b, f"armor.{slot}", it)
        elif k == "elytra":
            give(S, b, "armor.chest", "elytra")
        elif k == "totem":
            give(S, b, "weapon.offhand", "totem_of_undying")
        elif k == "turtle":
            give(S, b, "armor.head", "turtle_helmet")
        dmg = {"mob": "8 minecraft:mob_attack", "fall": "8 minecraft:fall", "explosion": "8 minecraft:explosion",
               "fire": "4 minecraft:in_fire", "elytra": "8 minecraft:mob_attack", "totem": "100 minecraft:generic",
               "nototem": "100 minecraft:generic"}.get(k)
        if dmg:
            for t in ((20, 40, 60) if k == "mob" else (20, 40) if k != "totem" and k != "nototem" else (20,)):
                S.cmd(f"damage {{bot:Ad{i}}} {dmg}", tick=t)
        if k == "nototem":      # D80: the dead player entity is gone from vanilla's world 19 ticks after death
            S.record(b, "Health", "AbsorptionAmount", "equipment", "active_effects", "Inventory", window=(0, 38))
        else:
            S.record(b, "Health", "AbsorptionAmount", "equipment", "active_effects", "Inventory")
        S.watch(b, None, "health", events=("player_combat_kill",))
        S.watch(b, None, events=("damage_event",), event_self=True)


def cmb08_thorns_trims(S):
    """CMB-08: armor enchant triggers and trims: a bot in iron armor with Thorns VII on the chest, legs and boots is hit by an
    8 damage mob_attack of a 100 HP zombie (thorns always fires at level 7: attacker Health changed, thorns damage 1..4 is a random
    draw, D1; every piece with Thorns loses 2 durability instead of the normal 2, the helmet normal), a second bot wears a netherite
    helmet with a `coast` trim (trims have no gameplay effect: durability and damage identical to the untrimmed helmet) and a third
    wears Protection IV armor against a fall, explosion and magic hit (per-type reduction, exact). Bot Health/equipment and
    attacker Health every tick."""
    S.rules(difficulty="normal", **NIGHT)
    a = S.bot("Th", -4.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", -4.5, 0, 1.6, "PersistenceRequired:1b,Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}]")   # AI on: a real melee hit triggers Thorns
    S.cmd("effect give {bot:Th} minecraft:resistance 100 4 true", tick=1)
    for slot, it in (("head", "iron_helmet"), ("chest", "iron_chestplate[enchantments={thorns:7}]"),
                     ("legs", "iron_leggings[enchantments={thorns:7}]"), ("feet", "iron_boots[enchantments={thorns:7}]")):
        give(S, a, f"armor.{slot}", it)
    S.record(z, "Health", mode="changed")
    S.record(a, "equipment", mode="changed")
    b = S.bot("Tr", 0.5, 0, 0.5, yaw=0)
    give(S, b, "armor.head", 'netherite_helmet[trim={material:"minecraft:gold",pattern:"minecraft:coast"}]')
    S.cmd("damage {bot:Tr} 8 minecraft:mob_attack", tick=10)
    S.record(b, "Health", "equipment")
    c = S.bot("Pr", 4.5, 0, 0.5, yaw=0)
    for slot, it in (("head", "iron_helmet"), ("chest", "iron_chestplate"), ("legs", "iron_leggings"), ("feet", "iron_boots")):
        give(S, c, f"armor.{slot}", it + "[enchantments={protection:4}]")
    for t, dmg in ((10, "8 minecraft:fall"), (30, "8 minecraft:explosion"), (50, "8 minecraft:magic"), (70, "8 minecraft:in_fire")):
        S.cmd(f"damage {{bot:Pr}} {dmg}", tick=t)
        S.cmd("effect give {bot:Pr} minecraft:instant_health 1 3 true", tick=t + 15)
    S.record(c, "Health", "equipment")
    S.watch(c, None, "health", events=("damage_event",), event_self=True)


# ------------------------------------------------------------------------------------------------ CMB-09
def cmb09_splash_lingering(S):
    """CMB-09: splash and lingering potion potency by distance: a strong healing splash potion (harms undead) lands on the floor
    and 100 HP zombies stand 1.5, 2.3, 3.1, 3.9 and 4.7 blocks from the impact point (damage scales with 1 - distance / 4,
    nothing at 4+); a second strong healing lingering potion lands beside two zombies (area effect cloud: radius, Age,
    Duration, WaitTime, instant damage applied every ReapplicationDelay). Zombie Health/HurtTime every tick, cloud
    Radius/Age/Duration/WaitTime every tick."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Sp", 0.5, 0, -6.5)
    pot = 'Item:{id:"minecraft:%s",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:strong_healing"}}}'
    S.summon("splash_potion", 0.5, 3.0, 0.5, "Motion:[0.0d,-0.5d,0.0d]," + pot % "splash_potion", tick=5)
    for i, dx in enumerate((1.5, 2.3, 3.1, 3.9, 4.7)):
        z = S.summon("zombie", 0.5 + dx, 0, 0.5, BIG)
        S.record(z, "Health", "HurtTime")
    S.summon("lingering_potion", -14.5, 3.0, 0.5, "Motion:[0.0d,-0.5d,0.0d]," + pot % "lingering_potion", tick=5)
    for i, dx in enumerate((-1.0, 2.0)):
        z = S.summon("zombie", -14.5 + dx, 0, 0.5, BIG)
        S.record(z, "Health", "HurtTime")
    cloud = S.select("@e[type=area_effect_cloud,x={x0},y={y0},z={z0},distance=..30,limit=1]", "cloud")
    S.record(cloud, "Radius", "Age", "Duration", "WaitTime", "ReapplicationDelay")
    S.watch(obs, None, events=("level_event", "sound"), event_ignore=("pitch", "seed"))


def cmb09_pearls_snowballs_bottles(S):
    """CMB-09: thrown items by fixed Motion: a snowball into a blaze (3 damage) and into a zombie (0 damage, knockback), an ender
    pearl owned by a survival bot landing 3 blocks away (teleport, 5 fall damage), one owned by a creative bot (teleport, no
    damage), one hitting a zombie (teleport to the hit point) and an experience bottle breaking beside a bot (xp orb value is a
    random draw, D1). Target Health/HurtTime/Motion, bot Pos and Health, XpTotal."""
    S.rules(difficulty="normal", **NIGHT)
    a = S.bot("Pa", -8.5, 0, 0.5)
    b = S.bot("Pb", -4.5, 0, 0.5)
    c = S.bot("Pc", -0.5, 0, 0.5, gamemode="creative")
    d = S.bot("Pd", 3.5, 0, 0.5)
    e = S.bot("Pe", 7.5, 0, 0.5)
    bl = S.summon("blaze", -8.5, 0, 5.5, NOAI)
    zb = S.summon("zombie", -6.5, 0, 5.5, BIG)
    S.summon("snowball", -8.5, 1.0, 9.5, "Motion:[0.0d,0.0d,-1.0d]", tick=3)
    S.summon("snowball", -6.5, 1.0, 9.5, "Motion:[0.0d,0.0d,-1.0d]", tick=3)
    S.summon("ender_pearl", -1.5, 3.0, 3.5, f"Owner:[I;{uuid_ints(b)}],Motion:[0.0d,-0.3d,0.0d]", tick=4)
    S.summon("ender_pearl", 2.5, 3.0, 3.5, f"Owner:[I;{uuid_ints(c)}],Motion:[0.0d,-0.3d,0.0d]", tick=4)
    zd = S.summon("zombie", 3.5, 0, 6.5, BIG)
    S.summon("ender_pearl", 3.5, 1.2, 9.5, f"Owner:[I;{uuid_ints(d)}],Motion:[0.0d,0.0d,-0.8d]", tick=4)
    S.summon("experience_bottle", 7.5, 3.0, 2.5, "Motion:[0.0d,-0.3d,0.0d]", tick=4)
    for h in (bl, zb, zd):
        S.record(h, "Health", "HurtTime", "Motion")
    for h in (b, c, d):
        S.record(h, "Pos", mode="final", known=D2)
        S.record(h, "Health", mode="shift", shift=1, known=D59)
    S.record(e, "XpTotal", mode="final", known=D1)
    S.watch(a, None, events=("damage_event",), known=D59)


# ------------------------------------------------------------------------------------------------ CMB-10
def cmb10_wind_knockback(S):
    """CMB-10d/CMB-10e/CMB-13: wind charge and breeze wind charge bursts on NoAI zombies with fixed Motion: a wind charge
    hitting a zombie (damage 1, knockback velocity), a breeze wind charge hitting one, one against a zombie with knockback
    resistance 1.0 and a wind charge into an item entity beside the burst (pushed). Zombie Health/Motion/Pos every tick
    (knockback is not applied to NoAI Pos by either server, Motion is), item Motion/Pos."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Wk", 0.5, 0, -6.5)
    res = big_kbres(1.0)
    for i, (et, nb) in enumerate([("wind_charge", BIG), ("breeze_wind_charge", BIG), ("wind_charge", res)]):
        x = lane(i, 4, 4)
        z = S.summon("zombie", x, 0, 3.5, nb)
        S.summon(et, x, 1.0, 8.5, "Motion:[0.0d,0.0d,-0.5d]", tick=3)
        S.record(z, "Health", "HurtTime", "Motion", "Pos")
    x = lane(3, 4, 4)
    it = S.summon("item", x + 0.8, 0, 3.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s')
    S.summon("wind_charge", x, 1.0, 8.5, "Motion:[0.0d,0.0d,-0.5d]", tick=3)
    S.record(it, "Motion", "Pos", known=D1)
    S.watch(obs, None, events=("damage_event", "explode", "level_particles"), event_ignore=("pos", "seed"), known=D1)


def cmb10_wind_blocks(S):
    """CMB-10d: wind charge burst block triggers: a wind charge hits the floor beside a lever, an oak door, an oak trapdoor, a stone
    button, a lit candle (extinguished) and an oak fence gate: the final client-visible block states. Which blocks the burst
    reaches depends on random explosion rays (D1)."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Wb", 0.5, 0, -8.5)
    blocks = ["lever[face=floor,facing=north,powered=false]", "oak_door[half=lower,facing=north,open=false]",
              "oak_trapdoor[half=bottom,open=false]", "stone_button[face=floor,facing=north]", "candle[lit=true]",
              "oak_fence_gate[facing=north,open=false]"]
    for i, bs in enumerate(blocks):
        x = i * 3 - 7
        S.block(x, 0, 2, bs)
        if bs.startswith("oak_door"):
            S.block(x, 1, 2, "oak_door[half=upper,facing=north,open=false]")
        S.summon("wind_charge", x + 0.5, 3.0, 2.5, "Motion:[0.0d,-0.5d,0.0d]", tick=3)
    cells = [S.blk(i * 3 - 7, y, 2) for i in range(6) for y in (0, 1)]
    S.watch(obs, obs, *cells, mode="final", known=D1)


def cmb10_fire_matrix(S):
    """CMB-10b/CMB-10c/CMB-10f: small fireball (5 damage, sets fire), a small fireball into a fire-resistant zombie, a dragon
    fireball landing beside two zombies (area effect cloud: instant damage, radius shrink), a fire charge item used on stone
    (fire block, charge consumed), a fire charge used on TNT (primes it) and a dispenser shooting a fire charge (inaccuracy is a
    random draw, D1). Zombie Health/Fire every tick, cloud Radius/Age, final block states and bot Inventory."""
    S.rules(difficulty="normal", **NIGHT)
    bot = S.bot("Fm", 0.5, 0, 0.5, yaw=0)
    z1 = S.summon("zombie", -10.5, 0, 5.5, BIG)
    S.summon("small_fireball", -10.5, 1.0, 9.5, "Motion:[0.0d,0.0d,-0.5d]", tick=3)
    z2 = S.summon("zombie", -7.5, 0, 5.5, BIG)
    S.cmd(f"effect give {U(z2)} minecraft:fire_resistance 60 0 true", tick=1)
    S.summon("small_fireball", -7.5, 1.0, 9.5, "Motion:[0.0d,0.0d,-0.5d]", tick=3)
    z3 = S.summon("zombie", -2.5, 0, 6.5, BIG)
    z4 = S.summon("zombie", -0.5, 0, 6.5, BIG)
    S.summon("dragon_fireball", -1.5, 3.0, 5.0, "Motion:[0.0d,-0.5d,0.0d]", tick=3)
    S.block(3, 0, 3, "stone")
    S.block(5, 0, 3, "tnt")
    give(S, bot, "hotbar.0", "fire_charge 4")
    X, Y, Z = S.abs(3, 0, 3)
    S.at(5, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, 1)))
    X, Y, Z = S.abs(5, 0, 3)
    S.at(10, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, 1)))
    z5 = S.summon("zombie", 9.5, 0, 8.5, BIG)
    S.block(9, 0, 3, 'dispenser[facing=south]{Items:[{Slot:0b,id:"minecraft:fire_charge",count:1}]}')
    S.cmd("setblock %d %d %d redstone_block" % S.abs(9, 0, 2), tick=8)
    cloud = S.select("@e[type=area_effect_cloud,x={x0},y={y0},z={z0},distance=..30,limit=1]", "cloud")
    for z in (z1, z2, z3, z4):
        S.record(z, "Health", "Fire")
    S.record(z5, "Health", "Fire", mode="final", tol=100, known=D1)
    S.record(cloud, "Radius", "Age")
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, bot, S.blk(3, 1, 3), S.blk(5, 0, 3), mode="final")


def cmb10_firework_matrix(S):
    """CMB-10g: firework rocket explosion damage: rockets with LifeTime 2 detonate 1.5 blocks from a 100 HP zombie with 0, 1, 2
    and 3 explosions (damage 5 + 2 per explosion within 5 blocks), a rocket 6 blocks away (out of range) and a rocket with a
    large ball + trail + flicker explosion. Zombie Health/HurtTime every tick, observer explode/level_event/damage_event."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Fq", 0.5, 0, -6.5)

    def fw(n, shape="small_ball", extra=""):
        ex = ",".join('{shape:"%s",colors:[I;255]%s}' % (shape, extra) for _ in range(n))
        return ('LifeTime:2,FireworksItem:{id:"minecraft:firework_rocket",count:1,components:{"minecraft:fireworks":{explosions:[%s]}}}' % ex)
    cases = [(0, 1.5, "small_ball", ""), (1, 1.5, "small_ball", ""), (2, 1.5, "star", ""), (3, 1.5, "burst", ""),
             (1, 6.0, "small_ball", ""), (1, 1.5, "large_ball", ",has_trail:1b,has_twinkle:1b")]
    for i, (n, dist, shape, extra) in enumerate(cases):
        x = lane(i, len(cases), 3)
        z = S.summon("zombie", x, 0, 2.5, BIG)
        S.summon("firework_rocket", x + dist, 1.0, 2.5, fw(n, shape, extra), tick=3)
        S.record(z, "Health", "HurtTime")
    S.watch(obs, None, events=("damage_event", "entity_event", "explode"))


def cmb10_redirect(S):
    """CMB-10i: projectile owner redirection: a bot punches a fireball (owner becomes the bot, motion follows its look), a wind
    charge, a small fireball and a dragon fireball flying at it. The projectile's Motion every tick and presence (a wind charge
    punch removes it)."""
    S.rules(difficulty="normal", **NIGHT)
    kinds = ["fireball", "wind_charge", "small_fireball", "dragon_fireball"]
    for i, k in enumerate(kinds):
        x = lane(i, len(kinds), 4)
        b = S.bot(f"Rd{i}", x, 0, 0.5, yaw=0)
        f = S.summon(k, x, 1.0, 4.5, "Motion:[0.0d,0.0d,-0.05d]", tick=2)
        S.at(6, lambda T, b=b, f=f: (T.bot(b).look_at_entity(T.eid(f)), T.bot(b).attack(T.eid(f))))
        # the bot aims at the position its client last saw: the tracker cadence of the projectile (D56) moves that by a few
        # hundredths, so the redirected motion (the bot's look vector) agrees to 0.02, not exactly
        S.record(f, "Motion", tol=0.02, reason="D56: aim at the tracked position")
        S.watch(b, f, "present")
        S.record(b, "Health")


# ------------------------------------------------------------------------------------------------ CMB-11
def cmb11_fishing_water(S):
    """CMB-11: a lure III / luck of the sea III rod cast into a 3x3 pool 4 blocks ahead: bobber in water (`fishing_bobber` present,
    bob/bite timing, loot and xp orbs are random draws, D1), the cast is reeled in at tick 160 (rod Damage: 1 with no
    hook, more with a catch). Bot Inventory and bobber presence are compared under the D1 marker; the cast sound and rod
    swing are compared exactly."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-1, -2, 3, 1, -2, 5, "stone")
    S.fill(-1, -1, 3, 1, -1, 5, "water")
    bot = S.bot("Fs", 0.5, 0, 0.5, yaw=0, pitch=25)
    give(S, bot, "hotbar.0", "fishing_rod[enchantments={lure:3,luck_of_the_sea:3}]")
    S.at(2, lambda T: T.bot(bot).use_item())
    S.at(160, lambda T: T.bot(bot).use_item())
    S.record(bot, "Inventory", "XpTotal", mode="final", known=D1)
    S.watch(bot, "fishing_bobber#1", "present", mode="seq", known=D1)
    S.watch(bot, None, events=("animate",))
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed"), known=D1)


# ------------------------------------------------------------------------------------------------ CMB-13
def cmb13_knockback_matrix(S):
    """CMB-13: attack knockback: one full-strength hit (tick 20) from an iron sword on 100 HP zombies: plain, knockback II, a
    sprint hit (sprint bonus), knockback resistance 0.5, resistance 1.0 (no knockback), a bare fist, sprint + knockback I and a
    hit on a target 2 blocks beside the attacker's look direction. Target Motion/Pos/Health every tick, observer
    entity-motion events through the Motion record."""
    S.rules(difficulty="normal", **NIGHT)
    res = big_kbres
    cases = [("iron_sword", False, BIG, 0.0), ("iron_sword[enchantments={knockback:2}]", False, BIG, 0.0),
             ("iron_sword", True, BIG, 0.0), ("iron_sword", False, res(0.5), 0.0), ("iron_sword", False, res(1.0), 0.0),
             (None, False, BIG, 0.0), ("iron_sword[enchantments={knockback:1}]", True, BIG, 0.0),
             ("iron_sword", False, BIG, 1.5)]
    for i, (item, sprint, nbt, off) in enumerate(cases):
        x = lane(i, len(cases), 3)
        b = S.bot(f"Kb{i}", x, 0, 0.5, yaw=0)
        z = S.summon("zombie", x + off, 0, 2.5, nbt)
        if item:
            give(S, b, "hotbar.0", item)
        if sprint:
            S.at(18, lambda T, b=b: T.bot(b).sprint(True))
        hit(S, b, 20, z)
        S.record(z, "Health", "HurtTime", "Motion", "Pos", tol=1e-9)


def cmb13_explosion_piston(S):
    """CMB-13: explosion and piston impulses on NoAI zombies: a TNT (Fuse 1) 1.5 blocks beside a zombie (explosion knockback and
    damage by exposure), a piston extending under a zombie (pushed up one block), a piston pushing a slime block with a zombie on
    top (slime impulse) and a horizontal sticky piston. Zombie Motion/Pos/Health every tick. The TNT's block damage rays are random
    (D1) but the entity knockback is not."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Ei", 0.5, 0, -8.5)
    z = S.summon("zombie", -9.5, 0, 3.5, BIG)
    S.summon("tnt", -8.0, 0, 3.5, "fuse:1s", tick=3)
    S.record(z, "Health", "HurtTime", "Motion", "Pos", known=D1)
    S.block(-3, 0, 3, "piston[facing=up,extended=false]")
    z2 = S.summon("zombie", -2.5, 1.0, 3.5, BIG)
    S.cmd("setblock %d %d %d redstone_block" % S.abs(-2, 0, 3), tick=4)
    S.block(3, 0, 3, "piston[facing=up,extended=false]")
    S.block(3, 1, 3, "slime_block")
    z3 = S.summon("zombie", 3.5, 2.0, 3.5, BIG)
    S.cmd("setblock %d %d %d redstone_block" % S.abs(4, 0, 3), tick=4)
    S.block(8, 0, 3, "sticky_piston[facing=east,extended=false]")
    z4 = S.summon("zombie", 9.5, 0, 3.5, BIG)
    S.cmd("setblock %d %d %d redstone_block" % S.abs(8, 0, 2), tick=4)
    # the first piston's redstone block is injected at an arbitrary moment of tick 4: vanilla itself pushes z2 up in some runs and
    # not in others (D58 boundary-tick race), the slime (z3) and the sticky piston (z4) cases are stable
    S.record(z2, "Motion", "Pos", "Health", known="D58: boundary-tick command race of the piston's redstone block (vanilla pushes the zombie in some runs only)")
    for h in (z3, z4):
        S.record(h, "Motion", "Pos", "Health")
    S.watch(obs, None, events=("explode",), event_ignore=("seed", "blocks"), known=D1)


# ------------------------------------------------------------------------------------------------ CMB-15
def cmb15_death_messages(S):
    """CMB-15: death handling per damage source: eight bots die (100 damage at tick 10) from a mob_attack by a zombie, an arrow
    by a zombie, fall, explosion, in_fire, drown, starve and magic; the player_combat_kill packet (death message component
    with the killer name or the generic text), health and DeathTime every tick, respawn at tick 30 (respawn point
    search is random: Pos excluded), keep inventory on."""
    S.rules(difficulty="normal", **NIGHT)
    kinds = [("minecraft:mob_attack", True), ("minecraft:arrow", True), ("minecraft:fall", False), ("minecraft:explosion", False),
             ("minecraft:in_fire", False), ("minecraft:drown", False), ("minecraft:starve", False), ("minecraft:magic", False)]
    for i, (t, by) in enumerate(kinds):
        x = lane(i, len(kinds), 3)
        b = S.bot(f"Dd{i}", x, 0, 0.5)
        tail = ""
        if by:
            z = S.summon("zombie", x, 0, 4.5, NOAI + ',CustomName:\'"Killer"\'')
            tail = f" by {U(z)}"
        S.cmd(f"damage {{bot:Dd{i}}} 100 {t}{tail}", tick=10)
        S.at(30, lambda T, b=b: T.bot(b).respawn())
        # D80: vanilla removes the dead player entity at DeathTime 20 (tick 29), Pumpkin keeps it until the respawn
        S.record(b, "Health", "DeathTime", "Inventory", window=(0, 28))
        S.record(b, "Health", "DeathTime", "Inventory", window=(30, 40))
        S.exclude(b, "Pos", "respawn point search draws from the level random")
        S.watch(b, None, "health", events=("player_combat_kill",))


def cmb15_death_drops(S):
    """CMB-15: death drops with keep inventory OFF: a bot with stone and a vanishing-curse sword, an armored bot (binding curse
    helmet drops too) with 30 levels (orbs 7 x level capped at 100) and an empty bot with 10 levels; `/kill` at tick 10,
    respawn at tick 30. Inventory, XpLevel, XpTotal, Score and DeathTime every tick, kill packet. Item and orb motion are
    random draws (D1): only counts are compared."""
    S.rules(difficulty="normal", time=18000, keep_inventory=False, respawn_radius=0, players_sleeping_percentage=100)
    for i in range(3):
        x = lane(i, 3, 10)
        b = S.bot(f"Dr{i}", x, 0, 0.5)
        if i == 0:
            give(S, b, "hotbar.0", "stone 5")
            give(S, b, "hotbar.1", "iron_sword[enchantments={vanishing_curse:1}]")
            S.cmd(f"xp set {{bot:Dr{i}}} 5 levels", tick=1)
        elif i == 1:
            give(S, b, "armor.head", "iron_helmet[enchantments={binding_curse:1}]")
            give(S, b, "armor.chest", "iron_chestplate")
            S.cmd(f"xp set {{bot:Dr{i}}} 30 levels", tick=1)
        else:
            S.cmd(f"xp set {{bot:Dr{i}}} 10 levels", tick=1)
        S.cmd(f"kill {{bot:Dr{i}}}", tick=10)
        S.at(30, lambda T, b=b: T.bot(b).respawn())
        # D80: vanilla removes the dead player entity at DeathTime 20 (tick 29), Pumpkin keeps it until the respawn
        S.record(b, "Inventory", "XpLevel", "XpTotal", "Score", "DeathTime", window=(0, 28))
        S.record(b, "Inventory", "XpLevel", "XpTotal", "Score", "DeathTime", window=(30, 40))
        S.exclude(b, "Pos", "respawn point search draws from the level random")
        S.watch(b, None, "health", events=("player_combat_kill",))


# ------------------------------------------------------------------------------------------------ CMB-16
def cmb16_peaceful_rules(S):
    """CMB-16: peaceful difficulty: hostile mobs are removed (husk, skeleton, slime, zombie with PersistenceRequired: all gone),
    passive mobs stay (chicken), neutral wolf stays; a bot damaged by 10 regenerates (`ServerPlayer.tickRegeneration`: 1 HP and
    1 saturation every 20 ticks, 1 food every 10 ticks while hungry, plus the normal food regeneration), its food stays full. Entity presence, bot Health/foodLevel every tick."""
    S.rules(difficulty="peaceful", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    bot = S.bot("Pc", 0.5, 0, 0.5)
    hs = [S.summon(t, lane(i, 5, 2), 0, 4.5, NOAI) for i, t in enumerate(["husk", "skeleton", "slime", "zombie", "chicken"])]
    S.cmd("damage {bot:Pc} 10 minecraft:generic", tick=3)
    S.cmd("effect give {bot:Pc} minecraft:hunger 2 255 true", tick=4)
    # the Peaceful heal / saturation gain fire at `tickCount % 20 == 0` of the player: a bot that joined during a tick is ticked
    # once more on Pumpkin (D59 b), so the whole regeneration series is shifted by one tick against vanilla's
    PH = "D59: the player's tickCount phase differs by one tick, which moves every `tickCount % 20` regeneration step"
    S.record(bot, "Health", "foodLevel", "foodSaturationLevel", known=PH)
    for h in hs:
        S.watch(bot, h, "present")
    S.watch(bot, None, "health", "food", known=PH)


def _starve(difficulty):
    def build(S):
        S.rules(difficulty=difficulty, **NIGHT)
        b = S.bot("St", 0.5, 0, 0.5)
        S.cmd("damage {bot:St} 17 minecraft:generic", tick=3)
        S.cmd("effect give {bot:St} minecraft:hunger 5 255 true", tick=4)
        S.record(b, "Health", "foodLevel", "foodSaturationLevel", "foodExhaustionLevel", "DeathTime")
        S.watch(b, None, "health", "food", events=("damage_event", "player_combat_kill"), event_self=True)
    return build


cmb16_starve_easy = _starve("easy")
cmb16_starve_normal = _starve("normal")
cmb16_starve_hard = _starve("hard")
cmb16_starve_easy.__doc__ = ("CMB-16: starvation by difficulty, EASY: a bot at 3 HP with food 0 (hunger 255) takes starve damage "
                             "only above 10 HP, so none. Health, food and damage_event every tick (270 ticks).")
cmb16_starve_normal.__doc__ = ("CMB-16: starvation by difficulty, NORMAL: a bot at 3 HP with food 0 loses 1 HP every 80 ticks "
                               "down to 1 HP. Health, food and damage_event every tick (270 ticks).")
cmb16_starve_hard.__doc__ = ("CMB-16: starvation by difficulty, HARD: a bot at 3 HP with food 0 loses 1 HP every 80 ticks "
                             "until it dies (death packet). Health, food and damage_event every tick (270 ticks).")


SCENARIOS = [
    ("cmb01a_cooldown_scaling", cmb01a_cooldown_scaling, 40),
    ("cmb01b_crit_conditions", cmb01b_crit_conditions, 25),
    ("cmb01c_sweep_matrix", cmb01c_sweep_matrix, 20),
    ("cmb01d_axe_shield", cmb01d_axe_shield, 90),
    ("cmb01e_hurt_time_window", cmb01e_hurt_time_window, 50),
    ("cmb01f_kill_credit", cmb01f_kill_credit, 90),
    ("cmb01g_reach_matrix", cmb01g_reach_matrix, 14),
    ("cmb02_bow_draw", cmb02_bow_draw, 150),
    ("cmb02_arrow_pickup", cmb02_arrow_pickup, 30),
    ("cmb02_arrow_states", cmb02_arrow_states, 30),
    ("cmb03_crossbow_states", cmb03_crossbow_states, 300),
    ("cmb04_trident_states", cmb04_trident_states, 70),
    ("cmb01k_player_knockback_velocity", cmb01k_player_knockback_velocity, 80),
    ("cmb05_mace_matrix", cmb05_mace_matrix, 60),
    ("cmb06_spear_matrix", cmb06_spear_matrix, 60),
    ("cmb07_shield_matrix", cmb07_shield_matrix, 60),
    ("cmb08_armor_durability", cmb08_armor_durability, 90),
    ("cmb08_thorns_trims", cmb08_thorns_trims, 100),
    ("cmb09_splash_lingering", cmb09_splash_lingering, 70),
    ("cmb09_pearls_snowballs_bottles", cmb09_pearls_snowballs_bottles, 40),
    ("cmb10_wind_knockback", cmb10_wind_knockback, 30),
    ("cmb10_wind_blocks", cmb10_wind_blocks, 25),
    ("cmb10_fire_matrix", cmb10_fire_matrix, 60),
    ("cmb10_firework_matrix", cmb10_firework_matrix, 25),
    ("cmb10_redirect", cmb10_redirect, 25),
    ("cmb11_fishing_water", cmb11_fishing_water, 170),
    ("cmb13_knockback_matrix", cmb13_knockback_matrix, 40),
    ("cmb13_explosion_piston", cmb13_explosion_piston, 30),
    ("cmb15_death_messages", cmb15_death_messages, 40),
    ("cmb15_death_drops", cmb15_death_drops, 40),
    ("cmb16_peaceful_rules", cmb16_peaceful_rules, 60),
    ("cmb16_starve_easy", cmb16_starve_easy, 270),
    ("cmb16_starve_normal", cmb16_starve_normal, 270),
    ("cmb16_starve_hard", cmb16_starve_hard, 270),
]


def _wide(build):
    """Scenario lanes reach x = +-12: the arena floor of live_lib is only 17x17, a bot beyond it floats and vanilla kicks it
    ("flying"), so every scenario gets a 49x49 stone floor first."""
    import functools

    @functools.wraps(build)
    def f(S):
        S.fill(-24, -1, -24, 24, -1, 24, "stone")
        S.drop_foreign_events = True    # D46: other scenarios' animations/events reach the observer on Pumpkin only
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
