"""Live smoke traces, round misc8 (L0 -> L1): enchantment melee/bow/curse/thorns/protection effects, mining speed
effects, visibility effects seen by a second bot, tab list updates, playsound/particle packets, ultrawarm and
respawn-anchor dimension rules, world spawn/respawn, `/tick` and selector execution (sort/limit/distance/type/scores/
random/count/player-only options) observed through attribute writes and `execute store ... entity` counters.
Same machinery and DSL as live_player/live_items/live_combat (`tools/parity/live_lib.py`, METHODS.md "Writing a live
scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`). Night, normal difficulty, `keep_inventory`
on (only the vanishing-curse scenario dies with items), `spawn_radius 0`.

Observation idioms used here: selectors have no direct client-visible effect, so each selector command writes a distinct
attribute base on the entities it selected (`S.record(e, "attributes", mode="final")`), or an `execute store result
entity <probe> AbsorptionAmount float 1 if ...` counter is read back from a NoAI probe zombie."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import dash  # noqa: E402

NAME = "live_misc"
AREA = "enchantment effects, effects, tab list, playsound/particle, dimension rules, spawn, /tick, selectors (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
BIG = NOAI + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bn(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def click(S, bot, tick, slot, button=0, mode=0):
    S.at(tick, lambda T: T.bot(bot).container_click(slot, button, mode))


def count(S, probe, tick, selector, how="result", prefix=""):
    """`execute store <how> entity <probe> AbsorptionAmount float 1 if entity <selector>`: the match count (result) or 1/0
    (success) of a selector, readable from the probe's NBT."""
    S.cmd(f"{prefix}execute store {how} entity {U(probe)} AbsorptionAmount float 1 if entity {selector}", tick=tick)


# ------------------------------------------------------------------------------------------------ enchantments
def m_sharp_smite_bane(S):
    """ENCH-02: sharpness V on a zombie, smite V on a zombie, bane of arthropods V on a spider (plus the slowness it
    applies) and smite V on a spider (no bonus). One full-strength hit each, 20 ticks apart (hotbar switch resets the
    attack cooldown 18 ticks before the hit); damage is deterministic, compared every tick."""
    S.rules(**RULES)
    bot = S.bot("Mz", 0.5, 0, 0.5, yaw=0)
    za = S.summon("zombie", 0.5, 0, 2.5, BIG)
    zb = S.summon("zombie", -1.5, 0, 2.5, BIG)
    sc = S.summon("spider", 2.5, 0, 2.5, BIG)
    sd = S.summon("spider", 0.5, 0, 4.5, BIG)
    give(S, bot, "hotbar.0", "iron_sword[enchantments={sharpness:5}]")
    give(S, bot, "hotbar.1", "iron_sword[enchantments={smite:5}]")
    give(S, bot, "hotbar.2", "iron_sword[enchantments={bane_of_arthropods:5}]")
    give(S, bot, "hotbar.3", "iron_sword[enchantments={smite:5}]")
    for t, slot, tgt in ((20, 0, za), (40, 1, zb), (60, 2, sc), (80, 3, sd)):
        if slot:
            S.at(t - 18, lambda T, s=slot: T.bot(bot).hotbar(s))
        S.at(t, lambda T, g=tgt: T.bot(bot).attack(T.eid(g)))
    for e in (za, zb, sc, sd):
        S.record(e, "Health")
    S.record(sc, "active_effects", mode="ever")
    S.record(sd, "active_effects", mode="ever")


def m_fire_knockback(S):
    """ENCH-02, CMB-13: fire aspect I + knockback I on one zombie, knockback II on a second, a plain sword on a third: the
    fire/visual-fire state, burn damage cadence, knockback motion, health."""
    S.rules(**RULES)
    bot = S.bot("Fk", 0.5, 0, 0.5, yaw=0)
    a = S.summon("zombie", 0.5, 0, 2.5, BIG)
    b = S.summon("zombie", 3.5, 0, 2.5, BIG)
    c = S.summon("zombie", -2.5, 0, 2.5, BIG)
    give(S, bot, "hotbar.0", "iron_sword[enchantments={fire_aspect:1,knockback:1}]")
    give(S, bot, "hotbar.1", "iron_sword[enchantments={knockback:2}]")
    give(S, bot, "hotbar.2", "iron_sword")
    S.at(20, lambda T: T.bot(bot).attack(T.eid(a)))
    S.at(22, lambda T: T.bot(bot).hotbar(1))
    S.at(40, lambda T: T.bot(bot).attack(T.eid(b)))
    S.at(42, lambda T: T.bot(bot).hotbar(2))
    S.at(60, lambda T: T.bot(bot).attack(T.eid(c)))
    for e in (a, b, c):
        S.record(e, "Health", "Motion", "Fire", "HasVisualFire")


