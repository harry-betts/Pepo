"""Mob behaviour smoke scenarios (Pass A, level L1): one live scenario per MOB sub-row, run on a real vanilla 26.3
server and on Pumpkin with `tools/parity/live_lib.py` (see METHODS.md "Writing a live scenario"). Each scenario
compares the headline outcome a player would notice (the zombie hits, the skeleton's arrow lands, the creeper
explodes, the slime splits, ...), usually with `mode="changed"` (did the value change over the run), `seq` (the
sequence of distinct values) or tolerances, because mob AI draws from Entity.random, which Pumpkin does not
reproduce. Exact traces are Pass B work. `LIVE_ONLY=<name,...>` selects scenarios (prefix `mob01` etc.).

Rows: the scenario name starts with the catalog sub-row it covers (mob01a_..)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_mobs"
AREA = "mob behaviour smoke scenarios (MOB sub-rows, L1): live vanilla server vs Pumpkin with a bot"

P = "PersistenceRequired:1b"
NIGHT = 18000
DAY = 6000


def eq(slot, item, count=1):
    return f'{slot}:{{id:"minecraft:{item}",count:{count}}}'


KI_LOOT = "D1: KI live_mobs: mob loot draws"
KI_RANDOM = "D1: KI live_mobs: random AI outcome"
KI_SPIDER_TARGET = "B4: KI live_mobs: spider loses its target on the pillar"
KI_DOOR = "B5: KI live_mobs: zombie stops at the broken door"


def ground(fn, r=14):
    """Scenarios get a wider stone floor than live_lib's 17x17 so ranged mobs do not fall off."""
    def build(S):
        S.fill(-r, -1, -r, r, -1, r, "stone")
        fn(S)
    return build


def watcher(S, x=0.5, z=-6.5, label="W"):
    """A creative bot that only watches (hostile mobs ignore creative players)."""
    return S.bot(label, x, 0, z, yaw=0, gamemode="creative")


# --------------------------------------------------------------------------------------------- MOB-01 zombie family
def mob01b_zombie_sun_burn(S):
    """Zombies burn in daylight (`isSunBurnTick`: random chance per tick), a helmet protects (the helmet takes the
    damage), husks never burn. NoAI keeps them in place (sun burning runs in aiStep regardless of NoAI)."""
    S.rules(difficulty="normal", time=DAY)
    watcher(S)
    z = S.summon("zombie", -2.5, 0, 2.5, f"{P},NoAI:1b")
    zh = S.summon("zombie", 0.5, 0, 2.5, f"{P},NoAI:1b,equipment:{{{eq('head', 'iron_helmet')}}}")
    h = S.summon("husk", 2.5, 0, 2.5, f"{P},NoAI:1b")
    S.record(z, "Health", mode="changed")
    S.record(z, "HasVisualFire", "Fire", mode="changed")
    S.record(zh, "Health", mode="changed")
    S.record(zh, "equipment.head.components", mode="changed")
    S.record(h, "Health", "Fire", mode="changed")


def mob01d_zombie_breaks_door(S):
    """Hard difficulty: a zombie with CanBreakDoors sees the bot over a 2-high wall (the bot stands on a block) and
    breaks the oak door in the wall to reach it (BreakDoorGoal, 240 ticks of break progress)."""
    S.rules(difficulty="hard", time=NIGHT)
    S.fill(-4, 0, 3, 4, 1, 3, "stone")
    S.block(0, 0, 3, "oak_door[half=lower,facing=north]")
    S.block(0, 1, 3, "oak_door[half=upper,facing=north]")
    S.block(0, 0, 0, "stone")
    bot = S.bot("Db", 0.5, 1, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 6.5, f"{P},CanBreakDoors:1b,Rotation:[180f,0f]")
    S.cmd("effect give {bot:Db} resistance 60 4 true", tick=1)
    S.watch(bot, None, S.blk(0, 0, 3), mode="ever",
            known="D1: vanilla itself is not deterministic here: its zombie sometimes wanders off (random pathing/target draws) and never reaches the door within 600 ticks (round 5: vanilla False, earlier runs True)")
    S.record(z, "@target", mode="ever")
    S.record(z, "@target", mode="seq", known=KI_DOOR)
    S.record(z, "Pos[2]", mode="final", tol=2.5, known=KI_DOOR)


