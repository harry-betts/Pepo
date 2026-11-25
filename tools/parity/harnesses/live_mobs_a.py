"""Mob smoke scenarios, set A (L0 -> L1): warden and sculk shrieker, creaking heart, bees and hives, copper golem,
sniffer, villager schedule / beds / iron golem / farming / breeding / bell. Same method as `live_mobs.py` (headline
outcome compared on vanilla 26.3 and Pumpkin with a bot; see METHODS.md "Writing a live scenario"). Mobs are NoAI
where behaviour is not the point; bots never leave the ground. `LIVE_ONLY=<name,...>` selects."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import DAY, KI_RANDOM, NIGHT, P, ground, use_on, uuid_ints, watcher  # noqa: E402

NAME = "live_mobs_a"
AREA = "mob behaviour smoke scenarios, set A (MOB-14/15/23/24/25/26 sub-rows, L1): live vanilla server vs Pumpkin with a bot"

STRONG = "effect give {bot:%s} resistance 3000 4 true"    # amplifier 4 = 100 %: the bot survives anything


def strong(S, label, tick=1):
    S.cmd(STRONG % label, tick=tick)


def place_floor(S, bot, cells, t0, every):
    """The (survival or creative) bot places the block in its hotbar slot 0 on the floor at each (x, z) in turn."""
    for i, (x, z) in enumerate(cells):
        X, Y, Z = S.abs(x, -1, z)
        S.at(t0 + i * every, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5),
                                                        T.bot(bot).use_item_on(X, Y, Z, face=1)))


# --------------------------------------------------------------------------------------------- MOB-14 warden
def mob14a_warden_hears_block_place(S):
    """MOB-14a: a warden 12 blocks away listens to the vibrations of the bot placing blocks and walks toward them."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Wl", 0.5, 0, 0.5, yaw=0)
    S.summon("warden", 0.5, 0, 12.5, f"{P}")
    strong(S, "Wl")
    S.cmd("item replace entity {bot:Wl} hotbar.0 with stone 64", tick=1)
    place_floor(S, bot, [(x, z) for z in (2, 3, 4) for x in (-1, 0, 1, 2)], 10, 12)
    S.watch(bot, "warden#1", "pos", tol=1.5, mode="changed")


def mob14b_warden_anger_from_hit(S):
    """MOB-14b: a warden hit by the bot gets angry and targets it."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Wa", 0.5, 0, 0.5, yaw=0)
    w = S.summon("warden", 0.5, 0, 2.5, f"{P}")
    strong(S, "Wa")
    S.at(2, lambda T: (T.bot(bot).look_at_entity(T.eid(w)), T.bot(bot).attack(T.eid(w))))
    S.record(w, "@target", mode="ever")


def mob14d_warden_sonic_boom(S):
    """MOB-14d: an angry warden behind a glass wall (cannot melee) roars and fires its sonic boom: the bot takes
    damage (anger preset with the bot as suspect)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.fill(-8, 0, 5, 8, 3, 5, "glass")
    bot = S.bot("Sb", 0.5, 0, 0.5, yaw=0)
    S.summon("warden", 0.5, 0, 10.5, f"{P},anger:{{suspects:[{{uuid:{uuid_ints(bot)},anger:150}}]}}")
    S.cmd("effect give {bot:Sb} resistance 3000 1 true", tick=1)
    S.watch(bot, None, "health", mode="ever")
    S.watch(bot, "warden#1", "meta.DATA_POSE", mode="ever")


