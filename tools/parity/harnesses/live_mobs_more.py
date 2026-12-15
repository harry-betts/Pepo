"""Mob smoke scenarios, second set (Pass A, L1): illagers, nether mobs, bosses, aquatic mobs, horses, bees, misc
animals, villagers, wandering traders and other entities. Same method as `live_mobs.py` (headline outcome compared on
vanilla 26.3 and Pumpkin with a bot; see METHODS.md "Writing a live scenario"). `LIVE_ONLY=<name,...>` selects."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import DAY, KI_RANDOM, NIGHT, P, eq, ground, use_on, uuid_ints, watcher  # noqa: E402

KI_GAP = "B1: KI live_mobs: mob gaps (rows left at L0)"

NAME = "live_mobs_more"
AREA = "mob behaviour smoke scenarios, second set (MOB sub-rows, L1): live vanilla server vs Pumpkin with a bot"

RES = "effect give {bot:%s} resistance 120 2 true"   # 60 %: damage still shows


def tough(S, bot_label, tick=1):
    S.cmd(RES % bot_label, tick=tick)


# --------------------------------------------------------------------------------------------- MOB-06 illagers
def mob06a_pillager_crossbow(S):
    """A pillager with a crossbow shoots the bot."""
    S.rules(difficulty="normal", time=NIGHT)
    # the pillager stands at z=9.5, past the default floor (+-8): without this it fell, on both servers
    S.fill(-6, -1, -3, 6, -1, 12, "stone")
    bot = S.bot("Pi", 0.5, 0, 0.5, yaw=0)
    S.summon("pillager", 0.5, 0, 9.5, f"{P},equipment:{{{eq('mainhand', 'crossbow')}}},Rotation:[180f,0f]")
    tough(S, "Pi")
    S.watch(bot, "arrow#1", "present", mode="ever")
    S.watch(bot, None, "health", mode="ever")


def mob06b_vindicator(S):
    """A vindicator with an iron axe walks to the bot and hits it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Vi", 0.5, 0, 0.5, yaw=0)
    S.summon("vindicator", 0.5, 0, 6.5, f"{P},equipment:{{{eq('mainhand', 'iron_axe')}}}")
    tough(S, "Vi")
    S.watch(bot, None, "health", mode="ever")


def mob06c_evoker_spells(S):
    """An evoker attacks the bot with fangs and summons vexes."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Ev", 0.5, 0, 0.5, yaw=0)
    S.summon("evoker", 0.5, 0, 8.5, f"{P}")
    tough(S, "Ev")
    S.watch(bot, "evoker_fangs#1", "present", mode="ever")
    S.watch(bot, "vex#1", "present", mode="ever")


def mob06d_evoker_totem(S):
    """A killed evoker drops a totem of undying."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "To")
    S.summon("evoker", 0.5, 0, 2.5, f"{P},NoAI:1b")
    S.cmd("kill @e[type=evoker,x={x0},y={y0},z={z0},distance=..5]", tick=3)
    S.watch(w, "item#1", "present", "meta.DATA_ITEM", mode="seq")


def mob06e_illusioner(S):
    """An illusioner shoots the bot with its bow."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Il", 0.5, 0, 0.5, yaw=0)
    S.summon("illusioner", 0.5, 0, 9.5, f"{P},equipment:{{{eq('mainhand', 'bow')}}}")
    tough(S, "Il")
    S.watch(bot, "arrow#1", "present", mode="ever")


def mob06f_ravager(S):
    """A ravager charges the bot and hits it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Ra", 0.5, 0, 0.5, yaw=0)
    S.summon("ravager", 0.5, 0, 7.5, f"{P}")
    tough(S, "Ra")
    S.watch(bot, None, "health", mode="ever")


def mob06g_vex(S):
    """A vex flies through walls at the bot; a vex at the end of its life takes damage and dies."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Vx", 0.5, 0, 0.5, yaw=0)
    v1 = S.summon("vex", 0.5, 1, 6.5, f"{P}")
    v2 = S.summon("vex", 6.5, 1, 6.5, f"{P},NoAI:1b,life_ticks:5")
    tough(S, "Vx")
    # whether the vex charges and hits inside the window is chance on both servers: vanilla's first hit came at tick 20,
    # 109, 183, 254 and 280 in five runs and not at all in a sixth (it never charged, only drifted off); Pumpkin's at
    # tick 20..311, none in two of seven. Charge goal, move control and goal priorities are the same as vanilla's.
    S.watch(bot, None, "health", mode="ever", known=KI_RANDOM)
    S.record(v2, "Health", mode="changed")


def mob06h_witch(S):
    """A witch throws splash potions at the bot."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Wt", 0.5, 0, 0.5, yaw=0)
    S.summon("witch", 0.5, 0, 7.5, f"{P}")
    tough(S, "Wt")
    S.watch(bot, "splash_potion#1", "present", mode="ever")


# --------------------------------------------------------------------------------------------- MOB-08 piglins
def mob08a_piglin_barter(S):
    """A piglin given a gold ingot admires it and throws out barter loot."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Ba", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    pg = S.summon("piglin", 0.5, 0, 2.5, f"{P},IsImmuneToZombification:1b")
    use_on(S, bot, pg, 4, "gold_ingot")
    S.record(pg, "equipment.offhand.id", mode="seq")
    S.watch(bot, "item#1", "pos", mode="tick", known="D1: PROBE (round 8): per-tick view of the item, compare the vanishing tick and position with vanilla")
    S.watch(bot, "item#1", "present", mode="seq",
            known="D1: the barter loot item is a random draw (loot table roll): a piglin or the bot collects some results (gold, food) and not others, so the item's presence history differs by loot")


def mob08b_piglin_gold_armor(S):
    """A piglin attacks a bot without gold armor and ignores one wearing a golden helmet."""
    S.rules(difficulty="normal", time=DAY)
    b1 = S.bot("Ng", -3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Gh", 3.5, 0, 0.5, yaw=0)
    S.fill(-1, 0, -2, 1, 3, 10, "stone")
    p1 = S.summon("piglin", -3.5, 0, 6.5, f"{P},IsImmuneToZombification:1b,equipment:{{{eq('mainhand', 'golden_sword')}}}")
    p2 = S.summon("piglin", 3.5, 0, 6.5, f"{P},IsImmuneToZombification:1b,equipment:{{{eq('mainhand', 'golden_sword')}}}")
    S.cmd("item replace entity {bot:Gh} armor.head with golden_helmet", tick=0)
    tough(S, "Ng")
    tough(S, "Gh")
    S.record(p1, "@target", mode="ever")
    S.record(p2, "@target", mode="seq", known=KI_RANDOM)


def mob08c_piglin_anger_sharing(S):
    """Hitting one piglin makes the nearby piglins angry at the bot too. The hit comes at tick 30 and by command: the others are
    taken from the hit piglin's `NEARBY_ADULT_PIGLINS` memory, which is empty before its first sensor scan (a random tick in
    0..19, D1), and the strolling piglin could be out of the bot's reach (see `live_l2_mobs_a` `mob08c_piglin_anger_sharing`)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("As", 0.5, 0, 0.5, yaw=0)
    S.cmd("item replace entity {bot:As} armor.head with golden_helmet", tick=0)
    p1 = S.summon("piglin", 0.5, 0, 2.5, f"{P},IsImmuneToZombification:1b")
    p2 = S.summon("piglin", 4.5, 0, 6.5, f"{P},IsImmuneToZombification:1b")
    tough(S, "As")
    u = p1.uuid
    S.cmd(f"damage {u[0:8]}-{u[8:12]}-{u[12:16]}-{u[16:20]}-{u[20:32]} 1 minecraft:player_attack by {{bot:As}}", tick=30)
    S.record(p1, "@target", mode="seq")
    S.record(p2, "@target", mode="seq")
    del bot