def mob01e_baby_zombie(S):
    """A baby zombie chases and hits the bot (faster than an adult); a chicken jockey carries its baby zombie."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Bz", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 7.5, f"{P},IsBaby:1b")
    c = S.summon("chicken", -5.5, 0, 7.5, f'{P},Passengers:[{{id:"minecraft:zombie",IsBaby:1b,{P}}}]')
    S.record(bot, "Health", mode="changed")
    S.record(z, "IsBaby", mode="final")
    S.record(c, "Passengers[0].id", mode="final")
    S.watch(bot, None, "health", mode="changed")


def mob01f_zombie_villager_cure(S):
    """A bot feeds a golden apple to a zombie villager with Weakness: the cure starts (DATA_CONVERTING_ID, Strength,
    Weakness removed, the apple is used up). A second zombie villager with ConversionTime 30 turns into a villager."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Cu", 0.5, 0, 0.5, yaw=0)
    zv = S.summon("zombie_villager", 0.5, 0, 2.5, f"{P},NoAI:1b")
    S.summon("zombie_villager", 4.5, 0, 4.5, f"{P},NoAI:1b,ConversionTime:30")
    S.cmd("effect give @e[type=zombie_villager,x={x0},y={y0},z={z0},distance=..3] weakness 120 0", tick=1)
    S.cmd("item replace entity {bot:Cu} hotbar.0 with golden_apple 2", tick=1)
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(zv)), T.bot(bot).interact(T.eid(zv))))
    S.watch(bot, zv, "meta.DATA_CONVERTING_ID", mode="seq")
    S.record(zv, "ConversionTime", mode="changed", window=(3, 80))
    S.watch(bot, "villager#1", "present", mode="seq")
    S.watch(bot, None, "slot.36", mode="seq")


def mob01g_villager_infection(S):
    """Hard difficulty: a zombie kills a villager, which becomes a zombie villager (100 % on hard)."""
    S.rules(difficulty="hard", time=NIGHT)
    watcher(S, 0.5, -7.5, "Iw")
    v = S.summon("villager", 0.5, 0, 2.5, f"{P},NoAI:1b,Health:1f")
    z = S.summon("zombie", 0.5, 0, 6.5, f"{P}")
    S.record(v, "Health", mode="changed")
    S.watch(S.bots[0][0], "zombie_villager#1", "present", mode="seq")


def mob01h_drowning_conversion(S):
    """A zombie under water whose conversion already started becomes a drowned; a husk becomes a zombie."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Dw")
    for x in (-2, 2):
        S.fill(x - 1, 0, 1, x + 1, 3, 3, "glass")
        S.fill(x, 0, 2, x, 3, 2, "water")
    z = S.summon("zombie", -1.5, 0, 2.5, f"{P},DrownedConversionTime:30,InWaterTime:600")
    h = S.summon("husk", 2.5, 0, 2.5, f"{P},DrownedConversionTime:30,InWaterTime:600")
    S.watch(w, "drowned#1", "present", mode="seq")
    S.watch(w, "zombie#1", "present", mode="seq")
    S.watch(w, z, "present", mode="seq")
    S.watch(w, h, "present", mode="seq")
    S.record(z, "DrownedConversionTime", "Pos[1]", mode="seq", window=(0, 5))


def mob01i_drowned_trident(S):
    """A drowned holding a trident throws it at the bot at night (TridentAttackGoal / RangedAttackGoal)."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Tr", 0.5, 0, 0.5, yaw=0)
    d = S.summon("drowned", 0.5, 0, 8.5, f"{P},equipment:{{{eq('mainhand', 'trident')}}},Rotation:[180f,0f]")
    S.cmd("effect give {bot:Tr} resistance 60 4 true", tick=1)
    S.watch(bot, "trident#1", "present", mode="seq")
    S.record(d, "@target", mode="seq")


def mob01j_zombie_pickup(S):
    """A zombie with CanPickUpLoot picks up an iron sword lying at its feet and holds it."""
    S.rules(difficulty="normal", time=NIGHT)
    watcher(S, 0.5, -7.5, "Pk")
    z = S.summon("zombie", 0.5, 0, 2.5, f"{P},NoAI:1b,CanPickUpLoot:1b")
    S.summon("item", 0.5, 0, 2.5, 'Item:{id:"minecraft:iron_sword",count:1},PickupDelay:0', tick=2)
    S.record(z, "equipment.mainhand.id", mode="final")


def mob01k_giant(S):
    """A giant exists, falls under gravity and has no AI goals (it stays where it lands)."""
    S.rules(difficulty="normal", time=NIGHT)
    g = S.summon("giant", 0.5, 3, 4.5, f"{P}")
    watcher(S, 0.5, -10.5, "Gi")
    S.record(g, "Pos", tol=1e-6)
    S.record(g, "Health", "OnGround")


