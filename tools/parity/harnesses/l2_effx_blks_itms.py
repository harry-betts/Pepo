"""Live L2 traces for EFFX, ENCH, BLKS and ITMS rows (vanilla 26.3 server vs Pumpkin, bots). Written without being run:
the coordinator debugs. Machinery: `tools/parity/live_lib.py`, `tools/parity/l2_common.py`, METHODS.md "Writing a live
scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`.

Style: full per-tick traces (block states, inventory slots, effect/attribute state as the client sees it, entity NBT, and the
packets sound/level_event/block_update/entity_event/take_item_entity) with tolerance 0, where the sequence is deterministic
(bots act at fixed ticks, NoAI targets, `item replace` loadouts, command driven events). Sound pitch and the sound seed are
random draws and are ignored. Where vanilla draws from `Entity.random` the scenario compares a headline (probe, final state)
and the docstring says so.

Scenario docstring heads name the catalog rows (`raise_l2.py` maps them). Rows that cannot be covered deterministically are
listed in the module's `NOT_COVERED` for the report."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, RawBot, W, rejoin, bn, give, probe, store, U, PNOAI  # noqa: E402

NAME = "l2_effx_blks_itms"
AREA = "L2 traces: effects, ranged/effect-runner enchantments, block mechanics, item use (live, bot)"

RULES = dict(difficulty="normal", time=6000)
NIGHT = dict(difficulty="normal", time=18000)
P = "PersistenceRequired:1b"
NOAI = P + ",NoAI:1b,Silent:1b,NoGravity:1b"
D46 = ("D46: block-break level events (2001) of neighbouring scenarios: vanilla sends them to players within 64 blocks, Pumpkin's chunk "
       "broadcast reaches the whole view distance (performance/view distance deviation)")

NOT_COVERED = {
    "ENCH-09": "enchant_randomly/enchant_with_levels loot, villager and piglin offers, mob equipment enchants draw from Entity.random/loot random: covered by loot_gen/trade_sets/villager_trade (M1), no deterministic live path",
    "ITMS-07": "firework flight and explosion shapes depend on random flight duration/spread: see live_misc2 d_firework_boom",
    "ITMS-09": "eye of ender flight path and break chance are random draws; ominous bottle/trial key flows are in live_mobs_c",
    "EFFX-01 (omens)": "bad omen -> raid omen conversion needs a village raid trigger (RAID rows)",
    "BLKS-20 (spawn protection)": "needs op/non-op bots and server.properties spawn-protection: server_ops territory",
}

# block_update/section_blocks_update are not compared as events: their position is ignored, so unrelated updates elsewhere
# (vanilla's natural terrain fluids, far chunk updates) would count; the scenario's own blocks are watched by path (S.blk).
EV = ("sound", "level_event", "block_event", "entity_event", "take_item_entity",
      "level_particles", "animate")
INV = tuple(f"slot.{i}" for i in range(36, 45)) + ("slot.45", "slot.5", "slot.6", "slot.7", "slot.8", "held")


def hit(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).attack(T.eid(target))))


def poke(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).interact(T.eid(target))))


def plan(S, bot, steps):
    """steps: (tick, kind, *args). hot n | use | rel | on (x,y,z)[,face[,cursor]] | dig (x,y,z) | look (x,y,z) | cmd text |
    hit handle | poke handle | move (x,y,z) | drop. Coordinates are scenario relative."""
    for st in steps:
        t, k, *a = st
        if k == "hot":
            S.at(t, lambda T, n=a[0]: T.bot(bot).hotbar(n))
        elif k == "use":
            S.at(t, lambda T: T.bot(bot).use_item())
        elif k == "rel":
            S.at(t, lambda T: T.bot(bot).release_use())
        elif k == "on":
            X, Y, Z = S.abs(*a[0])
            face = a[1] if len(a) > 1 else 1
            cur = a[2] if len(a) > 2 else (0.5, 1.0, 0.5)
            S.at(t, lambda T, X=X, Y=Y, Z=Z, face=face, cur=cur: T.bot(bot).use_item_on(X, Y, Z, face=face, cursor=cur))
        elif k == "dig":
            X, Y, Z = S.abs(*a[0])
            S.at(t, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 1, 0))
            S.at(t + (a[1] if len(a) > 1 else 1), lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 1, 3))
        elif k == "look":
            X, Y, Z = S.abs(*a[0])
            S.at(t, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).look_at(X, Y, Z))
        elif k == "cmd":
            S.cmd(a[0], tick=t)
        elif k == "hit":
            hit(S, bot, a[0], t)
        elif k == "poke":
            poke(S, bot, a[0], t)
        elif k == "drop":
            S.at(t, lambda T: T.bot(bot).drop())


def trace(S, bot, blocks=(), extra=(), events=EV, ignore=(), event_known=None, known=""):
    """Per-tick client view: the given blocks, the hotbar/armor/offhand slots and the held slot; packets `events`."""
    S.watch(bot, None, *[S.blk(*b) for b in blocks], *INV, *extra, events=events, event_ignore=("pitch", "seed", "pos") + tuple(ignore), known=known,
            event_known=event_known or [("animate {\"action\": 2", "D46: wake-up animation of another scenario's bot: Pumpkin broadcasts to its larger view distance, vanilla to the 128-block tracking range (performance/view distance deviation)"),
                                        ('"entity": "rabbit@', "D58: a naturally spawned rabbit of the shared vanilla world hops (entity_event 1, `rabbit@N` is not a scenario entity)"),
                                        ('"event": 2001', D46),
                                        ('"entity": "cow@', "D46: entity event of a cow of another scenario or the shared world (death poof 60): Pumpkin broadcasts to its larger view distance (performance/view distance deviation)"),
                                        ('"entity": "villager@', "D46: entity event of a villager of another scenario or the shared world (happy 14): Pumpkin broadcasts to its larger view distance (performance/view distance deviation)"),
                                        ('"sound": "item.goat_horn', "D46: a goat horn sound of another scenario's bot: Pumpkin broadcasts to its larger view distance, vanilla to the sound's own range (performance/view distance deviation)")])
    S.record(bot, "Inventory", mode="final")


def floor_(S, half=12):
    S.extent = (-32, -32, 32, 32)
    S.fill(-half, -1, -half, half, -1, half, "stone")


# ================================================================================================ EFFX
def effx01_instant_effects(S):
    """EFFX-01. Instant health/damage on a hurt bot (amplifiers 0 and 1, health series and damage_event per tick), on an
    undead zombie (inverted), saturation and hunger side effects (food, saturation, exhaustion per tick), and `oozing` and
    `wind_charged` mobs killed (two slimes appear; the explode packet of the wind burst). Weaving/infested draw from
    `Entity.random` and are checked as headline (a cobweb exists / nothing crashes)."""
    S.rules(**RULES)
    bot = S.bot("Ei", 0.5, 0, 0.5)
    z = S.summon("zombie", 3.5, 0, 3.5, f"{NOAI},Health:10f,equipment:{{head:{{id:\"minecraft:stone\",count:1}}}}")  # helmet: no random sun burn
    oz = S.summon("cow", -3.5, 0, 3.5, f"{NOAI},Health:2f")
    wc = S.summon("cow", -6.5, 0, 3.5, f"{NOAI},Health:2f")
    wv = S.summon("cow", 6.5, 0, 3.5, f"{NOAI},Health:2f")
    for t, c in ((2, "damage {bot:Ei} 12 minecraft:generic"), (5, "effect give {bot:Ei} instant_health 1 0"),
                 (7, "effect give {bot:Ei} instant_health 1 1"), (9, "effect give {bot:Ei} instant_damage 1 0"),
                 (11, "effect give {bot:Ei} instant_damage 1 1"), (14, "effect give {bot:Ei} saturation 1 2"),
                 (16, "effect give {bot:Ei} hunger 2 3"), (60, "effect clear {bot:Ei}"),
                 (5, f"effect give {U(z)} instant_health 1 0"), (8, f"effect give {U(z)} instant_damage 1 0"),
                 (20, f"effect give {U(oz)} oozing 30 0"), (22, f"kill {U(oz)}"),
                 (20, f"effect give {U(wc)} wind_charged 30 0"), (22, f"kill {U(wc)}"),
                 (20, f"effect give {U(wv)} weaving 30 0"), (22, f"kill {U(wv)}")):
        S.cmd(c, tick=t)
    CD = ("D58: vanilla's frozen server keeps ticking players between `tick step`s (ServerLevel entity loop exempts players from isEntityFrozen), "
          "so the bot's damageCooldownTime decrements 10 times in the 9 steps before the tick-11 instant_damage and vanilla applies it; "
          "the amount of wall-clock ticks is not reproducible, and the wind-burst explosion radius is a random draw (KNOWN_ISSUES effx01)")
    S.record(bot, "Health", "foodLevel", "foodSaturationLevel", "foodExhaustionLevel", tol=1e-4, known=CD)
    S.record(z, "Health", tol=1e-4)
    S.watch(bot, None, "health", "food", "saturation", events=("damage_event", "hurt_animation", "explode", "level_event"),
            event_self=False, event_ignore=("seed",), known=CD)
    p = [probe(S, i, x=-6.5, z=8.5) for i in range(2)]
    store(S, p[0], 40, "if entity @e[type=slime,distance=..12]", how="result", prefix="execute positioned {x0} {y0} {z0} run ")
    store(S, p[1], 40, "if block ~6 ~ ~3 minecraft:cobweb", how="success", prefix="execute positioned {x0} {y0} {z0} run ")


EFFECTS_ATTR = ("speed", "slowness", "haste", "mining_fatigue", "strength", "weakness", "jump_boost", "health_boost", "luck", "unluck",
                "slow_falling", "levitation", "dolphins_grace", "conduit_power", "hero_of_the_village", "bad_omen", "resistance",
                "absorption")


def effx03_attribute_effects(S):
    """EFFX-03. Eighteen effects at amplifier 0 or 2 are applied to the bot for 4 ticks each and cleared (attributes with
    modifier ids/operations/amounts as update_attributes, effect packets, health for health boost/absorption), then
    stacking: a long weak speed, a short strong one over it (the hidden effect returns when the strong one expires) and an
    attribute base/modifier command on top. Compared per tick."""
    S.rules(**RULES)
    bot = S.bot("Ea", 0.5, 0, 0.5)
    for i, e in enumerate(EFFECTS_ATTR):
        t = 3 + 5 * i
        S.cmd(f"effect give {{bot:Ea}} minecraft:{e} 4 {2 * (i % 2)} true", tick=t)
        S.cmd(f"effect clear {{bot:Ea}} minecraft:{e}", tick=t + 3)
    base = 3 + 5 * len(EFFECTS_ATTR)
    S.cmd("effect give {bot:Ea} minecraft:speed 40 0 true", tick=base)
    S.cmd("effect give {bot:Ea} minecraft:speed 5 2 true", tick=base + 3)
    S.cmd("attribute {bot:Ea} minecraft:movement_speed modifier add parity:m 0.5 add_multiplied_base", tick=base + 6)
    S.cmd("attribute {bot:Ea} minecraft:movement_speed modifier remove parity:m", tick=base + 12)
    S.cmd("effect clear {bot:Ea}", tick=base + 20)
    S.record(bot, "Health", "AbsorptionAmount", tol=1e-4)
    S.watch(bot, None, "health", "effects", "attributes", events=("update_attributes", "update_mob_effect", "remove_mob_effect"),
            event_self=True)   # other scenarios' bots in the same run are tracked differently by the two servers


def effx04_sensory_effects(S):
    """EFFX-04. Invisibility, glowing, night vision, blindness, darkness, nausea, fire resistance, water breathing and
    levitation on a zombie (shared flags metadata and effect packets an observer gets per tick) and on the bot; fire
    resistance blocks `/damage` of fire and lava types but not generic damage (health per tick)."""
    S.rules(**RULES)
    bot = S.bot("Es", 0.5, 0, 0.5)
    obs = S.bot("Eo", 4.5, 0, 0.5)
    z = S.summon("zombie", 2.5, 0, 3.5, NOAI + ",equipment:{head:{id:\"minecraft:stone\",count:1}}")
    es = ("invisibility", "glowing", "night_vision", "blindness", "darkness", "nausea", "fire_resistance", "water_breathing", "levitation")
    for i, e in enumerate(es):
        S.cmd(f"effect give {U(z)} minecraft:{e} 4 0 true", tick=3 + 5 * i)
        S.cmd(f"effect give {{bot:Es}} minecraft:{e} 4 0 false", tick=3 + 5 * i)
    base = 3 + 5 * len(es) + 4
    S.cmd("effect give {bot:Es} minecraft:fire_resistance 30 0", tick=base)
    S.cmd("damage {bot:Es} 4 minecraft:in_fire", tick=base + 2)
    S.cmd("damage {bot:Es} 4 minecraft:lava", tick=base + 4)
    S.cmd("damage {bot:Es} 3 minecraft:generic", tick=base + 6)
    S.watch(obs, z, "meta.DATA_SHARED_FLAGS_ID", "effects", "present")
    S.watch(obs, bot, "meta.DATA_SHARED_FLAGS_ID", mode="shift", shift=1,
            known="D58: vanilla sends no entity data of an earlier-joined bot to a later observer in this harness (cached trace: no set_entity_data for the bot at all); Pumpkin does")   # Pumpkin syncs the flag when the effect is added, vanilla with the tick's entity data
    S.watch(obs, bot, "effects")
    S.watch(bot, None, "health", "effects", events=("damage_event", "update_mob_effect", "remove_mob_effect"))
    S.record(bot, "Health", tol=1e-4)
    S.record(bot, "HurtTime", "Fire", "Air", mode="tick", known="D59: PROBE (round 9): hurt cooldown / fire state around the fire-resistant damage commands")


def _beacon(S, x, z, levels, nbt, above=None):
    """Pyramid of iron blocks (`levels` layers) under a beacon at (x, 0, z), optional block above it."""
    for lv in range(1, levels + 1):
        S.fill(x - lv, -lv, z - lv, x + lv, -lv, z + lv, "iron_block")
    S.block(x, 0, z, f"beacon{nbt}")
    if above:
        S.block(x, 1, z, above)


def _has(S, p, tick, bot, effect, amp=None, ambient=True):
    sel = '{id:"minecraft:%s"' % effect + (',amplifier:%db' % amp if amp is not None else "") + (",ambient:1b" if ambient else "") + "}"
    S.cmd("execute store success entity %s AbsorptionAmount float 1 if entity {bot:%s}[nbt={active_effects:[%s]}]" % (U(p), bn(S, bot), sel), tick=tick)
    S.record(p, "AbsorptionAmount", mode="final")


def effx05_beacon_level4(S):
    """EFFX-05. A level-4 beacon with speed (primary) and regeneration (secondary): after the first 80-tick pulse the bot
    below has speed amplifier 0 and regeneration amplifier 0, both ambient (probes at tick 170 on the bot's NBT). The pulse
    tick depends on the game time modulo 80, so only the end state is compared."""
    S.rules(**RULES)
    _beacon(S, 4, 4, 4, '{primary_effect:"minecraft:speed",secondary_effect:"minecraft:regeneration"}')
    bot = S.bot("Eb", 0.5, 0, 0.5)
    ps = [probe(S, i, x=-6.5, z=8.5) for i in range(3)]
    _has(S, ps[0], 170, bot, "speed", 0)
    _has(S, ps[1], 170, bot, "regeneration", 0)
    _has(S, ps[2], 170, bot, "speed", 1)         # not amplifier 1: primary != secondary


def effx05_beacon_range_and_amp(S):
    """EFFX-05. A level-1 beacon with speed as both powers (amplifier 1 only with level >= 4: it stays amplifier 0 at level 1):
    a bot 15 blocks away (inside the 20-block range) gets speed, a bot 25 blocks away (outside) does not."""
    S.rules(**RULES)
    S.extent = (-40, -32, 40, 32)
    S.fill(-1, -1, -1, 1, -1, 1, "iron_block")
    S.block(0, 0, 0, 'beacon{primary_effect:"minecraft:speed"}')
    near = S.bot("En", 15.5, 0, 0.5)
    far = S.bot("Ef", 25.5, 0, 0.5)
    ps = [probe(S, i, x=-6.5, z=8.5) for i in range(3)]
    _has(S, ps[0], 170, near, "speed", 0)
    _has(S, ps[1], 170, far, "speed", None, ambient=False)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:En} ~15.5 ~ ~0.5", tick=2)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Ef} ~25.5 ~ ~0.5", tick=2)
    store(S, ps[2], 170, "if entity @e[type=player,distance=..30,nbt={active_effects:[{id:\"minecraft:speed\"}]}]", how="result",
          prefix="execute positioned {x0} {y0} {z0} run ")
    # round 15 diagnostics (counts of the selector with one option removed, to see which option makes Pumpkin count 0)
    variants = ("@e[type=player,distance=..30]", "@e[type=player,nbt={active_effects:[{id:\"minecraft:speed\"}]}]",
                "@e[distance=..30,nbt={active_effects:[{id:\"minecraft:speed\"}]}]", "@a[distance=..30,nbt={active_effects:[{id:\"minecraft:speed\"}]}]")
    for k, sel in enumerate(variants):
        d = probe(S, 3 + k, x=-6.5, z=8.5)
        S.cmd("execute positioned {x0} {y0} {z0} run execute store result entity %s AbsorptionAmount float 1 if entity %s" % (U(d), sel), tick=170)
        S.record(d, "AbsorptionAmount", mode="final", known="D58: PROBE (round 15): selector option bisection for effx05")


def effx05_beam_blockers(S):
    """EFFX-05. Beam activation conditions: a level-1 beacon with stained glass above (beam passes: effect), with stone above
    (beam blocked: no effect) and with a bedrock-free sky beam over the pyramid with one missing base block (level 0: no
    effect). Each beacon is 40 blocks apart, bot standing next to each."""
    S.rules(**RULES)
    S.extent = (-64, -32, 64, 32)
    for x, above, hole in ((-40, "red_stained_glass", False), (0, "stone", False), (40, None, True)):
        S.fill(x - 1, -1, -1, x + 1, -1, 1, "iron_block")
        if hole:
            S.block(x, -1, 1, "air")
        S.block(x, 0, 0, 'beacon{primary_effect:"minecraft:haste"}')
        if above:
            S.block(x, 1, 0, above)
    bots = [S.bot(f"Eg{i}", x + 2.5, 0, 0.5) for i, x in enumerate((-40, 0, 40))]
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Eg0} ~-37.5 ~ ~0.5", tick=2)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Eg2} ~42.5 ~ ~0.5", tick=2)
    ps = [probe(S, i, x=-6.5, z=8.5) for i in range(3)]
    for p, b in zip(ps, bots):
        _has(S, p, 170, b, "haste", 0)


def effx06_potions(S):
    """EFFX-06. Five bots drink potions (night vision, strong healing after `/damage 12`, long swiftness, turtle master,
    strong leaping) after the same 32-tick use time: slot contents, effect packets and health every tick. A sixth bot holds
    splash, lingering, tipped arrow and custom-effect potions loaded with `item replace`: the item component codec round trip
    (inventory NBT at the end)."""
    S.rules(**RULES)
    names = ("night_vision", "strong_healing", "long_swiftness", "turtle_master", "strong_leaping")
    for i, pn in enumerate(names):
        b = S.bot(f"Ep{i}", 0.5 + 2 * i, 0, 0.5)
        give(S, b, "hotbar.0", 'potion[potion_contents={potion:"minecraft:%s"}]' % pn)
        if pn == "strong_healing":
            S.cmd("damage {bot:%s} 12 minecraft:generic" % bn(S, b), tick=2)
        S.at(4, lambda T, b=b: (T.bot(b).hotbar(0), T.bot(b).use_item()))
        S.watch(b, None, "slot.36", "health", "food", "effects", mode="tick", events=("update_mob_effect", "sound"), event_ignore=("pitch", "seed", "pos"))
        S.record(b, "Health", tol=1e-4)
    c = S.bot("Ec", 12.5, 0, 0.5)
    for slot, it in enumerate(('splash_potion[potion_contents={potion:"minecraft:poison",custom_color:255}]',
                               'lingering_potion[potion_contents={potion:"minecraft:regeneration"}]',
                               'tipped_arrow[potion_contents={potion:"minecraft:slowness"}] 5',
                               'potion[potion_contents={custom_effects:[{id:"minecraft:speed",duration:100,amplifier:2,show_icon:0b}]},custom_name=\'"X"\']',
                               'potion[potion_contents={potion:"minecraft:water"}]',
                               'potion[potion_contents={potion:"minecraft:awkward",custom_color:16711680}]')):
        give(S, c, f"hotbar.{slot}", it)
    S.record(c, "Inventory", mode="final")


# ================================================================================================ ENCH
def ench04_arrow_enchants(S):
    """ENCH-04. Arrows summoned with the shooter's bow in `weapon` hit NoAI cows: power (extra damage), punch (knockback
    motion), flame (fire ticks), piercing (hits two cows in line); the cows' health, fire and motion are compared every tick
    with the arrow position. `crit:0b` so no random crit bonus."""
    S.rules(**RULES)
    S.extent = (-40, -16, 40, 40)
    S.bot("Ew", -30.5, 0, -10.5)
    cases = [("power", 'power:4'), ("punch", 'punch:2'), ("flame", 'flame:1'), ("pierce", 'piercing:2')]
    for i, (n, ench) in enumerate(cases):
        x = -9 + 6 * i
        c1 = S.summon("cow", x + 0.5, 0, 10.5, NOAI)
        c2 = S.summon("cow", x + 0.5, 0, 13.5, NOAI)
        a = S.summon("arrow", x + 0.5, 1.0, 1.5,
                     'crit:0b,Motion:[0.0d,0.0d,3.0d],NoGravity:1b,damage:2.0d,weapon:{id:"minecraft:bow",count:1,components:{enchantments:{%s}}}'
                     % ench.replace(":", ":"), tick=3)
        S.record(c1, "Health", "Fire", "Motion", tol=1e-4)
        S.record(c2, "Health", "Fire", tol=1e-4)
        S.record(a, "Pos", "inGround", "pierce_level", "PierceLevel", tol=1e-4)


def ench04_crossbow_bow_ammo(S):
    """ENCH-04. Quick charge timing and ammo rules: crossbow with quick charge III is loaded after an 11-tick pull and not
    after 9 (charged_projectiles in the slot per tick), a plain crossbow after 26 ticks and not after 24; multishot fires
    three arrows (probe count of arrow entities) and uses one; infinity keeps the arrow count of a fired bow. Slots per tick."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    arrows = 'arrow 8'
    specs = (("a", 'crossbow[enchantments={quick_charge:3}]', 11), ("b", 'crossbow[enchantments={quick_charge:3}]', 9),
             ("c", "crossbow", 26), ("d", "crossbow", 24))
    for i, (n, it, hold) in enumerate(specs):
        b = S.bot(f"Eq{n}", 0.5 + 3 * i, 0, 0.5)
        give(S, b, "hotbar.0", it)
        give(S, b, "weapon.offhand", arrows)
        plan(S, b, [(3, "hot", 0), (4, "use"), (4 + hold, "rel")])
        S.watch(b, None, "slot.36", "slot.45", mode="tick")
        S.record(b, "Inventory", mode="final")
    m = S.bot("Em", 14.5, 0, 0.5, pitch=-20)
    give(S, m, "hotbar.0", "crossbow[enchantments={multishot:1,quick_charge:3}]")
    give(S, m, "weapon.offhand", arrows)
    plan(S, m, [(3, "hot", 0), (4, "use"), (16, "rel"), (20, "use")])
    inf = S.bot("Ei", -4.5, 0, 0.5, pitch=-20)
    give(S, inf, "hotbar.0", "bow[enchantments={infinity:1}]")
    give(S, inf, "hotbar.1", "arrow 8")
    plan(S, inf, [(3, "hot", 0), (4, "use"), (26, "rel")])
    S.watch(m, None, "slot.36", "slot.45", mode="tick")
    S.watch(inf, None, "slot.36", "slot.37", mode="tick")
    S.record(m, "Inventory", mode="final")
    S.record(inf, "Inventory", mode="final")
    p = probe(S, 0, x=-6.5, z=8.5)
    # the probe value lives in Rotation[1]: a mob clamps AbsorptionAmount to max_absorption (0) on a periodic tick
    S.cmd("execute positioned {x0} {y0} {z0} run execute store result entity %s Rotation[1] float 1 if entity @e[type=arrow,distance=..60]" % U(p), tick=40)
    S.record(p, "Rotation[1]", mode="final")


