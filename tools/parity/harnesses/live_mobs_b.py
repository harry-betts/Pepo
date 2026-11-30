"""Mob smoke scenarios, set B (L0 -> L1 rows: MOB-01c, 05c, 11e, 16e, 17f, 18b, 19d, 21b, 27d, 28e, 28h, 28i, 28l,
29c, 29d, 29g, 29h, 30a, 30d). Same method as `live_mobs_more.py`: headline outcome compared on vanilla 26.3 and Pumpkin
with a bot; deterministic outcomes only (NoAI where behaviour is not the point). `LIVE_ONLY=<name,...>` selects."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import DAY, NIGHT, P, eq, ground, use_on, uuid_ints, watcher  # noqa: E402

KI_GAP = "B1: KI live_mobs: mob gaps (rows left at L0)"

NAME = "live_mobs_b"
AREA = "mob behaviour smoke scenarios, set B (MOB sub-rows, L1): live vanilla server vs Pumpkin with a bot"

RES = "effect give {bot:%s} resistance 120 2 true"
SWORD = "item replace entity {bot:%s} hotbar.0 with diamond_sword 1"


def tough(S, label, tick=1):
    S.cmd(RES % label, tick=tick)


def hit(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).attack(T.eid(target))))


def _pool(S, x0, z0, x1, z1, depth=3):
    S.fill(x0 - 1, -1, z0 - 1, x1 + 1, depth, z1 + 1, "glass")
    S.fill(x0, 0, z0, x1, depth, z1, "water")


# --------------------------------------------------------------------------------------------- MOB-01c, MOB-05c
def mob01c_zombie_reinforcements_b(S):
    """MOB-01c. Hard difficulty, spawn_monsters on, reinforcement chance 1: the bot hits a (target-less, NoAI) zombie
    five times; vanilla calls another zombie (up to 50 position tries per hit, so the outcome is near certain)."""
    S.rules(difficulty="hard", time=NIGHT, spawn_monsters=True)
    S.extent = (-48, -48, 48, 48)
    S.fill(-44, -1, -44, 44, -1, 44, "stone")
    bot = S.bot("Rb", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 2.5,
                 f'{P},NoAI:1b,Health:200f,attributes:[{{id:"minecraft:max_health",base:200.0d}},'
                 f'{{id:"minecraft:spawn_reinforcements",base:1.0d}}]')
    tough(S, "Rb")
    for t in (5, 15, 25, 35, 45):
        hit(S, bot, z, t)
    S.watch(bot, "zombie#1", "present", mode="ever")


def mob05c_enderman_carried_block(S):
    """MOB-05c. An enderman keeps the block it carries (NBT and client carry-state metadata); with mob_griefing off it
    neither places it (EndermanLeaveBlockGoal) nor picks up another block (EndermanTakeBlockGoal), so no block changes."""
    S.rules(difficulty="normal", time=NIGHT, mob_griefing=False)
    S.fill(-3, 0, -3, 3, 0, 3, "grass_block")
    S.fill(-1, 0, -1, 1, 0, 1, "air")
    w = watcher(S, 0.5, -9.5, "Ec")
    e1 = S.summon("enderman", 0.5, 0, 0.5, f'{P},carriedBlockState:"minecraft:dirt"')
    e2 = S.summon("enderman", 6.5, 0, 0.5, P)
    S.record(e1, "carriedBlockState", mode="final")
    S.record(e2, "carriedBlockState", mode="final")
    S.watch(w, e1, "meta.DATA_CARRY_STATE", mode="seq")
    S.watch(w, None, S.blk(1, 0, 1), mode="final")
    S.watch(w, None, S.blk(0, 0, 0), mode="final")


# --------------------------------------------------------------------------------------------- MOB-11e
def mob11e_wither_destroys_blocks(S):
    """MOB-11e. A wither sealed into a 1x1 column of dirt (inside a bedrock shell) that is hurt (Invul 0) breaks the
    breakable blocks around it 20 ticks later (inflate(1,0,1) box), but never the bedrock."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-2, 0, -2, 2, 5, 2, "bedrock")
    S.fill(-1, 0, -1, 1, 4, 1, "dirt")
    S.fill(0, 0, 0, 0, 4, 0, "air")
    w = watcher(S, 0.5, -9.5, "Wd")
    wi = S.summon("wither", 0.5, 0, 0.5, f"{P},Invul:0")
    S.cmd("damage @e[type=wither,x={x0},y={y0},z={z0},distance=..6] 1", tick=3)
    S.watch(w, None, S.blk(1, 1, 0), mode="final")
    S.watch(w, None, S.blk(-1, 3, -1), mode="final")
    S.watch(w, None, S.blk(1, 2, 1), mode="final")
    S.watch(w, None, S.blk(2, 1, 0), mode="final")
    S.record(wi, "Invul", mode="final")