# --------------------------------------------------------------------------------------------- MOB-02 skeletons
def mob02a_skeleton_shoots_bot(S):
    """A skeleton with a bow shoots arrows at the bot (RangedBowAttackGoal) and hits it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Sk", 0.5, 0, 0.5, yaw=0)
    sk = S.summon("skeleton", 0.5, 0, 10.5, f"{P},equipment:{{{eq('mainhand', 'bow')}}},Rotation:[180f,0f]")
    S.record(bot, "Health", mode="changed")
    S.watch(bot, "arrow#1", "present", mode="ever")
    S.record(sk, "@target", mode="seq", window=(0, 150),
             known="D1: the skeleton drops its target when the bot dies or leaves line of sight, which follows the random arrow hits (bow inaccuracy and charge draws) of this run; the tick at which the bot is finished varies by several ticks")


def mob02b_tipped_arrows(S):
    """A stray's arrows give Slowness, a bogged's arrows Poison (the bot is on a resistance effect so it survives)."""
    S.rules(difficulty="normal", time=NIGHT)
    b1 = S.bot("St", -3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Bo", 3.5, 0, 0.5, yaw=0)
    S.fill(-1, 0, -2, 1, 3, 12, "stone")
    S.summon("stray", -3.5, 0, 10.5, f"{P},equipment:{{{eq('mainhand', 'bow')}}},Rotation:[180f,0f]")
    S.summon("bogged", 3.5, 0, 10.5, f"{P},equipment:{{{eq('mainhand', 'bow')}}},Rotation:[180f,0f]")
    S.cmd("effect give {bot:St} resistance 60 4 true", tick=1)
    S.cmd("effect give {bot:Bo} resistance 60 4 true", tick=1)
    S.watch(b1, None, "effects.slowness", mode="ever")
    S.watch(b2, None, "effects.poison", mode="ever")


def mob02c_skeleton_sword(S):
    """A skeleton holding a sword uses the melee goal instead of the bow (reassessWeaponGoal)."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Sw", 0.5, 0, 0.5, yaw=0)
    sk = S.summon("skeleton", 0.5, 0, 6.5, f"{P},equipment:{{{eq('mainhand', 'iron_sword')}}},Rotation:[180f,0f]")
    S.record(bot, "Health", mode="changed")
    S.watch(bot, "arrow#1", "present", mode="seq")
    S.record(sk, "equipment.mainhand.id", mode="final")


def mob02d_stray_conversion(S):
    """A skeleton freezing in powder snow (conversion already started) becomes a stray."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Ps")
    S.fill(-1, 0, 1, 1, 2, 3, "glass")
    S.fill(0, 0, 2, 0, 1, 2, "powder_snow")
    s = S.summon("skeleton", 0.5, 0, 2.5, f"{P}")
    S.watch(w, "stray#1", "present", mode="seq")
    S.watch(w, s, "present", mode="seq")


def mob02e_skeleton_sun_burn(S):
    """Skeletons burn in daylight; a stray too; a wither skeleton does not."""
    S.rules(difficulty="normal", time=DAY)
    watcher(S)
    s = S.summon("skeleton", -2.5, 0, 2.5, f"{P},NoAI:1b")
    st = S.summon("stray", 0.5, 0, 2.5, f"{P},NoAI:1b")
    ws = S.summon("wither_skeleton", 2.5, 0, 2.5, f"{P},NoAI:1b")
    S.record(s, "Health", mode="changed")
    S.record(st, "Health", mode="changed")
    S.record(ws, "Health", mode="changed")
    S.record(ws, "Fire", mode="changed", known="D1: the wither skeleton is sun-ignited at random ticks (the roll) and vanilla clears "
             "the fire on the next tick (fire immune): a one-tick Fire sample at tick 300 is a random draw")


def mob02f_spider_jockey(S):
    """A spider jockey: the skeleton rides the spider and both chase the bot."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Jk", 0.5, 0, 0.5, yaw=0)
    sp = S.summon("spider", 0.5, 0, 9.5,
                  f'{P},Passengers:[{{id:"minecraft:skeleton",{P},equipment:{{{eq("mainhand", "bow")}}}}}]')
    S.cmd("effect give {bot:Jk} resistance 60 4 true", tick=1)
    S.record(sp, "Passengers[0].id", mode="final")
    S.record(sp, "Pos", mode="changed", tol=1.0)


def mob02g_wither_skeleton_hit(S):
    """A wither skeleton's melee hit gives the bot Wither."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Wi", 0.5, 0, 0.5, yaw=0)
    S.summon("wither_skeleton", 0.5, 0, 5.5, f"{P},equipment:{{{eq('mainhand', 'stone_sword')}}},Rotation:[180f,0f]")
    S.cmd("effect give {bot:Wi} resistance 60 2 true", tick=1)
    S.watch(bot, None, "effects.wither", mode="seq")
    S.record(bot, "Health", mode="changed")


# --------------------------------------------------------------------------------------------- MOB-03 creeper
def mob03a_creeper_explodes(S):
    """A creeper walks to the bot, swells and explodes (the bot takes damage, the creeper is gone)."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Cr", 0.5, 0, 0.5, yaw=0)
    c = S.summon("creeper", 0.5, 0, 6.5, f"{P},Rotation:[180f,0f]")
    S.record(bot, "Health", mode="changed")
    S.watch(bot, c, "meta.DATA_SWELL_DIR", mode="seq")
    S.watch(bot, c, "present", mode="seq")
    S.watch(bot, None, events=("explode",), event_shift=40, event_ignore=("center", "knockback", "rest", "blocks"))