def ench10_damage_protection(S):
    """ENCH-10. Armor enchantments through `damage_protection`/`armor_effectiveness`: seven bots in full iron armor take 10
    points of in_fire, explosion, arrow, fall, magic and generic damage with fire/blast/projectile protection, feather
    falling, protection IV and no enchantment: health after each hit (per tick). `/damage` is the source, so only the
    damage pipeline and enchantment effects are exercised."""
    S.rules(**RULES)
    kinds = (("fire", "fire_protection", "in_fire"), ("blast", "blast_protection", "explosion"),
             ("proj", "projectile_protection", "arrow"), ("fall", "feather_falling", "fall"),
             ("prot", "protection", "generic"), ("none", None, "generic"), ("magic", "protection", "magic"))
    for i, (n, ench, dmg) in enumerate(kinds):
        b = S.bot(f"Ed{i}", 0.5 + 2 * i, 0, 0.5)
        lv = "{%s:4}" % ench if ench else "{}"
        for slot, piece in (("head", "helmet"), ("chest", "chestplate"), ("legs", "leggings"), ("feet", "boots")):
            give(S, b, f"armor.{slot}", f"iron_{piece}[enchantments={lv}]")
        S.cmd("effect give {bot:%s} minecraft:instant_health 1 3" % bn(S, b), tick=20)
        for t in (4, 12, 24):
            S.cmd("damage {bot:%s} 10 minecraft:%s" % (bn(S, b), dmg), tick=t)
        S.record(b, "Health", tol=1e-4)
        S.watch(b, None, "health", events=("damage_event",), event_self=True)


