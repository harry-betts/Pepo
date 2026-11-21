"""Live L1 extra headline scenarios, set 2 (vanilla vs Pumpkin, bot): bundle vs beehive-with-bees (ITMS-13f), kelp item
placement (BLOCK-06p), scheduled fluid tick across a chunk unload (BLOCK-04j, best effort), random zombie equipment
rates (MOB-29a/29b, statistical), brain memory expiry (MOB-30b). Same DSL as live_l1_extra.py (`tools/parity/live_lib.py`,
METHODS.md "Writing a live scenario"); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`.

Written without being run: the coordinator debugs. Unverified guesses: the item component name `bees` for `item replace`
(if vanilla reports an error the pick_block variant `itms13f_bundle_beehive_pick` covers the same rule), `data.n` on a
marker, and `forceload remove` really unloading the chunk (BLOCK-04j)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402

NAME = "live_l1_extra2"
AREA = "L1 extra live headline scenarios 2: bundle+beehive, kelp item, tick across unload, zombie equipment, memory expiry"

P = "PersistenceRequired:1b"


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def _dash(h):
    u = h.uuid
    return f"{u[0:8]}-{u[8:12]}-{u[12:16]}-{u[16:20]}-{u[20:32]}"


def floor(S, x0=-8, z0=-8, x1=8, z1=8):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def _bundle_clicks(S, bot):
    """apple (slot 38) then beehive (slot 37) clicked onto the bundle (slot 36) with the cursor, then the cursor put back."""
    S.at(4, lambda T: T.bot(bot).container_click(38, 0, 0, 0))     # pick up the apple
    S.at(6, lambda T: T.bot(bot).container_click(36, 0, 0, 0))     # click the bundle: insert
    S.at(10, lambda T: T.bot(bot).container_click(37, 0, 0, 0))    # pick up the beehive
    S.at(12, lambda T: T.bot(bot).container_click(36, 0, 0, 0))    # click the bundle: rejected (bees)
    S.at(16, lambda T: T.bot(bot).container_click(37, 0, 0, 0))    # put the carried item back
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", mode="seq", events=("sound",), event_ignore=("pitch", "seed"), known="B7: KI live_l1_extra2: Pumpkin syncs the beehive `bees` item component with the full entity_data (id string) where vanilla sends an empty entity_data (wire bytes differ); insertion behaviour is equal")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", mode="final", known="B7: KI live_l1_extra2: Pumpkin syncs the beehive `bees` item component with the full entity_data (id string) where vanilla sends an empty entity_data (wire bytes differ); insertion behaviour is equal")
    S.record(bot, "Inventory", mode="final")


def itms13f_bundle_beehive(S):
    """ITMS-13f: a bundle (hotbar 0), a beehive item holding a bee (hotbar 1, `bees` component) and an apple (hotbar 2):
    the apple fits into the bundle, the beehive with bees is rejected (`BundleContents` refuses items with the bees
    component). Slots 36..38, the final Inventory and the bundle insert / insert-fail sound events are compared."""
    S.rules(difficulty="peaceful", time=6000)
    floor(S)
    bot = S.bot("Bh", 0.5, 0, 0.5, yaw=0)
    n = _name(S, bot)
    S.cmd(f"item replace entity {{bot:{n}}} hotbar.0 with bundle 1", tick=1)
    S.cmd(f"item replace entity {{bot:{n}}} hotbar.1 with beehive[bees=[{{entity_data:{{id:\"minecraft:bee\"}},"
          "ticks_in_hive:0,min_ticks_in_hive:600}]] 1", tick=1)
    S.cmd(f"item replace entity {{bot:{n}}} hotbar.2 with apple 3", tick=1)
    _bundle_clicks(S, bot)


def itms13f_bundle_beehive_pick(S):
    """ITMS-13f (variant): the beehive item with bees comes from picking a placed beehive block entity holding a bee with
    `pick_item_from_block(include_data)` (creative bot), so it does not depend on the item component syntax of
    `/item replace`. The pick lands in the selected hotbar slot 0, so the bundle is given to hotbar 1 and the click
    sequence uses the slots accordingly: apple (38) into the bundle (37), then the hive (36) rejected."""
    S.rules(difficulty="peaceful", time=6000)
    floor(S)
    bot = S.bot("Bp", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    n = _name(S, bot)
    S.block(1, 0, 3, 'beehive[facing=north]{bees:[{entity_data:{id:"minecraft:bee"},ticks_in_hive:0,'
                     'min_ticks_in_hive:600}]}')
    X, Y, Z = S.abs(1, 0, 3)
    S.at(2, lambda T: T.bot(bot).pick_block(X, Y, Z, True))
    S.cmd(f"item replace entity {{bot:{n}}} hotbar.1 with bundle 1", tick=4)
    S.cmd(f"item replace entity {{bot:{n}}} hotbar.2 with apple 3", tick=4)
    S.at(8, lambda T: T.bot(bot).container_click(38, 0, 0, 0))
    S.at(10, lambda T: T.bot(bot).container_click(37, 0, 0, 0))
    S.at(14, lambda T: T.bot(bot).container_click(36, 0, 0, 0))
    S.at(16, lambda T: T.bot(bot).container_click(37, 0, 0, 0))
    S.at(20, lambda T: T.bot(bot).container_click(36, 0, 0, 0))
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", mode="seq", events=("sound",), event_ignore=("pitch", "seed"), known="B7: KI live_l1_extra2: Pumpkin syncs the beehive `bees` item component with the full entity_data (id string) where vanilla sends an empty entity_data (wire bytes differ); insertion behaviour is equal")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", mode="final", known="B7: KI live_l1_extra2: Pumpkin syncs the beehive `bees` item component with the full entity_data (id string) where vanilla sends an empty entity_data (wire bytes differ); insertion behaviour is equal")
    S.record(bot, "Inventory", mode="final")


def block06p_kelp_place_item(S):
    """BLOCK-06p: a survival bot standing in a glass pool places a kelp item on five bed blocks (sand, gravel, sand,
    magma block, sand) from above. Kelp gets a random age (0..24) in `getStateForPlacement`, so the block state ids differ
    and are not compared; instead marker entities store `execute if block <pos> kelp` (any age): placed on sand and gravel,
    refused on the magma block (`canAttachTo`). The bot's kelp stack in slot 36 and the marker results are compared."""
    S.rules(difficulty="peaceful", time=6000)
    floor(S)
    S.fill(-4, 0, 2, 4, 5, 8, "glass")
    S.fill(-3, 1, 3, 3, 5, 7, "water")
    beds = ["sand", "gravel", "sand", "magma_block", "sand"]
    for i, b in enumerate(beds):
        S.block(-2 + i, 0, 5, b)
    S.fill(-3, 0, 3, 3, 0, 3, "stone")      # keeps the bot from standing on the bed row
    bot = S.bot("Kp", 0.5, 2, 3.5, yaw=0)
    S.cmd("item replace entity {bot:%s} hotbar.0 with kelp 10" % _name(S, bot), tick=1)
    marks = []
    for i in range(5):
        x = -2 + i
        X, Y, Z = S.abs(x, 0, 5)
        S.at(4 + 4 * i, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5),
                                                  T.bot(bot).use_item_on(X, Y, Z, 1)))
        m = S.summon("marker", x + 0.5, 0, 6.5, "", tick=0)
        marks.append((m, x))
        S.cmd(f"execute store success entity {_dash(m)} data.n int 1 if block {X} {Y + 1} {Z} minecraft:kelp", tick=40)
        S.record(m, "data.n", mode="final")
    S.watch(bot, None, "slot.36", mode="final")
    S.record(bot, "Inventory", mode="final")


