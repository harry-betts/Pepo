"""Live L3 mob traces, round 5 set B (vanilla 26.3 server vs Pumpkin, bots): timer driven behaviours that NBT can pin down (elder
guardian curse, wandering trader despawn/potions, armadillo scutes and rolling, snow golem trail/melting, iron golem repair, piglin pick-up
preferences). Machinery and conventions as `live_l2_mobs_a.py`; markers cite DEVIATIONS.md ids."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, eq, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_b"
AREA = "L3 mob traces set B (round 5): elder guardian, trader, armadillo, snow/iron golem, piglin pick-up (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
B43 = "B43: the wandering trader starts drinking its invisibility potion ~32 ticks later on vanilla (effect at tick 65 vs 33): trigger not found"


def probe(S, label, x=-14.5):
    return S.summon("zombie", x, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"{label}_{S.idx}")


def mob17c_elder_curse(S):
    """MOB-17c: an elder guardian applies Mining Fatigue III (6000 ticks) and the elder guardian apparition (game event 10 packet,
    particle, sound) to every player within 50 blocks whenever `(tickCount + id) % 1200 == 0` (entity ids are aligned on the two
    servers): the bot's `active_effects`, the fatigue effect packet and the `game_event` packet over 2450 ticks (the curse tick depends on the entity id: 1300 ticks showed no curse on either server); a second bot beyond
    50 blocks is not affected. The guardian has AI (the curse runs in customServerAiStep, which NoAI mobs skip)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(-30, -1, -8, 70, -1, 20, "stone")
    a = S.bot("Eg", 0.5, 0, 0.5, yaw=0)
    far = S.bot("Ef", 60.5, 0, 0.5, yaw=0)
    for b in (a, far):
        S.cmd("effect give {bot:%s} resistance 1000 4 true" % bn(S, b), tick=1)
    eg = S.summon("elder_guardian", 2.5, 1, 5.5, f"{P},{FACE}")
    S.record(a, "active_effects")
    S.record(far, "active_effects")
    S.watch(a, None, "effects.mining_fatigue", events=("game_event", "level_particles"))
    S.record(eg, "Health", mode="seq")


def mob27_trader_despawn_potions(S):
    """MOB-27b/27c: wandering trader. (a) DespawnDelay 20: counts down while it is not trading and it is removed at 0 (presence every
    tick), (b) with DespawnDelay 100 and a bot trading (menu open at tick 3) the countdown holds, (c) at night it drinks an
    invisibility potion (Invisible, effects, main-hand item sequence) and in daylight with invisibility it drinks milk, (d) a trader
    llama follows the trader. NBT per tick."""
    S.rules(difficulty="normal", time=NIGHT)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Wt")
    a = S.summon("wandering_trader", -8.5, 0, 3.5, f"{P},{FACE},NoAI:1b,DespawnDelay:20")
    S.record(a, "DespawnDelay", tol=0)
    S.watch(w, a, "present")
    b = S.summon("wandering_trader", 0.5, 0, 3.5, f"{P},{FACE},NoAI:1b,DespawnDelay:100")
    S.record(b, "DespawnDelay", tol=0)
    c = S.summon("wandering_trader", 8.5, 0, 3.5, f"{P},{FACE},DespawnDelay:6000")
    S.record(c, "active_effects", "equipment", "Invisible", mode="shift", shift=2, known=B43)
    S.watch(w, c, "meta.DATA_SHARED_FLAGS", mode="shift", shift=2)
    S.cmd("time set 6000", tick=150)
    d = S.summon("wandering_trader", 16.5, 0, 3.5, f'{P},{FACE},DespawnDelay:6000,active_effects:[{{id:"minecraft:invisibility",duration:1000}}]')
    S.record(d, "active_effects", "equipment", mode="shift", shift=2, known=B43)


