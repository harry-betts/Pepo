"""Live L3 row scenarios, items / menus / loot family (vanilla 26.3 server vs Pumpkin): ITEM-01, CMB-11, ENCH-03, ITMS-07, ITMS-09,
ITMS-14, MENU-05, PROG-10. Written code-only (2026-12-07, never run): expect harness tuning on the first run."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_scn_blocks as B  # noqa: E402

NAME = "live_l3_scn_items"
AREA = "L3 row scenarios: component round trip, fishing statistics, fireworks, spawn items, recipes, stations, loot contexts (live)"

give, U, floor, use_on, cmd_at, env, has, quiet, RULES = B.give, B.U, B.floor, B.use_on, B.cmd_at, B.env, B.has, B.quiet, B.RULES
STILL = "NoAI:1b,PersistenceRequired:1b,Silent:1b"
LIVE_BOT_TICKS = 9500     # one 8-bot fishing statistics scenario per server run: every bot's packet log is held until the run ends

COMPONENTS = (
    'diamond_sword[damage=5,repair_cost=3,custom_name="x",item_name="y",lore=["a","b"],enchantments={sharpness:2},unbreakable={}]',
    'potion[potion_contents={custom_color:255,custom_effects:[{id:"speed",duration:100}]},rarity="epic",custom_data={a:1,b:[I;1,2]}]',
    'leather_chestplate[dyed_color=65280,trim={material:"gold",pattern:"coast"},attribute_modifiers=[{type:"armor",amount:1,operation:"add_value",id:"p:a"}]]',
    'written_book[written_book_content={title:"t",author:"a",pages:["p"]},enchantment_glint_override=true]',
    'writable_book[writable_book_content={pages:["q"]}]',
    'firework_rocket[fireworks={flight_duration:2,explosions:[{shape:"star",colors:[1],fade_colors:[2],has_trail:true,has_twinkle:true}]}]',
    'player_head[profile={name:"Notch"},note_block_sound="block.note_block.bell"]',
    'white_banner[banner_patterns=[{pattern:"creeper",color:"red"}],base_color="blue"]',
    'bundle[bundle_contents=[{id:"stone",count:3},{id:"apple",count:2}]]',
    'shulker_box[container=[{slot:0,item:{id:"stone",count:5}}],lock={items:"stick"}]',
    'compass[lodestone_tracker={target:{pos:[1,2,3],dimension:"overworld"},tracked:false}]',
    'suspicious_stew[suspicious_stew_effects=[{id:"poison",duration:60}],use_remainder={id:"bowl"},use_cooldown={seconds:2}]',
    'stick[max_damage=10,damage=2,max_stack_size=1,food={nutrition:2,saturation:1},consumable={consume_seconds:0.5},tool={rules:[]},weapon={},enchantable={value:3}]',
    'bee_nest[bees=[{entity_data:{id:"bee"},ticks_in_hive:1,min_ticks_in_hive:5}],block_state={honey_level:"3"}]',
    # 26.x `PotDecorations` is a {back,left,right,front} map of item templates (the pre-26 list of four ids is refused by /give)
    'decorated_pot[pot_decorations={back:{id:"brick"},left:{id:"angler_pottery_sherd"},right:{id:"brick"},front:{id:"brick"}},'
    'tooltip_display={hide_tooltip:true}]',
    'goat_horn[instrument="sing_goat_horn",damage_resistant={types:"#is_fire"},glider={},equippable={slot:"head"},item_model="stone"]',
)


def item01_component_round_trip(S):
    """ITEM-01: stacks with many component types given by command: the saved inventory, what the client is sent, and the same stacks
    after a move to an ender chest slot and back and after a drop and pickup."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Ia", 0.5, 0, 0.5)
    for i, item in enumerate(COMPONENTS):
        S.cmd("give {bot:Ia} " + item, tick=2 + i)
    S.cmd("item replace entity {bot:Ia} enderchest.0 from entity {bot:Ia} hotbar.0", tick=22)
    S.cmd("item replace entity {bot:Ia} weapon.offhand from entity {bot:Ia} enderchest.0", tick=24)
    S.at(26, lambda T: (T.bot(bot).hotbar(1), T.bot(bot).drop()))
    # the pickup delay of a thrown item is 40 ticks: the bot steps onto it afterwards and picks it up again
    S.cmd("execute as {bot:Ia} at @s run tp @s @e[type=item,sort=nearest,limit=1]", tick=68)
    S.record(bot, "Inventory", "EnderItems", "equipment", mode="final")
    S.watch(bot, None, *[f"slot.{36 + i}" for i in range(9)], mode="final")