def m_bow_punch(S):
    """ENCH-04: a full-draw power III + punch II bow shot at a NoAI zombie 6 blocks ahead: the arrow is consumed, the
    target takes damage and is knocked back (arrow inaccuracy and the crit bonus are random draws: headline outcome only)."""
    S.rules(**RULES)
    bot = S.bot("Bp", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 6.5, BIG)
    give(S, bot, "hotbar.0", "bow[enchantments={punch:2,power:3}]")
    give(S, bot, "hotbar.8", "arrow 16")
    S.at(2, lambda T: T.bot(bot).use_item())
    S.at(28, lambda T: T.bot(bot).release_use())
    S.record(bot, "Inventory", mode="final")
    S.record(z, "Health", mode="changed")
    S.record(z, "Motion", mode="ever")
    S.watch(bot, "arrow#1", "present", mode="ever")


def m_bow_flame_infinity(S):
    """ENCH-04: infinity + flame bow with only two arrows: the shot does not consume an arrow, the target is set on fire
    (Fire / visual fire) and damaged (arrow inaccuracy is random: headline outcome only)."""
    S.rules(**RULES)
    bot = S.bot("Bf", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 6.5, BIG)
    give(S, bot, "hotbar.0", "bow[enchantments={infinity:1,flame:1}]")
    give(S, bot, "hotbar.8", "arrow 2")
    S.at(2, lambda T: T.bot(bot).use_item())
    S.at(28, lambda T: T.bot(bot).release_use())
    S.record(bot, "Inventory", mode="final")
    S.record(z, "Health", mode="changed")
    S.record(z, "Fire", mode="ever")
    S.record(z, "HasVisualFire", mode="ever")


def m_binding_curse(S):
    """ENCH-05: a binding-curse chestplate cannot be taken off by a survival bot (shift-click, pickup click, swapping
    with a chestplate in hand by use) but can by a creative bot. Same inventory clicks for both bots; compared: the
    armour/inventory slots as the client sees them and the inventory NBT."""
    S.rules(**RULES)
    sv = S.bot("Bs", 0.5, 0, 0.5)
    cr = S.bot("Bc", 3.5, 0, 0.5, gamemode="creative")
    for b in (sv, cr):
        give(S, b, "armor.chest", "iron_chestplate[enchantments={binding_curse:1}]")
        give(S, b, "hotbar.0", "golden_chestplate")
        click(S, b, 4, 6, 0, 1)
        click(S, b, 6, 6, 0, 0)
        click(S, b, 8, 9, 0, 0)
        S.at(12, lambda T, b=b: T.bot(b).use_item())
        S.record(b, "Inventory", mode="final")
        S.watch(b, None, "slot.6", "slot.9", "slot.36", mode="final")


def m_vanishing_keep(S):
    """ENCH-05: with keepInventory on, vanishing-curse items (hotbar sword, helmet, offhand shield) are destroyed on
    death while the other items are kept; nothing is dropped. The bot has an own respawn point (set with /spawnpoint)."""
    S.rules(**RULES)
    bot = S.bot("Vk", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0.5, 0, 0.5)
    give(S, bot, "hotbar.0", "iron_sword[enchantments={vanishing_curse:1}]")
    give(S, bot, "hotbar.1", "iron_sword")
    give(S, bot, "armor.head", "iron_helmet[enchantments={vanishing_curse:1}]")
    give(S, bot, "armor.chest", "iron_chestplate")
    give(S, bot, "weapon.offhand", "shield[enchantments={vanishing_curse:1}]")
    give(S, bot, "container.0", "dirt 5")
    S.cmd(f"spawnpoint {{bot:Vk}} {X} {Y} {Z}", tick=1)
    S.cmd("kill {bot:Vk}", tick=4)
    S.at(12, lambda T: T.bot(bot).respawn())
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "slot.36", "slot.37", "slot.5", "slot.6", "slot.9", "slot.45", mode="final")
    S.watch(bot, "item#1", "present", mode="final")