def ench10_post_attack_and_drops(S):
    """ENCH-10. Weapon effects: fire aspect II (fire ticks on the cow), knockback II (motion of the target), sharpness V on a
    cow, smite V on a zombie and bane of arthropods V on a spider (health after one full-strength hit each, motion for 3
    ticks); and `equipment_drops`: a bot dying with a vanishing curse sword and a plain diamond leaves only the diamond
    (item entity probes). Hits at tick 20 so the attack strength is full."""
    S.rules(**RULES)
    bot = S.bot("Eh", 0.5, 0, 0.5, yaw=0)
    targets = [("fire_aspect", "cow"), ("knockback", "cow"), ("sharpness", "cow"), ("smite", "zombie"), ("bane_of_arthropods", "spider")]
    hs = []
    for i, (ench, et) in enumerate(targets):
        lv = 2 if ench in ("fire_aspect", "knockback") else 5
        give(S, bot, f"hotbar.{i}", f"diamond_sword[enchantments={{{ench}:{lv}}}]")
        # a helmet keeps the zombie from burning in daylight (sun burn timing is a per tick random draw)
        hat = ',equipment:{head:{id:"minecraft:stone",count:1}}' if et == "zombie" else ""
        h = S.summon(et, 0.5, 0, 1.6, f"{NOAI},Health:40f,attributes:[{{id:\"minecraft:max_health\",base:40d}}]" + hat, tick=0 if i == 0 else 10 * i + 8)
        hs.append(h)
        S.at(10 * i + 3, lambda T, i=i: T.bot(bot).hotbar(i))
        hit(S, bot, h, 10 * i + 20)
        S.record(h, "Health", "Fire", "Motion", tol=1e-4)
    S.cmd("item replace entity {bot:Eh} hotbar.7 with iron_sword[enchantments={vanishing_curse:1}]", tick=2)
    S.cmd("item replace entity {bot:Eh} hotbar.8 with diamond", tick=2)
    S.cmd("kill {bot:Eh}", tick=80)
    p = [probe(S, i, x=-6.5, z=8.5) for i in range(2)]
    pre = "execute positioned {x0} {y0} {z0} run "
    store(S, p[0], 84, 'if entity @e[type=item,distance=..6,nbt={Item:{id:"minecraft:diamond"}}]', how="success", prefix=pre)
    store(S, p[1], 84, 'if entity @e[type=item,distance=..6,nbt={Item:{id:"minecraft:iron_sword"}}]', how="success", prefix=pre)


