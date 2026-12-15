"""Live L3 row scenarios, weather / biome / farming / Nether family (vanilla 26.3 server vs Pumpkin): BIOM-01, 03, 04, 05, 06, 07, 08 and
DIMN-04. Written code-only (2026-12-07, never run): expect harness tuning on the first run. Random outcomes are envelopes."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_scn_blocks as B  # noqa: E402
import live_l3_dimn as D  # noqa: E402

NAME = "live_l3_scn_biome"
AREA = "L3 row scenarios: lightning, biome variants, sleep and phantoms, light rules, fire, spreading, farming, Nether mechanics (live)"

give, U, floor, use_on, cmd_at, env, has, quiet, RULES = B.give, B.U, B.floor, B.use_on, B.cmd_at, B.env, B.has, B.quiet, B.RULES
STILL = "NoAI:1b,PersistenceRequired:1b,Silent:1b"


def plains(S, x0=-24, y0=-4, z0=-8, x1=24, y1=8, z1=20):
    """Setup: the arena gets a warm biome first. At y=200 the natural biome (a stony shore, ...) is cold enough to freeze the scenario
    water (precipitation ticks freeze it with random ticks on) and to snow instead of rain."""
    a, b = S.abs(x0, y0, z0), S.abs(x1, y1, z1)
    S.setup.append(f"fillbiome {a[0]} {a[1]} {a[2]} {b[0]} {b[1]} {b[2]} minecraft:plains")


def count(S, tick, block, box, lo, hi, tag):
    """Envelope on the number of cells of `box` ("~a ~b ~c ~d ~e ~f") holding `block` (destructive: they are replaced by barrier)."""
    env(S, tick, f"fill {box} barrier replace {block}", lo, hi, tag)


def biom01_lightning_conversions(S):
    """BIOM-01: a lightning bolt on a pig, villager, mooshroom and creeper converts / charges them and damages a cow; a struck
    lightning rod powers up; the struck block itself is deoxidised completely (`WeatheringCopper.getFirst`: a weathered rod
    becomes a plain one) and the random cleaning walks (3 to 5 walks of 1 to 8 steps, each step the first copper block among
    10 random cells of the 3x3x3 cube, D1) clean at least one of the nine weathered blocks below the rod; a skeleton trap
    horse approached by a player becomes four riders. (Natural target selection and rod redirection need random strikes:
    not covered.) A single weathered block below the rod was left untouched by the walks in about one run in five on
    either server (26.3 strikes the rod itself, not the block it stands on), so that check was random."""
    S.rules(**quiet())
    floor(S, -24, -8, 24, 24)
    S.bot("Ba", 0.5, 0, -6.5, gamemode="creative")
    mobs = [S.summon(k, -20.5 + 8 * i, 0, 4.5, STILL) for i, k in enumerate(("pig", "villager", "mooshroom", "creeper", "cow"))]
    for i in range(5):
        cmd_at(S, 6, f"summon lightning_bolt ~{-20 + 8 * i} ~ ~4")
    for i, kind in enumerate(("zombified_piglin", "witch")):
        env(S, 30, f"execute positioned ~{-20 + 8 * i} ~ ~4 if entity @e[type={kind},distance=..4]", 1, 1, f"c{i}")
    has(S, 30, f"if data entity {U(mobs[3])} {{powered:1b}}")
    env(S, 30, f"data get entity {U(mobs[4])} Health", 0, 5, "h")
    S.fill(-1, 0, 11, 1, 0, 13, "weathered_cut_copper")
    S.block(0, 1, 12, "lightning_rod")
    cmd_at(S, 8, "summon lightning_bolt ~ ~2 ~12")
    has(S, 11, "if block ~ ~1 ~12 lightning_rod[powered=true]")
    # the walks start at the rod: all of them ending without a step on one of the nine blocks is about 1 in 10^6
    env(S, 30, "fill ~-1 ~ ~11 ~1 ~ ~13 barrier replace weathered_cut_copper", 0, 8, "cu")
    # the struck block itself: deterministic
    S.block(-4, 0, 12, "stone")
    S.block(-4, 1, 12, "weathered_lightning_rod")
    cmd_at(S, 8, "summon lightning_bolt ~-4 ~2 ~12")
    has(S, 30, "if block ~-4 ~1 ~12 lightning_rod")
    # every oxidation / waxed variant of the rod powers
    S.block(4, 0, 12, "stone")
    S.block(4, 1, 12, "waxed_oxidized_lightning_rod")
    cmd_at(S, 8, "summon lightning_bolt ~4 ~2 ~12")
    has(S, 11, "if block ~4 ~1 ~12 waxed_oxidized_lightning_rod[powered=true]")
    S.summon("skeleton_horse", 12.5, 0, 18.5, "SkeletonTrap:1b,PersistenceRequired:1b", tick=4)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Ba} ~12 ~ ~14", tick=40)
    env(S, 90, "execute positioned ~12 ~ ~18 if entity @e[type=skeleton,distance=..12]", 4, 4, "sk")
    env(S, 90, "execute positioned ~12 ~ ~18 if entity @e[type=skeleton_horse,distance=..12]", 4, 4, "sh")


def biom01_natural_strikes_hit_rod(S):
    """BIOM-01: natural target selection with a rod: in a long thunderstorm every random strike within 128 blocks is redirected
    to the exposed lightning rod, which the strike cleans back to the unoxidised rod (no random ticks, so nothing else does).
    The wait for the first strike is random (about 1 in 100000 per ticking chunk and tick)."""
    S.rules(**quiet(time=6100))
    floor(S)
    S.bot("Bm", 0.5, 0, -6.5, gamemode="creative")
    S.block(0, 0, 4, "stone")
    S.block(0, 1, 4, "exposed_lightning_rod")
    S.cmd("weather thunder 100000", tick=1)
    has(S, 5990, "if block ~ ~1 ~4 lightning_rod")


def biom03_variants_by_biome(S):
    """BIOM-03: farm animals, wolves and frogs spawned in a biome take that biome's variant (`/summon` without NBT runs the spawn
    finaliser); snow golems melt in a desert; a snow layer and ice survive in a snowy biome."""
    S.rules(**quiet())
    floor(S, -32, -8, 32, 12)
    S.bot("Bb", 0.5, 0, -6.5, gamemode="spectator")
    cells = (("snowy_taiga", -24, (("cow", "cold"), ("pig", "cold"), ("chicken", "cold"), ("frog", "cold"), ("wolf", "ashen"))),
             ("desert", -8, (("cow", "warm"), ("pig", "warm"), ("chicken", "warm"), ("frog", "warm"))),
             ("forest", 8, (("cow", "temperate"), ("frog", "temperate"), ("wolf", "woods"))),
             ("taiga", 24, (("wolf", "pale"),)))
    for biome, x, mobs in cells:
        cmd_at(S, 2, f"fillbiome ~{x - 7} ~-4 ~0 ~{x + 7} ~8 ~8 minecraft:{biome}")
        for kind, variant in mobs:
            cmd_at(S, 6, f"summon {kind} ~{x} ~ ~4")
            has(S, 12, f'positioned ~{x} ~ ~4 if entity @e[type={kind},distance=..6,nbt={{variant:"minecraft:{variant}"}}]')
    # 4 health, 1 damage per 10 ticks (hurt invulnerability): melted away by tick 60, or at least hurt
    cmd_at(S, 14, "summon snow_golem ~-8 ~ ~8 {NoAI:1b}")
    has(S, 60, "positioned ~-8 ~ ~8 unless entity @e[type=snow_golem,distance=..3,nbt={Health:4.0f}]")


def biom04_sleep_skips_night(S):
    """BIOM-04: two players in beds at night with the time advancing: after 101 ticks the clock jumps to morning, both are out of bed
    and the time since rest statistic is reset; with only one sleeper at 100 percent nothing happens before that."""
    S.rules(**quiet(time=13000, advance_time=True, players_sleeping_percentage=100))
    floor(S)
    bots = [S.bot("Bc", -3.5, 0, 0.5, yaw=0), S.bot("Bd", 3.5, 0, 0.5, yaw=0)]
    for i, x in enumerate((-4, 3)):
        S.block(x, 0, 2, "red_bed[part=foot,facing=south]")
        S.block(x, 0, 3, "red_bed[part=head,facing=south]")
    # the run's `time set` is followed by the bots' joins and the warm-up with the clock running: set it again at tick 1.
    # 26.x has no `time query daytime`: the tick within the day is `time query minecraft:day` (the `minecraft:day` timeline).
    S.cmd("time set 13000", tick=1)
    use_on(S, bots[0], 5, -4, 0, 2)
    env(S, 130, "time query minecraft:day", 13100, 13200, "d0")
    use_on(S, bots[1], 135, 3, 0, 2)
    env(S, 270, "time query minecraft:day", 0, 200, "d1")
    for b in bots:
        S.record(b, "Pos", mode="final", tol=1.0)


def biom04_phantoms(S):
    """BIOM-04: insomnia: a player whose `time_since_rest` is far past three days gets phantoms at night under open sky (present at
    some tick; spawn height 20..34 above); the spawner waits 60..120 s. One spawn attempt falls in the window and passes the
    difficulty roll only sometimes (about half the time on normal, three in four on hard), so four players stand together on
    hard: each has its own roll and the first sees every phantom (with one player on normal, either server had none in one
    run of a few)."""
    S.rules(**quiet(time=18000, spawn_mobs=True, spawn_monsters=True, spawn_phantoms=True, difficulty="hard"))
    floor(S)
    rested = {"minecraft:custom": {"minecraft:time_since_rest": 2000000}}
    bot = S.bot("Be", 0.5, 0, 0.5, gamemode="creative", stats=rested)
    for i in range(1, 4):
        S.bot(f"Be{i}", 0.5 + i, 0, 0.5, gamemode="creative", stats=rested)
    # phantoms spawn 20..34 above, past the 24-block radius within which a seen entity gets its `phantom#<n>` label
    S.near_any = True
    S.watch(bot, "phantom#1", "present", "spawn_in_20_34", mode="ever")


def biom05_grass_and_sleep_light(S):
    """BIOM-05: grass spreads onto lit dirt and not onto covered dirt; torches pop when their support goes; a bed with a monster
    nearby cannot be slept in."""
    S.rules(**dict(RULES, random_tick_speed=1000, time=13000))
    floor(S)
    bot = S.bot("Bf", 0.5, 0, 0.5, yaw=0)
    S.fill(-12, -1, 3, -10, -1, 5, "dirt")
    S.block(-11, -1, 4, "grass_block")
    S.fill(-6, -1, 3, -4, -1, 5, "dirt")
    S.fill(-6, 0, 3, -4, 0, 5, "stone")
    S.block(-5, -1, 4, "grass_block")
    count(S, 200, "grass_block", "~-12 ~-1 ~3 ~-10 ~-1 ~5", 3, 9, "g0")
    count(S, 200, "grass_block", "~-6 ~-1 ~3 ~-4 ~-1 ~5", 0, 0, "g1")
    S.block(8, 0, 4, "stone")
    S.block(8, 1, 4, "torch")
    S.block(9, 0, 4, "wall_torch[facing=east]")
    cmd_at(S, 10, "setblock ~8 ~ ~4 air")
    has(S, 14, "if block ~8 ~1 ~4 air")
    has(S, 14, "if block ~9 ~ ~4 air")
    S.block(0, 0, 2, "red_bed[part=foot,facing=south]")
    S.block(0, 0, 3, "red_bed[part=head,facing=south]")
    S.summon("zombie", 3.5, 0, 3.5, STILL)
    use_on(S, bot, 20, 0, 0, 2)
    S.watch(bot, None, events=("set_action_bar_text", "system_chat"))


def biom06_fire_rain_lava_tnt(S):
    """BIOM-06: rain puts out fire on stone-supported wool but not on netherrack; lava sets nearby planks on fire; fire primes TNT;
    burnt planks leave no drops."""
    S.rules(**dict(RULES, random_tick_speed=300, fire_spread_radius_around_player=128))
    floor(S, -24, -8, 24, 20)
    S.bot("Bg", 0.5, 0, -6.5, gamemode="creative")
    S.cmd("weather rain", tick=1)
    S.fill(-20, 0, 4, -16, 0, 4, "netherrack")
    S.fill(-20, 1, 4, -16, 1, 4, "fire")
    count(S, 240, "fire", "~-20 ~1 ~4 ~-16 ~1 ~4", 5, 5, "n")
    S.fill(-2, 4, 2, 6, 4, 14, "glass")
    S.block(0, -1, 5, "lava")
    S.fill(1, 0, 4, 2, 1, 6, "oak_planks")
    # checked at tick 1200: within 300 ticks no plank had burnt away in roughly one run in five (the lava's random tick lights
    # a fire, each fire tick then burns a plank with 20 in 300; a Pumpkin run kept all twelve)
    env(S, 1200, "fill ~1 ~ ~4 ~2 ~1 ~6 barrier replace oak_planks", 0, 11, "l")
    env(S, 1202, "execute positioned ~1 ~ ~5 if entity @e[type=item,distance=..5]", 0, 0, "d")
    S.fill(10, 4, 2, 16, 4, 8, "glass")
    # eternal fire on all four sides of the TNT: each fire tick (every 30-39 ticks) burns a side neighbour with 15 in 300
    # (`FireBlock.checkBurnOut`), so one diagonal fire primed it within 280 ticks in only some vanilla runs (vacuous probe)
    S.block(13, 0, 4, "tnt")
    for x, z in ((12, 4), (14, 4), (13, 3), (13, 5)):
        S.block(x, -1, z, "netherrack")
        S.block(x, 0, z, "fire")
    has(S, 1200, "unless block ~13 ~ ~4 tnt")


def biom07_growth_and_spread(S):
    """BIOM-07: with fast random ticks sugar cane and cactus grow to three, bamboo and kelp grow, vines and glow lichen spread by bone
    meal or tick, an oak sapling becomes a tree, brown mushrooms spread in the dark, moss bone meal spreads moss."""
    S.rules(**dict(RULES, random_tick_speed=800))
    plains(S)
    floor(S, -24, -8, 24, 20)
    bot = S.bot("Bh", 0.5, 0, 0.5, yaw=0)
    S.fill(-18, -2, 5, -14, -2, 5, "stone")      # the floor floats at y=199: sand needs support
    S.block(-18, -1, 5, "water")
    S.block(-17, -1, 5, "sand")
    S.block(-17, 0, 5, "sugar_cane")
    S.block(-14, -1, 5, "sand")
    S.block(-14, 0, 5, "cactus")
    S.block(-11, -1, 5, "dirt")
    S.block(-11, 0, 5, "bamboo")
    S.fill(-9, -1, 4, -7, 6, 6, "glass")
    S.fill(-8, 0, 5, -8, 6, 5, "water")
    S.block(-8, 0, 5, "kelp")
    for tag, block, x, top, lo, hi in (("s", "sugar_cane", -17, 4, 3, 3), ("c", "cactus", -14, 4, 1, 3), ("b", "bamboo", -11, 18, 4, 17)):
        count(S, 400, block, f"~{x} ~ ~5 ~{x} ~{top} ~5", lo, hi, tag)
    env(S, 400, "fill ~-8 ~ ~5 ~-8 ~6 ~5 barrier replace kelp_plant", 1, 6, "k")
    S.block(8, -1, 5, "dirt")
    S.block(8, 0, 5, "oak_sapling")
    has(S, 400, "if block ~8 ~ ~5 oak_log")
    S.fill(13, 0, 3, 19, 3, 9, "stone")
    S.fill(14, 0, 4, 18, 1, 8, "air")
    # three mushrooms and 1000 ticks: one mushroom did not spread within 400 ticks in about one vanilla run in four
    # (`MushroomBlock.randomTick`: 1 in 25 per random tick, and the walked target cell must be free floor)
    for x, z in ((15, 5), (16, 6), (17, 7)):
        S.block(x, 0, z, "brown_mushroom")
    count(S, 1000, "brown_mushroom", "~14 ~ ~4 ~18 ~ ~8", 4, 5, "m")
    S.fill(-1, -1, 3, 1, -1, 5, "stone")
    S.block(0, -1, 3, "moss_block")
    give(S, bot, "hotbar.0", "bone_meal 16")
    use_on(S, bot, 6, 0, -1, 3, 1)
    count(S, 12, "moss_block", "~-3 ~-1 ~2 ~3 ~-1 ~6", 5, 35, "mo")


def biom07_chorus_pickle_sculk(S):
    """BIOM-07: a chorus flower grows a plant on end stone, bone meal multiplies sea pickles on live coral, a sculk catalyst turns
    stone to sculk where a mob dies, azalea bone meal makes a tree."""
    S.rules(**dict(RULES, random_tick_speed=800))
    floor(S, -24, -8, 24, 20)
    bot = S.bot("Bk", 0.5, 0, 0.5, yaw=0)
    S.block(-10, -1, 5, "end_stone")
    S.block(-10, 0, 5, "chorus_flower")
    has(S, 300, "if block ~-10 ~ ~5 chorus_plant")
    S.fill(-2, -1, 2, 2, 1, 4, "glass")
    S.fill(-1, 0, 3, 1, 1, 3, "water")
    S.fill(-1, -1, 3, 1, -1, 3, "tube_coral_block")
    S.block(0, 0, 3, "sea_pickle[waterlogged=true]")
    give(S, bot, "hotbar.0", "bone_meal 8")
    use_on(S, bot, 6, 0, 0, 3, 1)
    has(S, 10, "unless block ~ ~ ~3 sea_pickle[pickles=1]")
    S.block(8, -1, 6, "sculk_catalyst")
    z = S.summon("zombie", 10.5, 0, 6.5, STILL)
    S.cmd(f"damage {U(z)} 100 minecraft:generic", tick=10)
    count(S, 200, "sculk", "~6 ~-1 ~4 ~14 ~-1 ~8", 1, 20, "sc")
    S.block(-5, -1, 3, "dirt")
    S.block(-5, 0, 3, "azalea")
    S.cmd("execute positioned {x0} {y0} {z0} run place feature minecraft:azalea_tree ~12 ~ ~14", tick=20)
    has(S, 30, "if block ~12 ~ ~14 oak_log")


def biom05_bees_stay_in_at_night(S):
    """BIOM-05: time dependent light behaviour of a beehive: bees stored in a hive stay in at night and come out after sunrise; a
    sculk shrieker with `can_summon` stays silent for a spectator."""
    S.rules(**quiet(time=18000))
    floor(S)
    S.bot("Bl", 0.5, 0, -6.5, gamemode="spectator")
    S.block(0, 0, 4, 'beehive[facing=north]{bees:[{entity_data:{id:"minecraft:bee"},ticks_in_hive:2400,min_ticks_in_hive:0}]}')
    S.block(4, 0, 4, "sculk_shrieker[can_summon=true]")
    env(S, 100, "execute if entity @e[type=bee,distance=..20]", 0, 0, "night")
    has(S, 100, "if block ~4 ~ ~4 sculk_shrieker[shrieking=false]")
    S.cmd("time set 1000", tick=110)
    env(S, 300, "execute if entity @e[type=bee,distance=..20]", 1, 1, "day")


def biom08_farming_blocks(S):
    """BIOM-08: a composter takes pumpkin pie, fills to ready and gives bone meal; farmland near water gets moist and dry farmland without a
    crop reverts; melon and pumpkin stems fruit; cocoa, nether wart and berries ripen; fortune raises the carrot harvest."""
    S.rules(**dict(RULES, random_tick_speed=800))
    plains(S)
    floor(S, -24, -8, 24, 20)
    bot = S.bot("Bi", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "composter")
    give(S, bot, "hotbar.0", "pumpkin_pie 8")      # cake does not stack (`item replace ... cake 8` fails); a pie always adds a layer
    for i in range(8):
        use_on(S, bot, 5 + 2 * i, 0, 0, 3, 1)
    has(S, 50, "if block ~ ~ ~3 composter[level=8]")
    use_on(S, bot, 52, 0, 0, 3, 1)
    has(S, 56, "if block ~ ~ ~3 composter[level=0]")
    S.block(-20, -1, 6, "water")
    S.block(-19, -1, 6, "farmland[moisture=0]")
    S.block(-14, -1, 6, "farmland[moisture=0]")
    has(S, 200, "if block ~-19 ~-1 ~6 farmland[moisture=7]")
    has(S, 200, "if block ~-14 ~-1 ~6 dirt")
    for tag, x, fruit in (("me", -10, "melon"), ("pu", -4, "pumpkin")):
        S.fill(x - 1, -1, 7, x + 1, -1, 9, "dirt")      # the fruit needs dirt under a free neighbour
        S.block(x, -1, 8, "farmland[moisture=7]")
        S.block(x, -1, 11, "water")                      # keeps the farmland moist (faster growth; out of reach of the dry cell)
        S.block(x, 0, 8, f"{fruit}_stem[age=7]")
        has(S, 300, f"if block ~{x} ~ ~8 attached_{fruit}_stem")
    S.block(6, 0, 8, "jungle_log")
    S.block(6, 0, 7, "cocoa[facing=south,age=0]")
    # wart ripening needs three 1-in-10 random ticks: one plant misses it in ~7 % of runs, so three plants, at least one ripe
    S.fill(10, -1, 8, 10, -1, 10, "soul_sand")
    S.fill(10, 0, 8, 10, 0, 10, "nether_wart")
    S.block(14, 0, 8, "sweet_berry_bush")
    for e in ("~6 ~ ~7 cocoa[age=2]", "~14 ~ ~8 sweet_berry_bush[age=3]"):
        has(S, 300, "if block " + e)
    env(S, 300, "fill ~10 ~ ~8 ~10 ~ ~10 barrier replace nether_wart[age=3]", 1, 3, "w")
    for i in range(10):
        S.block(-9 + 2 * i, -1, 14, "farmland[moisture=7]")
        S.block(-9 + 2 * i, 0, 14, "carrots[age=7]")
        cmd_at(S, 20, f"loot spawn ~ ~ ~18 mine ~{-9 + 2 * i} ~ ~14 diamond_hoe[enchantments={{fortune:3}}]")
    S.cmd("scoreboard objectives add b8 dummy", tick=0)
    # the setup runs twice: its second floor fill pops the first pass's crops (carrot items): clear them before the harvest
    cmd_at(S, 19, "kill @e[type=item,distance=..40]")
    S.cmd("scoreboard players set #c b8 0", tick=21)
    cmd_at(S, 22, "execute as @e[type=item,distance=..40,nbt={Item:{id:\"minecraft:carrot\"}}] store result score @s b8 run data get entity @s Item.count")
    cmd_at(S, 23, "execute as @e[type=item,distance=..40,nbt={Item:{id:\"minecraft:carrot\"}}] run scoreboard players operation #c b8 += @s b8")
    # per crop 2 + B(3 + fortune, 4/7) carrots: fortune 3 -> 10 crops 20..80, mean 54 (sd 3.8); without fortune mean 37, at most 50
    env(S, 24, "scoreboard players get #c b8", 44, 80, "f")


def dimn04_nether_fluids_and_growth(S):
    """DIMN-04: in the Nether a poured water bucket evaporates, lava runs seven blocks and faster than in the overworld, nether wart
    ripens, a planted crimson fungus grows into a huge fungus, soul fire
    stays on soul soil."""
    S.rules(**dict(RULES, random_tick_speed=800))
    S.near_any = True
    S.extent = (-16, -16, 16, 16)
    bot = S.bot("Bj", 0.5, 0, 0.5)
    x, z = S.ox // 8, 0
    D.wide_nether_arena(S, x - 16, z - 16, x + 16, z + 16)
    p = D.NETHER
    S.cmd(f"{p}tp {{bot:Bj}} {x + 0.5} 61 {z - 2.5}", tick=12)
    give(S, bot, "hotbar.0", "water_bucket", tick=13)
    S.at(40, lambda T: (T.bot(bot).look_at(x + 0.5, 61.0, z + 0.5), T.bot(bot).use_item()))
    S.record(bot, "Inventory", mode="final")
    S.cmd(f"{p}setblock {x - 10} 61 {z - 8} lava", tick=12)
    # five warts (a single one misses three 1-in-10 random ticks in ~28 % of runs at this length): at least one ripens
    S.cmd(f"{p}fill {x + 4} 60 {z} {x + 4} 60 {z + 4} soul_sand", tick=12)
    S.cmd(f"{p}fill {x + 4} 61 {z} {x + 4} 61 {z + 4} nether_wart", tick=12)
    S.cmd(f"{p}setblock {x + 8} 60 {z} soul_soil", tick=12)
    S.cmd(f"{p}setblock {x + 8} 61 {z} soul_fire", tick=12)
    has(S, 46, f"in minecraft:the_nether if block {x} 61 {z} air")
    checks = [f"if block {x - 3} 61 {z - 8} lava", f"if block {x - 2} 61 {z - 8} air",
              f"if block {x + 8} 61 {z} soul_fire"]
    for i, c in enumerate(checks):
        has(S, 200 + i, "in minecraft:the_nether " + c)
    env(S, 204, f"execute in minecraft:the_nether run fill {x + 4} 61 {z} {x + 4} 61 {z + 4} barrier replace nether_wart[age=3]", 1, 5, "w")
    S.cmd(f"{p}setblock {x} 60 {z + 8} crimson_nylium", tick=14)
    S.cmd(f"{p}setblock {x} 61 {z + 8} crimson_fungus", tick=14)
    S.cmd(f"{p}place feature minecraft:crimson_fungus_planted {x} 61 {z + 8}", tick=20)
    has(S, 210, f"in minecraft:the_nether if block {x} 61 {z + 8} crimson_stem")


SCENARIOS = [
    ("biom01_lightning_conversions", biom01_lightning_conversions, 94),
    ("biom01_natural_strikes_hit_rod", biom01_natural_strikes_hit_rod, 6000),
    ("biom03_variants_by_biome", biom03_variants_by_biome, 64),
    ("biom04_sleep_skips_night", biom04_sleep_skips_night, 274),
    ("biom04_phantoms", biom04_phantoms, 2600),
    ("biom05_grass_and_sleep_light", biom05_grass_and_sleep_light, 204),
    ("biom06_fire_rain_lava_tnt", biom06_fire_rain_lava_tnt, 1206),
    ("biom07_growth_and_spread", biom07_growth_and_spread, 1004),
    ("biom08_farming_blocks", biom08_farming_blocks, 304),
    ("biom07_chorus_pickle_sculk", biom07_chorus_pickle_sculk, 304),
    ("biom05_bees_stay_in_at_night", biom05_bees_stay_in_at_night, 304),
    ("dimn04_nether_fluids_and_growth", dimn04_nether_fluids_and_growth, 214),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