# --------------------------------------------------------------------------------------------- MOB-16e
def mob16e_phantom_cat_scare(S):
    """MOB-16e, MOB-22e. A phantom stops its sweep when a cat is within 16 blocks (the cat hisses): the bot next to a cat is never
    bitten, the one without a cat is."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    S.fill(-30, -1, -20, 30, -1, 20, "stone")
    b1 = S.bot("Nc", -14.5, 0, 0.5, yaw=0)
    b2 = S.bot("Wc", 14.5, 0, 0.5, yaw=0)
    S.summon("phantom", -14.5, 8, 6.5, f"{P}")
    S.summon("phantom", 14.5, 8, 6.5, f"{P}")
    S.summon("cat", 14.5, 0, 4.5, f"{P},NoAI:1b")
    tough(S, "Nc")
    tough(S, "Wc")
    S.watch(b1, None, "health", mode="ever")
    S.watch(b2, None, "health", mode="ever")


# --------------------------------------------------------------------------------------------- MOB-17f
def mob17f_guardian_hunts_squid_axolotl(S):
    """MOB-17f. A guardian targets a squid (more than 3 blocks away) and one targets an axolotl; the victims lose health."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -10, 1, -6, 10)
    _pool(S, 6, 1, 10, 10)
    w = watcher(S, 0.5, -9.5, "Gs")
    g1 = S.summon("guardian", -8.5, 1, 8.5, P)
    sq = S.summon("squid", -8.5, 1, 2.5, f"{P},NoAI:1b")
    g2 = S.summon("guardian", 8.5, 1, 8.5, P)
    ax = S.summon("axolotl", 8.5, 1, 2.5, f"{P},NoAI:1b")
    # the guardian's target search runs on a random interval (`NearestAttackableTargetGoal` randomInterval 10): when a target is re-acquired after
    # the attack varies between runs of the same server; the rules (who is a target) are exact in `live_l3_mobs_f.mob17f_guardian_target_rules`
    S.record(g1, "@target", mode="seq", known="D1: random target search interval (Entity.random not reproduced)")
    S.record(g2, "@target", mode="seq", known="D1: random target search interval (Entity.random not reproduced)")
    S.record(sq, "Health", mode="changed")
    S.record(ax, "Health", mode="changed")
    del w


# --------------------------------------------------------------------------------------------- MOB-18b
def mob18b_dolphin_fed_fish(S):
    """MOB-18b. Feeding a dolphin a raw cod consumes it and sets GotFish (the state the treasure search starts from)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Dl", 0.5, 0, 0.5, yaw=0)
    d = S.summon("dolphin", 0.5, 0, 2.5, f"{P},NoAI:1b,GotFish:0b")
    use_on(S, bot, d, 4, "cod", 2)
    S.record(d, "GotFish", mode="final")
    S.watch(bot, None, "slot.36", mode="final")


# --------------------------------------------------------------------------------------------- MOB-19d
def mob19d_frog_eats_slime(S):
    """MOB-19d. A frog eats a tiny slime and a tiny magma cube next to it (tongue attack); both disappear."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-48, -48, 48, 48)
    w = watcher(S, 0.5, -9.5, "Fr")
    S.summon("frog", -12.5, 0, 2.5, P)
    sl = S.summon("slime", -12.5, 0, 5.5, f"{P},NoAI:1b,Size:0")
    S.summon("frog", 12.5, 0, 2.5, P)
    mc = S.summon("magma_cube", 12.5, 0, 5.5, f"{P},NoAI:1b,Size:0")
    S.watch(w, sl, "present", mode="seq", known="D1: random frog walk/jump before the tongue attack (Entity.random not reproduced; the eating itself and the froglight drops are exact in `live_l3_mobs_h.mob19d_frog_froglights`)")
    S.watch(w, mc, "present", mode="seq", known="D1: KI live_mobs: the frog's tongue attack waits for a random walk/jump onto the target, which of the two servers eats the magma cube first varies between runs (this run: Pumpkin at tick 86, vanilla later)")