# ================================================================================================ BLKS
def blks02f_sculk_sensor_events(S):
    """BLKS-02f. A sculk sensor 4 blocks east of the bot receives one vibration at a time, 45 ticks apart: a block placed by
    the bot, the same block broken (creative), a NoAI zombie killed, an arrow landing on the floor, damage to a zombie and the
    bot walking. The sensor's block state (phase, power = vibration frequency) every tick, shift 1. Known gaps (catalog):
    arrow landing, block break, death and minecart vibrations were missed by Pumpkin."""
    S.rules(**RULES)
    S.near_events = 14                 # natural terrain fluid ticks far from the arena are vanilla-only noise
    bot = S.bot("Bs", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.block(4, 0, 0, "sculk_sensor")
    give(S, bot, "hotbar.0", "stone 8")
    z = S.summon("zombie", 1.5, 0, 3.5, f"{NOAI},Health:20f,equipment:{{head:{{id:\"minecraft:stone\",count:1}}}}", tick=0)
    X, Y, Z = S.abs(0.5, 0, 0.5)
    plan(S, bot, [(5, "hot", 0), (5, "on", (1, -1, 2)), (50, "dig", (1, 0, 2), 1), (95, "cmd", f"kill {U(z)}"),
                  (140, "cmd", "execute positioned {x0} {y0} {z0} run summon arrow ~3 ~3 ~2 {NoGravity:0b,Motion:[0.0d,-0.5d,0.0d],crit:0b}"),
                  (185, "cmd", "execute positioned {x0} {y0} {z0} run summon zombie ~2 ~ ~4 {NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:[\"v\"],equipment:{head:{id:\"minecraft:stone\",count:1}}}"),
                  (190, "cmd", "execute positioned {x0} {y0} {z0} run damage @e[tag=v,distance=..30] 1 minecraft:generic")])
    for i in range(10):
        S.at(235 + i, lambda T, i=i: T.bot(bot).move(x=X + 0.2 * (i + 1), y=Y, z=Z, on_ground=True))
    # round 26 diagnostics: did the tick-190 damage reach the zombie (Health 19), and is it still alive/present at 195
    for k, sel in enumerate(('@e[tag=v,nbt={Health:19.0f}]', '@e[tag=v]')):
        d = probe(S, 20 + k, x=-6.5, z=8.5)
        S.cmd("execute positioned {x0} {y0} {z0} run execute store success entity %s AbsorptionAmount float 1 if entity %s" % (U(d), sel), tick=195)
        S.record(d, "AbsorptionAmount", mode="final", known="PROBE (round 26): blks02f damage reached the zombie")
    R = ("the bot's own placement (tick 5) and creative break (ticks 50/51) arrive as `block_update` packets on Pumpkin; the vanilla headless "
         "bot reports none for blocks it just acted on (it applies the ack'd prediction and the sequence-protected update is not surfaced); the block "
         "state series of the cell itself is compared and agrees")
    S.watch(bot, None, S.blk(4, 0, 0), S.blk(1, 0, 2), mode="shift", shift=1, events=("block_update", "level_event", "sound"),
            event_shift=1, event_ignore=("pitch", "seed", "pos"),
            event_known=[('block_update {"state": 1}', R), ('block_update {"state": 0}', R)])


def blks02g_sculk_damage_diag(S):
    """BLKS-02f diagnostic (round 27): three sensors 20 blocks apart. 0: a NoAI Silent zombie present from tick 0 is damaged at
    tick 20; 1: the same zombie summoned at tick 5; 2: only an arrow summoned at tick 20 (PROJECTILE_SHOOT). Each sensor's block
    state every tick (expected reaction: distance delay after the event)."""
    S.rules(**RULES)
    S.near_events = 60
    bot = S.bot("Bg", 0.5, 0, -10.5, yaw=0, gamemode="creative")
    for k in range(3):
        S.fill(20 * k - 2, -1, -2, 20 * k + 8, -1, 8, "stone")
        S.block(4 + 20 * k, 0, 0, "sculk_sensor")
    Z = 'NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["v%d"],equipment:{head:{id:"minecraft:stone",count:1}}'
    S.summon("zombie", 2.5, 0, 4.5, Z % 0, tick=0)
    S.cmd("execute positioned {x0} {y0} {z0} run summon zombie ~22.5 ~ ~4.5 {%s}" % (Z % 1), tick=5)
    S.cmd("execute positioned {x0} {y0} {z0} run damage @e[tag=v0,distance=..60] 1 minecraft:generic", tick=20)
    S.cmd("execute positioned {x0} {y0} {z0} run damage @e[tag=v1,distance=..60] 1 minecraft:generic", tick=20)
    S.cmd("execute positioned {x0} {y0} {z0} run summon arrow ~43 ~3 ~2 {NoGravity:1b,Motion:[0.0d,0.0d,0.0d],crit:0b}", tick=20)
    S.watch(bot, None, *[S.blk(4 + 20 * k, 0, 0) for k in range(3)], mode="tick", events=("block_update", "sound"),
            event_ignore=("pitch", "seed", "pos"), known="PROBE (round 27): sculk damage/shoot reaction timing")


def blks02h_sculk_wool_dampening(S):
    """BLKS-02f (round 27 wave 2, written without a run). `VibrationSystem.User.isValidVibration` ends with the event's affected
    block state: BLOCK_PLACE / BLOCK_DESTROY of a block in `#dampens_vibrations` (wool, carpets) is not heard. One sensor, 4 blocks
    east of the bot: white wool placed at tick 5 and broken (creative) at tick 15 must not wake it; stone placed at tick 30 and broken
    at tick 85 must (the sensor is inactive again by then). The sensor's block state every tick, shift 1."""
    S.rules(**RULES)
    S.near_events = 14
    bot = S.bot("Bw", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.block(4, 0, 0, "sculk_sensor")
    give(S, bot, "hotbar.0", "white_wool 8")
    give(S, bot, "hotbar.1", "stone 8")
    plan(S, bot, [(5, "hot", 0), (5, "on", (1, -1, 2)), (15, "dig", (1, 0, 2), 1),
                  (30, "hot", 1), (30, "on", (1, -1, 2)), (85, "dig", (1, 0, 2), 1)])
    R = ("the bot's own placement and creative break arrive as `block_update` packets on Pumpkin; the vanilla headless bot reports none for "
         "blocks it just acted on (see blks02f); the block state series of the cell itself is compared and agrees")
    S.watch(bot, None, S.blk(4, 0, 0), S.blk(1, 0, 2), mode="shift", shift=1, events=("block_update", "level_event", "sound"),
            event_shift=1, event_ignore=("pitch", "seed", "pos"),
            event_known=[('block_update {"state": 1}', R), ('block_update {"state": 0}', R), ('block_update {"state": 2409}', R)])


def blks06_cauldron_composter_campfire_lectern(S):
    """BLKS-06. A water bucket fills a cauldron (level 3), a glass bottle takes one level (level 2, potion in the slot), a lava
    bucket fills a lava cauldron, a powder snow bucket a powder snow cauldron (level 3), an empty bucket takes the lava back;
    a full composter is emptied by an empty hand (level 0 + bone meal item); raw beef is put on a campfire (item in the block
    entity, cooking time after 40 ticks as a probe) and a zombie standing in the campfire loses health; a written book
    placed on a lectern. Block states, slots and packets per tick."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Bc", 0.5, 0, 0.5, yaw=0)
    for x, st in ((2, "cauldron"), (4, "cauldron"), (-2, "cauldron"), (0, "composter[level=8]"), (-4, "campfire[lit=true]"),
                  (5, "lectern[facing=north,has_book=false]")):
        S.block(x, 0, 3, st)
    # a helmet: daylight sun burn (a random draw per tick) would add its own damage to the campfire's
    z = S.summon("zombie", -4.5, 0, 3.5, f"{NOAI},Health:100f,attributes:[{{id:\"minecraft:max_health\",base:100d}}],equipment:{{head:{{id:\"minecraft:stone\",count:1}}}}")
    for i, it in enumerate(("water_bucket", "glass_bottle", "lava_bucket", "powder_snow_bucket", "bucket", "beef",
                            'written_book[written_book_content={title:"T",author:"A",pages:["p"]}]')):
        give(S, bot, f"hotbar.{i}", it)
    plan(S, bot, [(3, "hot", 0), (4, "on", (2, 0, 3), 1, (0.5, 0.5, 0.5)), (6, "hot", 1), (7, "on", (2, 0, 3), 1),
                  (9, "hot", 2), (10, "on", (4, 0, 3), 1), (12, "hot", 3), (13, "on", (-2, 0, 3), 1),
                  (16, "hot", 2), (17, "on", (4, 0, 3), 1), (19, "hot", 8), (20, "on", (0, 0, 3), 1),
                  (22, "hot", 5), (23, "on", (-4, 0, 3), 1), (26, "hot", 6), (27, "on", (5, 0, 3), 1)])
    trace(S, bot, blocks=[(2, 0, 3), (4, 0, 3), (-2, 0, 3), (0, 0, 3), (-4, 0, 3), (5, 0, 3)])
    S.record(z, "Health", tol=1e-3)
    p = [probe(S, i, x=-6.5, z=8.5) for i in range(2)]
    X, Y, Z = S.abs(-4, 0, 3)
    store(S, p[0], 40, f"if data block {X} {Y} {Z} Items[{{id:\"minecraft:beef\"}}]", how="success")
    store(S, p[1], 40, f"run data get block {X} {Y} {Z} CookingTimes[0]", how="result")


def blks07_sign_bed_pot(S):
    """BLKS-07. A bot edits a sign (sign_update packet: four lines, front), waxes it with honeycomb (no edit after), sleeps in a
    bed at night (pose metadata, position, respawn point set, sleep timer) and breaks a decorated pot placed with sherds (the
    pot item and sherd drops); block states per tick, the sign text copied into probe entities' custom names, the bot's
    NBT at the end. Banners/item frames/paintings are not covered."""
    S.rules(**NIGHT)
    floor_(S)
    bot = S.bot("Bd", 0.5, 0, 0.5, yaw=0)
    S.block(3, 0, 2, "oak_sign[rotation=8]")
    S.block(-2, 0, 2, "red_bed[part=foot,facing=south,occupied=false]")
    S.block(-2, 0, 3, "red_bed[part=head,facing=south,occupied=false]")
    S.block(3, 0, 4, 'decorated_pot{sherds:["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick","minecraft:arms_up_pottery_sherd"]}')
    give(S, bot, "hotbar.0", "honeycomb")
    SX, SY, SZ = S.abs(3, 0, 2)

    def edit(T):
        T.bot(bot).send("sign_update", W().blockpos(SX, SY, SZ).string("line one").string("line two")
                        .string("").string("l4").varint(1).bytes())   # 26.3: the SignTextSlot (1 = front) follows the lines
    S.at(3, edit)
    S.at(6, lambda T: T.bot(bot).hotbar(0))
    S.at(7, lambda T: T.bot(bot).use_item_on(SX, SY, SZ, face=1))
    S.at(10, edit)
    S.at(12, lambda T: T.bot(bot).use_item_on(*S.abs(-2, 0, 3), face=1))
    S.cmd("gamemode creative {bot:Bd}", tick=60)
    S.at(62, lambda T: T.bot(bot).dig(*S.abs(3, 0, 4), 1, 0))
    p = probe(S, 0, x=-6.5, z=8.5)
    S.cmd("data modify entity %s CustomName set from block %d %d %d front_text.messages[0]" % ((U(p),) + (SX, SY, SZ)), tick=14)
    store(S, probe(S, 1, x=-6.5, z=8.5), 14, f"run data get block {SX} {SY} {SZ} is_waxed")
    S.record(p, "CustomName", mode="final")
    trace(S, bot, blocks=[(3, 0, 2), (-2, 0, 2), (-2, 0, 3), (3, 0, 4)],
          event_known=[('@', "D58: a naturally spawned animal or villager of the shared vanilla world dies/is hurt (entity_event 3/60, `cow@N` is not a scenario entity)"),
                       ('"event": 2001', "D46: block-break level events of other scenarios or natural terrain (the data is a leaf/sign state far from the arena): "
                       "vanilla sends them to players within 64 blocks, Pumpkin's chunk broadcast reaches the whole view distance")])
    S.watch(bot, bot, "meta.DATA_POSE", "pos", mode="tick", tol=1e-3)
    S.record(bot, "SleepTimer", "Pos", "equipment", mode="final", tol=1e-3)


def blks09_pointed_dripstone_fall(S):
    """BLKS-09. A 3-long stalactite hangs from a stone ceiling over a NoAI cow 7 blocks below; the ceiling block is broken at tick
    4: the falling-block entity (position every tick, gravity exact), the cow's health after the impact and the dripstone
    blocks that remain (probe). A stalagmite under a falling stalactite and an amethyst cluster stage blocks are not covered."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Bp", 5.5, 0, 0.5)
    S.block(0, 9, 4, "stone")
    S.block(0, 8, 4, "pointed_dripstone[vertical_direction=down,thickness=base]")
    S.block(0, 7, 4, "pointed_dripstone[vertical_direction=down,thickness=middle]")
    S.block(0, 6, 4, "pointed_dripstone[vertical_direction=down,thickness=tip]")
    cow = S.summon("cow", 0.5, 0, 4.5, f"{NOAI},Health:20f")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~9 ~4 air", tick=4)
    S.record(cow, "Health", tol=1e-4)
    S.watch(bot, "falling_block#1", "present", mode="tick")
    S.watch(bot, "falling_block#1", "pos", mode="tick", tol=1e-3, known="D58: the vanilla headless bot simulates the falling block from the add packet motion (KNOWN_ISSUES l2_move_entity round 3, stalactite): the bot view differs from the server position")
    S.watch(bot, None, S.blk(0, 0, 4), mode="shift", shift=1)
    S.watch(bot, None, S.blk(0, 6, 4), S.blk(0, 7, 4), S.blk(0, 8, 4), mode="shift", shift=1,
            known="D60: the stalactite blocks set at tick 0 reach the vanilla bot as block updates, Pumpkin sends them in the chunk (initial state, not a change)")
    p = probe(S, 0, x=-6.5, z=8.5)
    S.cmd("execute positioned {x0} {y0} {z0} run execute store result entity %s AbsorptionAmount float 1 if entity @e[type=item,distance=..30]" % U(p), tick=40)
    S.record(p, "AbsorptionAmount", mode="final",
             known="D58: the item count within 30 blocks includes drops of the neighbouring scenarios and merges of the drops by timing (item merge checks every other tick): 4 vs 5 is not a rule difference")


PLANTS = (("oak_sapling", "grass_block"), ("oak_sapling", "stone"), ("dandelion", "dirt"), ("dandelion", "sand"),
          ("short_grass", "grass_block"), ("short_grass", "stone"), ("brown_mushroom", "dirt"), ("brown_mushroom", "mycelium"),
          ("lily_pad", "water"), ("lily_pad", "stone"), ("nether_wart", "soul_sand"), ("nether_wart", "dirt"),
          ("cactus", "sand"), ("cactus", "dirt"), ("sugar_cane", "sand"), ("sugar_cane", "stone"), ("bamboo", "dirt"),
          ("bamboo", "stone"), ("wheat_seeds", "farmland"), ("wheat_seeds", "dirt"), ("twisting_vines", "netherrack"),
          ("torchflower_seeds", "farmland"), ("mangrove_propagule", "dirt"), ("pale_moss_carpet", "stone"),
          ("leaf_litter", "dirt"))


def blks11_plant_survival(S):
    """BLKS-11. A creative bot places 25 plant items on a 5x5 field of surfaces (item, floor pairs listed in PLANTS: valid and
    invalid soils, water, farmland, soul sand, mycelium, netherrack): the resulting block states (every cell, final and per
    tick) show which placements survive `canSurvive`. Cells lie within reach of the bot at the middle."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Bl", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    cells = [(x, z) for z in range(2, 7) for x in range(-2, 3)]
    for (x, z), (item, floor) in zip(cells, PLANTS):
        S.block(x, -1, z, floor)
    for batch in range(3):
        for k in range(9):
            idx = batch * 9 + k
            if idx < len(PLANTS):
                give(S, bot, f"hotbar.{k}", PLANTS[idx][0], tick=1 + batch * 30)
    for idx, ((x, z), (item, floor)) in enumerate(zip(cells, PLANTS)):
        t = 4 + 3 * (idx % 9) + 30 * (idx // 9)
        plan(S, bot, [(t, "hot", idx % 9), (t + 1, "on", (x, -1, z), 1)])
    # twisting vines are placed with a random `age` (`GrowingPlantHeadBlock.getStateForPlacement`: `random.nextInt(25)`)
    rnd = "D1: random age of a placed twisting vine (GrowingPlantHeadBlock.getStateForPlacement random.nextInt(25))"
    fixed = [c for i, c in enumerate(cells[:len(PLANTS)]) if PLANTS[i][0] != "twisting_vines"]
    vines = [c for i, c in enumerate(cells[:len(PLANTS)]) if PLANTS[i][0] == "twisting_vines"]
    S.watch(bot, None, *[S.blk(x, 0, z) for x, z in fixed], mode="shift", shift=1)
    S.watch(bot, None, *[S.blk(x, 0, z) for x, z in fixed], mode="final")
    S.watch(bot, None, *[S.blk(x, 0, z) for x, z in vines], mode="shift", shift=1, known=rnd)
    S.watch(bot, None, *[S.blk(x, 0, z) for x, z in vines], mode="final", known=rnd)


def blks12_wood_and_bookshelf(S):
    """BLKS-12. Axe on logs: strip (log, wood, hyphae), scrape not applicable; log placed against faces gets the right axis;
    persistent leaves placed by the bot; a chiseled bookshelf takes books by the clicked slot (cursor position -> slot_N
    occupied states, last interacted slot) and gives them back with an empty hand; block states and axe durability per tick."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Bw", 0.5, 0, 0.5, yaw=0)
    S.block(-3, 0, 3, "oak_log[axis=y]")
    S.block(-1, 0, 3, "oak_wood[axis=y]")
    S.block(1, 0, 3, "crimson_hyphae[axis=x]")
    S.block(3, 0, 3, "chiseled_bookshelf[facing=north]")
    give(S, bot, "hotbar.0", "diamond_axe")
    give(S, bot, "hotbar.1", "oak_log 4")
    give(S, bot, "hotbar.2", "oak_leaves 4")
    give(S, bot, "hotbar.3", "book 6")
    steps = [(3, "hot", 0), (4, "on", (-3, 0, 3), 1), (6, "on", (-1, 0, 3), 1), (8, "on", (1, 0, 3), 1),
             (10, "hot", 1), (11, "on", (0, -1, 5), 1), (13, "on", (0, 0, 5), 4), (15, "on", (0, 0, 5), 2),
             (17, "hot", 2), (18, "on", (-3, -1, 6), 1),
             (20, "hot", 3)]
    for i, (cx, cy) in enumerate(((0.2, 0.8), (0.5, 0.8), (0.8, 0.8), (0.2, 0.2), (0.5, 0.2), (0.8, 0.2))):
        steps.append((22 + 3 * i, "on", (3, 0, 3), 3, (cx, cy, 1.0)))
    steps += [(42, "hot", 8), (43, "on", (3, 0, 3), 3, (0.5, 0.8, 1.0)), (45, "on", (3, 0, 3), 3, (0.2, 0.2, 1.0))]
    plan(S, bot, steps)
    trace(S, bot, blocks=[(-3, 0, 3), (-1, 0, 3), (1, 0, 3), (3, 0, 3), (0, 0, 5), (0, 0, 6), (-3, 0, 6)])