def mob03a_creeper_flint(S):
    """A bot ignites a creeper with flint and steel (DATA_IS_IGNITED), it explodes."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Fl", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    c = S.summon("creeper", 0.5, 0, 3.5, f"{P},NoAI:1b")
    S.cmd("item replace entity {bot:Fl} hotbar.0 with flint_and_steel", tick=1)
    S.at(4, lambda T: (T.bot(bot).look_at_entity(T.eid(c)), T.bot(bot).interact(T.eid(c))))
    S.watch(bot, c, "meta.DATA_IS_IGNITED", mode="seq")
    S.watch(bot, c, "present", mode="seq")


def mob03c_charged_creeper(S):
    """Lightning striking a creeper makes it charged (powered)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Ch")
    c = S.summon("creeper", 0.5, 0, 2.5, f"{P},NoAI:1b,Health:20f")
    S.cmd("summon lightning_bolt {x0} {y0} {z0}", tick=3)
    S.cmd("tp @e[type=lightning_bolt,x={x0},y={y0},z={z0},distance=..2] ~0.5 ~ ~2.5", tick=3)
    S.record(c, "powered", mode="final")
    S.watch(w, c, "meta.DATA_IS_POWERED", mode="seq")


def mob03d_creeper_fears_cat(S):
    """MOB-22e. A creeper chasing the bot keeps away from a cat (AvoidEntityGoal for cats/ocelots)."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Ca", 0.5, 0, 0.5, yaw=0)
    S.summon("cat", 0.5, 0, 2.5, f"{P},NoAI:1b")
    c = S.summon("creeper", 0.5, 0, 6.5, f"{P},Rotation:[180f,0f]")
    S.record(c, "Pos[2]", mode="final", tol=3.0, known=KI_RANDOM)
    S.record(bot, "Health", mode="changed", known=KI_RANDOM)


def mob03e_creeper_disc(S):
    """A creeper killed by a skeleton's arrow drops a music disc."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Mu")
    sk = S.summon("skeleton", 0.5, 0, 8.5, f"{P},NoAI:1b")
    S.summon("creeper", 0.5, 0, 2.5, f"{P},NoAI:1b,Health:1f")
    S.summon("arrow", 0.5, 1.0, 6.5,
             "pickup:0b,crit:0b,Motion:[0.0d,0.0d,-1.5d],Owner:[I;%d,0,4660,22136]" % (0x5000 + S.idx), tick=2)
    S.watch(w, "item#1", "present", mode="seq")
    S.watch(w, "item#2", "present", mode="seq")
    S.watch(w, "item#1", "meta.DATA_ITEM", mode="seq", known=KI_LOOT)
    S.watch(w, "item#2", "meta.DATA_ITEM", mode="seq", known=KI_LOOT)
    del sk


# --------------------------------------------------------------------------------------------- MOB-04 spiders
def mob04a_spider_climbs(S):
    """A spider walks to a 4-block pillar with the bot on top and climbs it."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(0, 0, 3, 0, 3, 3, "stone")
    bot = S.bot("Cl", 0.5, 4, 3.5, yaw=180)
    sp = S.summon("spider", 0.5, 0, -2.5, f"{P}")
    S.cmd("effect give {bot:Cl} resistance 60 4 true", tick=1)
    S.record(sp, "Pos[1]", mode="ever", window=(0, 120))
    S.record(sp, "@target", mode="seq", window=(0, 100))
    S.record(sp, "@target", mode="seq", known=KI_SPIDER_TARGET)


def mob04b_spider_day_neutral(S):
    """In daylight a spider does not target the bot (SpiderTargetGoal needs brightness < 0.5)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Sn", 0.5, 0, 0.5, yaw=0)
    sp = S.summon("spider", 0.5, 0, 6.5, f"{P}")
    S.record(sp, "@target", mode="seq")
    S.record(bot, "Health", mode="changed")


def mob04c_cave_spider_poison(S):
    """A cave spider's bite poisons the bot (normal difficulty: 7 s)."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Po", 0.5, 0, 0.5, yaw=0)
    S.summon("cave_spider", 0.5, 0, 4.5, f"{P}")
    S.cmd("effect give {bot:Po} resistance 60 2 true", tick=1)
    S.watch(bot, None, "effects.poison", mode="seq")


def mob04d_spider_cobweb(S):
    """Spiders are not slowed by cobwebs (a zombie would be): a spider crosses a cobweb field to the bot."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(-2, 0, 2, 2, 0, 5, "cobweb")
    bot = S.bot("Cw", 0.5, 0, 0.5, yaw=0)
    sp = S.summon("spider", 0.5, 0, 7.5, f"{P}")
    S.cmd("effect give {bot:Cw} resistance 60 4 true", tick=1)
    S.record(sp, "Pos[2]", mode="final", tol=2.0)
    S.record(bot, "Health", mode="changed")


def mob04f_spider_leap(S):
    """A spider leaps at the bot (LeapAtTargetGoal: an upward impulse) and bites."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Lp", 0.5, 0, 0.5, yaw=0)
    sp = S.summon("spider", 0.5, 0, 6.5, f"{P}")
    S.cmd("effect give {bot:Lp} resistance 60 2 true", tick=1)
    # headline: the spider leaves the ground at some tick (leap timing is random, so not a sequence)
    S.record(sp, "Pos[1]", mode="ever", tol=0.3, window=(0, 150))
    S.record(bot, "Health", mode="changed")


# --------------------------------------------------------------------------------------------- MOB-05 enderman, silverfish
def mob05a_enderman_teleport(S):
    """An enderman hit by the bot teleports away (and becomes angry)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -48, 48, 48)
    bot = S.bot("En", 0.5, 0, 0.5, yaw=0)
    e = S.summon("enderman", 0.5, 0, 2.5, f"{P}")
    S.cmd("effect give {bot:En} resistance 60 4 true", tick=1)
    S.at(3, lambda T: (T.bot(bot).look_at_entity(T.eid(e)), T.bot(bot).attack(T.eid(e))))
    S.record(e, "Pos", mode="changed", tol=2.0, window=(0, 20))
    S.record(e, "@target", mode="seq")