def mob08d_piglin_pickup(S):
    """A piglin picks up a gold ingot lying near it."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Pp")
    pg = S.summon("piglin", 0.5, 0, 2.5, f"{P},IsImmuneToZombification:1b,CanPickUpLoot:1b")
    S.summon("item", 2.5, 0, 2.5, 'Item:{id:"minecraft:gold_ingot",count:1},PickupDelay:0', tick=2)
    S.record(pg, "equipment.offhand.id", mode="seq")
    del w


def mob08e_piglin_hunts_hoglin(S):
    """An adult piglin hunts a baby hoglin."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -9.5, "Hh")
    pg = S.summon("piglin", 0.5, 0, 0.5, f"{P},IsImmuneToZombification:1b,equipment:{{{eq('mainhand', 'golden_sword')}}}")
    hg = S.summon("hoglin", 0.5, 0, 5.5, f"{P},IsImmuneToZombification:1b,Age:-24000,NoAI:1b")
    S.record(hg, "Health", mode="changed", known=KI_RANDOM)
    del w, pg


def mob08f_piglin_zombification(S):
    """A piglin in the overworld turns into a zombified piglin after 300 ticks."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Zo")
    pg = S.summon("piglin", 0.5, 0, 2.5, f"{P},NoAI:0b,TimeInOverworld:280")
    S.watch(w, pg, "present", mode="seq")
    S.watch(w, "zombified_piglin#1", "present", mode="seq")


def mob08g_piglin_brute(S):
    """A piglin brute with a golden axe attacks the bot (gold armor does not help)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Bt", 0.5, 0, 0.5, yaw=0)
    S.cmd("item replace entity {bot:Bt} armor.head with golden_helmet", tick=0)
    S.summon("piglin_brute", 0.5, 0, 6.5, f"{P},IsImmuneToZombification:1b,equipment:{{{eq('mainhand', 'golden_axe')}}}")
    tough(S, "Bt")
    S.watch(bot, None, "health", mode="ever")


# --------------------------------------------------------------------------------------------- MOB-09 hoglin, strider
def mob09a_hoglin_repellent(S):
    """A hoglin attacks the bot, but not when a warped fungus is next to it (repellent)."""
    S.rules(difficulty="normal", time=DAY)
    b1 = S.bot("Ho", -4.5, 0, 0.5, yaw=0)
    b2 = S.bot("Rp", 4.5, 0, 0.5, yaw=0)
    S.fill(-1, 0, -2, 1, 3, 10, "stone")
    S.fill(3, -1, 6, 6, -1, 9, "crimson_nylium")
    S.block(5, 0, 8, "warped_fungus")
    h1 = S.summon("hoglin", -4.5, 0, 6.5, f"{P},IsImmuneToZombification:1b")
    h2 = S.summon("hoglin", 4.5, 0, 6.5, f"{P},IsImmuneToZombification:1b")
    tough(S, "Ho")
    tough(S, "Rp")
    S.record(h1, "@target", mode="seq")
    # Vanilla hoglin sensors start at a random delay (`Sensor.randomlyDelayStart`, nextInt(20) each from Entity.random): when the
    # NEAREST_PLAYERS sensor fires before HOGLIN_SPECIFIC_SENSOR finds the fungus, the hoglin by the fungus briefly targets the bot
    # until `BecomePassiveIfMemoryPresent` pacifies it (seen on either server, ticks 2-26). The pacified end state is compared.
    S.record(h2, "@target", mode="final")


def mob09b_hoglin_zoglin(S):
    """A hoglin in the overworld becomes a zoglin after 300 ticks."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Zg")
    hg = S.summon("hoglin", 0.5, 0, 2.5, f"{P},TimeInOverworld:280")
    S.watch(w, hg, "present", mode="seq")
    S.watch(w, "zoglin#1", "present", mode="seq")


def mob09c_strider_lava(S):
    """A strider stands on lava (does not sink) and shivers out of it."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Sd")
    S.fill(-2, -1, 1, 2, -1, 5, "lava")
    s1 = S.summon("strider", 0.5, 0, 3.5, f"{P},NoAI:1b")
    s2 = S.summon("strider", 5.5, 0, 3.5, f"{P},NoAI:1b")
    S.record(s1, "Pos[1]", mode="final", tol=0.2)
    S.record(s1, "Health", mode="changed")
    S.watch(w, s2, "meta.DATA_SUFFOCATING", mode="seq")


def mob09d_strider_saddle(S):
    """A bot saddles a strider."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Ss", 0.5, 0, 0.5, yaw=0)
    s = S.summon("strider", 0.5, 0, 2.5, f"{P},NoAI:1b")
    use_on(S, bot, s, 4, "saddle")
    S.record(s, "equipment.saddle.id", mode="final")


def mob09e_strider_jockey(S):
    """A strider jockey: a zombified piglin riding a strider (summoned with a passenger)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Sj")
    s = S.summon("strider", 0.5, 0, 2.5, f'{P},Passengers:[{{id:"minecraft:zombified_piglin",{P}}}]')
    S.record(s, "Passengers[0].id", mode="final")
    del w


# --------------------------------------------------------------------------------------------- MOB-10 ghast, blaze, breeze
def mob10a_ghast_fireball(S):
    """A ghast shoots a fireball at the bot."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -48, 48, 48)
    bot = S.bot("Gs", 0.5, 0, 0.5, yaw=0)
    S.summon("ghast", 0.5, 6, 16.5, f"{P}")
    tough(S, "Gs")
    S.watch(bot, "fireball#1", "present", mode="ever", known=KI_RANDOM)


def mob10b_blaze(S):
    """A blaze shoots small fireballs at the bot."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Bz", 0.5, 0, 0.5, yaw=0)
    S.summon("blaze", 0.5, 0, 9.5, f"{P}")
    tough(S, "Bz")
    S.watch(bot, "small_fireball#1", "present", mode="ever")


