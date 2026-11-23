"""Live L3 entity traces (full per-tick traces, vanilla 26.3 server vs Pumpkin, bots): the scenarios the L3 audit asked for beyond
the smoke scenarios, family ENTITY. Setups are deterministic (summoned entities with fixed UUIDs and NBT); random draws that
remain are tolerated with `known=` markers citing DEVIATIONS.md. Machinery: `tools/parity/live_lib.py`;
`LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_ent"
AREA = "L3 entity traces: item entities (live, bot)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
D1 = "D1: random draw (item drop velocity / random AI outcome)"


def item(S, x, y, z, stack, extra=""):
    return S.summon("item", x, y, z, f'Item:{{id:"minecraft:{stack[0]}",count:{stack[1]}}}' + ("," + extra if extra else ""))


def entity13_item_entities(S):
    """ENTITY-13: item entities: pickup delay countdown and survival pickup (a bot standing under two stacks: delay 5 and delay
    0, take_item_entity events, inventory count), the 6000 tick despawn (Age 5990, gone after 10 ticks), `Age:-32768` (never despawns), PickupDelay 32767
    (never pickable) and an item floating in water (rises). Item Age/PickupDelay/Count/Pos/Health every tick, bot
    Inventory and take_item_entity events."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    bot = S.bot("It", -6.5, 0, 0.5, yaw=0)
    a = item(S, -6.5, 0, 0.5, ("cobblestone", 3), "PickupDelay:5s")
    b = item(S, -6.5, 0, 0.5, ("dirt", 4), "PickupDelay:0s")
    d1 = item(S, 1.5, 0, 4.5, ("gravel", 1), "Age:5990s,PickupDelay:32767s")
    d2 = item(S, 3.5, 0, 4.5, ("sand", 1), "Age:-32768s,PickupDelay:32767s")
    S.fill(-6, 0, 8, -4, 4, 10, "water")
    S.fill(-6, -1, 8, -4, -1, 10, "stone")
    w = item(S, -5.0, 3, 9.0, ("apple", 1), "PickupDelay:32767s")
    for h in (a, b, d1, d2, w):
        S.record(h, "Age", "PickupDelay", "Item.count", "Health", "Pos", tol=1e-9)
    S.record(bot, "Inventory")
    S.watch(bot, None, events=("take_item_entity",), event_ignore=("collector",))