def mob14cg_shrieker_summons_warden(S):
    """MOB-14c, MOB-14g: a sculk shrieker with can_summon next to a bot that keeps placing blocks (player game events)
    shrieks, raises the warning level and finally summons a warden that emerges (pose change)."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-48, -48, 48, 48)
    bot = S.bot("Sh", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, -2, "sculk_shrieker[can_summon=true]")
    strong(S, "Sh")
    S.cmd("item replace entity {bot:Sh} hotbar.0 with stone 64", tick=1)
    place_floor(S, bot, [(x, z) for z in (1, 2, 3, 4) for x in (-3, -2, -1, 1, 2, 3)], 10, 40)
    S.watch(bot, "warden#1", "present", mode="ever")
    S.watch(bot, "warden#1", "meta.DATA_POSE", mode="ever")


# --------------------------------------------------------------------------------------------- MOB-15 creaking
def _heart(S):
    """A natural creaking heart in a pale oak log column; stone on three sides, the fourth side (4,0,7) is free."""
    S.block(4, -1, 6, "pale_oak_log[axis=y]")
    S.block(4, 1, 6, "pale_oak_log[axis=y]")
    S.block(4, 0, 6, "creaking_heart[axis=y,natural=true]")
    S.block(3, 0, 6, "stone")
    S.block(5, 0, 6, "stone")
    S.block(4, 0, 5, "stone")


def _hit_creaking(S, bot_label, t0=200, t1=350):
    S.every(t0, t1, lambda T: T.cmd("damage @e[type=creaking,x={x0},y={y0},z={z0},distance=..32] 1 player_attack by @p"),
            step=50)


def mob15b_creaking_heart_damage_transfer(S):
    """MOB-15b: a creaking spawned by a natural heart at night is not killed by player damage (damage goes to the
    heart): it is still there after several hits."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Ch", 0.5, 0, 0.5, yaw=0)
    _heart(S)
    strong(S, "Ch")
    _hit_creaking(S, "Ch")
    S.watch(bot, "creaking#1", "present", mode="ever")
    S.watch(bot, "creaking#1", "present", mode="final")


def mob15c_creaking_heart_resin(S):
    """MOB-15c: a hit on the heart's creaking makes the heart grow resin clumps on the one free side."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Cr", 0.5, 0, 0.5, yaw=0)
    _heart(S)
    strong(S, "Cr")
    _hit_creaking(S, "Cr", 200, 400)
    S.watch(bot, None, S.blk(4, 0, 7), mode="final")


def mob15d_creaking_heart_night_spawn(S):
    """MOB-15d: at night a natural creaking heart (the pale garden spawn mechanism) spawns a creaking near a player."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Cn", 0.5, 0, 0.5, yaw=0)
    _heart(S)
    strong(S, "Cn")
    S.watch(bot, "creaking#1", "present", mode="ever")


# --------------------------------------------------------------------------------------------- MOB-23 bees
def mob23a_bee_pollination(S):
    """MOB-23a: a bee with no nectar flies to a nearby poppy and gets nectar from pollinating it."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Bp")
    S.block(3, -1, 3, "dirt")
    S.block(3, 0, 3, "poppy")
    b = S.summon("bee", 0.5, 1, 2.5, f"{P}")
    S.record(b, "HasNectar", mode="ever")
    del w


def _hive(S, x, z, nectar, minticks=40, honey=0, facing="north"):
    nect = "HasNectar:1b," if nectar else ""
    S.block(x, 0, z, f'beehive[facing={facing},honey_level={honey}]{{bees:[{{entity_data:{{id:"minecraft:bee",{nect}'
                     f'{P}}},ticks_in_hive:0,min_ticks_in_hive:{minticks}}}]}}')


def mob23b_hive_nectar_honey_level(S):
    """MOB-23b: a bee carrying nectar is released from the hive after its time and the hive honey level rises 0 -> 1."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Bh")
    _hive(S, 3, 3, True, 40)
    S.watch(w, None, S.blk(3, 0, 3), mode="final")
    S.watch(w, "bee#1", "present", mode="ever")