# --------------------------------------------------------------------------------------------- MOB-21b
def mob21b_horse_breeding_attributes(S):
    """MOB-21b. Two tame horses in love with fixed attributes breed: a foal appears, the parents leave love mode and get
    the breeding age; the foal's attribute set is sent (values are random, compared with a wide tolerance)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Hb")
    attrs = ('attributes:[{id:"minecraft:jump_strength",base:0.6d},{id:"minecraft:movement_speed",base:0.2d},'
             '{id:"minecraft:max_health",base:20.0d}]')
    h1 = S.summon("horse", -0.5, 0, 3.5, f"{P},Tame:1b,InLove:600,Age:0,{attrs}")
    h2 = S.summon("horse", 2.5, 0, 3.5, f"{P},Tame:1b,InLove:600,Age:0,{attrs}")
    S.record(h1, "InLove", mode="final")
    S.record(h2, "InLove", mode="final")
    S.record(h1, "Age", mode="final", tol=1.0, reason="breeding cooldown is one tick off (decrement order vs goals), KNOWN_ISSUES live_mobs")
    S.watch(w, "horse#1", "present", mode="seq")
    S.watch(w, "horse#1", "attributes", mode="final", tol=16.0)


# --------------------------------------------------------------------------------------------- MOB-27d
def mob27d_trader_llama_defends(S):
    """MOB-27d. A trader llama leashed to its wandering trader keeps the leash, and targets the bot that hurt the trader."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Tl", 0.5, 0, 0.5, yaw=0)
    t = S.summon("wandering_trader", 0.5, 0, 2.5, f"{P},NoAI:1b,DespawnDelay:24000")
    ll = S.summon("trader_llama", 3.5, 0, 2.5, f"{P},leash:{{UUID:{uuid_ints(t)}}}")
    tough(S, "Tl")
    hit(S, bot, t, 10)
    S.record(ll, "leash", mode="final")
    S.record(ll, "@target", mode="seq")


# --------------------------------------------------------------------------------------------- MOB-28
def mob28e_hanging_entities(S):
    """MOB-28e. Painting (variant), item frame (item, rotation) and glow item frame keep their fields; the bot hitting
    a framed item knocks the item out of the frame (first hit), the frame stays."""
    S.rules(difficulty="normal", time=DAY)
    S.fill(-5, 0, 3, 5, 3, 3, "stone")
    bot = S.bot("Hg", 0.5, 0, 0.5, yaw=0)
    f1 = S.summon("item_frame", 0.5, 1, 2.5, 'facing:2b,Item:{id:"minecraft:diamond",count:1},ItemRotation:2b')
    f2 = S.summon("glow_item_frame", 3.5, 1, 2.5, 'facing:2b,Item:{id:"minecraft:emerald",count:1},ItemRotation:3b')
    p = S.summon("painting", -2.5, 1, 2.5, 'facing:2b,variant:"minecraft:kebab"')
    hit(S, bot, f1, 6)
    S.record(f1, "Item", mode="final")
    S.record(f2, "Item", "ItemRotation", mode="final")
    S.record(p, "variant", mode="final")
    S.watch(bot, f1, "present", mode="seq")
    S.watch(bot, p, "present", mode="seq")


def mob28h_ominous_item_spawner(S):
    """MOB-28h. An ominous item spawner spawns its item after spawn_item_after_ticks and then removes itself."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Oi")
    sp = S.summon("ominous_item_spawner", 0.5, 1, 2.5, 'item:{id:"minecraft:diamond",count:1},spawn_item_after_ticks:20L')
    S.watch(w, sp, "present", mode="seq")
    S.watch(w, "item#1", "present", mode="seq")
    S.watch(w, "item#1", "meta.DATA_ITEM", mode="seq")


def mob28i_lightning_strike(S):
    """MOB-28i. A lightning bolt hurts the bot nearby, turns a villager into a witch and a pig into a zombified piglin."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Lg", 0.5, 0, 1.0, yaw=0)
    v = S.summon("villager", 2.5, 0, 3.0, f"{P},NoAI:1b")
    pg = S.summon("pig", -1.5, 0, 3.0, f"{P},NoAI:1b")
    tough(S, "Lg")
    S.summon("lightning_bolt", 0.5, 0, 3.0, "", tick=3)
    S.watch(bot, None, "health", mode="ever")
    S.watch(bot, v, "present", mode="seq")
    S.watch(bot, pg, "present", mode="seq")
    S.watch(bot, "witch#1", "present", mode="seq")
    S.watch(bot, "zombified_piglin#1", "present", mode="seq")