def mob10c_happy_ghast_harness(S):
    """A bot puts a harness on a happy ghast."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Hg", 0.5, 0, 0.5, yaw=0)
    g = S.summon("happy_ghast", 0.5, 0, 4.5, f"{P},NoAI:1b")
    use_on(S, bot, g, 4, "white_harness")
    S.record(g, "equipment.body.id", mode="final")


def mob10d_breeze(S):
    """A breeze shoots wind charges at the bot."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Bw", 0.5, 0, 0.5, yaw=0)
    S.summon("breeze", 0.5, 0, 8.5, f"{P}")
    tough(S, "Bw")
    S.watch(bot, "breeze_wind_charge#1", "present", mode="ever")


# --------------------------------------------------------------------------------------------- MOB-11 wither, MOB-13 shulker
def mob11a_wither_build(S):
    """A bot places the last wither skeleton skull on a soul sand T: a wither is summoned (vanilla only summons on
    an entity's placement, `setPlacedBy`, not on `/setblock`)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -48, 48, 48)
    bot = S.bot("Wb", 0.5, 0, 2.5, yaw=0, gamemode="creative")
    S.block(0, 0, 6, "soul_sand")
    S.fill(-1, 1, 6, 1, 1, 6, "soul_sand")
    S.block(-1, 2, 6, "wither_skeleton_skull")
    S.block(1, 2, 6, "wither_skeleton_skull")
    S.cmd("item replace entity {bot:Wb} hotbar.0 with wither_skeleton_skull", tick=1)
    X, Y, Z = S.abs(0, 1, 6)
    S.at(4, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1)))
    S.watch(bot, "wither#1", "present", mode="ever")


def mob13c_shulker_bullet(S):
    """A shulker fires a homing bullet at the bot. Whether that bullet arrives inside the window is random (first shot at
    tick 30, 37 and 129 in three vanilla runs, and the bullet can wander back into the shulker), so Levitation from a
    bullet is checked on a second bot, out of the shulker's range, with a summoned bullet that falls on it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Sb", 0.5, 0, 0.5, yaw=0)
    S.summon("shulker", 0.5, 0, 6.5, f"{P}")
    tough(S, "Sb")
    S.watch(bot, "shulker_bullet#1", "present", mode="ever")
    S.watch(bot, None, "effects.levitation", mode="ever", known=KI_RANDOM)
    drop = S.bot("Sd", 12.5, 0, -10.5, yaw=0)
    S.summon("shulker_bullet", 12.5, 3, -10.5, tick=5)
    S.watch(drop, None, "effects.levitation", mode="ever")


def mob13d_shulker_color(S):
    """Shulker color and attach face are kept."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Sc")
    sh = S.summon("shulker", 0.5, 0, 2.5, f"{P},NoAI:1b,Color:3b")
    S.record(sh, "Color", "AttachFace", mode="final")
    S.watch(w, sh, "meta.DATA_COLOR", mode="seq")


# --------------------------------------------------------------------------------------------- MOB-14 warden, 15 creaking, 16 phantom
def mob14b_warden_attack(S):
    """A warden next to the bot attacks it (and Darkness pulses)."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Wd", 0.5, 0, 0.5, yaw=0)
    S.summon("warden", 0.5, 0, 4.5, f"{P}")
    tough(S, "Wd")
    S.cmd("item replace entity {bot:Wd} hotbar.0 with snowball 16", tick=1)
    S.every(10, 100, lambda T: T.bot(bot).use_item(), step=10)
    S.watch(bot, None, "health", mode="ever")


def mob15a_creaking_frozen(S):
    """A creaking does not move while the bot looks at it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Cg", 0.5, 0, 0.5, yaw=0)
    c = S.summon("creaking", 0.5, 0, 8.5, f"{P}")
    tough(S, "Cg")
    S.every(1, 120, lambda T: T.bot(bot).look_at(*(lambda p: (p[0], p[1] + 2.0, p[2]) if p[0] is not None else (0.0, 0.0, 0.0))(T.pos(c))))
    S.record(c, "Pos", mode="changed", tol=0.5)


def mob16b_phantom(S):
    """A phantom swoops at the bot and bites it."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -48, 48, 48)
    bot = S.bot("Ph", 0.5, 0, 0.5, yaw=0)
    S.summon("phantom", 0.5, 10, 6.5, f"{P}")
    tough(S, "Ph")
    S.watch(bot, None, "health", mode="ever")


def mob16c_phantom_sun(S):
    """A phantom burns in daylight."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Pn")
    ph = S.summon("phantom", 0.5, 3, 2.5, f"{P},NoAI:1b")
    S.record(ph, "Health", mode="changed")
    del w


# --------------------------------------------------------------------------------------------- MOB-17 guardians, 18 squid/dolphin, 19 small aquatics
def _pool(S, x0, z0, x1, z1, depth=3):
    S.fill(x0 - 1, -1, z0 - 1, x1 + 1, depth, z1 + 1, "glass")
    S.fill(x0, 0, z0, x1, depth, z1, "water")


def mob17a_guardian_beam(S):
    """A guardian locks its beam onto a bot in the water and damages it."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -3, -1, 3, 8)
    bot = S.bot("Gu", 0.5, 0, 0.5, yaw=0)
    g = S.summon("guardian", 0.5, 1, 6.5, f"{P}")
    tough(S, "Gu")
    S.watch(bot, None, "health", mode="ever")
    S.watch(bot, g, "meta.DATA_ID_ATTACK_TARGET", mode="ever")


def mob17b_guardian_thorns(S):
    """Hitting a guardian whose spikes are out hurts the attacker (thorns)."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -2, -1, 2, 4)
    bot = S.bot("Th", 0.5, 0, 0.5, yaw=0)
    g = S.summon("guardian", 0.5, 0, 2.5, f"{P},NoAI:1b")
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(g)), T.bot(bot).attack(T.eid(g))))
    S.watch(bot, None, "health", mode="ever")


def mob17c_elder_fatigue(S):
    """An elder guardian gives nearby players Mining Fatigue."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Mf", 0.5, 0, 0.5, yaw=0)
    S.summon("elder_guardian", 0.5, 0, 8.5, f"{P},NoAI:1b")
    S.watch(bot, None, "effects.mining_fatigue", mode="seq")


def mob17e_guardian_flop(S):
    """A guardian on land flops (jumps)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Gf")
    g = S.summon("guardian", 0.5, 0, 2.5, f"{P}")
    S.record(g, "Pos[1]", mode="ever", tol=0.2)
    del w


def mob18a_squid_ink(S):
    """A squid hit by the bot squirts ink."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -2, 1, 2, 5)
    bot = S.bot("Sq", 0.5, 0, -1.5, yaw=0)
    sq = S.summon("squid", 0.5, 1, 1.5, f"{P}")
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(sq)), T.bot(bot).attack(T.eid(sq))))
    S.record(sq, "Health", mode="changed")
    S.record(sq, "Pos", mode="changed", tol=0.5)


