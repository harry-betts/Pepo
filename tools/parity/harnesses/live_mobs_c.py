"""Mob smoke scenarios, set C (Pass A round 29, L0 -> L1 rows with no earlier corpus). Same method as `live_mobs_b.py`.
`LIVE_ONLY=<name,...>` selects."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import DAY, NIGHT, P, eq, ground, use_on, uuid_ints, watcher  # noqa: E402

NAME = "live_mobs_c"
AREA = "mob behaviour smoke scenarios, set C (MOB/BIOM sub-rows, L1): live vanilla server vs Pumpkin with a bot"


def biom02h_snow_golem_melts_in_desert(S):
    """BIOM-02h. A snow golem standing in a desert biome takes fire damage (`snow_golem_melts`) and loses health."""
    S.rules(difficulty="normal", time=DAY)
    S.cmd("execute positioned {x0} {y0} {z0} run fillbiome ~-4 ~-2 ~-4 ~4 ~4 ~4 minecraft:desert", tick=0)
    g = S.summon("snow_golem", 0.5, 0, 0.5, f"{P},NoAI:1b", tick=2)
    S.record(g, "Health", mode="final", tol=0.01)


def mob11f_dragon_boss_bar(S):
    """MOB-11f. An ender dragon and a wither show a boss bar (add event) to a nearby player."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -7.5, "Bb")
    S.summon("ender_dragon", 0.5, 20, 20.5, f"{P}")
    S.summon("wither", 10.5, 0, 10.5, f"{P},Invul:0")
    S.watch(w, None, events=("boss_event",), event_shift=1)


def entity19_display_and_stands(S):
    """ENTITY-19, MOB-28c. Armor stand pose/equipment/flags and display entity (item/block/text) fields round trip through
    summon and tick; an interaction entity keeps its size."""
    S.rules(difficulty="peaceful", time=DAY)
    a = S.summon("armor_stand", 0.5, 0, 0.5, f"{P},ShowArms:1b,Small:1b,Pose:{{Head:[10f,20f,30f],LeftArm:[0f,45f,0f]}},"
                 f"equipment:{{{eq('head', 'iron_helmet')},{eq('mainhand', 'stick')}}}")
    i = S.summon("item_display", 3.5, 1, 0.5, f"{P},item:{{id:\"minecraft:diamond\",count:1}},item_display:\"head\","
                 "transformation:{left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],translation:[0f,1f,0f]},"
                 "billboard:\"center\",brightness:{sky:7,block:3},view_range:2f,glow_color_override:16711680")
    b = S.summon("block_display", -3.5, 1, 0.5, f"{P},block_state:\"minecraft:stone\",shadow_radius:0.5f")
    t = S.summon("text_display", 0.5, 1, 3.5, f"{P},text:'\"hi\"',line_width:100,background:1073741824,alignment:\"left\","
                 "text_opacity:200,see_through:1b,default_background:0b")
    n = S.summon("interaction", 0.5, 0, -3.5, f"{P},width:1.5f,height:2.5f,response:1b")
    S.record(a, "Pose", "ShowArms", "Small", "equipment", "Invisible", "DisabledSlots", "Marker", mode="final")
    S.record(i, "item.id", "item.count", "item_display", "transformation", "billboard", "brightness", "view_range", "glow_color_override", mode="final")
    S.record(b, "block_state", "shadow_radius", "transformation", mode="final")
    S.record(t, "text", "line_width", "background", "alignment", "text_opacity", "see_through", "default_background", mode="final")
    S.record(n, "width", "height", "response", mode="final")


COMMON = ('CustomName:\'"Bob"\',CustomNameVisible:1b,Silent:1b,NoGravity:1b,Glowing:1b,Invulnerable:1b,Tags:["a","b"],'
          'PersistenceRequired:1b,LeftHanded:1b,Health:7f,NoAI:1b,'
          'active_effects:[{id:"minecraft:speed",amplifier:1b,duration:2000,show_particles:0b}],'
          'equipment:{head:{id:"minecraft:iron_helmet",count:1},mainhand:{id:"minecraft:stick",count:1}},'
          'drop_chances:{head:0.5f,mainhand:0.25f}')