def blks13_concrete_powder(S):
    """BLKS-13. Concrete powder of all 16 colours turns to concrete next to water: placed by `setblock` next to a water source
    (neighbour update), dropped as a falling block into a water pool (landing in water), and placed by the bot against
    water; a powder block not touching water stays powder. Final block states of every cell."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Bn", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    cols = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue",
            "brown", "green", "red", "black")
    for i, c in enumerate(cols):
        x = -8 + i
        S.block(x, 0, 6, "water")
        S.cmd("execute positioned {x0} {y0} {z0} run setblock ~%d ~ ~7 minecraft:%s_concrete_powder" % (x, c), tick=3)
    for i in range(4):
        S.block(-3 + 2 * i, 0, 9, "water")
        S.cmd("execute positioned {x0} {y0} {z0} run summon falling_block ~%d ~6 ~9 {BlockState:\"minecraft:%s_concrete_powder\",Time:1,NoGravity:0b}" % (-3 + 2 * i, cols[i]), tick=4)
    give(S, bot, "hotbar.0", "red_concrete_powder 3")
    plan(S, bot, [(5, "hot", 0), (6, "on", (-3, -1, 3), 1), (8, "on", (2, -1, 3), 1)])
    S.block(-3, 0, 4, "water")
    S.watch(bot, None, *[S.blk(-8 + i, 0, 7) for i in range(16)], *[S.blk(-3 + 2 * i, 0, 9) for i in range(4)], S.blk(-3, 0, 3), S.blk(2, 0, 3),
            mode="final")
    S.watch(bot, None, *[S.blk(-8 + i, 0, 7) for i in range(16)], mode="shift", shift=1)


def blks18_portal_frame_and_light(S):
    """BLKS-18. End portal frame ring: eleven frames filled by `setblock` and the twelfth filled with an eye of ender by the
    bot closes the ring and creates the 3x3 end portal blocks; light blocks change level when the bot uses a light item
    (level 15 -> 14 ... states per tick); a spawner with `Delay:20` (no random delay) and a bot in range spawns a mob around
    tick 20 and not out of range (headline probes: mob count, spawner Delay). Block states per tick."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Bf", 0.5, 0, 0.5, yaw=0)
    ring = [(-1, 3, "south"), (0, 3, "south"), (1, 3, "south"), (-1, 7, "north"), (0, 7, "north"), (1, 7, "north"),
            (-2, 4, "east"), (-2, 5, "east"), (-2, 6, "east"), (2, 4, "west"), (2, 5, "west"), (2, 6, "west")]
    for i, (x, z, f) in enumerate(ring):
        S.block(x, 0, z, f"end_portal_frame[facing={f},eye={'false' if i == 11 else 'true'}]")
    S.block(5, 0, 2, "light[level=15]")
    S.block(7, 0, 12, 'spawner{Delay:20s,MinSpawnDelay:20s,MaxSpawnDelay:20s,SpawnCount:1s,SpawnRange:2s,MaxNearbyEntities:6s,'
                      'RequiredPlayerRange:16s,SpawnData:{entity:{id:"minecraft:pig",NoAI:1b,PersistenceRequired:1b}}}')
    S.block(7, 0, 40, 'spawner{Delay:20s,MinSpawnDelay:20s,MaxSpawnDelay:20s,SpawnCount:1s,SpawnRange:2s,MaxNearbyEntities:6s,'
                      'RequiredPlayerRange:16s,SpawnData:{entity:{id:"minecraft:cow",NoAI:1b,PersistenceRequired:1b}}}')
    give(S, bot, "hotbar.0", "ender_eye")
    give(S, bot, "hotbar.1", "light[block_state={level:\"7\"}] 4")
    plan(S, bot, [(3, "hot", 0), (4, "on", (2, 0, 6), 1, (0.5, 0.5, 0.5)), (4, "look", (2, 0.5, 6.5)),
                  (8, "hot", 1), (9, "on", (5, 0, 2), 1), (11, "on", (5, 0, 2), 1), (13, "on", (5, 0, 2), 1)])
    ring_state = [(x, 0, z) for x, z, _ in ring]
    S.extent = (-32, -32, 40, 56)
    X, Y, Z = S.abs(0, 0, 5)
    trace(S, bot, blocks=ring_state + [(0, 0, 4), (0, 0, 5), (0, 0, 6), (5, 0, 2)],
          event_known=("level_event", "D46: level events of other scenarios (lava fizz 1501, block break particles 2001 at tick 6): vanilla sends "
                       "them to players within 64 blocks, Pumpkin's chunk broadcast reaches the whole view distance (performance/view distance deviation)"))
    p = [probe(S, i, x=-6.5, z=8.5) for i in range(3)]
    store(S, p[0], 40, "if entity @e[type=pig,distance=..6]", how="result", prefix="execute positioned {x0} {y0} {z0} run ")
    store(S, p[1], 40, "if entity @e[type=cow,distance=..60]", how="result", prefix="execute positioned {x0} {y0} {z0} run ")
    store(S, p[2], 40, f"if block {X} {Y} {Z} minecraft:end_portal", how="success")