def mob18d_dolphin_moisture(S):
    """A dolphin out of water dries out (Moistness decreases)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Do")
    d = S.summon("dolphin", 0.5, 0, 2.5, f"{P}")
    S.record(d, "Moistness", mode="changed")
    del w


def mob19b_pufferfish(S):
    """A pufferfish puffs up when the bot is near and poisons it on contact."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -2, -1, 2, 3)
    bot = S.bot("Pf", 0.5, 0, 0.5, yaw=0)
    pf = S.summon("pufferfish", 0.5, 0, 1.0, f"{P}")
    S.record(pf, "PuffState", mode="ever")
    S.watch(bot, None, "effects.poison", mode="ever")


def mob19c_tadpole_grows(S):
    """A tadpole about to grow up becomes a frog."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -1, 1, 1, 3, depth=1)
    w = watcher(S, 0.5, -7.5, "Tp")
    t = S.summon("tadpole", 0.5, 0, 2.5, f"{P},Age:23990")
    S.watch(w, t, "present", mode="seq")
    S.watch(w, "frog#1", "present", mode="seq")


def mob19e_axolotl_bucket(S):
    """A bot scoops an axolotl into a water bucket."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -1, 1, 1, 3, depth=1)
    bot = S.bot("Ax", 0.5, 0, -1.5, yaw=0)
    a = S.summon("axolotl", 0.5, 0, 2.0, f"{P},NoAI:1b,Variant:2")
    use_on(S, bot, a, 4, "water_bucket")
    S.watch(bot, a, "present", mode="seq")
    S.watch(bot, None, "slot.36", mode="changed")


def mob19a_cod_bucket(S):
    """A bot scoops a cod into a water bucket."""
    S.rules(difficulty="normal", time=NIGHT)
    _pool(S, -1, 1, 1, 3, depth=1)
    bot = S.bot("Co", 0.5, 0, -1.5, yaw=0)
    c = S.summon("cod", 0.5, 0, 2.0, f"{P},NoAI:1b")
    use_on(S, bot, c, 4, "water_bucket")
    S.watch(bot, c, "present", mode="seq")
    S.watch(bot, None, "slot.36", mode="changed")


def mob19f_turtle_scute(S):
    """A baby turtle growing up drops a turtle scute."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Tu")
    S.summon("turtle", 0.5, 0, 2.5, f"{P},NoAI:1b,Age:-2")
    S.watch(w, "item#1", "present", "meta.DATA_ITEM", mode="seq")


# --------------------------------------------------------------------------------------------- MOB-21 horses
def mob21c_donkey_chest(S):
    """A bot puts a chest on its tame donkey."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Dk", 0.5, 0, 0.5, yaw=0)
    d = S.summon("donkey", 0.5, 0, 2.5, f"{P},NoAI:1b,Tame:1b,Owner:{uuid_ints(bot)}")
    use_on(S, bot, d, 4, "chest")
    S.record(d, "ChestedHorse", mode="final")


def mob21a_horse_feed(S):
    """Feeding an untamed horse golden carrots raises its temper (taming progress)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Hf", 0.5, 0, 0.5, yaw=0)
    h = S.summon("horse", 0.5, 0, 2.5, f"{P},NoAI:1b,Temper:0")
    use_on(S, bot, h, 4, "golden_carrot", 4)
    S.record(h, "Temper", mode="final")


def mob21d_llama_spit(S):
    """A llama hit by the bot spits at it."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Ll", 0.5, 0, 0.5, yaw=0)
    ll = S.summon("llama", 0.5, 0, 4.5, f"{P}")
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(ll)), T.bot(bot).attack(T.eid(ll))))
    S.watch(bot, "llama_spit#1", "present", mode="ever")


def mob21f_skeleton_trap(S):
    """A skeleton trap horse near a player strikes lightning and spawns skeleton horsemen."""
    S.rules(difficulty="hard", time=NIGHT)
    bot = S.bot("Tp", 0.5, 0, 0.5, yaw=0)
    tough(S, "Tp")
    S.summon("skeleton_horse", 0.5, 0, 6.5, f"{P},SkeletonTrap:1b")
    S.watch(bot, "lightning_bolt#1", "present", mode="seq")
    S.watch(bot, "skeleton#1", "present", mode="seq")


def mob21e_camel(S):
    """A camel exists, sits/stands (pose) and keeps its saddle."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Cm", 0.5, 0, 0.5, yaw=0)
    c = S.summon("camel", 0.5, 0, 3.5, f"{P},NoAI:1b,Tame:1b,Owner:{uuid_ints(bot)}")
    use_on(S, bot, c, 4, "saddle")
    S.record(c, "equipment.saddle.id", mode="final")


# --------------------------------------------------------------------------------------------- MOB-23 bees
def mob23c_bee_anger(S):
    """A bee hit by the bot gets angry, stings it (Poison) and loses its stinger."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Be", 0.5, 0, 0.5, yaw=0)
    b = S.summon("bee", 0.5, 1, 2.5, f"{P}")
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(b)), T.bot(bot).attack(T.eid(b))))
    S.record(b, "HasStung", mode="ever")
    S.watch(bot, None, "effects.poison", mode="ever")


def mob23f_bee_nbt(S):
    """Bee NBT fields are kept (nectar, stung, cannot-enter-hive ticks)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Bn")
    b = S.summon("bee", 0.5, 1, 2.5, f"{P},NoAI:1b,HasNectar:1b,CannotEnterHiveTicks:400")
    S.record(b, "HasNectar", "HasStung", mode="final")
    S.record(b, "CannotEnterHiveTicks", mode="changed")
    del w


# --------------------------------------------------------------------------------------------- MOB-25 misc animals
def mob25a_allay_item(S):
    """A bot gives an allay an item; the allay holds it."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Al", 0.5, 0, 0.5, yaw=0)
    a = S.summon("allay", 0.5, 1, 2.5, f"{P},NoAI:1b")
    use_on(S, bot, a, 4, "diamond")
    S.record(a, "equipment.mainhand.id", mode="final")


def mob25b_bat(S):
    """A bat flies around (and roosts under a ceiling)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Bb")
    b = S.summon("bat", 0.5, 2, 2.5, f"{P}")
    S.record(b, "Pos", mode="changed", tol=0.5)
    del w


def mob25c_armadillo_scute(S):
    """An armadillo drops a scute when its timer runs out."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Ar")
    S.summon("armadillo", 0.5, 0, 2.5, f"{P},scute_time:5")
    S.watch(w, "item#1", "present", "meta.DATA_ITEM", mode="seq")


def mob25f_killer_rabbit(S):
    """The killer bunny attacks the bot."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Kr", 0.5, 0, 0.5, yaw=0)
    S.summon("rabbit", 0.5, 0, 5.5, f"{P},RabbitType:99")
    tough(S, "Kr")
    S.watch(bot, None, "health", mode="ever")


def mob25g_panda_aggressive(S):
    """An aggressive panda hit by the bot hits back."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Pd", 0.5, 0, 0.5, yaw=0)
    pd = S.summon("panda", 0.5, 0, 2.5, f'{P},MainGene:"aggressive",HiddenGene:"aggressive"')
    tough(S, "Pd")
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(pd)), T.bot(bot).attack(T.eid(pd))))
    S.record(pd, "@target", mode="seq")
    S.watch(bot, None, "health", mode="ever")