COMMON_PATHS = ("CustomName", "CustomNameVisible", "Silent", "NoGravity", "Glowing", "Invulnerable", "Tags",
                "PersistenceRequired", "LeftHanded", "Health", "NoAI", "active_effects", "equipment", "drop_chances")


def entity16_nbt_round_trip(S):
    """ENTITY-16. Common entity/mob NBT given to `/summon` is read back unchanged (name, flags, tags, effects, gear,
    drop chances) for a spread of mob types."""
    S.rules(difficulty="normal", time=NIGHT)
    x = -12.5
    for kind in ("zombie", "skeleton", "creeper", "pig", "cow", "sheep", "villager", "wolf", "horse", "bat", "spider",
                 "enderman", "iron_golem", "piglin", "phantom"):
        h = S.summon(kind, x, 0, 0.5, f"{COMMON}".replace("PersistenceRequired:1b,", "PersistenceRequired:1b,") )
        S.record(h, *COMMON_PATHS, mode="final")
        x += 1.5 if x < 11 else 0


def entity07_passive_breeding(S):
    """ENTITY-07. Two cows, two sheep and two pigs in love mode breed: a baby appears for each pair (seen by the bot)."""
    S.rules(difficulty="peaceful", time=DAY)
    w = watcher(S, 0.5, -9.5, "Pb")
    for i, kind in enumerate(("cow", "sheep", "pig")):
        x = -8.5 + 8 * i
        S.summon(kind, x, 0, 1.5, f"{P},InLove:600")
        S.summon(kind, x + 1, 0, 1.5, f"{P},InLove:600")
    for i in (1, 2, 3):
        S.watch(w, f"experience_orb#{i}", "present", mode="ever")
    S.watch(w, None, events=("level_event",))


def entity09_villager_data(S):
    """ENTITY-09. Villager profession/level/xp load from NBT; a nitwit and a baby villager keep their data."""
    S.rules(difficulty="peaceful", time=DAY)
    for i, nbt in enumerate(('VillagerData:{profession:"minecraft:librarian",level:3,type:"minecraft:desert"},Xp:70',
                             'VillagerData:{profession:"minecraft:nitwit",level:1,type:"minecraft:snow"}',
                             'VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Age:-24000')):
        h = S.summon("villager", -2.5 + 2.5 * i, 0, 0.5, f"{P},NoAI:1b,{nbt}")
        S.record(h, "VillagerData", "Xp", "Age", mode="final")


def entity10_wither_shoots(S):
    """ENTITY-10. A fully charged wither (no Invul) attacks a survival bot with wither skulls."""
    S.rules(difficulty="normal", time=NIGHT)
    bot = S.bot("Wt", 0.5, 0, 0.5, yaw=0)
    S.summon("wither", 0.5, 0, 12.5, f"{P},Invul:0,Health:300f")
    S.cmd("effect give {bot:Wt} resistance 120 4 true", tick=1)
    S.watch(bot, "wither_skull#1", "present", mode="ever")