def _pond(S):
    # A closed stone basin: the arena floats at Y0 = 200, so open pond sides cascade waterfalls down to the terrain (tens of thousands
    # of fluid block updates logged per bot: the first run grew the harness to 16 GB).
    floor(S, -24, -8, 24, 14)
    S.fill(-25, -5, 0, 25, -1, 13, "stone")
    S.fill(-24, -4, 1, 24, -1, 12, "water")


def _anglers(S, prefix, rod, n, x0, cycles, wait, holder, obj, what="*"):
    for k in range(n):
        name = f"{prefix}{k}"
        bot = S.bot(name, x0 + 3 * k, 0, -1.5, pitch=20)
        give(S, bot, "hotbar.0", rod)
        t = 5 + k
        for _ in range(cycles):
            S.at(t, lambda T, bot=bot: T.bot(bot).use_item())
            S.at(t + wait, lambda T, bot=bot: T.bot(bot).use_item())
            t += wait + 2
        end = 5 + n + cycles * (wait + 2) + 5
        S.cmd(f"execute store result score #t {obj} run clear {{bot:{name}}} {what} 0", tick=end)
        S.cmd(f"scoreboard players operation #{holder} {obj} += #t {obj}", tick=end)


def cmb11_bite_statistics(S):
    """CMB-11: bite timing and rain: eight lure III rods, eight cast cycles reeled 130 ticks after the cast in rain: the group catch
    count and the experience collected lie in the same envelope on both servers."""
    S.rules(**quiet())
    _pond(S)
    S.cmd("weather rain", tick=1)
    S.cmd("scoreboard objectives add f11 dummy", tick=0)
    S.cmd("scoreboard players set #l f11 0", tick=1)
    _anglers(S, "Ib", "fishing_rod[enchantments={lure:3,unbreaking:3}]", 8, -12.5, 8, 130, "l", "f11")
    end = 5 + 8 + 8 * 132 + 8
    # calibrated on vanilla: 6 and 9 catches in two runs (p ~ 0.12 a cast): 1..18 catches is the 99.9 % binomial range (+ the 8 rods)
    env(S, end, "scoreboard players get #l f11", 8 + 1, 8 + 18, "n")


def ench03_luck_of_the_sea_statistics(S):
    """ENCH-03: luck of the sea: eight lure V + luck III rods over twelve cycles of 90 ticks: the number of catches that are not fish
    (treasure and junk: luck shifts junk to treasure) stays in the vanilla envelope, as does the fish count."""
    S.rules(**quiet())
    _pond(S)
    S.cmd("scoreboard objectives add f3 dummy", tick=0)
    for h in ("a", "f"):
        S.cmd(f"scoreboard players set #{h} f3 0", tick=1)
    _anglers(S, "Ic", "fishing_rod[enchantments={lure:5,luck_of_the_sea:3,unbreaking:3}]", 8, -12.5, 12, 90, "a", "f3")
    end = 5 + 8 + 12 * 92 + 8
    for k in range(8):
        S.cmd(f"execute store result score #t f3 run clear {{bot:Ic{k}}} #minecraft:fishes 0", tick=end)
        S.cmd("scoreboard players operation #f f3 += #t f3", tick=end)
    S.cmd("scoreboard players operation #a f3 -= #f f3", tick=end + 1)
    # calibrated on vanilla (two runs: 19 fish + 1 other, 16 fish + 2 other of 96 casts): the 99.9 % binomial ranges; "other"
    # includes the 8 rods. Too few non-fish catches to see luck's junk -> treasure shift: this only bounds the catch mix.
    env(S, end + 2, "scoreboard players get #f f3", 5, 32, "fish")
    env(S, end + 4, "scoreboard players get #a f3", 8, 8 + 9, "other")