def mob25h_polar_bear(S):
    """A polar bear with a cub nearby attacks the bot."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Pb", 0.5, 0, 0.5, yaw=0)
    S.summon("polar_bear", 0.5, 0, 6.5, f"{P}")
    S.summon("polar_bear", 2.5, 0, 6.5, f"{P},Age:-24000,NoAI:1b")
    tough(S, "Pb")
    S.watch(bot, None, "health", mode="ever")


def mob25e_goat_horns(S):
    """Goat horn flags are kept."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Gt")
    g = S.summon("goat", 0.5, 0, 2.5, f"{P},NoAI:1b,HasLeftHorn:0b,IsScreamingGoat:1b")
    S.record(g, "HasLeftHorn", "HasRightHorn", "IsScreamingGoat", mode="final")
    del w


# --------------------------------------------------------------------------------------------- MOB-26 villagers, MOB-27 trader
def mob26f_villager_panic(S):
    """MOB-26f. A villager flees from a zombie."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -9.5, "Vp")
    v = S.summon("villager", 0.5, 0, 2.5, f"{P}")
    S.summon("zombie", 0.5, 0, 5.5, f"{P},NoAI:1b")
    S.record(v, "Pos", mode="changed", tol=1.5)
    del w


def mob26k_villager_pickup(S):
    """MOB-26k. A villager picks up bread lying next to it into its inventory."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Vb")
    v = S.summon("villager", 0.5, 0, 2.5, f"{P},NoAI:0b")
    S.summon("item", 0.5, 0, 2.5, 'Item:{id:"minecraft:bread",count:3},PickupDelay:0', tick=2)
    S.record(v, "Inventory", mode="final")
    del w


def mob26a_villager_profession(S):
    """MOB-26a. An unemployed villager next to a lectern becomes a librarian."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Lb")
    S.block(2, 0, 2, "lectern")
    v = S.summon("villager", 0.5, 0, 2.5, f"{P}")
    S.record(v, "VillagerData.profession", mode="seq")
    del w


def mob27a_wandering_trader(S):
    """MOB-27a, MOB-27b. A wandering trader at night drinks an invisibility potion; one with a short DespawnDelay despawns."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Wn")
    t1 = S.summon("wandering_trader", -2.5, 0, 2.5, f"{P}")
    t2 = S.summon("wandering_trader", 3.5, 0, 2.5, "DespawnDelay:10")
    S.watch(w, t1, "meta.DATA_SHARED_FLAGS_ID", mode="seq")
    S.watch(w, t2, "present", mode="seq")


def mob27c_trader_milk(S):
    """MOB-27c. In daylight an invisible wandering trader drinks milk (UseItemGoal: the bucket goes into the main hand
    for the drink, the invisibility effect is removed, the shared invisible flag clears)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Wm")
    t = S.summon("wandering_trader", 0.5, 0, 2.5,
                 f'{P},active_effects:[{{id:"minecraft:invisibility",amplifier:0b,duration:100000,show_particles:0b}}]')
    S.watch(w, t, "meta.DATA_SHARED_FLAGS_ID", mode="seq")
    S.record(t, "active_effects", mode="final")


def mob28a_armor_stand_plate(S):
    """MOB-28a. An armor stand on a stone and on a wooden pressure plate does not press either (powered stays false),
    a NoAI zombie on a stone plate (control) and one on a wooden plate do."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Ap")
    cases = [(-6, "stone_pressure_plate", "armor_stand"), (-3, "oak_pressure_plate", "armor_stand"),
             (0, "stone_pressure_plate", "zombie"), (3, "oak_pressure_plate", "zombie")]
    for x, plate, et in cases:
        S.block(x, 0, 3, plate)
        S.summon(et, x + 0.5, 0, 3.5, f"{P},NoAI:1b" if et == "zombie" else "", tick=3)
        S.watch(w, None, S.blk(x, 0, 3), mode="seq")


def mob28n_command_spawner_minecart(S):
    """MOB-28n. A command block minecart keeps its command and a spawner minecart its spawn data and spawner settings
    (RequiredPlayerRange 0: no spawns)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Cm")
    c = S.summon("command_block_minecart", -1.5, 0, 2.5, 'Command:"say hi",TrackOutput:0b')
    m = S.summon("spawner_minecart", 2.5, 0, 2.5,
                 'SpawnData:{entity:{id:"minecraft:pig"}},RequiredPlayerRange:0s,SpawnCount:2s,MaxSpawnDelay:400s')
    S.record(c, "Command", "TrackOutput", mode="final")
    S.record(m, "SpawnData", "RequiredPlayerRange", "SpawnCount", "MaxSpawnDelay", mode="final")
    del w


# --------------------------------------------------------------------------------------------- MOB-28 misc entities
def mob28b_interaction(S):
    """MOB-28b. An interaction entity records the bot's attack and its use."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("In", 0.5, 0, 0.5, yaw=0)
    i = S.summon("interaction", 0.5, 0, 2.5, "width:1f,height:2f,response:1b")
    mk = S.summon("marker", 2.5, 0, 2.5, "data:{a:1b,b:\"x\"}")
    S.record(mk, "data", mode="final")
    S.at(4, lambda T: (T.bot(bot).look_at_entity(T.eid(i)), T.bot(bot).attack(T.eid(i))))
    S.at(8, lambda T: T.bot(bot).interact(T.eid(i)))
    S.record(i, "attack.player", "interaction.player", mode="final")


def mob28c_text_display(S):
    """MOB-28c. A text display keeps its text and is sent to the client."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Td")
    t = S.summon("text_display", 0.5, 1, 2.5, 'text:"hello",billboard:"center"')
    S.record(t, "text", "billboard", mode="final")
    S.watch(w, t, "present", mode="seq")


def mob28d_leash_knot(S):
    """MOB-28d. A bot leashes a cow to a fence: a leash knot appears."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Le", 0.5, 0, 0.5, yaw=0)
    cow = S.summon("cow", 0.5, 0, 2.5, f"{P},NoAI:1b")
    S.block(2, 0, 1, "oak_fence")
    use_on(S, bot, cow, 4, "lead")
    X, Y, Z = S.abs(2, 0, 1)
    S.at(8, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1)))
    S.record(cow, "leash", mode="changed")
    S.watch(bot, "leash_knot#1", "present", mode="seq")


def mob28e_item_frame(S):
    """A bot puts an item into an item frame."""
    S.rules(difficulty="normal", time=DAY)
    S.fill(-1, 0, 3, 1, 2, 3, "stone")
    bot = S.bot("If", 0.5, 0, 0.5, yaw=0)
    f = S.summon("item_frame", 0.5, 1, 2.5, "Facing:2b,Invisible:0b")
    use_on(S, bot, f, 4, "diamond")
    S.record(f, "Item.id", mode="final")