def m_thorns(S):
    """ENCH-05/ENCH-10: thorns XI (always triggers, fixed damage 1: no random draw) chestplate; `/damage ... by <zombie>`
    hurts the bot twice, the attacker takes thorns damage and the chestplate loses durability."""
    S.rules(**RULES)
    bot = S.bot("Tn", 0.5, 0, 0.5)
    z = S.summon("zombie", 0.5, 0, 2.5, BIG)
    give(S, bot, "armor.chest", "iron_chestplate[enchantments={thorns:11}]")
    S.cmd(f"damage {{bot:Tn}} 2 minecraft:mob_attack by {U(z)}", tick=2)
    S.cmd(f"damage {{bot:Tn}} 2 minecraft:mob_attack by {U(z)}", tick=30)
    S.record(z, "Health", mode="shift", shift=1)
    S.record(bot, "Health", mode="shift", shift=1)
    S.record(bot, "Inventory", mode="final")
    S.watch(bot, None, "health", mode="shift", shift=1, events=("damage_event",))


def m_protection_types(S):
    """ENCH-10: damage_protection effects through the generic runner: blast protection IV vs explosion, feather falling IV
    boots vs fall, fire protection IV vs on_fire, projectile protection IV vs arrow, protection IV vs mob_attack, and
    an unenchanted control (`/damage` values chosen so the result is exact)."""
    S.rules(**RULES)
    cases = [("Pa", "armor.chest", "iron_chestplate[enchantments={blast_protection:4}]", "10 minecraft:explosion"),
             ("Pb", "armor.feet", "diamond_boots[enchantments={feather_falling:4}]", "8 minecraft:fall"),
             ("Pc", "armor.chest", "iron_chestplate[enchantments={fire_protection:4}]", "6 minecraft:on_fire"),
             ("Pd", "armor.chest", "iron_chestplate[enchantments={projectile_protection:4}]", "10 minecraft:arrow"),
             ("Pe", "armor.chest", "iron_chestplate[enchantments={protection:4}]", "10 minecraft:mob_attack"),
             ("Pf", "armor.chest", "iron_chestplate", "10 minecraft:mob_attack")]
    for i, (name, slot, item, dmg) in enumerate(cases):
        b = S.bot(name, 0.5 + 1.2 * i, 0, 0.5)
        give(S, b, slot, item)
        S.cmd(f"damage {{bot:{name}}} {dmg}", tick=3)
        S.record(b, "Health", mode="shift", shift=1)
        S.record(b, "Inventory", mode="final")
        S.watch(b, None, "health", mode="shift", shift=1, events=("damage_event",), event_self=True)


# ------------------------------------------------------------------------------------------------ effects
def m_haste_fatigue_dig(S):
    """EFFX-03: mining speed effects. Three bots break a dirt block by hand (start at tick 3, "finish" sent at tick 8 when
    the progress is still below 0.7, so the server completes the break itself later): haste II breaks it earlier than no
    effect, mining fatigue I much later. Compared: block updates as the bot sees them (within 1 tick), effects and
    movement-speed attributes of a speed II / slowness bot."""
    S.rules(**RULES)
    names = (("Hd", "haste 100 1"), ("Pl", None), ("Fg", "mining_fatigue 100 0"))
    for i, (name, eff) in enumerate(names):
        b = S.bot(name, 0.5 + 2 * i, 0, 0.5, yaw=0)
        bx = 2 * i
        S.block(bx, 0, 2, "dirt")
        X, Y, Z = S.abs(bx, 0, 2)
        if eff:
            S.cmd(f"effect give {{bot:{name}}} {eff} true", tick=1)
        S.at(3, lambda T, b=b, X=X, Y=Y, Z=Z: T.bot(b).dig(X, Y, Z, 1, 0))
        S.at(8, lambda T, b=b, X=X, Y=Y, Z=Z: T.bot(b).dig(X, Y, Z, 1, 3))
        S.watch(b, None, S.blk(bx, 0, 2), mode="shift", shift=1)
        S.watch(b, None, "effects", mode="ever")
    sp = S.bot("Sd", 8.5, 0, 0.5)
    S.cmd("effect give {bot:Sd} speed 100 1 true", tick=2)
    S.cmd("effect give {bot:Sd} slowness 100 2 true", tick=3)
    S.record(sp, "attributes", mode="final")
    S.watch(sp, None, "attributes", "effects", mode="final")