def _craft(S, bot, tick, grid, base, take=True):
    """In an open crafting table: for each (grid slot 1..9 or a tuple of them, hotbar index) pick up the hotbar stack and put it
    down there (one slot: the whole stack, left click; several slots: one item each, right clicks), then shift-click the result
    out. -> the next free tick."""
    for slots, hot in grid:
        S.at(tick, lambda T, hot=hot: T.bot(bot).container_click(base + hot))
        tick += 1
        for slot in (slots if isinstance(slots, tuple) else (slots,)):
            S.at(tick, lambda T, slot=slot, b=int(isinstance(slots, tuple)): T.bot(bot).container_click(slot, b))
            tick += 1
    if take:
        S.at(tick, lambda T: T.bot(bot).container_click(0, 0, 1))
        tick += 1
    return tick


def itms07_star_and_rocket_crafting(S):
    """ITMS-07: crafting a firework star (shape ingredient, two dyes, diamond, glowstone), adding a fade colour, and rockets with
    flight duration 3 carrying that star."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Id", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 2, "crafting_table")
    for i, item in enumerate(("gunpowder", "red_dye", "blue_dye", "diamond", "glowstone_dust", "gold_nugget")):
        give(S, bot, f"hotbar.{i}", item)
    use_on(S, bot, 5, 0, 0, 2, 1)
    _craft(S, bot, 8, [(i + 1, i) for i in range(6)], 37)
    S.record(bot, "Inventory", window=(24, 24))
    S.cmd("item replace entity {bot:Id} hotbar.1 with yellow_dye", tick=26)
    S.cmd("item replace entity {bot:Id} hotbar.2 with firework_star[firework_explosion={shape:\"creeper\",colors:[11743532]}]", tick=26)
    _craft(S, bot, 28, [(1, 2), (2, 1)], 37)
    # the rocket: paper, three gunpowder (flight duration 3) and the faded star (the second quick-moved result: hotbar.7, the first
    # one took hotbar.8)
    for i, item in enumerate(("paper", "gunpowder 3")):
        S.cmd(f"item replace entity {{bot:Id}} hotbar.{3 + i} with {item}", tick=36)
    t = _craft(S, bot, 38, [(1, 3), ((2, 3, 4), 4), (5, 7)], 37)
    S.at(t + 1, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", mode="final")


def itms07_explosion_matrix(S):
    """ITMS-07: rockets with every explosion shape: entity events and damage by number of stars (none, one, three) to mobs next to the
    burst."""
    S.rules(**quiet())
    floor(S, -24, -8, 24, 14)
    bot = S.bot("Ie", 0.5, 0, -6.5, gamemode="creative")
    shapes = ("small_ball", "large_ball", "star", "creeper", "burst")
    for i, shape in enumerate(shapes):
        x = -20 + 10 * i
        n = (1, 3, 1, 0, 2)[i]
        stars = ",".join('{shape:"%s",colors:[I;1]}' % shape for _ in range(n))
        cow = S.summon("cow", x + 1.5, 0, 4.5, STILL)
        S.summon("firework_rocket", x + 0.5, 0.5, 4.5,
                 'LifeTime:8,FireworksItem:{id:"minecraft:firework_rocket",count:1,components:{"minecraft:fireworks":{explosions:[%s]}}}' % stars, tick=4)
        S.record(cow, "Health", mode="final")
    S.watch(bot, None, events=("entity_event",), event_shift=1)


def itms09_eye_of_ender(S):
    """ITMS-09: a thrown eye of ender flies towards the stronghold and is gone (dropped or shattered) after 80 ticks; an eye put into
    an end portal frame fills it, and the twelfth opens the portal."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("If", 0.5, 0, -2.5, yaw=0, pitch=-20)
    give(S, bot, "hotbar.0", "ender_eye 8")
    S.at(5, lambda T: T.bot(bot).use_item())
    S.watch(bot, "eye_of_ender#1", "pos", tol=1.0, window=(8, 60))
    S.watch(bot, "eye_of_ender#1", "present", mode="seq")
    for x in (3, 4, 5):
        S.block(x, 0, 0, "end_portal_frame[facing=south,eye=true]")
        S.block(x, 0, 4, "end_portal_frame[facing=north,eye=true]")
    for z in (1, 2, 3):
        S.block(2, 0, z, "end_portal_frame[facing=east,eye=true]")
        S.block(6, 0, z, "end_portal_frame[facing=west,eye=true]")
    S.block(3, 0, 0, "end_portal_frame[facing=south,eye=false]")
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:If} ~3.5 ~ ~-2.5", tick=100)
    use_on(S, bot, 104, 3, 0, 0, 1)
    has(S, 110, "if block ~3 ~ ~ end_portal_frame[eye=true]")
    has(S, 110, "if block ~4 ~ ~2 end_portal")
    S.record(bot, "Inventory", mode="final")