def mob23d_hive_rain_keeps_bees(S):
    """MOB-23d, BIOM-02f: while it rains the occupant stays in the hive (no release, honey level unchanged)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Br")
    S.cmd("weather rain", tick=0)
    _hive(S, 3, 3, True, 40)
    S.watch(w, None, S.blk(3, 0, 3), mode="final")
    S.watch(w, "bee#1", "present", mode="ever")


def biom02f_bee_returns_villager_ignores_rain(S):
    """BIOM-02f. Rain: a bee that is outside (hive_pos set, 8 blocks from its hive, carrying nectar) flies home and enters
    the hive (it is gone from the world, the hive keeps one occupant); a villager standing in the open ignores the rain
    (its schedule is time based: Pos stays within tolerance of the control villager under a roof). Thunder is not covered."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Bw")
    S.cmd("weather rain", tick=0)
    hx, hy, hz = S.abs(4, 0, 4)
    S.block(4, 0, 4, 'beehive[facing=north,honey_level=0]{bees:[]}')
    bee = S.summon("bee", 0.5, 1, 2.5, f"{P},HasNectar:1b,hive_pos:[I;{hx},{hy},{hz}]")
    S.record(bee, "HasNectar", "hive_pos", mode="changed")
    S.watch(w, bee, "present", mode="final")
    S.watch(w, None, S.blk(4, 0, 4), mode="final")
    v1 = S.summon("villager", -4.5, 0, 3.5, f"{P}")
    S.fill(-7, 3, 5, -5, 3, 7, "stone")
    v2 = S.summon("villager", -6.0, 0, 6.5, f"{P}")
    S.record(v1, "Pos", mode="changed", tol=2.0, known="D1: a villager's idle stroll (RandomStroll 1/120 per tick, a world random draw) may or may not start within 200 ticks: only the unroofed/roofed difference is the point, the draw varies per run")
    S.record(v2, "Pos", mode="changed", tol=2.0, known="D1: a villager's idle stroll (RandomStroll 1/120 per tick, a world random draw) may or may not start within 200 ticks: only the unroofed/roofed difference is the point, the draw varies per run")


def mob23e_campfire_calms_hive(S):
    """MOB-23e: taking honey with a glass bottle from a full hive angers and releases its bees, but not when a lit
    campfire is below the hive (smoke): the second bot is stung (Poison), the first is not. The released bee's first melee check
    runs before its target is set (a 20 tick cooldown on both servers) and its wander goal may move it away meanwhile, so the
    sting tick is random: 240 ticks make it (almost) certain on both."""
    S.rules(difficulty="normal", time=DAY)
    b1 = S.bot("Sm", -3.5, 0, 0.5, yaw=0)
    b2 = S.bot("Ns", 3.5, 0, 0.5, yaw=0)
    S.block(-3, -1, 3, "campfire")
    _hive(S, -3, 3, False, 2400, honey=5)
    _hive(S, 3, 3, False, 2400, honey=5)
    for b, lab, hx in ((b1, "Sm", -3), (b2, "Ns", 3)):
        S.cmd("item replace entity {bot:%s} hotbar.0 with glass_bottle 4" % lab, tick=1)
        X, Y, Z = S.abs(hx, 0, 3)
        S.at(8, lambda T, b=b, X=X, Y=Y, Z=Z: (T.bot(b).look_at(X + 0.5, Y + 0.5, Z + 0.5),
                                               T.bot(b).use_item_on(X, Y, Z, face=2, cursor=(0.5, 0.5, 0.0))))
    S.watch(b1, None, S.blk(-3, 0, 3), mode="final")
    S.watch(b2, None, S.blk(3, 0, 3), mode="final")
    S.watch(b1, None, "effects.poison", mode="ever")
    S.watch(b2, None, "effects.poison", mode="ever")
    S.watch(b2, "bee#1", "present", mode="ever")