def m_instant_effect_duration(S):
    """EFFX: an instantaneous effect given with a duration re-applies on every tick of it (D83): a golem hurt by 60 and given
    Instant Health for 5 ticks heals each tick; the same effect given with the default duration heals once."""
    S.rules(**RULES)
    a = S.bot("Ih", 0.5, 0, -4.5, yaw=0)
    long_ = S.summon("iron_golem", -1.5, 0, 0.5, "NoAI:1b,Silent:1b")
    once = S.summon("iron_golem", 2.5, 0, 0.5, "NoAI:1b,Silent:1b")
    for g in (long_, once):
        S.cmd(f"damage {dash(g)} 60 minecraft:generic", tick=2)
    S.cmd(f"effect give {dash(long_)} minecraft:instant_health 5", tick=15)
    S.cmd(f"effect give {dash(once)} minecraft:instant_health", tick=15)
    for g in (long_, once):
        S.record(g, "Health", "active_effects", window=(14, 24))


def m_dying_mob_keeps_effects(S):
    """EFFX: a dead mob keeps its effects until the corpse is removed 20 ticks later (D84): a husk with Speed and Glowing is
    killed and its saved data is read while it is still falling over."""
    S.rules(**RULES)
    S.bot("Dm", 0.5, 0, -4.5, yaw=0)
    husk = S.summon("husk", 0.5, 0, 0.5, "NoAI:1b,Silent:1b,PersistenceRequired:1b")
    S.cmd(f"effect give {dash(husk)} minecraft:speed 60", tick=3)
    S.cmd(f"effect give {dash(husk)} minecraft:glowing 60", tick=3)
    S.cmd(f"damage {dash(husk)} 100 minecraft:generic", tick=8)
    S.record(husk, "active_effects", "Health", window=(8, 20))


def m_invisible_glowing_seen(S):
    """EFFX-04: bot A gets invisibility, glowing and slowness; bot B (a second client) sees A's shared flags (invisible,
    glowing bits) and armour appear and disappear (invisibility cleared at tick 20), A sees its own effect packets."""
    S.rules(**RULES)
    # the observer joins FIRST: a later joiner is not told about earlier stationary bots by vanilla (debug25)
    b = S.bot("Ib", 3.5, 0, 0.5)
    a = S.bot("Ia", 0.5, 0, 0.5)
    give(S, a, "armor.head", "iron_helmet")
    S.cmd("effect give {bot:Ia} invisibility 30 0 true", tick=3)
    S.cmd("effect give {bot:Ia} glowing 30 0 true", tick=5)
    S.cmd("effect give {bot:Ia} slowness 30 1 true", tick=7)
    S.cmd("effect clear {bot:Ia} minecraft:invisibility", tick=20)
    S.record(a, "active_effects", mode="seq", tol=4, known="D58: oracle jitter: the vanilla run reads the effect duration 0-3 ticks later "
             "than Pumpkin (596 vs 599 at the same trace tick, varies between vanilla runs)")
    S.watch(b, a, "meta.DATA_SHARED_FLAGS_ID", "equipment.head")
    S.watch(a, None, "effects")