def mob28f_mannequin(S):
    """MOB-28f. A mannequin exists and keeps its fields."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Mn")
    m = S.summon("mannequin", 0.5, 0, 2.5, 'immovable:1b,description:"test"')
    S.record(m, "Health", "immovable", mode="final")
    S.watch(w, m, "present", mode="seq")


# --------------------------------------------------------------------------------------------- MOB-01c, MOB-24e (late additions)
def mob01c_zombie_reinforcements(S):
    """Hard difficulty, `spawn_monsters` on: a zombie whose reinforcement chance is 1 calls another zombie when the
    bot hits it (position random within 7..40 blocks)."""
    S.rules(difficulty="hard", time=NIGHT, spawn_monsters=True)
    S.extent = (-48, -48, 48, 48)
    S.fill(-40, -1, -40, 40, -1, 40, "stone")
    bot = S.bot("Re", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 2.5,
                 f'{P},NoAI:1b,attributes:[{{id:"minecraft:spawn_reinforcements",base:1.0d}}]')
    tough(S, "Re")
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(z)), T.bot(bot).attack(T.eid(z))))
    S.watch(bot, "zombie#1", "present", mode="ever")


def mob24e_copper_golem_scrape(S):
    """A bot scrapes an exposed copper golem with an axe (weather state back to unaffected); honeycomb waxes another."""
    S.rules(difficulty="normal", time=DAY)
    b1 = S.bot("Ax", -3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Wx", 3.5, 0, 0.5, yaw=0)
    g1 = S.summon("copper_golem", -3.5, 0, 2.5, f'{P},NoAI:1b,weather_state:"exposed"')
    g2 = S.summon("copper_golem", 3.5, 0, 2.5, f"{P},NoAI:1b")
    use_on(S, b1, g1, 4, "iron_axe")
    use_on(S, b2, g2, 4, "honeycomb")
    S.record(g1, "weather_state", mode="final")
    S.record(g2, "next_weather_age", mode="final")


# --------------------------------------------------------------------------------------------- round 3 (MOB-06i, 11, 12, 13)
OMINOUS_BANNER = ('{id:"minecraft:white_banner",count:1,components:{"minecraft:rarity":"uncommon","minecraft:item_name":{translate:'
                  '"block.minecraft.ominous_banner"},"minecraft:tooltip_display":{hidden_components:["minecraft:banner_patterns"]},'
                  '"minecraft:banner_patterns":['
                  '{pattern:"minecraft:rhombus",color:"cyan"},{pattern:"minecraft:stripe_bottom",color:"light_gray"},'
                  '{pattern:"minecraft:stripe_center",color:"gray"},{pattern:"minecraft:border",color:"light_gray"},'
                  '{pattern:"minecraft:stripe_middle",color:"black"},{pattern:"minecraft:half_horizontal",color:"light_gray"},'
                  '{pattern:"minecraft:circle",color:"light_gray"},{pattern:"minecraft:border",color:"black"}]}}')


def mob06i_captain_bad_omen(S):
    """A patrol captain wearing the ominous banner is killed by the bot outside a raid: the bot gets Bad Omen."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Cp", 0.5, 0, 0.5, yaw=0)
    z = S.summon("pillager", 0.5, 0, 2.5, f"{P},NoAI:1b,PatrolLeader:1b,Patrolling:1b,Health:1f,"
                                         f"equipment:{{head:{OMINOUS_BANNER}}}")
    S.cmd("item replace entity {bot:Cp} hotbar.0 with diamond_sword 1", tick=1)
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(z)), T.bot(bot).attack(T.eid(z))))
    S.record(z, "PatrolLeader", mode="final")
    S.watch(bot, None, "effects.bad_omen", mode="ever")
    S.watch(bot, "item#1", "present", mode="ever")


def mob11b_wither_spawn_explosion(S):
    """A freshly summoned wither is invulnerable for Invul ticks, then explodes (power 7) destroying nearby blocks;
    a creative bot observes."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Wx", 0.5, 0, 12.5, yaw=180, gamemode="creative")
    S.block(0, 0, 3, "dirt")
    S.block(2, 1, 3, "glass")
    w = S.summon("wither", 0.5, 1, 6.5, f"{P},Invul:20")
    S.record(w, "Invul", mode="seq")
    S.watch(bot, None, S.blk(0, 0, 3), mode="final")
    S.watch(bot, None, S.blk(2, 1, 3), mode="final")


def mob11c_wither_armor(S):
    """Below half health the wither is immune to arrows; at full health an arrow hurts it."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    w1 = S.summon("wither", -6.5, 1, 6.5, f"{P},NoAI:1b,Health:100f")
    w2 = S.summon("wither", 6.5, 1, 6.5, f"{P},NoAI:1b")
    S.summon("arrow", -6.5, 2.0, 3.5, "Motion:[0.0d,0.0d,3.0d],pickup:0b", tick=2)
    S.summon("arrow", 6.5, 2.0, 3.5, "Motion:[0.0d,0.0d,3.0d],pickup:0b", tick=2)
    S.record(w1, "Health", mode="final", tol=3.0)
    S.record(w2, "Health", mode="final", tol=3.0)


def mob11d_wither_skulls(S):
    """An awake wither shoots wither skulls at a survival bot, which gets the Wither effect."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Ws", 0.5, 0, 0.5, yaw=0)
    S.summon("wither", 0.5, 1, 12.5, f"{P}")
    tough(S, "Ws")
    S.watch(bot, "wither_skull#1", "present", mode="ever")
    S.watch(bot, None, "effects.wither", mode="ever")


def mob11g_wither_nether_star(S):
    """A killed wither drops a nether star."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Ns")
    S.summon("wither", 0.5, 1, 2.5, f"{P},NoAI:1b")
    S.cmd("kill @e[type=wither,x={x0},y={y0},z={z0},distance=..6]", tick=3)
    S.watch(w, "item#1", "present", "meta.DATA_ITEM", mode="seq")


def mob12a_dragon_phase(S):
    """An ender dragon summoned in the overworld flies (position changes) and keeps its phase."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -7.5, "Dp")
    d = S.summon("ender_dragon", 0.5, 20, 20.5, f"{P}")
    S.record(d, "DragonPhase", mode="final")
    S.watch(w, d, "present", mode="seq")


def mob12b_crystal_healing(S):
    """A damaged ender dragon near an end crystal heals (1 health per 10 ticks)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    d = S.summon("ender_dragon", 0.5, 20, 20.5, f"{P},Health:100f")
    S.summon("end_crystal", 0.5, 20, 30.5, f"{P},ShowBottom:0b")
    S.record(d, "Health", mode="final", tol=4.0)