def mob28l_fishing_bobber(S):
    """MOB-28l. Casting a fishing rod spawns a bobber; reeling it in removes it."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Fb", 0.5, 0, 0.5, yaw=0)
    S.cmd("item replace entity {bot:Fb} hotbar.0 with fishing_rod 1", tick=1)
    S.at(5, lambda T: T.bot(bot).use_item())
    S.at(40, lambda T: T.bot(bot).use_item())
    S.watch(bot, "fishing_bobber#1", "present", mode="seq")


# --------------------------------------------------------------------------------------------- MOB-29
def mob29c_pickup_rules(S):
    """MOB-29c. A zombie with CanPickUpLoot picks up an iron chestplate lying on it, one without does not, and one already
    wearing a diamond chestplate keeps it (only better gear replaces)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Pk")
    zs = []
    for x, nbt in ((-6.5, "CanPickUpLoot:0b"), (-2.5, "CanPickUpLoot:1b"),
                   (2.5, f"CanPickUpLoot:1b,equipment:{{{eq('chest', 'diamond_chestplate')}}}")):
        zs.append(S.summon("zombie", x, 0, 2.5, f"{P},NoAI:1b,{nbt}"))
        S.summon("item", x, 0, 2.5, 'Item:{id:"minecraft:iron_chestplate",count:1},PickupDelay:0', tick=2)
    for z in zs:
        S.record(z, "equipment.chest.id", mode="final")
    del w


def mob29d_drop_chances(S):
    """MOB-29d. Equipment drop chance 1.0 drops the held iron sword only when a player killed the villager; chance 2.0
    drops it without a player killer."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Dc", 0.5, 0, 0.5, yaw=0)
    sw = eq("mainhand", "iron_sword")
    va = S.summon("villager", 0.5, 0, 2.5, f'{P},NoAI:1b,Health:1f,equipment:{{{sw}}},drop_chances:{{mainhand:1.0f}}')
    S.summon("villager", -5.5, 0, 2.5, f'{P},NoAI:1b,Tags:["pb"],equipment:{{{sw}}},drop_chances:{{mainhand:1.0f}}')
    S.summon("villager", 5.5, 0, 2.5, f'{P},NoAI:1b,Tags:["pc"],equipment:{{{sw}}},drop_chances:{{mainhand:2.0f}}')
    S.cmd(SWORD % "Dc", tick=1)
    hit(S, bot, va, 5)
    S.cmd("kill @e[type=villager,tag=pb,x={x0},y={y0},z={z0},distance=..12]", tick=15)
    S.cmd("kill @e[type=villager,tag=pc,x={x0},y={y0},z={z0},distance=..12]", tick=25)
    for i in (1, 2, 3):
        S.watch(bot, f"item#{i}", "present", mode="seq",
                known="D1: the drop's random spawn velocity (`ItemEntity` ctor draws x/z in -0.1..0.1) decides whether it drifts into the bot's pickup box before it settles: the pickup tick is a random outcome") if i == 1 else S.watch(bot, f"item#{i}", "present", mode="seq")
        S.watch(bot, f"item#{i}", "pos", mode="tick", known="D1: PROBE (round 8): per-tick view of the item, compare the vanishing tick and position with vanilla")
        S.watch(bot, f"item#{i}", "meta.DATA_ITEM", mode="seq",
                known="D1: a dropped damageable equipment stack gets a random damage (`Mob.dropFromEquipment`: max - "
                      "nextInt(1 + nextInt(max - 3))): the `damage` component is a random draw")


def mob29g_charged_creeper_head(S):
    """MOB-29g. A zombie killed by a charged creeper's explosion drops (at least) an item: its head (random flesh may
    join it)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -9.5, "Cc")
    S.summon("creeper", 0.5, 0, 2.5, f"{P},NoAI:1b,powered:1b,ignited:1b,Fuse:10s,ExplosionRadius:3b")
    z = S.summon("zombie", 2.5, 0, 2.5, f"{P},NoAI:1b")
    S.watch(w, z, "present", mode="seq")
    S.watch(w, "item#1", "present", mode="ever")


def mob29h_xp_amounts(S):
    """MOB-29h. Killing a zombie (5 xp), a baby zombie (12) and a blaze (10) by the bot gives it that experience."""
    S.rules(difficulty="normal", time=NIGHT)
    for x, kind, nbt, lab in ((-12.5, "zombie", "", "Xa"), (0.5, "zombie", "IsBaby:1b,", "Xb"), (12.5, "blaze", "", "Xc")):
        b = S.bot(lab, x, 0, 0.5, yaw=0)
        m = S.summon(kind, x, 0, 2.5, f"{P},NoAI:1b,{nbt}Health:1f")
        S.cmd(SWORD % lab, tick=1)
        hit(S, b, m, 5)
        # a blaze's 10 xp is split in orbs (3 + 7) that reach the bot in a random order: the float progress differs in
        # the last bit (0.33333337 vs 0.33333334), level and total are exact
        S.watch(b, None, "xp", mode="final", tol=1e-6)