def mob05b_enderman_stare(S):
    """Looking an enderman in the eyes makes it angry at the bot; a bot wearing a carved pumpkin is ignored."""
    S.rules(difficulty="normal", time=NIGHT)
    b1 = S.bot("Ey", -3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Pu", 3.5, 0, 0.5, yaw=0)
    S.fill(-1, 0, -3, 1, 4, 12, "stone")
    e1 = S.summon("enderman", -3.5, 0, 6.5, f"{P},NoAI:0b,Rotation:[180f,0f]")
    e2 = S.summon("enderman", 3.5, 0, 6.5, f"{P},Rotation:[180f,0f]")
    S.cmd("item replace entity {bot:Pu} armor.head with carved_pumpkin", tick=1)
    S.cmd("effect give {bot:Ey} resistance 60 4 true", tick=1)
    S.cmd("effect give {bot:Pu} resistance 60 4 true", tick=1)
    for b, e in ((b1, e1), (b2, e2)):
        S.every(2, 120, lambda T, b=b, e=e: T.bot(b).look_at(*_eyes(T, e)), step=1)
    S.record(e1, "@target", mode="seq")
    S.record(e2, "@target", mode="seq")


def _eyes(T, e):
    x, y, z = T.pos(e)
    if x is None:
        return (0.0, 0.0, 0.0)
    return (x, y + 2.55, z)


def mob05c_enderman_takes_block(S):
    """An enderman surrounded by grass picks up a block (EndermanTakeBlockGoal, random)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(-3, -1, -3, 3, -1, 3, "grass_block")
    S.fill(-3, 0, -3, 3, 0, 3, "grass_block")
    S.fill(-1, 0, -1, 1, 0, 1, "air")
    watcher(S, 0.5, -9.5, "Tk")
    e = S.summon("enderman", 0.5, 0, 0.5, f"{P},NoAI:0b")
    S.record(e, "carriedBlockState", mode="changed", known=KI_RANDOM)


def mob05d_enderman_water(S):
    """An enderman in water takes damage (isSensitiveToWater) and teleports out."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -48, 48, 48)
    w = watcher(S, 0.5, -7.5, "Wa")
    S.fill(-1, 0, 1, 1, 0, 3, "water")
    e = S.summon("enderman", 0.5, 0, 2.5, f"{P}")
    S.record(e, "Health", mode="changed")
    S.record(e, "Pos", mode="changed", tol=2.0)
    del w


def mob05e_silverfish_infested(S):
    """Breaking infested stone releases a silverfish."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Sf")
    # a floor it cannot merge into: on stone the silverfish vanishes back into a block at a random tick
    S.fill(-14, -1, -14, 14, -1, 14, "smooth_stone")
    S.block(0, 0, 3, "infested_stone")
    S.cmd("setblock {x0} {y0} %d air destroy" % (S.oz + 3), tick=3)
    S.watch(w, "silverfish#1", "present", mode="seq")


def mob05f_endermite_despawn(S):
    """An endermite despawns once its Lifetime reaches 2400 ticks (non-persistent ones only)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Em")
    m1 = S.summon("endermite", -1.5, 0, 2.5, "Lifetime:2385")
    m2 = S.summon("endermite", 2.5, 0, 2.5, f"Lifetime:2385,{P}")
    S.watch(w, m1, "present", mode="seq")
    S.watch(w, m2, "present", mode="seq")


# --------------------------------------------------------------------------------------------- MOB-07 slimes
def mob07a_slime_split(S):
    """A killed size-4 slime splits into smaller slimes (2-4, random count)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -9.5, "Sl")
    s = S.summon("slime", 0.5, 0, 3.5, f"{P},Size:3,NoAI:1b")
    S.cmd("kill @e[type=slime,x={x0},y={y0},z={z0},distance=..6]", tick=3)
    S.watch(w, s, "present", mode="seq")
    S.watch(w, "slime#1", "present", mode="seq")
    S.watch(w, "slime#2", "present", mode="seq")


def mob07b_slime_attacks(S):
    """A size-2 slime hops to the bot and damages it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Sa", 0.5, 0, 0.5, yaw=0)
    s = S.summon("slime", 0.5, 0, 6.5, f"{P},Size:1")
    S.record(bot, "Health", mode="changed")
    S.record(s, "Pos", mode="changed", tol=1.0)


def mob07d_magma_cube_lava(S):
    """A magma cube in lava takes no damage and does not burn."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Mc")
    S.fill(-2, 0, 1, 2, 1, 5, "glass")
    S.fill(-1, 0, 2, 1, 1, 4, "lava")
    m = S.summon("magma_cube", 0.5, 0, 3.5, f"{P},Size:1,NoAI:1b")
    S.record(m, "Health", mode="changed")
    del w


def mob07e_sulfur_cube(S):
    """A sulfur cube exists, is affected by gravity and survives the run."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Su")
    c = S.summon("sulfur_cube", 0.5, 2, 3.5, f"{P}")
    S.record(c, "Health", mode="changed")
    S.record(c, "Pos", mode="ever")
    S.watch(w, c, "present", mode="seq")