def mob12c_dragon_death(S):
    """A killed ender dragon plays its death sequence and is removed after 200 ticks."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -7.5, "Dd")
    d = S.summon("ender_dragon", 0.5, 20, 20.5, f"{P}")
    S.cmd("kill @e[type=ender_dragon,x={x0},y={y0},z={z0},distance=..80]", tick=5)
    S.watch(w, d, "present", mode="seq")


def mob13a_shulker_closed_armor(S):
    """A closed shulker takes less damage than a peeking one (covered armor modifier)."""
    S.rules(difficulty="normal", time=NIGHT)
    s1 = S.summon("shulker", -3.5, 0, 2.5, f"{P},NoAI:1b,Peek:0b,Tags:[\"pa\"]")
    s2 = S.summon("shulker", 3.5, 0, 2.5, f"{P},NoAI:1b,Peek:100b,Tags:[\"pb\"]")
    S.cmd("damage @e[type=shulker,tag=pa,x={x0},y={y0},z={z0},distance=..10] 10", tick=3)
    S.cmd("damage @e[type=shulker,tag=pb,x={x0},y={y0},z={z0},distance=..10] 10", tick=3)
    S.record(s1, "Health", "Peek", mode="final", tol=0.01)
    S.record(s2, "Health", "Peek", mode="final", tol=0.01)


def mob13b_shulker_attachment(S):
    """Shulkers keep their attach face; one whose block is removed finds a new place (teleports) and survives."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(-1, 0, 4, 1, 2, 4, "stone")
    s1 = S.summon("shulker", 0.5, 0, 3.5, f"{P},NoAI:1b,AttachFace:2b")
    s2 = S.summon("shulker", 4.5, 0, 2.5, f"{P},NoAI:1b")
    S.record(s1, "AttachFace", mode="final")
    S.record(s2, "AttachFace", mode="final")