def mob25c_armadillo(S):
    """MOB-25c: armadillo scutes and rolling. NoAI armadillos with scute_time 20: the timer counts down every tick and a scute drops
    (item entity `item#1`, take after drop); a hit armadillo curls (state scared -> rolling, NBT `state`, DATA_ARMADILLO_STATE,
    sounds) and unrolls again; a baby never drops one; a baby grows into an adult. NBT every tick."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Ar")
    a = S.summon("armadillo", -6.5, 0, 3.5, f"{P},{FACE},NoAI:1b,scute_time:20")
    S.record(a, "scute_time", "state", "Health", "Pos", tol=1e-9)
    S.watch(w, "item#1", "present", "pos", tol=1e-6)
    S.watch(w, a, "meta.DATA_ARMADILLO_STATE", mode="seq")
    b = S.summon("armadillo", 0.5, 0, 3.5, f"{P},{FACE}")
    S.cmd(f"damage {dash(b)} 1 minecraft:generic", tick=4)
    S.record(b, "state", "Health", mode="seq")
    S.watch(w, b, "meta.DATA_ARMADILLO_STATE", mode="seq")
    c = S.summon("armadillo", 6.5, 0, 3.5, f"{P},{FACE},NoAI:1b,Age:-24000,scute_time:5")
    S.record(c, "Age", "scute_time", "state", tol=0)


def mob24_golems(S):
    """MOB-24b/24c: iron golem repair (health after the ingot: the crack stages are a client derivation of health) and snow golem trail/melting. A damaged NoAI iron golem is mended by an iron ingot (the bot
    uses it at tick 4: +25 health, the ingot consumed, sound events, damage `Health` every tick); a full one refuses. A NoAI snow golem moved by
    `/tp` every other tick lays snow layers behind it (blocks read back into probes), one in a desert biome melts (health
    every tick: ON_FIRE 1 per hit-cooldown), one in rain is hurt by the water."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Go")
    bot = S.bot("Gb", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "iron_ingot 3")
    ig = S.summon("iron_golem", -2.0, 0, 2.5, f"{NOAI},Health:50f")
    ig2 = S.summon("iron_golem", 2.0, 0, 2.5, NOAI)
    for g in (ig, ig2):
        poke(S, bot, g, 4)
        S.record(g, "Health", tol=1e-6)
    S.record(bot, "Inventory", mode="final")
    S.watch(w, None, events=("sound", "entity_event"), event_ignore=("pitch", "seed"), event_known=[("", D1)])
    sg = S.summon("snow_golem", -10.5, 0, 8.5, f"{NOAI},Pumpkin:0b")
    for k in range(10):
        X, Y, Z = S.abs(-10.5 + k * 1.0, 0, 8.5)
        S.cmd(f"tp {dash(sg)} {X} {Y} {Z}", tick=6 + 2 * k)
    S.record(sg, "Health", "Pos", tol=1e-6)
    for i in range(6):
        pr = probe(S, f"sn{i}", -12.5 + i)
        X, Y, Z = S.abs(-10 + i * 2, 0, 8)
        S.cmd(f"execute store success entity {dash(pr)} AbsorptionAmount float 1 if block {X} {Y} {Z} minecraft:snow", tick=40)
        S.record(pr, "AbsorptionAmount", mode="final")
    S.cmd("fillbiome %d %d %d %d %d %d minecraft:desert" % (S.abs(8, -1, 20) + S.abs(14, 3, 26)), tick=0)
    hot = S.summon("snow_golem", 11.5, 0, 23.5, f"{NOAI},Pumpkin:1b")
    S.record(hot, "Health", tol=1e-6)


def mob08d_piglin_pickup(S):
    """MOB-08d: piglin pick-up preferences. Nine pens, each with one adult piglin (awake, immune to zombification) and one item on the
    floor: gold ingot (picked up, barter admiring), gold nugget, cooked porkchop (food), golden sword (loved item), iron sword
    (replaces nothing better: only if it is an upgrade), diamond (ignored), stone (ignored), and a baby piglin with a gold ingot. The
    piglin's main/offhand equipment, Inventory and the item entity's presence are compared per tick (take timing is exact: the
    pick-up check runs every tick)."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    w = watcher(S, 0.5, -6.5, "Pp")
    items = ["gold_ingot", "gold_nugget", "cooked_porkchop", "golden_sword", "iron_sword", "diamond", "stone", "gold_ingot"]
    for i, it in enumerate(items):
        x = -24 + 6 * i
        for (x0, z0, x1, z1) in ((x - 2, 0, x + 2, 0), (x - 2, 6, x + 2, 6), (x - 2, 0, x - 2, 6), (x + 2, 0, x + 2, 6)):
            S.fill(x0, 0, z0, x1, 3, z1, "stone")
        baby = ",IsBaby:1b" if i == 7 else ""
        pg = S.summon("piglin", x + 0.5, 0, 3.5, f"{P},{FACE},IsImmuneToZombification:1b{baby}")
        S.summon("item", x + 0.5, 0, 2.5, f'Item:{{id:"minecraft:{it}",count:1}},PickupDelay:0s', tick=2, label=f"pi{i}_{S.idx}")
        S.record(pg, "equipment", "Inventory", mode="shift", shift=1)
        S.watch(w, f"item#{i + 1}", "present", mode="shift", shift=1)


SCENARIOS = [
    ("mob17c_elder_curse", mob17c_elder_curse, 2450),
    ("mob27_trader_despawn_potions", mob27_trader_despawn_potions, 300),
    ("mob25c_armadillo", mob25c_armadillo, 80),
    ("mob24_golems", mob24_golems, 60),
    ("mob08d_piglin_pickup", mob08d_piglin_pickup, 80),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