# --------------------------------------------------------------------------------------------- passive mob helpers
def uuid_ints(h):
    return "[I;" + ",".join(str(int.from_bytes(bytes.fromhex(h.uuid[i:i + 8]), "big", signed=True)) for i in range(0, 32, 8)) + "]"


def use_on(S, bot, target, tick, item, count=1, slot=0):
    """Give the bot `item` in hotbar `slot` and use it on `target` at `tick` (interact)."""
    S.cmd("item replace entity {bot:%s} hotbar.%d with %s %d" % (bot.label[:-len(str(S.idx))], slot, item, count), tick=1)
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).interact(T.eid(target))))


# --------------------------------------------------------------------------------------------- MOB-20 farm animals
def mob20a_milk_and_mooshroom(S):
    """Milking a cow with a bucket gives milk; a bowl on a mooshroom gives mushroom stew; shears turn a mooshroom
    into a cow."""
    S.rules(difficulty="normal", time=DAY)
    b1 = S.bot("Mi", -3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Ms", 3.5, 0, 0.5, yaw=0)
    cow = S.summon("cow", -3.5, 0, 2.5, f"{P},NoAI:1b")
    m = S.summon("mooshroom", 3.5, 0, 2.5, f"{P},NoAI:1b")
    use_on(S, b1, cow, 4, "bucket")
    use_on(S, b2, m, 4, "bowl")
    S.cmd("item replace entity {bot:Ms} hotbar.1 with shears", tick=1)
    S.at(8, lambda T: T.bot(b2).hotbar(1))
    S.at(10, lambda T: (T.bot(b2).look_at_entity(T.eid(m)), T.bot(b2).interact(T.eid(m))))
    S.watch(b1, None, "slot.36", mode="seq")
    S.watch(b2, None, "slot.36", mode="seq")
    S.watch(b2, m, "present", mode="seq")
    S.watch(b2, "cow#1", "present", mode="seq")


def mob20b_sheep_shear_dye(S):
    """Shearing a sheep (Sheared, wool drops), dyeing another one red."""
    S.rules(difficulty="normal", time=DAY)
    b1 = S.bot("Sh", -3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Dy", 3.5, 0, 0.5, yaw=0)
    s1 = S.summon("sheep", -3.5, 0, 2.5, f"{P},NoAI:1b,Color:0b")
    s2 = S.summon("sheep", 3.5, 0, 2.5, f"{P},NoAI:1b,Color:0b")
    use_on(S, b1, s1, 4, "shears")
    use_on(S, b2, s2, 4, "red_dye")
    S.record(s1, "Sheared", mode="seq")
    S.record(s2, "Color", mode="seq")
    S.watch(b1, s1, "meta.DATA_WOOL_ID", mode="seq")


def mob20c_sheep_breed_color(S):
    """A red and a yellow sheep fed wheat breed; the lamb is orange (dye mixing)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Br", 0.5, 0, 0.5, yaw=0)
    a = S.summon("sheep", -0.5, 0, 3.5, f"{P},Color:14b")
    b = S.summon("sheep", 1.5, 0, 3.5, f"{P},Color:4b")
    use_on(S, bot, a, 3, "wheat", 4)
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(b)), T.bot(bot).interact(T.eid(b))))
    S.record(a, "InLove", mode="changed", window=(0, 10))
    S.watch(bot, "sheep#1", "present", "meta.DATA_WOOL_ID", "meta.DATA_BABY_ID", mode="seq")


def mob20d_pig_saddle_lightning(S):
    """A bot saddles a pig; lightning turns another pig into a zombified piglin."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Pg", -3.5, 0, 0.5, yaw=0)
    p1 = S.summon("pig", -3.5, 0, 2.5, f"{P},NoAI:1b")
    p2 = S.summon("pig", 4.5, 0, 4.5, f"{P},NoAI:1b")
    use_on(S, bot, p1, 4, "saddle")
    S.cmd("summon lightning_bolt %.1f %d %.1f" % (S.ox + 4.5, L.Y0, S.oz + 4.5), tick=3)
    S.record(p1, "equipment.saddle.id", mode="final")
    S.watch(bot, p2, "present", mode="seq")
    S.watch(bot, "zombified_piglin#1", "present", mode="seq")


def mob20e_chicken_egg_fall(S):
    """A chicken lays an egg when EggLayTime runs out; a falling chicken flaps (slow fall)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Ck")
    S.summon("chicken", -2.5, 0, 2.5, f"{P},NoAI:1b,EggLayTime:5")
    c2 = S.summon("chicken", 2.5, 8, 2.5, f"{P},NoAI:1b")
    S.watch(w, "item#1", "present", "meta.DATA_ITEM", mode="seq")
    S.record(c2, "Pos", "Motion", tol=1e-9, window=(0, 40))


# --------------------------------------------------------------------------------------------- MOB-22 tameables
def mob22a_wolf_anger(S):
    """Hitting a wolf makes it angry: it targets the bot and bites back."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Wo", 0.5, 0, 0.5, yaw=0)
    wf = S.summon("wolf", 0.5, 0, 2.5, f"{P}")
    S.at(3, lambda T: (T.bot(bot).look_at_entity(T.eid(wf)), T.bot(bot).attack(T.eid(wf))))
    S.record(wf, "@target", mode="ever")
    S.record(bot, "Health", mode="ever")