# --------------------------------------------------------------------------------------------- MOB-24 copper golem
def mob24d_copper_golem_chest_sorting(S):
    """MOB-24d: a copper golem takes an item out of a copper chest and carries it (holds it in its main hand) toward
    the chest that already holds that item."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Cs")
    S.block(3, 0, 3, 'copper_chest[facing=north]{Items:[{Slot:0b,id:"minecraft:apple",count:3}]}')
    S.block(6, 0, 3, 'chest[facing=north]{Items:[{Slot:0b,id:"minecraft:apple",count:1}]}')
    g = S.summon("copper_golem", 4.5, 0, 5.5, f"{P}")
    S.record(g, "equipment.mainhand.id", mode="ever")
    S.record(g, "Pos", mode="changed", tol=1.0)
    del w


def mob24e_copper_golem_oxidation(S):
    """MOB-24e: a copper golem whose weather age elapsed oxidises one stage; an oxidised one turns into a statue
    (the entity is removed)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Cx")
    g1 = S.summon("copper_golem", -3.5, 0, 2.5, f'{P},NoAI:1b,weather_state:"unaffected",next_weather_age:5L')
    g2 = S.summon("copper_golem", 3.5, 0, 2.5, f'{P},NoAI:1b,weather_state:"oxidized",next_weather_age:5L')
    S.record(g1, "weather_state", mode="ever")
    S.watch(w, g2, "present", mode="ever", known="D1: the oxidized golem turns into a statue with 0.58% per tick (random draw, ~37% within 80 ticks)")


# --------------------------------------------------------------------------------------------- MOB-25 sniffer
def mob25d_sniffer_digs(S):
    """MOB-25d: a sniffer on grass sniffs, digs and drops a seed (random timing: long run, headline only)."""
    S.rules(difficulty="normal", time=DAY)
    S.fill(-6, -1, -2, 8, -1, 8, "grass_block")
    w = watcher(S, 0.5, -7.5, "Sn")
    sn = S.summon("sniffer", 0.5, 0, 3.5, f"{P}")
    S.watch(w, sn, "meta.DATA_STATE", mode="ever", known=KI_RANDOM)
    S.watch(w, "item#1", "present", mode="ever", known=KI_RANDOM)


# --------------------------------------------------------------------------------------------- MOB-26 villagers
def _bed(S, x, z):
    """A white bed with the head at (x, 0, z) and the foot at (x, 0, z + 1) (facing north)."""
    S.block(x, 0, z, "white_bed[facing=north,part=head]")
    S.block(x, 0, z + 1, "white_bed[facing=north,part=foot]")


def mob26b_villager_sleeps_at_night(S):
    """MOB-26b, MOB-30c: at night a villager with a bed in range goes to bed and sleeps (sleeping_pos is set; the rest activity runs)."""
    S.rules(difficulty="normal", time=NIGHT)
    w = watcher(S, 0.5, -7.5, "Vs")
    _bed(S, 2, 4)
    v = S.summon("villager", 0.5, 0, 2.5, f"{P}")
    S.record(v, "sleeping_pos", mode="ever")
    S.record(v, "Brain.memories.minecraft:home", "Brain.memories.minecraft:last_slept", "Brain.memories.minecraft:walk_target",
             "Brain.memories.minecraft:cant_reach_walk_target_since", "Brain.memories.minecraft:meeting_point",
             "Brain.memories.minecraft:job_site", "Brain.memories.minecraft:potential_job_site", mode="ever")
    S.record(v, "Pos", mode="changed", tol=0.5)
    del w


def mob26c_villager_claims_bed(S):
    """MOB-26c: a villager next to a free bed claims it (its home memory is set)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Vc")
    _bed(S, 2, 4)
    v = S.summon("villager", 0.5, 0, 2.5, f"{P}")
    S.record(v, "Brain.memories.minecraft:home", mode="ever")
    del w


def mob26e_iron_golem_built(S):
    """MOB-26e: a creative bot places a carved pumpkin on top of a T of four iron blocks: an iron golem appears."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Ig", 0.5, 0, 2.5, yaw=0, gamemode="creative")
    S.block(0, 0, 6, "iron_block")
    S.fill(-1, 1, 6, 1, 1, 6, "iron_block")
    S.cmd("item replace entity {bot:Ig} hotbar.0 with carved_pumpkin", tick=1)
    X, Y, Z = S.abs(0, 1, 6)
    S.at(5, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1)))
    S.watch(bot, "iron_golem#1", "present", mode="ever")