def block04j_ticks_across_unload(S):
    """BLOCK-04j (best effort): a water source is placed on a stone platform in a far chunk (x=56, outside the bots'
    view distance 2) and that chunk's force load removed in the same tick, so the 5-tick fluid tick is still pending when the
    chunk unloads. At tick 40 the force load is added again. Marker m1 (tick 20) records whether the neighbour block is
    visible as flowing water while unloaded (expected 0 on both: `execute if block` does not load chunks), marker m2
    (tick 70) whether the flow happened after reload (expected 1: the saved tick runs). If `forceload remove` does not
    unload the chunk on one side, m1 shows it."""
    S.rules(difficulty="peaceful", time=6000)
    floor(S)
    S.extent = (-32, -32, 72, 32)
    S.fill(54, -1, 6, 58, -1, 10, "stone")
    S.fill(54, 0, 6, 58, 0, 10, "air")
    wx, wy, wz = S.abs(56, 0, 8)
    nx, ny, nz = S.abs(57, 0, 8)
    bot = S.bot("Tu", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    m1 = S.summon("marker", 0.5, 0, 3.5, "", tick=0)
    m2 = S.summon("marker", 1.5, 0, 3.5, "", tick=0)
    S.cmd(f"setblock {wx} {wy} {wz} minecraft:water", tick=1)
    S.cmd(f"forceload remove {wx} {wz}", tick=1)
    S.cmd(f"execute store success entity {_dash(m1)} data.n int 1 if block {nx} {ny} {nz} minecraft:water", tick=20)
    S.cmd(f"forceload add {wx} {wz}", tick=40)
    S.cmd(f"execute store success entity {_dash(m2)} data.n int 1 if block {nx} {ny} {nz} minecraft:water", tick=70)
    S.record(m1, "data.n", mode="final")
    S.record(m2, "data.n", mode="final")
    del bot


def mob29a_spawn_equipment_rates(S):
    """MOB-29a/29b (statistical): 60 zombies are summoned with the raw `/summon zombie` command (finalizeSpawn runs: random
    equipment, baby, ...) on hard at night inside a closed glass pen, then marker entities store how many of them wear a
    helmet / a chestplate / hold a main-hand item (vanilla: armor chance 0.1 on hard, then a 0.095..0.5 chain per slot).
    Sample 60, tolerance 9 per count (about 3 sigma of Binomial(60, 0.1) is 7; the chain makes chestplates rarer), and
    the zombie total (tolerance 3: suffocation in the crowd)."""
    S.rules(difficulty="hard", time=18000)
    floor(S)
    S.fill(-4, 0, 4, 4, 3, 12, "glass")
    S.fill(-3, 0, 5, 3, 2, 11, "air")
    bot = S.bot("Ze", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    ms = {k: S.summon("marker", 0.5 + i, 0, -3.5, "", tick=0, label=f"zm_{k}_{S.idx}")
          for i, k in enumerate(("n", "head", "chest", "hand"))}
    for k in range(60):
        ax, ay, az = S.abs(0, 0, 0)
        S.cmd(f"summon zombie {ax - 2.5 + (k % 6)} {ay} {az + 6.5 + (k // 6) % 5 * 0.9}", tick=1)
    sel = "@e[type=zombie,x={x0},y={y0},z={z0},distance=..20%s]"
    for key, extra in (("n", ""), ("head", ",nbt={equipment:{head:{}}}"), ("chest", ",nbt={equipment:{chest:{}}}"),
                       ("hand", ",nbt={equipment:{mainhand:{}}}")):
        S.cmd(f"execute store result entity {_dash(ms[key])} data.n int 1 if entity " + sel % extra, tick=6)
    S.record(ms["n"], "data.n", mode="final", tol=3.0, reason="zombies lost to suffocation in the crowd")
    for key in ("head", "chest", "hand"):
        S.record(ms[key], "data.n", mode="final", tol=9.0, reason="random armor/weapon rolls (statistical)")
    del bot


def _hit(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).attack(T.eid(target))))