def blks19_golems_and_carving(S):
    """BLKS-19. Golem patterns: an iron golem (T of iron blocks plus a carved pumpkin placed on top), a snow golem (two snow
    blocks plus a carved pumpkin) and an unfinished pattern (stays blocks): entity presence/position/NBT, blocks removed;
    shears on a pumpkin carve it facing the bot and drop 4 seeds (item count probe), shear durability."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Bg", 0.5, 0, 0.5, yaw=0)
    for dx in (-1, 0, 1):
        S.block(-6 + dx, 1, 7, "iron_block")
    S.block(-6, 0, 7, "iron_block")
    S.block(0, 0, 7, "snow_block")
    S.block(0, 1, 7, "snow_block")
    S.block(6, 0, 7, "snow_block")
    S.block(3, 0, 3, "pumpkin")
    give(S, bot, "hotbar.0", "shears")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-6 ~2 ~7 carved_pumpkin[facing=south]", tick=4)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~0 ~2 ~7 carved_pumpkin[facing=south]", tick=6)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~6 ~1 ~7 carved_pumpkin[facing=south]", tick=8)
    plan(S, bot, [(3, "hot", 0), (12, "on", (3, 0, 3), 5)])
    S.watch(bot, "iron_golem#1", "present", mode="tick")
    S.watch(bot, "snow_golem#1", "present", mode="tick")
    S.watch(bot, "iron_golem#1", "pos", mode="tick", tol=1e-3,
            known="D58: the vanilla headless bot simulates a golem spawned 0.05 above the floor from the add packet (KNOWN_ISSUES l2_move_entity round 3: client-side simulation after the first move packet)")
    S.watch(bot, "snow_golem#1", "pos", mode="tick", tol=1e-3,
            known="D58: the vanilla headless bot simulates a golem spawned 0.05 above the floor from the add packet (KNOWN_ISSUES l2_move_entity round 3: client-side simulation after the first move packet)")
    S.watch(bot, None, *[S.blk(x, y, 7) for x in (-7, -6, -5, 0, 6) for y in (0, 1, 2)], S.blk(3, 0, 3), mode="shift", shift=1)
    S.record(bot, "Inventory", mode="final")
    p = probe(S, 0, x=-6.5, z=8.5)
    store(S, p, 24, "if entity @e[type=item,distance=..8,nbt={Item:{id:\"minecraft:pumpkin_seeds\"}}]", how="result",
          prefix="execute positioned {x0} {y0} {z0} run ")


def blks20_break_and_drops(S):
    """BLKS-20. Break side effects with a creative-free bot (haste 5 for instant mining): stone with and without a pickaxe,
    glass with silk touch and without, leaves with shears and without, ice with silk touch; a flower pushed by a piston and a
    torch washed away by water drop their items; `/setblock ... destroy` and `/fill ... destroy` drop items. Item entity counts
    per type (probes) and the bot's inventory; blocks per tick. Fortune is random and not used."""
    S.rules(**RULES)
    S.near_events = 14                 # natural terrain fluid ticks far from the arena are vanilla-only noise
    floor_(S)
    bot = S.bot("Bk", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Bk} haste 99 5 true", tick=1)
    cells = [("stone", "diamond_pickaxe"), ("stone", "stick"), ("glass", "diamond_pickaxe[enchantments={silk_touch:1}]"),
             ("glass", "diamond_pickaxe"), ("oak_leaves[persistent=true]", "shears"), ("oak_leaves[persistent=true]", "stick"),
             ("ice", "diamond_pickaxe[enchantments={silk_touch:1}]")]
    for i, (blk, tool) in enumerate(cells):
        x = -3 + i
        S.block(x, 0, 5, blk)
        give(S, bot, "hotbar.0", tool, tick=3 + 8 * i)
        plan(S, bot, [(4 + 8 * i, "hot", 0), (5 + 8 * i, "dig", (x, 0, 5), 2)])
    t = 3 + 8 * len(cells)
    S.block(-8, -1, 9, "dirt")                # a poppy needs a dirt block: on stone it pops at the first neighbour update (order of the setup)
    S.block(-8, 0, 9, "poppy")
    S.block(-8, 0, 10, "sticky_piston[facing=south,extended=false]")
    S.block(-5, 0, 9, "torch")
    S.block(-5, 1, 9, "water")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-8 ~ ~11 redstone_block", tick=t)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-4 ~ ~9 stone", tick=t)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-4 ~ ~9 minecraft:stone destroy", tick=t + 2)
    S.cmd("execute positioned {x0} {y0} {z0} run fill ~5 ~ ~9 ~5 ~ ~9 minecraft:dirt", tick=t + 3)
    S.cmd("execute positioned {x0} {y0} {z0} run fill ~5 ~ ~9 ~5 ~ ~9 minecraft:air destroy", tick=t + 5)
    trace(S, bot, blocks=[(-3 + i, 0, 5) for i in range(7)] + [(-8, 0, 9), (-8, 0, 12), (-5, 0, 9), (-4, 0, 9), (5, 0, 9)], events=("take_item_entity",))
    # the water placed above the torch runs down a long column below the arena: vanilla's first flow tick lands one game tick
    # before Pumpkin's and the per-tick block/section updates of that column interleave differently (water decay/tick order
    # between the column and the neighbouring terrain; KNOWN_ISSUES round 5 blks20), the cells of the arena are compared strictly above
    S.watch(bot, None, events=("block_update", "section_blocks_update"), event_ignore=("pitch", "seed", "pos"),
            known="D59: water column below the arena: fluid tick phase of a long falling column differs by one tick (blks20)")
    ps = [probe(S, i, x=-6.5, z=14.5) for i in range(5)]
    pre = "execute positioned {x0} {y0} {z0} run "
    for p, it in zip(ps, ("cobblestone", "glass", "oak_leaves", "poppy", "dirt")):
        store(S, p, t + 30, 'if entity @e[type=item,distance=..30,nbt={Item:{id:"minecraft:%s"}}]' % it, how="result", prefix=pre)


# ================================================================================================ ITMS
def itms02_buckets_and_bottles(S):
    """ITMS-02. A water bucket placed on the floor (water source), scooped again, lava placed and scooped, powder snow
    placed, a cod bucket placed on water (a cod appears, bucket empties), a glass bottle filled from the water source
    (water bottle) and a cow milked with an empty bucket (milk bucket): block states, hotbar slots and the sound/level_event
    packets per tick."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Ib", 0.5, 0, 0.5, yaw=0)
    S.block(4, 0, 4, "water")
    S.fill(3, -1, 3, 5, -1, 5, "stone")
    cow = S.summon("cow", -3.5, 0, 2.5, NOAI)
    for i, it in enumerate(("water_bucket", "lava_bucket", "powder_snow_bucket", "cod_bucket", "glass_bottle", "bucket")):
        give(S, bot, f"hotbar.{i}", it)
    plan(S, bot, [(3, "hot", 0), (4, "on", (0, -1, 3), 1), (6, "look", (0.5, 0.2, 3.5)), (7, "use"),
                  (9, "hot", 1), (10, "on", (2, -1, 3), 1), (12, "look", (2.5, 0.2, 3.5)), (13, "use"),
                  (15, "hot", 2), (16, "on", (-2, -1, 3), 1),
                  (18, "hot", 3), (19, "on", (4, 0, 4), 1),
                  (21, "hot", 4), (22, "look", (4.5, 0.2, 4.5)), (23, "use"),
                  (25, "hot", 5)])
    poke(S, bot, cow, 27)
    PS = ("D110: the decaying water remnant reaches the powder snow cell in the level tick of the click: vanilla handles the packet first (snow placed, then "
          "replaced by the water in the same tick), Pumpkin runs the scheduled ticks first (water, then the snow replaces it; water again 5 ticks later)")
    trace(S, bot, blocks=[(0, 0, 3), (2, 0, 3), (4, 0, 4), (4, 1, 4), (5, 0, 4)])
    S.watch(bot, None, S.blk(-2, 0, 3), known=PS)
    S.watch(bot, "cod#1", "present", "pos", mode="final", tol=1e-3)


def itms02_fish_buckets_and_milking(S):
    """ITMS-02 (fish, axolotl and tadpole buckets, goat milking): one bot per case in front of a closed 3x3 water pool. Placing: salmon,
    pufferfish, tropical fish (a stored `BucketVariantTag`), axolotl (a stored variant and age), tadpole and cod buckets are used on the
    water (the entity appears with the stored data: `FromBucket`, variant, puff state; the bucket becomes an empty bucket); catching: an
    empty bucket used on a NoAI salmon, pufferfish, tropical fish, axolotl, tadpole and cod swimming in a second pool (the bucket becomes
    the matching fish bucket with `bucket_entity_data` and the mob is gone) and on a goat and a screaming goat (milk bucket). The
    hotbar slot per tick, the sound / level_event packets (pitch ignored) and the NBT of the entities that were placed (final)."""
    S.rules(**RULES)
    floor_(S, 16)
    placed = (("salmon_bucket", "salmon"), ("pufferfish_bucket", "pufferfish"),
              ("tropical_fish_bucket[bucket_entity_data={BucketVariantTag:117506305}]", "tropical_fish"),
              ("axolotl_bucket[bucket_entity_data={Variant:2,Age:0}]", "axolotl"), ("tadpole_bucket", "tadpole"), ("cod_bucket", "cod"))
    for i, (item, kind) in enumerate(placed):
        x = -15 + 5 * i
        # a pool sunk into the floor (no rim above it): the bucket ray goes straight into the pool; a raised rim made the
        # bucket hit the rim and spill the water at the bot (splash / swim sounds)
        S.fill(x - 1, -2, 3, x + 1, -2, 5, "stone")
        S.fill(x - 1, -1, 3, x + 1, -1, 5, "water")
        b = S.bot(f"Ip{i}", x + 0.5, 0, 0.5, yaw=0, pitch=40)
        give(S, b, "hotbar.0", item)
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        X, Y, Z = S.abs(x, -1, 4)
        S.at(5, lambda T, b=b, X=X, Y=Y, Z=Z: (T.bot(b).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(b).use_item()))
        e = S.select("@e[type=%s,x=%d,y=%d,z=%d,distance=..6,limit=1]" % (kind, S.ox + x, L.Y0, S.oz + 4), f"placed{i}")
        S.record(e, "Pos", mode="final", tol=2.0, known="D1: placed fish swim by random goals")
        for path in ("FromBucket", "Variant", "PuffState", "BucketVariantTag", "Age", "Health", "Air", "NoAI", "Silent", "CustomName"):
            if kind == "tropical_fish" and path == "Variant":
                # D1: vanilla ignores `BucketVariantTag` for a placed tropical fish and draws a fresh random variant (three
                # runs: 918273, 117506305, 67699456); Pumpkin applies the stored one
                S.record(e, path, mode="final", known="D1: placed tropical fish variant is a random draw on vanilla")
            else:
                S.record(e, path, mode="final")
        S.watch(b, None, "slot.36", events=("sound", "level_event"), event_ignore=("pitch", "seed", "pos"),
                event_known=('"event": 2001', D46))
        S.record(b, "Inventory", mode="final")
    caught = ("salmon", "pufferfish", "tropical_fish", "axolotl", "tadpole", "cod")
    for i, kind in enumerate(caught):
        x = -15 + 5 * i
        zc = 12
        S.fill(x - 1, -2, zc - 1, x + 1, -2, zc + 1, "stone")
        S.fill(x - 1, -1, zc - 1, x + 1, -1, zc + 1, "water")
        mob = S.summon(kind, x + 0.5, -1, zc + 0.5, NOAI.replace(",NoGravity:1b", "") + ",NoGravity:1b")
        b = S.bot(f"Ic{i}", x + 0.5, 0, zc - 3.5, yaw=0, pitch=40)
        give(S, b, "hotbar.0", "bucket")
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        S.at(6, lambda T, b=b, mob=mob: (T.bot(b).look_at_entity(T.eid(mob)), T.bot(b).interact(T.eid(mob))))
        S.watch(b, None, "slot.36", events=("sound", "level_event"), event_ignore=("pitch", "seed", "pos"), event_known=('"event": 2001', D46))
        S.record(b, "Inventory", mode="final")
        S.record(mob, "Health", mode="final")
    for i, kind in enumerate(("goat", "goat")):
        x = 12 + 4 * i
        b = S.bot(f"Ig{i}", x + 0.5, 0, 0.5, yaw=0)
        goat = S.summon("goat", x + 0.5, 0, 2.5, NOAI + (",IsScreamingGoat:1b" if i else ""))
        give(S, b, "hotbar.0", "bucket")
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        S.at(6, lambda T, b=b, goat=goat: (T.bot(b).look_at_entity(T.eid(goat)), T.bot(b).interact(T.eid(goat))))
        S.watch(b, None, "slot.36", events=("sound", "level_event"), event_ignore=("pitch", "seed", "pos"), event_known=('"event": 2001', D46))
        S.record(b, "Inventory", mode="final")


def itms03_tools_trace(S):
    """ITMS-03. Axe strip, shovel path, hoe till, shears carve, flint and steel, brush on suspicious sand, a hoe on rooted dirt
    and moss bone-meal-free, and a bucket-less campfire put out with a shovel: block states and tool durability in the inventory
    every tick with the sound/level_event/particle packets."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("It", 0.5, 0, 0.5, yaw=0)
    S.block(-2, -1, 3, "grass_block")
    S.block(-1, -1, 3, "dirt")
    S.block(0, 0, 3, "oak_log[axis=y]")
    S.block(1, 0, 3, "pumpkin")
    S.block(-3, 0, 5, "campfire[lit=true]")
    S.block(3, -1, 5, "rooted_dirt")
    for i, it in enumerate(("diamond_axe", "diamond_shovel", "diamond_hoe", "shears", "flint_and_steel")):
        give(S, bot, f"hotbar.{i}", it)
    plan(S, bot, [(3, "hot", 0), (4, "on", (0, 0, 3), 1), (6, "hot", 1), (7, "on", (-2, -1, 3), 1), (9, "hot", 2), (10, "on", (-1, -1, 3), 1),
                  (12, "hot", 3), (13, "on", (1, 0, 3), 3), (15, "hot", 4), (16, "on", (2, -1, 3), 1), (18, "hot", 1),
                  (19, "on", (-3, 0, 5), 1), (21, "hot", 2), (22, "on", (3, -1, 5), 1)])
    trace(S, bot, blocks=[(-2, -1, 3), (-1, -1, 3), (0, 0, 3), (1, 0, 3), (2, 0, 3), (-3, 0, 5), (3, -1, 5)])