# --------------------------------------------------------------------------------------------- MOB-30
def mob30a_sensors(S):
    """MOB-30a. Hurt-by sensor: a villager hit by the bot panics and runs away; scare sensor: an armadillo with an
    undead zombie next to it rolls up (scared)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Sn", -5.5, 0, 0.5, yaw=0)
    v = S.summon("villager", -5.5, 0, 2.5, P)
    a = S.summon("armadillo", 6.5, 0, 3.5, P)
    S.summon("zombie", 8.5, 0, 3.5, f"{P},NoAI:1b")
    hit(S, bot, v, 5)
    S.record(v, "Pos", mode="changed", tol=2.0)
    S.record(a, "state", mode="seq")


def mob30d_wolf_sit_blocks_follow(S):
    """MOB-30d. Goal priority and control flags: a sitting tame wolf ignores FollowOwnerGoal (sit goal holds MOVE), a
    standing one 11 blocks away walks towards its owner."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Wf", 0.5, 0, 0.5, yaw=0)
    own = f"Tame:1b,Owner:{uuid_ints(bot)}"
    w1 = S.summon("wolf", 0.5, 0, 11.5, f"{P},{own},Sitting:1b")
    w2 = S.summon("wolf", -5.5, 0, 9.9, f"{P},{own}")
    S.record(w1, "Pos", mode="changed", tol=1.0)
    S.record(w2, "Pos", mode="changed", tol=1.0)


# --------------------------------------------------------------------------------------------- ENTITY-06f
HELM6 = 'equipment:{head:{id:"minecraft:stone",count:1}}'   # no daylight burn (a per-tick random draw) in the health sequences


def entity06f_far_despawn(S):
    """ENTITY-06f. Far-away removal (`Mob.checkDespawn`, `removeWhenFarAway`, despawn distance 128): a zombie without
    persistence 140 blocks from the only player (nearest player in the whole server is this scenario's bot; the next
    scenario origin is 128 blocks away in x only) is discarded on the next ticks, an identical one with
    PersistenceRequired stays, and a non-persistent one 100 blocks away stays (the soft despawn needs 600 idle ticks)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-8, -8, 8, 150)
    S.fill(-3, -1, 96, 3, -1, 104, "stone")
    S.fill(-3, -1, 136, 3, -1, 144, "stone")
    S.bot("Fd", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    far = S.summon("zombie", 0.5, 0, 140.5, "NoAI:1b,"+HELM6)
    kept = S.summon("zombie", 2.5, 0, 140.5, f"{P},NoAI:1b,"+HELM6)
    mid = S.summon("zombie", 0.5, 0, 100.5, "NoAI:1b,"+HELM6)
    for h in (far, kept, mid):
        S.record(h, "Health", mode="seq")


SCENARIOS = [(n, ground(f), t) for n, f, t in [
    ("mob01c_zombie_reinforcements_b", mob01c_zombie_reinforcements_b, 70),
    ("mob05c_enderman_carried_block", mob05c_enderman_carried_block, 40),
    ("mob11e_wither_destroys_blocks", mob11e_wither_destroys_blocks, 50),
    ("mob16e_phantom_cat_scare", mob16e_phantom_cat_scare, 300),
    ("mob17f_guardian_hunts_squid_axolotl", mob17f_guardian_hunts_squid_axolotl, 240),
    ("mob18b_dolphin_fed_fish", mob18b_dolphin_fed_fish, 20),
    ("mob19d_frog_eats_slime", mob19d_frog_eats_slime, 240),
    ("mob21b_horse_breeding_attributes", mob21b_horse_breeding_attributes, 220),
    ("mob27d_trader_llama_defends", mob27d_trader_llama_defends, 60),
    ("mob28e_hanging_entities", mob28e_hanging_entities, 20),
    ("mob28h_ominous_item_spawner", mob28h_ominous_item_spawner, 80),
    ("mob28i_lightning_strike", mob28i_lightning_strike, 30),
    ("mob28l_fishing_bobber", mob28l_fishing_bobber, 60),
    ("mob29c_pickup_rules", mob29c_pickup_rules, 30),
    ("mob29d_drop_chances", mob29d_drop_chances, 50),
    ("mob29g_charged_creeper_head", mob29g_charged_creeper_head, 40),
    ("mob29h_xp_amounts", mob29h_xp_amounts, 60),
    ("mob30a_sensors", mob30a_sensors, 100),
    ("mob30d_wolf_sit_blocks_follow", mob30d_wolf_sit_blocks_follow, 100),
    ("entity06f_far_despawn", entity06f_far_despawn, 40),
]]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