def block17q_tnt_knockback_packet(S):
    """BLOCK-17q/17p, CMB-13. A primed TNT next to a survival bot sends it the explosion packet with knockback and damages it
    (damage event, bot health)."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Tn", 0.5, 0, 0.5, yaw=0)
    S.summon("tnt", 2.5, 0, 0.5, "fuse:20s,Fuse:20s")
    S.watch(bot, None, "health", mode="final", tol=0.01, events=("explode", "damage_event"),
            event_ignore=("rest", "blocks", "source_direct", "source_cause"))


def block13j_portal_spawns_piglin(S):
    """BLOCK-13j. A nether portal in the overworld spawns zombified piglins on random ticks."""
    S.rules(difficulty="normal", time=NIGHT, random_tick_speed=4000)
    w = watcher(S, 0.5, -9.5, "Pp")
    S.fill(-2, 0, 4, 1, 4, 4, "obsidian")
    S.fill(-1, 1, 4, 0, 3, 4, "nether_portal[axis=x]")
    S.watch(w, "zombified_piglin#1", "present", mode="ever")


def item16_trade_generation(S):
    """ITEM-16c/16d/16e. Opening a villager's trade screen generates offers for its profession (count within the
    vanilla range; the random picks and generated item modifiers are not compared)."""
    S.rules(difficulty="peaceful", time=DAY)
    bot = S.bot("Tr", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    vs = []
    for i, prof in enumerate(("librarian", "farmer", "armorer")):
        v = S.summon("villager", -3.5 + 3.5 * i, 0, 3.5, f"{P},NoAI:1b,VillagerData:{{profession:\"minecraft:{prof}\",level:1,type:\"minecraft:plains\"}}")
        vs.append(v)
        S.at(5 + 4 * i, lambda T, v=v: (T.bot(bot).look_at_entity(T.eid(v)), T.bot(bot).interact(T.eid(v))))
    for v in vs:
        S.record(v, "Offers.Recipes#len", mode="final", tol=2.0)


def mob18c_dolphin_grace_boat(S):
    """MOB-18c. A bot riding a boat in a water pool next to a dolphin: the dolphin swims about (Pos changes) and a
    boat rider is not `isSwimming`, so the swim-with-player goal never gives Dolphin's Grace (compared with `ever`);
    the boat-follow goal only reacts when the rider moves horizontally."""
    S.rules(difficulty="peaceful", time=DAY)
    S.fill(-8, -1, 0, 8, 5, 12, "glass")
    S.fill(-7, 0, 1, 7, 4, 11, "water")
    bot = S.bot("Dg", 0.5, 1, 6.5, yaw=0, gamemode="creative")
    S.summon("oak_boat", 0.5, 1, 6.5, "", tick=2)
    S.cmd("ride {bot:Dg} mount @e[type=oak_boat,limit=1,sort=nearest]", tick=4)
    d = S.summon("dolphin", 3.5, 1, 8.5, P)
    S.record(d, "Pos", mode="changed", tol=0.3)
    S.record(d, "Health", mode="final", tol=0.01)
    S.watch(bot, None, "effects.dolphins_grace", mode="ever")
    S.watch(bot, None, "effects.dolphins_grace", "held", mode="final")


def mob19g_nautilus(S):
    """MOB-19g. A nautilus and a zombie nautilus swim in a pool (they move, keep their health), and a zombie nautilus
    in daylight keeps its health (it does not burn)."""
    S.rules(difficulty="normal", time=DAY)
    S.fill(-6, -1, 2, 6, 4, 10, "glass")
    S.fill(-5, 0, 3, 5, 3, 9, "water")
    w = watcher(S, 0.5, -3.5, "Na")
    n = S.summon("nautilus", -2.5, 1, 5.5, P)
    z = S.summon("zombie_nautilus", 2.5, 1, 5.5, P)
    S.record(n, "Health", mode="final", tol=0.01)
    S.record(z, "Health", mode="final", tol=0.01)
    S.record(n, "Pos", mode="changed", tol=0.3)
    S.record(z, "Pos", mode="changed", tol=0.3)
    S.watch(w, n, "present", mode="seq")
    S.watch(w, z, "present", mode="seq")


def itms09_ominous_bottle(S):
    """ITMS-09. Drinking an ominous bottle (amplifier 2) gives the bot Bad Omen III and uses up the bottle."""
    S.rules(difficulty="normal", time=DAY)
    bot = S.bot("Ob", 0.5, 0, 0.5, yaw=0)
    S.cmd("item replace entity {bot:Ob} hotbar.0 with ominous_bottle[ominous_bottle_amplifier=2] 1", tick=1)
    S.at(3, lambda T: T.bot(bot).use_item())
    S.watch(bot, None, "effects.bad_omen", "held", mode="final")
    S.watch(bot, None, "effects.bad_omen", mode="ever")


def itms13c_bundle_use_drops(S):
    """ITMS-13c. Right-clicking a bundle drops its contents as item entities over the next ticks and empties it."""
    S.rules(difficulty="peaceful", time=DAY)
    bot = S.bot("Bu", 0.5, 0, 0.5, yaw=0)
    S.cmd('item replace entity {bot:Bu} hotbar.0 with bundle[bundle_contents=[{id:"minecraft:apple",count:3},'
          '{id:"minecraft:stick",count:5}]] 1', tick=1)
    S.at(3, lambda T: T.bot(bot).use_item())
    # the drop velocity is random (D1: only presence and the item metadata are compared per tick); vanilla sends the bundle
    # slot update one tick after the use, Pumpkin in the same tick (shift 1)
    for n in (1, 2):
        S.watch(bot, f"item#{n}", "present", "meta.DATA_ITEM", mode="tick")
    S.watch(bot, None, "slot.36", mode="shift", shift=1,
            known="D125: vanilla syncs the bundle slot one tick after the use, Pumpkin in the same tick")


def itms13g_bundle_click_sounds(S):
    """ITMS-13g. Bundle sounds (the tooltip is drawn by the client from the synced `bundle_contents`, compared as slot components): putting an
    apple stack into a bundle with the cursor and taking it out again (right click), a refused shulker box (insert fail), the bundle on the
    cursor picking up a slot and emptying into an empty slot, and using a filled bundle (drop contents sounds), with the slots after each step."""
    S.rules(difficulty="peaceful", time=DAY)
    bot = S.bot("Bc", 0.5, 0, 0.5, yaw=0)
    ear = S.bot("Bo", 3.5, 0, 0.5)    # vanilla `Player.playSound` excludes the acting player: only an observer receives the sounds
    S.cmd("item replace entity {bot:Bc} hotbar.0 with bundle 1", tick=1)
    S.cmd("item replace entity {bot:Bc} hotbar.1 with apple 5", tick=1)
    S.cmd("item replace entity {bot:Bc} hotbar.2 with shulker_box 1", tick=1)
    click = lambda t, slot, button: S.at(t, lambda T: T.bot(bot).container_click(slot, button, 0, 0))
    click(4, 37, 0)    # pick up the apples
    click(6, 36, 0)    # click the bundle: insert
    click(10, 36, 1)   # right click the bundle: take one out
    click(14, 37, 0)   # put it down
    click(18, 38, 0)   # pick up the shulker box
    click(20, 36, 0)   # refused by the bundle
    click(24, 38, 0)   # put it back
    click(28, 36, 0)   # pick up the bundle
    click(30, 37, 0)   # bundle on the cursor takes the apples from the slot
    click(32, 39, 1)   # right click an empty slot: put them down
    click(34, 39, 0)   # and take them again
    click(36, 36, 0)   # put the bundle back
    S.at(40, lambda T: T.bot(bot).hotbar(0))
    S.at(42, lambda T: T.bot(bot).use_item())
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", mode="seq")
    S.watch(ear, None, events=("sound",), event_ignore=("pitch", "seed"))



def _phantom_bot(S, label):
    """A survival bot on a grass platform away from the scenario floor (the 17x17 stone floor would block the sky) and
    low enough that a phantom spawned 20..34 blocks above stays within live_lib's 24-block `near` window of Y0.
    time_since_rest is preset far above 72000 so PhantomSpawner's `nextInt(timeSinceRest) < 72000` skip is ~0."""
    S.rules(difficulty="hard", time=NIGHT, spawn_mobs=True, spawn_monsters=True, spawn_phantoms=True)
    S.fill(18, -16, 18, 22, 12, 22, "air")
    S.fill(18, -17, 18, 22, -17, 22, "grass_block")
    bot = S.bot(label, 20.5, -16, 20.5, yaw=0,
                stats={"minecraft:custom": {"minecraft:time_since_rest": 2000000000}})
    S.cmd("effect give {bot:%s} resistance infinite 4 true" % label, tick=1)
    return bot