def mob30b_memory_expiry(S):
    """MOB-30b: a goat, an allay and a zoglin (mobs whose brain is saved) are hit once by a survival bot with resistance
    (ticks 3, 5, 7); `Brain.memories.minecraft:hurt_by_entity` (set by the hurt-by sensor, expires after 100 ticks) is
    recorded as a value sequence over 120 ticks: absent, the attacker UUID, absent again. Timing is not compared
    (`seq`), only the order. Pumpkin stores `Brain: {memories: {"minecraft:<name>": {value, ttl}}}`; the ttl itself is
    compared only as 'did it ever appear'."""
    S.rules(difficulty="normal", time=6000)
    floor(S)
    bot = S.bot("Mm", 0.5, 0, 0.5, yaw=0)
    n = _name(S, bot)
    S.cmd("effect give {bot:%s} resistance 120 4 true" % n, tick=1)
    S.cmd("item replace entity {bot:%s} hotbar.0 with diamond_sword 1" % n, tick=1)
    goat = S.summon("goat", 0.5, 0, 2.5, P)
    allay = S.summon("allay", 2.0, 0.2, 1.5, P)
    zog = S.summon("zoglin", -2.0, 0, 1.5, P)
    for t, m in ((3, goat), (5, allay), (7, zog)):
        _hit(S, bot, m, t)
        S.record(m, "Brain.memories.minecraft:hurt_by_entity.value", mode="seq")
        S.record(m, "Brain.memories.minecraft:hurt_by_entity.ttl", mode="ever")
        S.record(m, "Brain.memories.minecraft:hurt_by", mode="ever")
        S.record(m, "Health", mode="final", tol=0.01, known="B3: KI live_l1_extra2: Pumpkin deals different damage to a goat/zoglin hit three times in 4 ticks (8 and 2 hp)")


SCENARIOS = [
    ("itms13f_bundle_beehive", itms13f_bundle_beehive, 25),
    ("itms13f_bundle_beehive_pick", itms13f_bundle_beehive_pick, 30),
    ("block06p_kelp_place_item", block06p_kelp_place_item, 50),
    ("block04j_ticks_across_unload", block04j_ticks_across_unload, 80),
    ("mob29a_spawn_equipment_rates", mob29a_spawn_equipment_rates, 12),
    ("mob30b_memory_expiry", mob30b_memory_expiry, 125),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