# ------------------------------------------------------------------------------------------------ server-side packets
def m_tab_list(S):
    """PROG-06: three bots; game mode changes of bot A (creative, spectator, survival) and tab-list order changes through
    a `list` display-slot objective are seen by the others as player_info_update packets (game mode / list order
    entries; join entries and latency are not compared)."""
    S.rules(**RULES)
    a = S.bot("Tl1", 0.5, 0, 0.5)
    b = S.bot("Tl2", 2.5, 0, 0.5)
    S.bot("Tl3", 4.5, 0, 0.5)
    S.cmd("scoreboard objectives add mtab dummy", tick=1)
    S.cmd("scoreboard objectives setdisplay list mtab", tick=2)
    for t, gm in ((3, "creative"), (6, "spectator"), (9, "survival")):
        S.cmd(f"gamemode {gm} {{bot:Tl1}}", tick=t)
    S.cmd("scoreboard players set {bot:Tl1} mtab 5", tick=12)
    S.cmd("scoreboard players set {bot:Tl2} mtab 3", tick=13)
    S.cmd("scoreboard players set {bot:Tl1} mtab 1", tick=16)
    S.cmd("gamemode adventure {bot:Tl2}", tick=18)
    S.watch(a, None, events=("player_info_update",))
    S.watch(b, None, events=("player_info_update",))
    S.record(a, "playerGameType", mode="seq")
    S.record(b, "playerGameType", mode="seq")


def m_sound_particle(S):
    """PROG-08: `/playsound` (near, far without and with a minimum volume, huge volume) and `/particle` (force, normal,
    far normal = not sent, far force, dust and block options) produce the same sound / level_particles packets."""
    S.rules(**RULES)
    bot = S.bot("Sp", 0.5, 0, 0.5)
    P = "execute positioned {x0} {y0} {z0} run "
    S.cmd(P + "playsound minecraft:entity.experience_orb.pickup player {bot:Sp} ~ ~2 ~ 1 0.5", tick=3)
    S.cmd(P + "playsound minecraft:block.note_block.harp master {bot:Sp} ~40 ~ ~ 1 1", tick=5)
    S.cmd(P + "playsound minecraft:block.note_block.harp master {bot:Sp} ~40 ~ ~ 1 1 0.5", tick=7)
    S.cmd(P + "playsound minecraft:entity.arrow.hit_player player {bot:Sp} ~40 ~ ~ 100 1", tick=9)
    S.cmd(P + "particle minecraft:heart ~ ~2 ~ 0.5 0.5 0.5 0 5 force {bot:Sp}", tick=11)
    S.cmd(P + "particle minecraft:flame ~ ~1 ~ 0 0 0 0.1 0 normal", tick=12)
    S.cmd(P + "particle minecraft:dust{color:[1.0,0.0,0.0],scale:2.0} ~ ~1 ~ 0 0 0 0 1 force", tick=13)
    S.cmd(P + "particle minecraft:block{block_state:\"minecraft:stone\"} ~ ~1 ~ 0 0 0 0 1 normal", tick=14)
    S.cmd(P + "particle minecraft:heart ~100 ~ ~ 0 0 0 0 1 normal", tick=15)
    S.cmd(P + "particle minecraft:heart ~100 ~ ~ 0 0 0 0 1 force", tick=16)
    S.watch(bot, None, events=("sound", "sound_entity", "level_particles"))


# ------------------------------------------------------------------------------------------------ dimensions, spawn, ticks
def m_nether_ultrawarm(S):
    """DIMN-05: ultrawarm dimension rules observed through `execute in`: a wet sponge placed in the nether becomes a sponge,
    a dispenser's water bucket evaporates in the nether (no water above it) but places water in the overworld, and the
    overworld wet sponge stays wet. Results are read from probe zombies (`execute store ... if block`): 1 = condition true."""
    S.rules(**RULES)
    S.bot("Nw", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 0)
    NY = 100
    N = "execute in minecraft:the_nether run "
    S.setup.append(f"{N}forceload add {X} {Z} {X + 7} {Z + 3}")
    probes = [S.summon("zombie", 5.5 + i, 0, 1.5, NOAI, label=f"nprobe{i}_{S.idx}") for i in range(4)]
    for t in (3, 8):
        S.cmd(f"{N}fill {X - 1} {NY - 1} {Z - 1} {X + 6} {NY + 3} {Z + 3} stone", tick=t)
        S.cmd(f"{N}fill {X} {NY} {Z} {X + 5} {NY + 2} {Z + 2} air", tick=t)
    S.cmd(f"{N}setblock {X} {NY} {Z + 1} wet_sponge", tick=10)
    S.cmd(f"{N}setblock {X + 3} {NY} {Z + 1} dispenser[facing=up]"
          '{Items:[{Slot:0b,id:"minecraft:water_bucket",count:1}]}', tick=10)
    S.cmd(f"{N}setblock {X + 3} {NY} {Z + 2} redstone_block", tick=12)
    # overworld control
    S.block(-3, 0, 5, "wet_sponge")
    S.block(0, 0, 5, 'dispenser[facing=up]{Items:[{Slot:0b,id:"minecraft:water_bucket",count:1}]}')
    S.cmd("setblock %d %d %d redstone_block" % S.abs(0, 0, 6), tick=12)
    OX, OY, OZ = S.abs(0, 1, 5)
    SX, SY, SZ = S.abs(-3, 0, 5)
    for p, expr, pre in ((probes[0], f"block {X} {NY} {Z + 1} minecraft:sponge", N),
                         (probes[1], f"block {X + 3} {NY + 1} {Z + 1} minecraft:water", N),
                         (probes[2], f"block {SX} {SY} {SZ} minecraft:wet_sponge", ""),
                         (probes[3], f"block {OX} {OY} {OZ} minecraft:water", "")):
        S.cmd(f"{pre}execute store result entity {U(p)} AbsorptionAmount float 1 if {expr}", tick=24)
        S.record(p, "AbsorptionAmount", mode="final")