def itms14_cooking_and_remainders(S):
    """ITMS-14: furnace, blast furnace, smoker and campfire cook times and stored experience; a cake crafted from milk buckets leaves
    the buckets; `/recipe give` and `take` counts."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Ig", 0.5, 0, 0.5, yaw=0)
    for x, block, item in ((-8, "furnace", "raw_iron"), (-6, "blast_furnace", "raw_iron"), (-4, "smoker", "beef")):
        cmd_at(S, 2, f'setblock ~{x} ~ ~3 {block}{{Items:[{{Slot:0b,id:"minecraft:{item}",count:2}},{{Slot:1b,id:"minecraft:coal",count:1}}]}}')
        # output count after 150 / 300 / 425 ticks (furnace) and 60 / 150 / 250 (blast furnace, smoker): the counts vanilla reads
        # (1, 2, 2 each, read off vanilla: the cookers run ahead of the recipes' 200-tick cook times under the harness clock, for a
        # reason not yet understood; Pumpkin matches every read)
        for i, t in enumerate((150, 300, 425) if block == "furnace" else (60, 150, 250)):
            env(S, t, f"data get block ~{x} ~ ~3 Items[{{Slot:2b}}].count", min(i + 1, 2), min(i + 1, 2), f"{-x}_{i}")
        has(S, 430, f"if data block ~{x} ~ ~3 RecipesUsed")
    S.block(4, 0, 3, "campfire")
    cmd_at(S, 2, 'data merge block ~4 ~ ~3 {Items:[{Slot:0b,id:"minecraft:beef",count:1}],CookingTimes:[I;0,0,0,0],CookingTotalTimes:[I;100,0,0,0]}')
    env(S, 110, "execute positioned ~4 ~ ~3 if entity @e[type=item,distance=..3,nbt={Item:{id:\"minecraft:cooked_beef\"}}]", 1, 1, "cf")
    S.block(0, 0, 2, "crafting_table")
    for i, item in enumerate(("milk_bucket", "milk_bucket", "milk_bucket", "sugar 2", "egg", "wheat 3")):
        give(S, bot, f"hotbar.{i}", item)
    use_on(S, bot, 5, 0, 0, 2, 1)
    t = _craft(S, bot, 8, [(1, 0), (2, 1), (3, 2), ((4, 6), 3), (5, 4), ((7, 8, 9), 5)], 37)     # milk x3 / sugar egg sugar / wheat x3
    S.at(t, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", window=(30, 30))
    S.cmd("recipe take {bot:Ig} *", tick=32)
    for i, c in enumerate(("recipe give {bot:Ig} minecraft:cake", "recipe give {bot:Ig} minecraft:cake", "recipe take {bot:Ig} minecraft:cake",
                           "recipe take {bot:Ig} minecraft:cake")):
        B.store_probe(S, 34 + 2 * i, "result", "run " + c)


def menu05_brewing_chain(S):
    """MENU-05 (brewing): three water bottles brewed with nether wart, then blaze powder (strength), redstone (long) and gunpowder
    (splash); fuel use, brew times and the bottles read after each step."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Ih", 0.5, 0, 0.5, yaw=0)
    bottle = 'id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}'
    S.block(0, 0, 3, 'brewing_stand{Items:[{Slot:0b,%s},{Slot:1b,%s},{Slot:2b,%s},{Slot:4b,id:"minecraft:blaze_powder",count:2}]}' % ((bottle,) * 3))
    use_on(S, bot, 4, 0, 0, 3, 2)
    for i, item in enumerate(("nether_wart", "blaze_powder", "redstone", "gunpowder")):
        S.cmd("execute positioned {x0} {y0} {z0} run item replace block ~ ~ ~3 container.3 with " + item, tick=6 + 420 * i)
    S.watch(bot, None, events=("container_set_slot", "container_set_data"), event_shift=1, event_ignore=("state",))
    S.record(bot, "Inventory", mode="final")
    for i in range(3):
        has(S, 1690, f'if data block ~ ~ ~3 Items[{{Slot:{i}b,id:"minecraft:splash_potion",components:{{"minecraft:potion_contents":{{potion:"minecraft:long_strength"}}}}}}]')