def mob22b_wolf_armor(S):
    """The owner puts wolf armor on a tame wolf (body slot)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Wa", 0.5, 0, 0.5, yaw=0)
    wf = S.summon("wolf", 0.5, 0, 2.5, f"{P},NoAI:1b,Owner:{uuid_ints(bot)}")
    use_on(S, bot, wf, 4, "wolf_armor")
    S.record(wf, "equipment.body.id", mode="final")
    S.watch(bot, wf, "equipment.body", mode="seq")


def mob22c_variants(S):
    """Wolf and cat variants are kept and sent to the client."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Va")
    wf = S.summon("wolf", -2.5, 0, 2.5, f'{P},NoAI:1b,variant:"minecraft:snowy"')
    ct = S.summon("cat", 2.5, 0, 2.5, f'{P},NoAI:1b,variant:"minecraft:calico"')
    S.record(wf, "variant", mode="final")
    S.record(ct, "variant", mode="final")
    S.watch(w, wf, "meta.DATA_VARIANT_ID", mode="seq")
    S.watch(w, ct, "meta.DATA_VARIANT_ID", mode="seq")


def mob22d_cat_sit(S):
    """The owner orders a tame cat to sit (interact with an empty hand)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Si", 0.5, 0, 0.5, yaw=0)
    ct = S.summon("cat", 0.5, 0, 2.5, f"{P},Owner:{uuid_ints(bot)}")
    S.at(4, lambda T: (T.bot(bot).look_at_entity(T.eid(ct)), T.bot(bot).interact(T.eid(ct))))
    S.record(ct, "Sitting", mode="final")
    S.watch(bot, ct, "meta.DATA_FLAGS_ID", mode="seq")


def mob22f_ocelot_trust(S):
    """Feeding cod to an ocelot until it trusts the bot (1/3 chance per cod)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Oc", 0.5, 0, 0.5, yaw=0)
    oc = S.summon("ocelot", 0.5, 0, 3.5, f"{P}")
    S.cmd("item replace entity {bot:Oc} hotbar.0 with cod 16", tick=1)
    S.every(4, 64, lambda T: (T.bot(bot).look_at_entity(T.eid(oc)), T.bot(bot).interact(T.eid(oc))), step=4)
    S.record(oc, "Trusting", mode="final")


def mob22g_parrot_shoulder(S):
    """A tame parrot lands on its standing owner's shoulder (the parrot entity is removed, the player keeps it)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Pa", 0.5, 0, 0.5, yaw=0)
    pa = S.summon("parrot", 0.5, 0, 2.5, f"{P},Owner:{uuid_ints(bot)}")
    S.watch(bot, pa, "present", mode="ever", known=KI_RANDOM)   # landing time is random; seen on both sides


def mob22h_fox_pickup(S):
    """A fox picks up an item lying next to it and holds it in its mouth."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Fx")
    fx = S.summon("fox", 0.5, 0, 2.5, f"{P}")
    S.summon("item", 1.5, 0, 2.5, 'Item:{id:"minecraft:sweet_berries",count:1},PickupDelay:0', tick=2)
    S.record(fx, "equipment.mainhand.id", mode="final")
    del w


# --------------------------------------------------------------------------------------------- MOB-24 golems
def mob24a_iron_golem_fights(S):
    """An iron golem attacks a zombie nearby and kills it."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -9.5, "Ig")
    S.summon("iron_golem", 0.5, 0, 0.5, f"{P}")
    z = S.summon("zombie", 0.5, 0, 6.5, f"{P}")
    S.record(z, "Health", mode="changed")
    S.watch(w, z, "present", mode="seq")


def mob24b_build_iron_golem(S):
    """Placing a carved pumpkin on a T of iron blocks builds an iron golem (PlayerCreated)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Bg")
    S.block(0, 0, 3, "iron_block")
    S.fill(-1, 1, 3, 1, 1, 3, "iron_block")
    S.cmd("setblock %d %d %d carved_pumpkin[facing=north]" % S.abs(0, 2, 3), tick=3)
    S.watch(w, "iron_golem#1", "present", mode="seq")
    S.watch(w, None, S.blk(0, 2, 3), mode="seq")