def m_respawn_anchor(S):
    """DIMN-05: using a charged respawn anchor in the overworld (not the nether) explodes it: the block is removed, the
    explosion packet is sent and the bot (resistance IV) takes damage."""
    S.rules(**{**RULES, "fire_damage": False})       # the explosion's fire is placed by random draws: no in_fire noise (debug16)
    bot = S.bot("Ra", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 4, "respawn_anchor[charges=2]")
    X, Y, Z = S.abs(0, 0, 4)
    S.cmd("effect give {bot:Ra} resistance 99 3 true", tick=1)
    S.at(4, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 1.0, 0.5)))
    S.record(bot, "Health", mode="final")
    S.watch(bot, None, S.blk(0, 0, 4), mode="final")
    S.watch(bot, None, "health", mode="final", events=("explode",), event_ignore=("blocks",))  # block count: random rays (debug16)


def m_world_spawn(S):
    """DIMN-06, CMD-07: `/setworldspawn` and `/spawnpoint`: a bot without an own respawn point respawns at the world spawn
    (`spawn_radius 0`), a bot with `/spawnpoint` respawns at it (positions within 1.5 blocks, respawn NBT)."""
    S.rules(**RULES)
    wa = S.bot("Wa", 0.5, 0, 0.5)
    wb = S.bot("Wb", 3.5, 0, 0.5)
    WX, WY, WZ = S.abs(6, 0, 6)
    AX, AY, AZ = S.abs(-5, 0, -5)
    S.cmd(f"setworldspawn {WX} {WY} {WZ}", tick=1)
    S.cmd(f"spawnpoint {{bot:Wa}} {AX} {AY} {AZ}", tick=2)
    S.cmd("kill {bot:Wa}", tick=5)
    S.cmd("kill {bot:Wb}", tick=5)
    S.at(10, lambda T: (T.bot(wa).respawn(), T.bot(wb).respawn()))
    for b in (wa, wb):
        S.record(b, "Pos", mode="final", tol=1.5)
        S.record(b, "respawn", mode="final")
        S.record(b, "Health", "foodLevel", mode="final")
        S.watch(b, None, "health", mode="final", events=("player_combat_kill",))