def menu05_smithing_trim_and_anvil_wear(S):
    """MENU-05 (smithing trim, anvil damage roll): an armour trim applied at the smithing table; 40 anvil renames wear the anvil
    (12 percent per use: expected damage stage between chipped and destroyed)."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Ii", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 2, "smithing_table")
    for i, item in enumerate(("coast_armor_trim_smithing_template", "iron_chestplate", "gold_ingot")):
        give(S, bot, f"hotbar.{i}", item)
    use_on(S, bot, 4, 0, 0, 2, 1)
    for i in range(3):
        S.at(7 + i, lambda T, i=i: T.bot(bot).container_click(31 + i, 0, 1))
    S.at(12, lambda T: T.bot(bot).container_click(3, 0, 1))
    S.at(14, lambda T: T.bot(bot).close_container())
    S.record(bot, "Inventory", window=(18, 18))
    S.block(2, 0, 2, "anvil")
    S.cmd("xp set {bot:Ii} 100 levels", tick=20)
    S.cmd("clear {bot:Ii}", tick=20)
    use_on(S, bot, 24, 2, 0, 2, 1)
    for i in range(40):
        t = 26 + 6 * i
        S.cmd("item replace entity {bot:Ii} hotbar.0 with stick", tick=t)
        S.at(t + 1, lambda T: T.bot(bot).container_click(30, 0, 1))
        S.at(t + 2, lambda T, i=i: T.bot(bot).rename_item(f"n{i}"))
        S.at(t + 4, lambda T: T.bot(bot).container_click(2, 0, 1))
    has(S, 270, "unless block ~2 ~ ~2 anvil")


def prog10_bartering(S):
    """PROG-10 (bartering): six adult piglins each get a gold ingot: the ingots are consumed and every piglin throws something back
    (the item itself is a random draw). The piglin may pick a thrown item up again 10 ticks later (it lands within reach and the
    empty main hand takes any item, on both servers): an item near the box or a main-hand item counts as the barter."""
    S.rules(**quiet())
    floor(S)
    S.bot("Ij", 0.5, 0, -7.5, gamemode="creative")
    for i in range(6):
        x = -15 + 6 * i
        S.fill(x - 2, 0, 2, x + 2, 2, 6, "glass")
        S.fill(x - 1, 0, 3, x + 1, 2, 5, "air")
        S.summon("piglin", x + 0.5, 0, 4.5, "PersistenceRequired:1b,IsImmuneToZombification:1b,CannotHunt:1b")
        S.summon("item", x + 0.5, 0.2, 4.5, 'Item:{id:"minecraft:gold_ingot",count:1}', tick=10)
    env(S, 200, 'execute if entity @e[type=item,distance=..40,nbt={Item:{id:"minecraft:gold_ingot"}}]', 0, 1, "g")
    S.cmd(f"scoreboard objectives add pb{S.idx} dummy", tick=0)
    for i in range(6):
        p = f"positioned ~{-15 + 6 * i} ~ ~4"
        cmd_at(S, 198, f"execute {p} store result score #b{i} pb{S.idx} if entity @e[type=item,distance=..3]")
        cmd_at(S, 198, f"execute {p} store result score #c{i} pb{S.idx} if items entity @e[type=piglin,distance=..3] weapon.mainhand *")
        S.cmd(f"scoreboard players operation #b{i} pb{S.idx} += #c{i} pb{S.idx}", tick=199)
        has(S, 200, f"if score #b{i} pb{S.idx} matches 1..")


def prog10_archaeology(S):
    """PROG-10 (archaeology): brushing suspicious sand and gravel with a fixed loot table seed gives the same item on both servers and
    leaves sand / gravel."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Ik", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "brush")
    for i, (x, block, table) in enumerate(((0, "sand", "desert_pyramid"), (2, "gravel", "trail_ruins_rare"))):
        S.block(x, 0, 2, f'suspicious_{block}{{LootTable:"minecraft:archaeology/{table}",LootTableSeed:{77 + i}L}}')
        S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Ik} ~%s ~ ~.5" % (x + 0.5), tick=3 + 130 * i)
        use_on(S, bot, 8 + 130 * i, x, 0, 2, 1)
        S.at(120 + 130 * i, lambda T: T.bot(bot).release_use())
        has(S, 125 + 130 * i, f"if block ~{x} ~ ~2 {block}")
    S.record(bot, "Inventory", mode="final")