def mob16a_phantom_insomnia(S):
    """MOB-16a. A survival bot under open sky at night on hard with time_since_rest far above 72000 ticks attracts
    phantoms: the spawner's first check runs right away, later ones every 1200-2400 ticks (presence compared). Each check
    still rolls `difficulty.isHarderThan(nextFloat() * 3)` (2.25 on hard: one in four fails) and only one or two checks fall
    into the 3000 ticks, so a run without a phantom happens on either server (vanilla runs ended both ways)."""
    bot = _phantom_bot(S, "Pi")
    S.watch(bot, "phantom#1", "present", mode="ever",
            known="D1: KI live_mobs_c: whether the spawner's random draws (difficulty roll, 1200-2400 tick delay) spawn a phantom within 3000 ticks is random on both servers (vanilla runs: with and without one)")


def mob16d_phantom_spawn_height(S):
    """MOB-16d. Phantoms spawn 20..34 blocks above the player (`pos.above(20 + nextInt(15))`): the first phantom the
    bot sees is added within that band (client-visible spawn height relative to the bot; a boolean, not the exact y)."""
    bot = _phantom_bot(S, "Ph")
    S.watch(bot, "phantom#1", "present", "spawn_in_20_34", mode="ever",
            known="D1: KI live_mobs_c: whether the spawner's random draws (difficulty scaling, nextInt) spawn a phantom within 3000 ticks is random; Pumpkin's phantom spawns in the 20..34 band")