def m_tick_step(S):
    """SRVC-06: `/tick step 3` and `/tick rate 20` issued mid-run (the harness itself freezes and steps): a falling item
    and its Age end the run at the same value on both servers. Open risk: how the extra steps interleave with the
    harness' own `tick step 1` differs between the drivers, so only the final state is compared."""
    S.rules(**RULES)
    S.bot("Tk", 0.5, 0, 0.5)
    it = S.summon("item", 3.5, 6, 3.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,Motion:[0.0d,0.0d,0.0d]')
    S.cmd("tick step 3", tick=3)
    S.cmd("tick rate 20", tick=8)
    S.record(it, "Pos", mode="final")
    S.record(it, "Age", mode="final", known="D58: harness race: the Pumpkin driver's own `tick step 1` overwrites the pending "
             "`frozen_ticks_to_run` of the scenario's `tick step 3` (vanilla steps through the agent, no race); "
             "Age is 3 ticks short on Pumpkin when the overwrite wins")


# ------------------------------------------------------------------------------------------------ selectors
def m_sel_sort_limit(S):
    """CMD-03 (execute as/at with @e arguments): sort=nearest limit=2, sort=furthest limit=1, distance range, type
    negation, scores range, `execute as ... run scoreboard players add`, nested `execute at @s` with distance, `@n`, and a
    dx/dy/dz volume. Every command writes a distinct attribute base on its selection; compared: each mob's attributes."""
    S.rules(**RULES)
    S.bot("Qs", 0.5, 0, 0.5)
    tg = 'Tags:["msel"],' + NOAI
    zs = [S.summon("zombie", 0.5, 0, 2.5 + 2 * i, tg) for i in range(4)]
    sk = S.summon("skeleton", 2.5, 0, 3.5, tg)
    S.cmd("scoreboard objectives add mss dummy", tick=1)
    for i, z in enumerate(zs):
        S.cmd(f"scoreboard players set {U(z)} mss {i + 1}", tick=2)
    B = "execute at {bot:Qs} run "
    S.cmd(B + "attribute @e[tag=msel,type=zombie,sort=nearest,limit=2] minecraft:armor base set 5", tick=3)
    S.cmd(B + "attribute @e[tag=msel,sort=furthest,limit=1] minecraft:armor_toughness base set 4", tick=4)
    S.cmd(B + "attribute @e[tag=msel,distance=3..7] minecraft:knockback_resistance base set 0.5", tick=5)
    S.cmd(B + "attribute @e[tag=msel,type=!zombie] minecraft:follow_range base set 7", tick=6)
    S.cmd("attribute @e[tag=msel,scores={mss=2..3}] minecraft:attack_damage base set 9", tick=7)
    S.cmd("execute as @e[tag=msel,scores={mss=..2}] run scoreboard players add @s mss 10", tick=8)
    S.cmd("attribute @e[tag=msel,scores={mss=11..}] minecraft:step_height base set 3", tick=9)
    S.cmd("execute at {bot:Qs} as @e[tag=msel,sort=nearest,limit=1] at @s run attribute "
          "@e[tag=msel,distance=..2.1] minecraft:scale base set 1.5", tick=10)
    S.cmd(B + "attribute @n[tag=msel] minecraft:gravity base set 0.05", tick=11)
    S.cmd("execute positioned {x0} {y0} {z0} positioned ~0.5 ~ ~4.5 run attribute @e[tag=msel,dx=0,dy=0,dz=0] "
          "minecraft:burning_time base set 0.5", tick=12)
    for e in zs + [sk]:
        S.record(e, "attributes", mode="final")


def m_sel_random(S):
    """CMD-03f: `sort=random` with limit 2 and limit 10 over five tagged zombies, and `@r` with one bot: the number of
    selected entities (not which ones) is read back through `execute store result entity` counters."""
    S.rules(**RULES)
    S.bot("Qr", 0.5, 0, 0.5)
    for i in range(5):
        S.summon("zombie", -3.5 + 2 * i, 0, 3.5, 'Tags:["mrnd"],' + NOAI)
    c1, c2, c3 = (S.summon("zombie", -3.5 + 2 * i, 0, 6.5, NOAI) for i in range(3))
    S.cmd("tag @e[tag=mrnd,sort=random,limit=2] add pick", tick=3)
    S.cmd("tag @e[tag=mrnd,sort=random,limit=10] add all", tick=4)
    count(S, c1, 5, "@e[tag=pick]")
    count(S, c2, 6, "@e[tag=all]")
    count(S, c3, 7, "@r")
    for c in (c1, c2, c3):
        S.record(c, "AbsorptionAmount", mode="final")


def m_sel_counts(S):
    """CMD-03g: counts of `@e[distance=..8]` around the scenario (bot, mobs and probes), `@e[type=!player]`,
    `@a[distance=..8]`, `@e[limit=3]` and the success of a bare `@e` (a bare global `@e` count is not comparable: other
    scenarios and border chunks; KNOWN_ISSUES 29)."""
    S.rules(**RULES)
    S.bot("Qc", 0.5, 0, 0.5)
    for i in range(3):
        S.summon("zombie", -2.5 + 2 * i, 0, 3.5, NOAI)
    S.summon("spider", 3.5, 0, 5.5, NOAI)
    cs = [S.summon("zombie", -3.5 + 1.5 * i, 0, 7.5, NOAI) for i in range(6)]
    P = "execute positioned {x0} {y0} {z0} run "
    count(S, cs[0], 4, "@e[distance=..8]", prefix=P)
    count(S, cs[1], 5, "@e[type=!player,distance=..8]", prefix=P)
    count(S, cs[2], 6, "@e[type=zombie,distance=..8]", prefix=P)
    count(S, cs[3], 7, "@a[distance=..8]", prefix=P)
    count(S, cs[4], 8, "@e[distance=..8,limit=3]", prefix=P)
    count(S, cs[5], 9, "@e", how="success")
    for c in cs:
        S.record(c, "AbsorptionAmount", mode="final")


def m_sel_players(S):
    """CMD-03h: player-only selector options: `gamemode`, `level` ranges, negated gamemode, `advancements={...=true/false}`
    and `@p` from a position; each command writes a distinct attribute base on the selected bots (compared: their attributes)."""
    S.rules(**RULES)
    pa = S.bot("Sa", 0.5, 0, 0.5)
    pb = S.bot("Sb", 3.5, 0, 0.5, gamemode="creative")
    pc = S.bot("Sc", 6.5, 0, 0.5, gamemode="adventure")
    S.cmd("xp set {bot:Sa} 5 levels", tick=2)
    S.cmd("xp set {bot:Sc} 12 levels", tick=2)
    S.cmd("advancement grant {bot:Sa} only minecraft:story/mine_stone", tick=3)
    S.cmd("attribute @a[gamemode=creative] minecraft:armor base set 4", tick=6)
    S.cmd("attribute @a[level=5..] minecraft:armor_toughness base set 2", tick=7)
    S.cmd("attribute @a[level=..11,gamemode=!creative] minecraft:knockback_resistance base set 0.5", tick=8)
    S.cmd("attribute @a[gamemode=adventure] minecraft:attack_damage base set 3", tick=9)
    S.cmd("attribute @a[advancements={minecraft:story/mine_stone=true}] minecraft:step_height base set 1", tick=10)
    S.cmd("attribute @a[advancements={minecraft:story/mine_stone=false}] minecraft:scale base set 1.1", tick=11)
    S.cmd("execute positioned {x0} {y0} {z0} run attribute @p minecraft:gravity base set 0.07", tick=12)
    for b in (pa, pb, pc):
        S.record(b, "attributes", mode="final")


SCENARIOS = [
    ("m_sharp_smite_bane", m_sharp_smite_bane, 95),
    ("m_fire_knockback", m_fire_knockback, 70),
    ("m_bow_punch", m_bow_punch, 50),
    ("m_bow_flame_infinity", m_bow_flame_infinity, 50),
    ("m_binding_curse", m_binding_curse, 20),
    ("m_vanishing_keep", m_vanishing_keep, 20),
    ("m_thorns", m_thorns, 40),
    ("m_protection_types", m_protection_types, 25),
    ("m_haste_fatigue_dig", m_haste_fatigue_dig, 70),
    ("m_instant_effect_duration", m_instant_effect_duration, 30),
    ("m_dying_mob_keeps_effects", m_dying_mob_keeps_effects, 26),
    ("m_invisible_glowing_seen", m_invisible_glowing_seen, 30),
    ("m_tab_list", m_tab_list, 25),
    ("m_sound_particle", m_sound_particle, 25),
    ("m_nether_ultrawarm", m_nether_ultrawarm, 30),
    ("m_respawn_anchor", m_respawn_anchor, 20),
    ("m_world_spawn", m_world_spawn, 20),
    ("m_tick_step", m_tick_step, 20),
    ("m_sel_sort_limit", m_sel_sort_limit, 18),
    ("m_sel_random", m_sel_random, 10),
    ("m_sel_counts", m_sel_counts, 12),
    ("m_sel_players", m_sel_players, 16),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