def mob26g_villager_farmer_harvest(S):
    """MOB-26g: a farmer villager with a composter harvests the ripe wheat next to it (the crop block changes)."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -7.5, "Vf")
    S.block(2, -1, 3, "farmland[moisture=7]")
    S.block(2, 0, 3, "wheat[age=7]")
    S.block(0, 0, 3, "composter")
    S.summon("villager", 0.5, 0, 1.5, f'{P},VillagerData:{{profession:"minecraft:farmer",level:1,type:"minecraft:plains"}},'
                                      f'Inventory:[{{id:"minecraft:wheat_seeds",count:8}}]')
    S.watch(w, None, S.blk(2, 0, 3), mode="ever")


def mob26g_villager_breeding(S):
    """MOB-26g: two willing villagers (enough bread) with two free beds make a baby villager."""
    S.rules(difficulty="normal", time=DAY)
    w = watcher(S, 0.5, -9.5, "Vb")
    _bed(S, -3, 4)
    _bed(S, 4, 4)
    bread = 'Inventory:[{id:"minecraft:bread",count:6}]'
    S.summon("villager", 0.5, 0, 2.5, f"{P},{bread}")
    S.summon("villager", 2.5, 0, 2.5, f"{P},{bread}")
    S.watch(w, "villager#1", "present", mode="ever")


def mob26h_villager_bell_raiders_glow(S):
    """MOB-26h: the bot rings a village bell with a raider (pillager) in range: the raider is highlighted (Glowing)
    and the villager hears the bell."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Bl", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "bell[attachment=floor,facing=north]")
    v = S.summon("villager", 3.5, 0, 3.5, f"{P}")
    p = S.summon("pillager", 8.5, 0, 3.5, f"{P},NoAI:1b")
    X, Y, Z = S.abs(0, 0, 3)
    S.at(5, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5),
                       T.bot(bot).use_item_on(X, Y, Z, face=2, cursor=(0.5, 0.5, 0.0))))
    S.record(p, "active_effects", mode="ever")
    S.record(v, "Brain.memories.minecraft:hear_bell_time", mode="ever")


SCENARIOS = [(n, ground(f), t) for n, f, t in [
    ("mob14a_warden_hears_block_place", mob14a_warden_hears_block_place, 260),
    ("mob14b_warden_anger_from_hit", mob14b_warden_anger_from_hit, 80),
    ("mob14d_warden_sonic_boom", mob14d_warden_sonic_boom, 300),
    ("mob14cg_shrieker_summons_warden", mob14cg_shrieker_summons_warden, 1300),
    ("mob15b_creaking_heart_damage_transfer", mob15b_creaking_heart_damage_transfer, 420),
    ("mob15c_creaking_heart_resin", mob15c_creaking_heart_resin, 460),
    ("mob15d_creaking_heart_night_spawn", mob15d_creaking_heart_night_spawn, 400),
    ("mob23a_bee_pollination", mob23a_bee_pollination, 800),
    ("mob23b_hive_nectar_honey_level", mob23b_hive_nectar_honey_level, 120),
    ("mob23d_hive_rain_keeps_bees", mob23d_hive_rain_keeps_bees, 120),
    ("biom02f_bee_returns_villager_ignores_rain", biom02f_bee_returns_villager_ignores_rain, 200),
    ("mob23e_campfire_calms_hive", mob23e_campfire_calms_hive, 240),
    ("mob24d_copper_golem_chest_sorting", mob24d_copper_golem_chest_sorting, 500),
    ("mob24e_copper_golem_oxidation", mob24e_copper_golem_oxidation, 80),
    ("mob25d_sniffer_digs", mob25d_sniffer_digs, 1500),
    ("mob26b_villager_sleeps_at_night", mob26b_villager_sleeps_at_night, 500),
    ("mob26c_villager_claims_bed", mob26c_villager_claims_bed, 300),
    ("mob26e_iron_golem_built", mob26e_iron_golem_built, 40),
    ("mob26g_villager_farmer_harvest", mob26g_villager_farmer_harvest, 600),
    ("mob26g_villager_breeding", mob26g_villager_breeding, 900),
    ("mob26h_villager_bell_raiders_glow", mob26h_villager_bell_raiders_glow, 150),
]]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