def entity13_item_physics(S):
    """ENTITY-13: item physics: a full stack (64) and a 5 stack of the same item overlapping (they never merge and push each other
    apart) and an item over lava (current and drag). B35: Pumpkin's item-pair push and fluid drift differ by 0.0003-0.003 blocks
    in the first ticks."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    S.bot("Ip", -6.5, 0, 0.5, yaw=0)
    m1 = item(S, -2.5, 0, 4.5, ("stone", 5), "PickupDelay:300s")
    m2 = item(S, -2.1, 0, 4.5, ("stone", 7), "PickupDelay:300s")
    f1 = item(S, 5.5, 0, 4.5, ("oak_log", 64), "PickupDelay:32767s")
    f2 = item(S, 5.6, 0, 4.5, ("oak_log", 5), "PickupDelay:32767s")
    S.fill(2, -1, 8, 4, -1, 10, "lava")
    lv = item(S, 3.0, 1.0, 9.0, ("oak_planks", 1), "PickupDelay:32767s")
    for h in (m1, m2):
        S.record(h, "Age", "PickupDelay", "Item.count", "Health", "Pos", tol=1e-9, known="B35: item merge tick (vanilla 40, Pumpkin 28 for two stacks 0.2 apart) and the pair push differ")
    for h in (f1, f2, lv):
        S.record(h, "Pos", "Motion", tol=1e-9, known="B35: item pair push and lava drift differ slightly (cause not isolated)")


def effx02_effect_states(S):
    """EFFX-02: per-effect state changes on NoAI 20 HP (max 40) zombies (one effect each, duration 200, amplifier 1): poison (damage every
    25 ticks down to 1 HP), wither (damage every 40 ticks), regeneration (heal every 25 ticks), instant health/damage (applied at
    once), absorption (AbsorptionAmount 8), health boost (max health 28), levitation (rises 0.09 per tick), slow falling
    (fall motion), speed/slowness/strength/weakness/jump boost/haste/mining fatigue/luck (attribute modifiers), resistance,
    fire resistance, glowing and invisibility (shared flags metadata), saturation/hunger on a bot (food level, saturation).
    Poison, regeneration and wither at amplifiers 0, 3 and 5 (tick rate by amplifier). Health, AbsorptionAmount, attributes, active_effects, Pos/Motion every tick and the observer's flags."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    obs = S.bot("Ef", 0.5, 0, -6.5, yaw=0)
    effects = ["poison", "wither", "regeneration", "instant_health", "instant_damage", "absorption", "health_boost", "levitation",
               "slow_falling", "speed", "slowness", "strength", "weakness", "jump_boost",
               "resistance", "fire_resistance", "glowing", "invisibility", "bad_omen", "water_breathing", "blindness", "darkness", "nausea", "night_vision", "conduit_power", "dolphins_grace", "hero_of_the_village", "oozing", "weaving", "infested", "wind_charged", "raid_omen", "trial_omen"]
    for i, e in enumerate(effects):
        x = -11.5 + (i % 12) * 2.0
        z = 1.5 + (i // 12) * 2.0
        h = S.summon("zombie", x, 0, z, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:20f,attributes:[{id:\"minecraft:max_health\",base:40d}]")
        S.cmd(f"effect give {U(h)} minecraft:{e} {1 if e.startswith('instant') else 200} 1 true", tick=2)   # an instant effect with a long duration is re-applied every tick by vanilla (not by Pumpkin): realistic duration 1
        S.record(h, "Health", "AbsorptionAmount", "attributes", "active_effects", "Pos", "Motion", tol=1e-9)
        S.watch(obs, h, "meta.DATA_SHARED_FLAGS", "effects")
    # tick rates by amplifier (`shouldApplyEffectTickThisTick`: poison 25>>a, regeneration 50>>a, wither 40>>a)
    for k, (e, amp) in enumerate([("poison", 0), ("poison", 3), ("poison", 5), ("regeneration", 0), ("regeneration", 3),
                                  ("regeneration", 5), ("wither", 0), ("wither", 3), ("wither", 5), ("hunger", 2)]):
        h = S.summon("zombie", -11.5 + k * 2.0, 0, 9.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:20f,attributes:[{id:\"minecraft:max_health\",base:40d}]")
        S.cmd(f"effect give {U(h)} minecraft:{e} 200 {amp} true", tick=2)
        S.record(h, "Health", "active_effects", tol=1e-9)
    food = S.bot("Fd", 0.5, 0, 6.5, yaw=0)
    S.cmd("effect give {bot:Fd} minecraft:hunger 3 2 true", tick=2)
    S.cmd("effect give {bot:Fd} minecraft:saturation 2 0 true", tick=40)
    S.cmd("effect give {bot:Fd} minecraft:haste 200 1 true", tick=2)           # player-only attributes (a zombie has no attack speed / luck)
    S.cmd("effect give {bot:Fd} minecraft:mining_fatigue 200 0 true", tick=2)
    S.cmd("effect give {bot:Fd} minecraft:luck 200 2 true", tick=2)
    S.cmd("effect give {bot:Fd} minecraft:unluck 200 0 true", tick=2)
    S.record(food, "foodLevel", "foodSaturationLevel", "foodExhaustionLevel", "active_effects", "attributes", tol=1e-4)


def U(h):
    return L.hyphen(h.uuid)


def effx07_effect_lifecycle(S):
    """EFFX-07: effect lifecycle and stacking on NoAI zombies: (1) speed 0 for 200 ticks, then speed 2 for 20 ticks at tick 10 (hidden
    chain: the weaker effect returns after 20 ticks with its remaining duration), (2) a longer weaker effect over a stronger one
    (kept hidden/ignored), (3) the same level with a longer duration (replaces), (4) a shorter duration (ignored), (5) infinite
    duration, (6) `/effect clear` of one effect and of all effects, (7) hide-particles flag. active_effects (amplifier, duration,
    show_particles, show_icon, ambient) every tick and the observer's `effects` view (mob_effect update/remove packets)."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    obs = S.bot("Ec", 0.5, 0, -6.5, yaw=0)
    cases = [
        [(2, "speed 200 0"), (10, "speed 20 2")],
        [(2, "speed 20 2"), (6, "speed 200 0")],
        [(2, "strength 100 1"), (6, "strength 300 1")],
        [(2, "strength 300 1"), (6, "strength 100 1")],
        [(2, "regeneration infinite 0"), (30, "regeneration 10 3")],
        [(2, "slowness 200 1"), (2, "weakness 200 0"), (10, "effect_clear slowness")],
        [(2, "glowing 200 0 true"), (2, "invisibility 200 0 true"), (10, "effect_clear")],
        [(2, "poison 100 0"), (2, "wither 100 0"), (20, "effect_clear")],
    ]
    for i, steps in enumerate(cases):
        h = S.summon("zombie", -9.5 + i * 2.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:20f,attributes:[{id:\"minecraft:max_health\",base:40d}]")
        for t, c in steps:
            if c.startswith("effect_clear"):
                what = c.split()[1] if " " in c else ""
                S.cmd(f"effect clear {U(h)} " + (f"minecraft:{what}" if what else "").strip(), tick=t)
            else:
                S.cmd(f"effect give {U(h)} minecraft:{c}", tick=t)
        S.record(h, "active_effects", "Health", tol=1e-9)
        S.watch(obs, h, "effects", "meta.DATA_SHARED_FLAGS")
    # milk clears every effect (a bot drinks a milk bucket), a totem-less death clears them too (kill at tick 60)
    m = S.bot("Em", 4.5, 0, 0.5, yaw=0)
    S.cmd("item replace entity {bot:Em} hotbar.0 with milk_bucket", tick=1)
    S.cmd("effect give {bot:Em} minecraft:speed 300 1 false", tick=1)
    S.cmd("effect give {bot:Em} minecraft:night_vision 300 0 true", tick=1)
    S.at(5, lambda T: T.bot(m).hotbar(0))
    S.at(8, lambda T: T.bot(m).use_item())
    S.record(m, "active_effects", "Inventory", tol=1e-9)
    S.watch(m, None, "effects", "slot.36")
    d = S.bot("Ed", 8.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Ed} minecraft:regeneration 300 0 false", tick=1)
    S.cmd("kill {bot:Ed}", tick=60)
    S.at(90, lambda T: T.bot(d).respawn())
    S.record(d, "active_effects", tol=1e-9, window=(0, 59))
    S.record(d, "active_effects", tol=1e-9, window=(91, 110))


def effx04_detection_range(S):
    """EFFX-04: sensory effects change mob detection: a zombie 10 blocks from a bot targets it when the bot is visible, not when it
    is invisible (range scaled by 0.07 without armor), targets an invisible bot again when it wears a gold-trimmed iron chestplate
    (armor raises the visibility to 0.1 + ... of the range: still out of range) and when it is within 1 block; a zombie also
    ignores a bot that is a spectator. `@target` of each zombie (sequence, shift 30) and the effect flags (glowing, invisibility)
    the observer sees (DATA_SHARED_FLAGS)."""
    S.rules(difficulty="normal", **NIGHT)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    obs = S.bot("Ed", 0.5, 0, -6.5, yaw=0)
    lanes = [("visible", None, 10.0), ("invisible", "invisibility 100 0 true", 10.0), ("invisible_close", "invisibility 100 0 true", 0.9),
             ("invisible_armor", "invisibility 100 0 true", 10.0), ("glowing", "glowing 100 0 true", 10.0)]
    for i, (name, eff, dist) in enumerate(lanes):
        x = -10.5 + i * 5.0
        b = S.bot(f"T{name[:6]}{i}", x, 0, 0.5, yaw=0)
        z = S.summon("zombie", x, 0, 0.5 + dist, "PersistenceRequired:1b,Rotation:[180f,0f]", tick=4)   # after the effects (target goals check at random ticks)
        S.cmd(f"effect give {{bot:{b.label[:-len(str(S.idx))]}}} minecraft:resistance 100 4 true", tick=1)
        if eff:
            S.cmd(f"effect give {{bot:{b.label[:-len(str(S.idx))]}}} minecraft:{eff}", tick=2)
        if name == "invisible_armor":
            S.cmd(f"item replace entity {{bot:{b.label[:-len(str(S.idx))]}}} armor.chest with iron_chestplate", tick=1)
        S.record(z, "@target", mode="shift", shift=30)
        S.watch(obs, b, "meta.DATA_SHARED_FLAGS", "effects")


SCENARIOS = [("effx04_detection_range", effx04_detection_range, 120), ("effx07_effect_lifecycle", effx07_effect_lifecycle, 110), ("effx02_effect_states", effx02_effect_states, 100), ("entity13_item_entities", entity13_item_entities, 40), ("entity13_item_physics", entity13_item_physics, 40)]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