def itms05_books_and_nametag(S):
    """ITMS-05. A bot signs a book (`edit_book` packet with title: written book in the slot, generation 0, author), a name tag
    renames a NoAI cow (custom name, no despawn), a lectern takes the book (block state has_book) and an enchanted book
    keeps its stored enchantment. Slots per tick and the entity/block NBT at the end."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Ik", 0.5, 0, 0.5, yaw=0)
    cow = S.summon("cow", 2.5, 0, 2.5, NOAI)
    S.block(-3, 0, 3, "lectern[facing=north,has_book=false]")
    give(S, bot, "hotbar.0", "writable_book[writable_book_content={pages:[{raw:\"Hello\"}]}]")
    give(S, bot, "hotbar.1", "name_tag[custom_name='\"Bessie\"']")
    give(S, bot, "hotbar.2", "enchanted_book[stored_enchantments={sharpness:3}]")

    def sign(T):
        T.bot(bot).send("edit_book", W().varint(0).varint(1).string("Hello").bool(True).string("Title").bytes())
    S.at(4, lambda T: T.bot(bot).hotbar(0))
    S.at(5, sign)
    plan(S, bot, [(8, "hot", 1), (9, "poke", cow), (12, "hot", 0), (13, "on", (-3, 0, 3), 1)])
    trace(S, bot, blocks=[(-3, 0, 3)])
    S.record(cow, "CustomName", "PersistenceRequired", mode="final")


def itms05_nametag_despawn(S):
    """ITMS-05 (name tag use and despawn rules): a bot 300 blocks away from every other bot uses a name tag on a zombie; it then
    returns to the scenario origin, which leaves the far group of mobs more than 128 blocks from every player. Presence of
    each mob after 28 ticks (`Mob.checkDespawn`: a plain zombie is discarded at once, a zombie with `PersistenceRequired` or one
    that got a name tag stays, a zombie with only a `CustomName` NBT is not persistent and is discarded, cows never despawn) and
    the name tag's custom name and persistence flag on the tagged mobs (a zombie, a sheep)."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Ik", 0.5, 0, 0.5, yaw=0)
    X, Y, Z = S.abs(0, 0, 0)
    FZ = 300
    S.setup.append(f"forceload add {X - 4} {Z + FZ - 4} {X + 12} {Z + FZ + 6}")
    S.cmd(f"fill {X - 2} {Y - 1} {Z + FZ - 2} {X + 10} {Y - 1} {Z + FZ + 4} stone", tick=12)
    plain = S.summon("zombie", 0.5, 0, FZ + 0.5, NOAI.replace(P + ",", "") + ",Invulnerable:1b", tick=14)
    pers = S.summon("zombie", 2.5, 0, FZ + 0.5, NOAI + ",Invulnerable:1b", tick=14)
    named_nbt = S.summon("zombie", 4.5, 0, FZ + 0.5, NOAI.replace(P + ",", "") + ",Invulnerable:1b,CustomName:'\"Joe\"'", tick=14)
    tagged = S.summon("zombie", 6.5, 0, FZ + 0.5, NOAI.replace(P + ",", "") + ",Invulnerable:1b", tick=14)
    sheep = S.summon("sheep", 6.5, 0, FZ + 2.5, NOAI.replace(P + ",", "") + ",Invulnerable:1b", tick=14)
    cow = S.summon("cow", 8.5, 0, FZ + 0.5, NOAI.replace(P + ",", "") + ",Invulnerable:1b", tick=14)
    give(S, bot, "hotbar.0", "name_tag[custom_name='\"Tagged\"']")
    give(S, bot, "hotbar.1", "name_tag[custom_name='\"Wool\"']")
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Ik} ~6.5 ~ ~%.1f" % (FZ - 1.5), tick=4)
    plan(S, bot, [(30, "hot", 0), (32, "poke", tagged), (34, "hot", 1), (36, "poke", sheep)])
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Ik} ~0.5 ~ ~0.5", tick=40)
    for k, z in enumerate((plain, pers, named_nbt, tagged, sheep, cow)):
        pr = probe(S, k, x=-6.5, z=8.5)
        store(S, pr, 66, f"if entity {U(z)}", how="success")
    S.record(tagged, "CustomName", "PersistenceRequired", mode="final")
    S.record(sheep, "CustomName", "PersistenceRequired", mode="final")