def prog10_vault(S):
    """PROG-10 (vault): a trial key opens a vault once: the key is used, loot is ejected, a second key is refused for the same
    player."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Il", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "vault[facing=north]")
    give(S, bot, "hotbar.0", "trial_key 2")
    use_on(S, bot, 60, 0, 0, 3, 2)
    has(S, 130, "if data block ~ ~ ~3 server_data.rewarded_players[0]")
    use_on(S, bot, 140, 0, 0, 3, 2)
    env(S, 150, "clear {bot:Il} trial_key 0", 1, 1, "keys")
    env(S, 152, "execute if entity @e[type=item,distance=..16]", 0, 20, "loot")


SCENARIOS = [
    ("item01_component_round_trip", item01_component_round_trip, 80),
    ("cmb11_bite_statistics", cmb11_bite_statistics, 1082),
    ("ench03_luck_of_the_sea_statistics", ench03_luck_of_the_sea_statistics, 1132),
    ("itms07_star_and_rocket_crafting", itms07_star_and_rocket_crafting, 52),
    ("itms07_explosion_matrix", itms07_explosion_matrix, 30),
    ("itms09_eye_of_ender", itms09_eye_of_ender, 114),
    ("itms14_cooking_and_remainders", itms14_cooking_and_remainders, 436),
    ("menu05_brewing_chain", menu05_brewing_chain, 1694),
    ("menu05_smithing_trim_and_anvil_wear", menu05_smithing_trim_and_anvil_wear, 274),
    ("prog10_bartering", prog10_bartering, 204),
    ("prog10_archaeology", prog10_archaeology, 260),
    ("prog10_vault", prog10_vault, 156),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