# --------------------------------------------------------------------------------------------- round 3 additions
def mob26i_cure_discounts(S):
    """MOB-26i. A zombie villager that carries offers, gossip and xp is cured (ConversionTime 10, ConversionPlayer = the bot):
    the cured villager (a new random UUID, selected by position) keeps VillagerData/Xp/Offers, its Gossips gain the curing
    player's major/minor positive entries (20/25), and the offers get the gossip special price. Recorded by selector."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = watcher(S, 0.5, -7.5, "Cd")
    offers = ('Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:8},sell:{id:"minecraft:book",count:1},maxUses:12,uses:0,'
              'xp:5,priceMultiplier:0.05f,specialPrice:0,demand:0},{buy:{id:"minecraft:paper",count:24},'
              'sell:{id:"minecraft:emerald",count:1},maxUses:16,uses:0,xp:2,priceMultiplier:0.05f,specialPrice:0,demand:0}]}')
    gossips = 'Gossips:[{Type:"minor_negative",Target:[I;11,12,13,14],Value:30},{Type:"trading",Target:[I;21,22,23,24],Value:12}]'
    S.summon("zombie_villager", 0.5, 0, 2.5,
             f'{P},NoAI:1b,ConversionTime:10,ConversionPlayer:{uuid_ints(bot)},VillagerData:{{type:"minecraft:plains",'
             f'profession:"minecraft:librarian",level:2}},Xp:50,{offers},{gossips}')
    v = S.select("@e[type=villager,x={x0},y={y0},z={z0},distance=..8,limit=1]", "cured")
    S.record(v, "VillagerData", "Xp", "Offers", "Gossips", mode="changed", window=(3, 40))
    S.watch(bot, "villager#1", "present", mode="seq")


def _cow_kill(S, label, sword, extra="", watch_xp=True):
    bot = S.bot(label, 0.5, 0, 0.5, yaw=0)
    c = S.summon("cow", 0.5, 0, 2.5, f"{P},NoAI:1b,Health:1f{extra}")
    S.cmd("item replace entity {bot:%s} hotbar.0 with %s" % (label, sword), tick=1)
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(c)), T.bot(bot).attack(T.eid(c))))
    return bot, c


def mob29e_cow_loot_xp(S):
    """MOB-29e. A cow killed by the bot with a Looting III sword drops loot and an experience orb: the cow is dead,
    a beef item (at least 1, looting raises the maximum) and an orb appear, the bot collects the orb (its xp changes
    once, the value 1..3 is random so only the change is compared) and the item slot types after pickup match."""
    S.rules(difficulty="normal", time=DAY)
    bot, c = _cow_kill(S, "Lc", "diamond_sword[enchantments={looting:3}]")
    S.record(c, "Health", "DeathTime", mode="changed")
    S.watch(bot, "item#1", "present", mode="ever")
    S.watch(bot, "experience_orb#1", "present", mode="ever")
    S.watch(bot, None, "xp", mode="ever")
    S.watch(bot, c, "present", mode="seq")
    S.watch(bot, None, events=("take_item_entity",), event_ignore=("amount",),
            event_known=("take_item_entity", "D1: which drops exist (leather 0-1 + looting, beef count) and when each drifts into the pickup box follows the random drop draws and spawn velocities"))


def mob29e_cow_plain_loot(S):
    """MOB-29e. Same cow killed with a plain sword (no looting): same item/orb presence, death and pickup events."""
    S.rules(difficulty="normal", time=DAY)
    bot, c = _cow_kill(S, "Lp", "diamond_sword")
    S.record(c, "Health", "DeathTime", mode="changed")
    S.watch(bot, "item#1", "present", mode="ever")
    S.watch(bot, "experience_orb#1", "present", mode="ever")
    S.watch(bot, None, "xp", mode="ever")
    S.watch(bot, c, "present", mode="seq")


def mob29f_baby_cow_no_xp(S):
    """MOB-29f. A baby cow killed by the bot drops no experience orb (the bot's xp never changes) and no orb is seen;
    the baby's beef/leather loot table still drops (item presence compared)."""
    S.rules(difficulty="normal", time=DAY)
    bot, c = _cow_kill(S, "Lb", "diamond_sword", ",Age:-24000")
    S.watch(bot, "experience_orb#1", "present", mode="ever")
    S.watch(bot, "item#1", "present", mode="ever")
    S.watch(bot, None, "xp", mode="ever")
    S.watch(bot, c, "present", mode="seq")


def mob29f_cow_not_killed_by_player(S):
    """MOB-29f. An adult cow killed by /kill (no player involved) drops its items but no experience orb (xp orbs need
    a recent player hit)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Lk", 0.5, 0, 0.5, yaw=0)
    S.summon("cow", 0.5, 0, 2.5, f"{P},NoAI:1b", label="cowk")
    S.cmd("kill @e[type=cow,x={x0},y={y0},z={z0},distance=..6]", tick=5)
    S.watch(bot, "item#1", "present", mode="ever")
    S.watch(bot, "experience_orb#1", "present", mode="ever")
    S.watch(bot, None, "xp", mode="ever")


def mob28j_evoker_fangs(S):
    """Evoker fangs summoned on the bot hurt it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Ef", 0.5, 0, 0.5, yaw=0)
    S.summon("evoker_fangs", 0.5, 0, 0.5, "Warmup:0", tick=2)
    S.watch(bot, None, "health", mode="ever")


def mob28n_furnace_minecart(S):
    """MOB-28n. A furnace minecart keeps its fuel."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Fm")
    m = S.summon("furnace_minecart", 0.5, 0, 2.5, "Fuel:200s")
    S.record(m, "Fuel", mode="final")
    del w


SCENARIOS = [(n, ground(f), t) for n, f, t in [
    ("mob06a_pillager_crossbow", mob06a_pillager_crossbow, 200),
    ("mob06b_vindicator", mob06b_vindicator, 160),
    ("mob06c_evoker_spells", mob06c_evoker_spells, 300),
    ("mob06d_evoker_totem", mob06d_evoker_totem, 20),
    ("mob06e_illusioner", mob06e_illusioner, 200),
    ("mob06f_ravager", mob06f_ravager, 160),
    ("mob06g_vex", mob06g_vex, 400),
    ("mob06h_witch", mob06h_witch, 200),
    ("mob08a_piglin_barter", mob08a_piglin_barter, 260),
    ("mob08b_piglin_gold_armor", mob08b_piglin_gold_armor, 200),
    ("mob08c_piglin_anger_sharing", mob08c_piglin_anger_sharing, 100),
    ("mob08d_piglin_pickup", mob08d_piglin_pickup, 100),
    ("mob08e_piglin_hunts_hoglin", mob08e_piglin_hunts_hoglin, 300),
    ("mob08f_piglin_zombification", mob08f_piglin_zombification, 60),
    ("mob08g_piglin_brute", mob08g_piglin_brute, 160),
    ("mob09a_hoglin_repellent", mob09a_hoglin_repellent, 200),
    ("mob09b_hoglin_zoglin", mob09b_hoglin_zoglin, 60),
    ("mob09c_strider_lava", mob09c_strider_lava, 40),
    ("mob09d_strider_saddle", mob09d_strider_saddle, 20),
    ("mob09e_strider_jockey", mob09e_strider_jockey, 20),
    ("mob10a_ghast_fireball", mob10a_ghast_fireball, 200),
    ("mob10b_blaze", mob10b_blaze, 200),
    ("mob10c_happy_ghast_harness", mob10c_happy_ghast_harness, 20),
    ("mob10d_breeze", mob10d_breeze, 200),
    ("mob11a_wither_build", mob11a_wither_build, 20),
    ("mob13c_shulker_bullet", mob13c_shulker_bullet, 200),
    ("mob13d_shulker_color", mob13d_shulker_color, 10),
    ("mob14b_warden_attack", mob14b_warden_attack, 200),
    ("mob15a_creaking_frozen", mob15a_creaking_frozen, 120),
    ("mob16b_phantom", mob16b_phantom, 300),
    ("mob16c_phantom_sun", mob16c_phantom_sun, 100),
    ("mob17a_guardian_beam", mob17a_guardian_beam, 200),
    ("mob17b_guardian_thorns", mob17b_guardian_thorns, 20),
    ("mob17c_elder_fatigue", mob17c_elder_fatigue, 60),
    ("mob17e_guardian_flop", mob17e_guardian_flop, 100),
    ("mob18a_squid_ink", mob18a_squid_ink, 20),
    ("mob18d_dolphin_moisture", mob18d_dolphin_moisture, 20),
    ("mob19a_cod_bucket", mob19a_cod_bucket, 20),
    ("mob19b_pufferfish", mob19b_pufferfish, 100),
    ("mob19c_tadpole_grows", mob19c_tadpole_grows, 30),
    ("mob19e_axolotl_bucket", mob19e_axolotl_bucket, 20),
    ("mob19f_turtle_scute", mob19f_turtle_scute, 20),
    ("mob21a_horse_feed", mob21a_horse_feed, 20),
    ("mob21c_donkey_chest", mob21c_donkey_chest, 20),
    ("mob21d_llama_spit", mob21d_llama_spit, 100),
    ("mob21e_camel", mob21e_camel, 20),
    ("mob21f_skeleton_trap", mob21f_skeleton_trap, 60),
    ("mob23c_bee_anger", mob23c_bee_anger, 200),
    ("mob23f_bee_nbt", mob23f_bee_nbt, 20),
    ("mob25a_allay_item", mob25a_allay_item, 20),
    ("mob25b_bat", mob25b_bat, 60),
    ("mob25c_armadillo_scute", mob25c_armadillo_scute, 20),
    ("mob25e_goat_horns", mob25e_goat_horns, 10),
    ("mob25f_killer_rabbit", mob25f_killer_rabbit, 200),
    ("mob25g_panda_aggressive", mob25g_panda_aggressive, 160),
    ("mob25h_polar_bear", mob25h_polar_bear, 200),
    ("mob26a_villager_profession", mob26a_villager_profession, 300),
    ("mob26f_villager_panic", mob26f_villager_panic, 100),
    ("mob26k_villager_pickup", mob26k_villager_pickup, 200),
    ("mob27a_wandering_trader", mob27a_wandering_trader, 100),
    ("mob28b_interaction", mob28b_interaction, 15),
    ("mob28c_text_display", mob28c_text_display, 10),
    ("mob28d_leash_knot", mob28d_leash_knot, 20),
    ("mob28e_item_frame", mob28e_item_frame, 15),
    ("mob28f_mannequin", mob28f_mannequin, 10),
    ("mob01c_zombie_reinforcements", mob01c_zombie_reinforcements, 40),
    ("mob24e_copper_golem_scrape", mob24e_copper_golem_scrape, 15),
    ("mob06i_captain_bad_omen", mob06i_captain_bad_omen, 40),
    ("mob11b_wither_spawn_explosion", mob11b_wither_spawn_explosion, 60),
    ("mob11c_wither_armor", mob11c_wither_armor, 40),
    ("mob11d_wither_skulls", mob11d_wither_skulls, 300),
    ("mob11g_wither_nether_star", mob11g_wither_nether_star, 40),
    ("mob12a_dragon_phase", mob12a_dragon_phase, 100),
    ("mob12b_crystal_healing", mob12b_crystal_healing, 200),
    ("mob12c_dragon_death", mob12c_dragon_death, 260),
    ("mob13a_shulker_closed_armor", mob13a_shulker_closed_armor, 20),
    ("mob13b_shulker_attachment", mob13b_shulker_attachment, 20),
    ("mob26i_cure_discounts", mob26i_cure_discounts, 40),
    ("mob29e_cow_loot_xp", mob29e_cow_loot_xp, 40),
    ("mob29f_baby_cow_no_xp", mob29f_baby_cow_no_xp, 40),
    ("mob29e_cow_plain_loot", mob29e_cow_plain_loot, 40),
    ("mob29f_cow_not_killed_by_player", mob29f_cow_not_killed_by_player, 40),
    ("mob28j_evoker_fangs", mob28j_evoker_fangs, 30),
    ("mob28n_furnace_minecart", mob28n_furnace_minecart, 10),
    ("mob27c_trader_milk", mob27c_trader_milk, 120),
    ("mob28a_armor_stand_plate", mob28a_armor_stand_plate, 30),
    ("mob28n_command_spawner_minecart", mob28n_command_spawner_minecart, 10),
]]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