def mob24c_snow_golem(S):
    """A snow golem throws snowballs at a zombie; shears remove its pumpkin."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Sg", -4.5, 0, 0.5, yaw=0, gamemode="creative")
    g = S.summon("snow_golem", 0.5, 0, 0.5, f"{P}")
    S.summon("zombie", 0.5, 0, 8.5, f"{P},NoAI:1b")
    S.cmd("item replace entity {bot:Sg} hotbar.0 with shears", tick=1)
    S.at(60, lambda T: (T.bot(bot).look_at_entity(T.eid(g)), T.bot(bot).interact(T.eid(g))))
    S.watch(bot, "snowball#1", "present", mode="seq")
    S.record(g, "Pumpkin", mode="final")


SCENARIOS = [
    ("mob01b_zombie_sun_burn", mob01b_zombie_sun_burn, 300),
    ("mob01d_zombie_breaks_door", mob01d_zombie_breaks_door, 600),
    ("mob01e_baby_zombie", mob01e_baby_zombie, 200),
    ("mob01f_zombie_villager_cure", mob01f_zombie_villager_cure, 80),
    ("mob01g_villager_infection", mob01g_villager_infection, 200),
    ("mob01h_drowning_conversion", mob01h_drowning_conversion, 80),
    ("mob01i_drowned_trident", mob01i_drowned_trident, 200),
    ("mob01j_zombie_pickup", mob01j_zombie_pickup, 30),
    ("mob01k_giant", mob01k_giant, 40),
    ("mob02a_skeleton_shoots_bot", mob02a_skeleton_shoots_bot, 200),
    ("mob02b_tipped_arrows", mob02b_tipped_arrows, 200),
    ("mob02c_skeleton_sword", mob02c_skeleton_sword, 200),
    ("mob02d_stray_conversion", mob02d_stray_conversion, 460),
    ("mob02e_skeleton_sun_burn", mob02e_skeleton_sun_burn, 300),
    ("mob02f_spider_jockey", mob02f_spider_jockey, 200),
    ("mob02g_wither_skeleton_hit", mob02g_wither_skeleton_hit, 200),
    ("mob03a_creeper_explodes", mob03a_creeper_explodes, 200),
    ("mob03a_creeper_flint", mob03a_creeper_flint, 60),
    ("mob03c_charged_creeper", mob03c_charged_creeper, 30),
    ("mob03d_creeper_fears_cat", mob03d_creeper_fears_cat, 200),
    ("mob03e_creeper_disc", mob03e_creeper_disc, 30),
    ("mob04a_spider_climbs", mob04a_spider_climbs, 200),
    ("mob04b_spider_day_neutral", mob04b_spider_day_neutral, 200),
    ("mob04c_cave_spider_poison", mob04c_cave_spider_poison, 200),
    ("mob04d_spider_cobweb", mob04d_spider_cobweb, 200),
    ("mob04f_spider_leap", mob04f_spider_leap, 200),
    ("mob05a_enderman_teleport", mob05a_enderman_teleport, 60),
    ("mob05b_enderman_stare", mob05b_enderman_stare, 120),
    ("mob05c_enderman_takes_block", mob05c_enderman_takes_block, 400),
    ("mob05d_enderman_water", mob05d_enderman_water, 60),
    ("mob05e_silverfish_infested", mob05e_silverfish_infested, 30),
    ("mob05f_endermite_despawn", mob05f_endermite_despawn, 30),
    ("mob07a_slime_split", mob07a_slime_split, 30),
    ("mob07b_slime_attacks", mob07b_slime_attacks, 300),
    ("mob07d_magma_cube_lava", mob07d_magma_cube_lava, 60),
    ("mob07e_sulfur_cube", mob07e_sulfur_cube, 100),
    ("mob20a_milk_and_mooshroom", mob20a_milk_and_mooshroom, 30),
    ("mob20b_sheep_shear_dye", mob20b_sheep_shear_dye, 30),
    ("mob20c_sheep_breed_color", mob20c_sheep_breed_color, 300),
    ("mob20d_pig_saddle_lightning", mob20d_pig_saddle_lightning, 30),
    ("mob20e_chicken_egg_fall", mob20e_chicken_egg_fall, 40),
    ("mob22a_wolf_anger", mob22a_wolf_anger, 200),
    ("mob22b_wolf_armor", mob22b_wolf_armor, 20),
    ("mob22c_variants", mob22c_variants, 10),
    ("mob22d_cat_sit", mob22d_cat_sit, 20),
    ("mob22f_ocelot_trust", mob22f_ocelot_trust, 70),
    ("mob22g_parrot_shoulder", mob22g_parrot_shoulder, 400),
    ("mob22h_fox_pickup", mob22h_fox_pickup, 200),
    ("mob24a_iron_golem_fights", mob24a_iron_golem_fights, 200),
    ("mob24b_build_iron_golem", mob24b_build_iron_golem, 20),
    ("mob24c_snow_golem", mob24c_snow_golem, 100),
]


SCENARIOS = [(n, ground(f), t) for n, f, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