def block12v_bee_grows_crop(S):
    """BLOCK-12v. A bee holding nectar (`HasNectar:1b`) with a valid hive (a beehive block about 20 blocks away; it may not
    enter it, `CannotEnterHiveTicks`) flies over a field of age-0 wheat and `BeeGrowCropGoal` grows crops below it one
    stage at a time (about 1 in 15 goal ticks, at most 10 crops): the bee's `CropsGrownSincePollination` rises above 0.
    Growth is random, so only that headline (did the counter change) is compared; random ticks are off so no wheat
    grows on its own. The field is a glass box 3 high: the goal only looks 1 and 2 blocks below the bee, and a free bee
    climbs or wanders off towards its hive, so the first growth came late (vanilla tick 46, 198 and 213 in three runs,
    Pumpkin 1, 82 and not within 600 ticks, D1); in the box the bee stays over the wheat."""
    S.rules(difficulty="normal", time=DAY, random_tick_speed=0)
    w = watcher(S, 0.5, -7.5, "Bg")
    S.fill(-13, 0, -4, 13, 3, 13, "glass")
    S.fill(-12, 0, -3, 12, 2, 12, "air")
    S.fill(-12, -1, -3, 12, -1, 12, "farmland")
    S.fill(-12, 0, -3, 12, 0, 12, "wheat[age=0]")
    S.block(13, 0, -12, "beehive[facing=north]")
    hx, hy, hz = S.abs(13, 0, -12)
    b = S.summon("bee", 0.5, 1, 5.5, f"{P},HasNectar:1b,CropsGrownSincePollination:0,CannotEnterHiveTicks:3000,"
                 f"hive_pos:[I;{hx},{hy},{hz}]")
    S.record(b, "CropsGrownSincePollination", mode="changed")
    S.record(b, "HasNectar", mode="final")
    del w


SCENARIOS = [(n, ground(f), t) for n, f, t in [
    ("block12v_bee_grows_crop", block12v_bee_grows_crop, 1200),
    ("mob16a_phantom_insomnia", mob16a_phantom_insomnia, 3000),
    ("mob16d_phantom_spawn_height", mob16d_phantom_spawn_height, 3000),
    ("mob18c_dolphin_grace_boat", mob18c_dolphin_grace_boat, 200),
    ("itms13g_bundle_click_sounds", itms13g_bundle_click_sounds, 60),
    ("itms13c_bundle_use_drops", itms13c_bundle_use_drops, 60),
    ("itms09_ominous_bottle", itms09_ominous_bottle, 60),
    ("mob19g_nautilus", mob19g_nautilus, 200),
    ("item16_trade_generation", item16_trade_generation, 30),
    ("block17q_tnt_knockback_packet", block17q_tnt_knockback_packet, 80),
    ("block13j_portal_spawns_piglin", block13j_portal_spawns_piglin, 200),
    ("entity07_passive_breeding", entity07_passive_breeding, 120),
    ("entity09_villager_data", entity09_villager_data, 10),
    ("entity10_wither_shoots", entity10_wither_shoots, 100),
    ("entity16_nbt_round_trip", entity16_nbt_round_trip, 10),
    ("entity19_display_and_stands", entity19_display_and_stands, 10),
    ("mob11f_dragon_boss_bar", mob11f_dragon_boss_bar, 40),
    ("biom02h_snow_golem_melts_in_desert", biom02h_snow_golem_melts_in_desert, 20),
]]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