def itms05_map_content(S):
    """ITMS-05 (map content): the world around the arena is replaced by a flat stone floor over the whole 128x128 window of a scale 0 map
    (the arena floats at Y 199, so no natural terrain is mapped: D3 does not apply) with patches of map colour blocks (wool, sand,
    grass, snow, ores, wood, terracotta, magma, nether blocks, ice), water of depth 1, 2, 5 and 12 over stone (depth shading), a
    staircase of stone columns of height 1..4 (height shading against the north neighbour) and a lava patch. A bot uses an empty map
    (it becomes a filled map centred on the bot) and walks 3 blocks; every `map_item_data` packet (scale, lock, decorations with the
    player marker, patch rectangle, md5 of all colour bytes and the first runs) and the map item slot are compared per tick, then the
    block under a patch changes (red wool becomes lime wool, a stone column is added) and the map item data follows."""
    S.rules(random_tick_speed=0, **RULES)   # a random tick freezing one of the water pools changed a map pixel at a random tick on Pumpkin (flaky one pixel patch)
    S.extent = (-80, -80, 64, 64)
    S.fill(-80, -1, -80, 63, -1, 63, "stone")
    a = S.bot("Mp", 0.5, 0, 0.5, yaw=0)
    row = ("lime_wool", "red_wool", "sand", "grass_block", "snow_block", "gold_block", "diamond_block", "netherrack", "deepslate",
           "oak_planks", "terracotta", "cyan_terracotta", "magma_block", "ice", "packed_ice", "emerald_block", "lapis_block",
           "birch_planks", "crimson_planks", "warped_planks", "podzol", "mycelium", "clay", "black_wool", "white_concrete")
    for i, b in enumerate(row):
        x = -66 + (i % 12) * 5
        z = -66 + (i // 12) * 5
        S.fill(x, -1, z, x + 3, -1, z + 3, b)
    for i, depth in enumerate((1, 2, 5, 12)):
        x = -66 + i * 7
        S.fill(x, -1 - depth, 20, x + 4, -1 - depth, 24, "stone")
        S.fill(x, -depth, 20, x + 4, -1, 24, "water")
    for i in range(4):
        S.fill(-30 + 3 * i, 0, 20, -28 + 3 * i, i, 24, "stone")
    S.fill(0, -2, 30, 6, -2, 36, "stone")
    S.fill(0, -1, 30, 6, -1, 36, "lava")
    give(S, a, "hotbar.0", "map", tick=1)
    S.at(3, lambda T: T.bot(a).use_item())

    def walk(T):
        k = T.tick - 5
        X, Y, Z = S.abs(0.5 + 1.0 * k, 0, 0.5)
        T.bot(a).move(x=X, y=Y, z=Z, on_ground=True)
    S.every(6, 8, walk)
    # a map used on a banner marks it on the map (a named red banner and a plain blue one), used again it is removed
    S.block(5, 0, 3, 'red_banner[rotation=4]{CustomName:\'"Home"\'}')
    S.block(1, 0, 5, "blue_banner[rotation=0]")
    for t, (bx, bz) in ((11, (5, 3)), (12, (1, 5)), (22, (5, 3))):
        BX, BY, BZ = S.abs(bx, 0, bz)
        S.at(t, lambda T, BX=BX, BY=BY, BZ=BZ: (T.bot(a).look_at(BX + 0.5, BY + 0.5, BZ + 0.5), T.bot(a).use_item_on(BX, BY, BZ, 1)))
    S.cmd("setblock %d %d %d lime_wool" % S.abs(-65, -1, -65), tick=14)
    S.cmd("fill %d %d %d %d %d %d diamond_block" % (S.abs(-40, 0, 20) + S.abs(-38, 3, 24)), tick=16)
    S.record(a, "Inventory", mode="final")
    S.watch(a, None, "slot.36", events=("map_item_data",))


def itms06_dye_wax_trace(S):
    """ITMS-06. Dye on a sign (dyed text colour), glow ink sac (glowing text), honeycomb on a sign and on copper (waxed
    states), an axe scraping wax from copper and dye on a sheep and a wolf (colour NBT): block states, slots and packets per
    tick; entity NBT at the end."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Id", 0.5, 0, 0.5, yaw=0)
    S.block(-3, 0, 3, "oak_sign[rotation=8]")
    S.block(-1, 0, 3, "copper_block")
    S.block(1, 0, 3, "oak_sign[rotation=8]")
    sheep = S.summon("sheep", 3.5, 0, 2.5, NOAI + ",Color:0b")
    for i, it in enumerate(("red_dye", "glow_ink_sac", "honeycomb", "diamond_axe", "blue_dye")):
        give(S, bot, f"hotbar.{i}", it, tick=1)
    plan(S, bot, [(3, "hot", 0), (4, "on", (-3, 0, 3), 1), (6, "hot", 1), (7, "on", (-3, 0, 3), 1), (9, "hot", 2), (10, "on", (1, 0, 3), 1),
                  (12, "on", (-1, 0, 3), 1), (14, "hot", 3), (15, "on", (-1, 0, 3), 1), (17, "hot", 4), (18, "poke", sheep)])
    S.record(sheep, "Color", mode="final")
    trace(S, bot, blocks=[(-3, 0, 3), (-1, 0, 3), (1, 0, 3)])
    p = [probe(S, i, x=-6.5, z=8.5) for i in range(2)]
    SX, SY, SZ = S.abs(-3, 0, 3)
    store(S, p[0], 24, f"run data get block {SX} {SY} {SZ} front_text.has_glowing_text", how="result")
    S.cmd("data modify entity %s CustomName set from block %d %d %d front_text.color" % (U(p[1]), SX, SY, SZ), tick=24)
    S.record(p[1], "CustomName", mode="final")


def itms08_horns_and_discs(S):
    """ITMS-08. A goat horn used by the bot (instrument sound, 140-tick use cooldown packet and the second use refused), a
    music disc inserted into a jukebox (`level_event` 1010 with the disc id, block state has_record), ejected by an empty
    hand, and a comparator reading the jukebox (powered state of a lamp). Packets and states per tick."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Ih", 0.5, 0, 0.5, yaw=0)
    S.block(3, 0, 3, "jukebox")
    S.block(3, 0, 4, "comparator[facing=south]")
    S.block(3, 0, 5, "redstone_lamp")
    give(S, bot, "hotbar.0", "goat_horn[instrument=\"minecraft:ponder_goat_horn\"]")
    give(S, bot, "hotbar.1", "music_disc_cat")
    plan(S, bot, [(3, "hot", 0), (4, "use"), (6, "use"), (10, "hot", 1), (11, "on", (3, 0, 3), 1), (60, "hot", 8), (61, "on", (3, 0, 3), 1)])
    trace(S, bot, blocks=[(3, 0, 3), (3, 0, 4), (3, 0, 5)], events=EV + ("cooldown",),
          ignore=("dist", "speed", "count"),   # jukebox note particle: random colour/offset draws
          event_known=('"event": 2001', "D46: block-break level events of neighbouring scenarios: vanilla sends them to players within 64 blocks, Pumpkin's chunk broadcast reaches the whole view distance (performance/view distance deviation)"))


def itms10_armor_equip(S):
    """ITMS-10. Equipping by use (helmet, chestplate, elytra, carved pumpkin, skull), swapping with an equipped piece (the old
    piece goes to the hand), a dispenser equipping armor onto a zombie, a shift-click quick move and armor attribute
    modifiers per slot (armor, toughness, knockback resistance as update_attributes). Slots and attributes per tick."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Ia", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 3.5, 0, 3.5, NOAI)
    S.block(5, 0, 3, "dispenser[facing=west]{Items:[{Slot:0b,id:\"minecraft:diamond_helmet\",count:1}]}")
    for i, it in enumerate(("iron_helmet", "netherite_chestplate", "elytra", "carved_pumpkin", "diamond_helmet", "skeleton_skull")):
        give(S, bot, f"hotbar.{i}", it)
    plan(S, bot, [(3, "hot", 0), (4, "use"), (6, "hot", 1), (7, "use"), (9, "hot", 2), (10, "use"), (12, "hot", 3), (13, "use"),
                  (15, "hot", 4), (16, "use"), (18, "hot", 5), (19, "use")])
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~5 ~-1 ~3 redstone_block", tick=22)
    trace(S, bot, extra=("attributes",), events=EV + ("update_attributes", "set_equipment"),
          event_known=("item.goat_horn.sound", "D46: goat horn of another scenario's bot (itms08, volume 16): vanilla sends it to players within 16 * 16 blocks, Pumpkin's chunk broadcast reaches further (performance/view distance deviation)"))
    S.watch(bot, z, "equipment.head", "equipment.chest", mode="tick")


def itms12_components_use(S):
    """ITMS-12. Component behaviours: a `consumable` item with `use_remainder` (stew leaves a bowl), `use_cooldown` (ender
    pearl cooldown packet and a refused second throw), food with and without `always_edible`, `equippable` custom item,
    `damage_resistant` item entity in lava (survives), `death_protection` totem, a `custom_data`/stack-size 16 stacking
    (merge on pickup): slots per tick and packets."""
    S.rules(**RULES)
    floor_(S)
    bot = S.bot("Ic", 0.5, 0, 0.5, yaw=0, pitch=-30)
    S.block(5, 0, 6, "lava")
    S.summon("item", 5.5, 1.5, 6.5, 'Item:{id:"minecraft:diamond",count:1,components:{"minecraft:damage_resistant":{types:"#minecraft:is_fire"}}},PickupDelay:32767s,Motion:[0.0d,0.0d,0.0d]')
    S.summon("item", 7.5, 1.5, 6.5, 'Item:{id:"minecraft:diamond",count:1},PickupDelay:32767s,Motion:[0.0d,0.0d,0.0d]')
    for i, it in enumerate(("mushroom_stew", "ender_pearl 4", "bread", "golden_apple",
                            "stick[equippable={slot:\"head\"},max_stack_size=16] 16",
                            "stone[consumable={consume_seconds:0.5,animation:\"eat\"},use_remainder={id:\"minecraft:bowl\"}] 2")):
        give(S, bot, f"hotbar.{i}", it)
    S.cmd("damage {bot:Ic} 6 minecraft:generic", tick=2)
    plan(S, bot, [(3, "hot", 0), (4, "use"), (40, "hot", 1), (41, "use"), (43, "use"), (46, "hot", 2), (47, "use"), (80, "hot", 3), (81, "use"),
                  (115, "hot", 4), (116, "use"), (118, "hot", 5), (119, "use")])
    S.at(60, lambda T: T.bot(bot).release_use())
    trace(S, bot, events=("cooldown", "sound", "entity_event", "take_item_entity", "add_entity"), extra=("health", "food", "saturation"),
          known="D58: the bot decoder keeps the rest of the packet as `_raw` after a component it cannot decode (equippable): Pumpkin syncs the slot inside a "
                "wider container packet than vanilla's single slot packet, so the raw tails differ",
          event_known=("add_entity {", "D1: the thrown pearl's inaccuracy is a random draw (motion differs in the last digits) and a falling block of another scenario is "
                       "tracked by vanilla's 128-block range only (performance/view distance deviation)"))
    S.watch(bot, "item#1", "present", mode="final")
    S.watch(bot, "item#2", "present", mode="final")


SCENARIOS = [
    ("effx01_instant_effects", effx01_instant_effects, 70),
    ("effx03_attribute_effects", effx03_attribute_effects, 140),
    ("effx04_sensory_effects", effx04_sensory_effects, 80),
    ("effx05_beacon_level4", effx05_beacon_level4, 175),
    ("effx05_beacon_range_and_amp", effx05_beacon_range_and_amp, 175),
    ("effx05_beam_blockers", effx05_beam_blockers, 175),
    ("effx06_potions", effx06_potions, 50),
    ("ench04_arrow_enchants", ench04_arrow_enchants, 50),
    ("ench04_crossbow_bow_ammo", ench04_crossbow_bow_ammo, 45),
    ("ench10_damage_protection", ench10_damage_protection, 40),
    ("ench10_post_attack_and_drops", ench10_post_attack_and_drops, 90),
    ("blks02f_sculk_sensor_events", blks02f_sculk_sensor_events, 260),
    ("blks02g_sculk_damage_diag", blks02g_sculk_damage_diag, 60),
    ("blks02h_sculk_wool_dampening", blks02h_sculk_wool_dampening, 110),
    ("blks06_cauldron_composter_campfire_lectern", blks06_cauldron_composter_campfire_lectern, 45),
    ("blks07_sign_bed_pot", blks07_sign_bed_pot, 80),
    ("blks09_pointed_dripstone_fall", blks09_pointed_dripstone_fall, 45),
    ("blks11_plant_survival", blks11_plant_survival, 100),
    ("blks12_wood_and_bookshelf", blks12_wood_and_bookshelf, 50),
    ("blks13_concrete_powder", blks13_concrete_powder, 30),
    ("blks18_portal_frame_and_light", blks18_portal_frame_and_light, 45),
    ("blks19_golems_and_carving", blks19_golems_and_carving, 30),
    ("blks20_break_and_drops", blks20_break_and_drops, 120),
    ("itms02_buckets_and_bottles", itms02_buckets_and_bottles, 35),
    ("itms02_fish_buckets_and_milking", itms02_fish_buckets_and_milking, 20),
    ("itms03_tools_trace", itms03_tools_trace, 30),
    ("itms05_books_and_nametag", itms05_books_and_nametag, 24),
    ("itms05_nametag_despawn", itms05_nametag_despawn, 70),
    ("itms05_map_content", itms05_map_content, 30),
    ("itms06_dye_wax_trace", itms06_dye_wax_trace, 28),
    ("itms08_horns_and_discs", itms08_horns_and_discs, 70),
    ("itms10_armor_equip", itms10_armor_equip, 30),
    ("itms12_components_use", itms12_components_use, 130),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
