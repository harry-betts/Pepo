"""Live L3 row scenarios, progression / command family (vanilla 26.3 server vs Pumpkin): PLAYER-09, PROG-01, PROG-06, CMD-01, CMD-10.
Written code-only (2026-12-07, never run): expect harness tuning on the first run."""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_scn_blocks as B  # noqa: E402
import live_l3_ent10 as E  # noqa: E402

NAME = "live_l3_scn_prog"
AREA = "L3 row scenarios: advancement rewards and stats, remaining triggers, tab list, spreadplayers, place and test commands (live)"

give, U, floor, use_on, cmd_at, env, has, quiet = B.give, B.U, B.floor, B.use_on, B.cmd_at, B.env, B.has, B.quiet
STILL = "NoAI:1b,PersistenceRequired:1b,Silent:1b"


def _adv(trigger, conditions=None, rewards=None, display=None):
    d = {"criteria": {"c": {"trigger": "minecraft:" + trigger, **({"conditions": conditions} if conditions else {})}}}
    if rewards:
        d["rewards"] = rewards
    if display:
        # vanilla `Advancement.validate`: a root (no parent) with a display needs a background, so displayed ones hang off story/root
        d["parent"] = "minecraft:story/root"
        d["display"] = {"icon": {"id": "minecraft:stone"}, "title": display, "description": "d", "announce_to_chat": True}
    return json.dumps(d)


PLAIN = {"hook": "fishing_rod_hooked", "chan": "channeled_lightning", "interact": "player_interacted_with_entity",
         "potion": "brewed_potion", "enter": "enter_block", "bed": "slept_in_bed", "bred": "bred_animals", "use": "using_item",
         "consume": "consume_item", "hero": "hero_of_the_village", "hurt": "player_hurt_entity", "killed": "player_killed_entity",
         "bucket": "filled_bucket", "enchant": "enchanted_item", "ender": "used_ender_eye", "target": "target_hit",
         "slide": "slide_down_block", "shear": "player_sheared_equipment", "trade": "villager_trade", "fall": "fall_after_explosion",
         "to_entity": "thrown_item_picked_up_by_entity", "to_player": "thrown_item_picked_up_by_player"}

DATAPACKS = {"scn_prog": {
    "pack.mcmeta": json.dumps({"pack": {"description": "scn_prog", "min_format": 121, "max_format": 121}}),
    "data/scn/advancement/reward.json": _adv("impossible", rewards={"experience": 37, "recipes": ["minecraft:cake"],
                                                                     "loot": ["scn:gift"], "function": "scn:done"}, display="Reward"),
    "data/scn/advancement/auto.json": _adv("inventory_changed", {"items": [{"items": "minecraft:emerald"}]}, {"experience": 5}, "Auto"),
    "data/scn/loot_table/gift.json": json.dumps({"type": "minecraft:advancement_reward", "pools": [{"rolls": 1, "entries": [
        # no `set_count`: vanilla 26.3 grants a single diamond for `{"function": "minecraft:set_count", "count": 3}` here
        # (the count became a `ContextIntProvider` holder), Pumpkin three; the reward path is what PLAYER-09 tests
        {"type": "minecraft:item", "name": "minecraft:diamond"}]}]}),
    "data/scn/function/done.mcfunction": "give @s apple 2\n",
    **{f"data/scn/advancement/{k}.json": _adv(t) for k, t in PLAIN.items()},
    "data/scn/advancement/crafter.json": _adv("crafter_recipe_crafted", {"recipes": "minecraft:stick"}),
    # exact trigger conditions (prog01_exact_conditions): the recipe id is the recipe's, not the result item's
    "data/scn/advancement/rc_bamboo.json": _adv("recipe_crafted", {"recipes": "minecraft:stick_from_bamboo_item"}),
    "data/scn/advancement/rc_stick.json": _adv("recipe_crafted", {"recipes": "minecraft:stick"}),
    "data/scn/advancement/cr_bamboo.json": _adv("crafter_recipe_crafted", {"recipes": "minecraft:stick_from_bamboo_item"}),
    "data/scn/advancement/cr_stick.json": _adv("crafter_recipe_crafted", {"recipes": "minecraft:stick"}),
    **{f"data/scn/advancement/tr_{k}.json": _adv("villager_trade", {"villager": {
        "type": "minecraft:entity_properties", "entity": "this", "predicate": pred}}) for k, pred in {
        "villager": {"minecraft:entity_type": "minecraft:villager"},
        "wandering": {"minecraft:entity_type": "minecraft:wandering_trader"},
        "near": {"minecraft:distance": {"horizontal": {"max": 4.0}}},
        "far": {"minecraft:distance": {"horizontal": {"min": 10.0}}}}.items()},
    "data/scn/advancement/eye_any.json": _adv("used_ender_eye", {"distance": {"min": 0.0}}),
    "data/scn/advancement/eye_near.json": _adv("used_ender_eye", {"distance": {"max": 1.0}}),
}}

# vanilla `Raid.getBannerComponentPatch` (26.3 javap): patterns, tooltip_display hiding them, item_name, rarity uncommon
OMINOUS_PATTERNS = ('"minecraft:banner_patterns":[{pattern:"minecraft:rhombus",color:"cyan"},{pattern:"minecraft:stripe_bottom",'
                    'color:"light_gray"},{pattern:"minecraft:stripe_center",color:"gray"},{pattern:"minecraft:border",color:"light_gray"},'
                    '{pattern:"minecraft:stripe_middle",color:"black"},{pattern:"minecraft:half_horizontal",color:"light_gray"},'
                    '{pattern:"minecraft:circle",color:"light_gray"},{pattern:"minecraft:border",color:"black"}]')
OMINOUS_BANNER = ('{id:"minecraft:white_banner",count:1,components:{%s,"minecraft:tooltip_display":{hidden_components:'
                  '["minecraft:banner_patterns"]},"minecraft:item_name":{translate:"block.minecraft.ominous_banner"},'
                  '"minecraft:rarity":"uncommon"%%s}}' % OMINOUS_PATTERNS)


def player09_advancement_rewards_and_stats(S):
    """PLAYER-09: an advancement's rewards at runtime (experience, recipes, loot, function), a criterion met by play (picking up an
    emerald), revoke and grant again, and statistics counted by mining, crafting, dropping and jumping."""
    S.rules(**quiet(show_advancement_messages=True))
    floor(S)
    bot = S.bot("Pa", 0.5, 0, 0.5, yaw=0)
    stats = ("minecraft.mined:minecraft.stone", "minecraft.broken:minecraft.wooden_pickaxe", "minecraft.dropped:minecraft.apple",
             "minecraft.picked_up:minecraft.emerald", "minecraft.custom:minecraft.drop")
    for i, c in enumerate(stats):
        S.cmd(f"scoreboard objectives add p9_{S.idx}_{i} {c}", tick=1)
    S.cmd("advancement grant {bot:Pa} only scn:reward", tick=4)
    S.cmd("advancement grant {bot:Pa} only scn:reward", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run summon item ~.5 ~ ~.5 {Item:{id:\"minecraft:emerald\",count:2}}", tick=12)
    S.at(70, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).drop()))
    S.block(0, 0, 2, "stone")
    give(S, bot, "hotbar.1", "wooden_pickaxe[damage=58]", tick=72)
    X, Y, Z = S.abs(0, 0, 2)
    S.at(74, lambda T: (T.bot(bot).hotbar(1), T.bot(bot).look_at(X + .5, Y + .5, Z + .5), T.bot(bot).dig(X, Y, Z, 2, 0)))
    S.at(120, lambda T: T.bot(bot).dig(X, Y, Z, 2, 3))
    # the thrown diamond (pickup delay 40) and the mined cobblestone land at random spots, some within pickup reach: they go
    S.cmd("execute positioned {x0} {y0} {z0} run kill @e[type=item,distance=..10]", tick=108)
    S.cmd("execute positioned {x0} {y0} {z0} run kill @e[type=item,distance=..10]", tick=122)
    S.cmd("advancement revoke {bot:Pa} only scn:reward", tick=125)
    for i in range(len(stats)):
        B.store_probe(S, 130 + i, "result", f"run scoreboard players get {{bot:Pa}} p9_{S.idx}_{i}")
    # the hotbar's first two slots over time (count; 0 = empty): which reward lands where, and what the drop takes
    for t in (6, 14, 68, 76):
        for slot in (0, 1, 2):
            B.store_probe(S, t, "result", "run data get entity {bot:Pa} Inventory[{Slot:%db}].count" % slot)
    S.record(bot, "Inventory", window=(3, 16))
    S.record(bot, "XpTotal", "recipeBook.recipes", "Inventory", mode="final")
    S.watch(bot, None, events=("system_chat",))


def prog01_remaining_triggers(S):
    """PROG-01 (B62 leftovers): `fishing_rod_hooked`, `channeled_lightning`, `player_interacted_with_entity`, `enter_block`,
    `slept_in_bed`, `consume_item`, `using_item`, `player_hurt_entity`, `player_killed_entity`, `filled_bucket`,
    `player_sheared_equipment` (and `channeled_lightning` staying ungranted): granted or not after each action."""
    S.rules(**quiet(time=13000))
    floor(S)
    bot = S.bot("Pb", 0.5, 0, 0.5, yaw=0, pitch=0)
    cow = S.summon("cow", 0.5, 0, 3.5, STILL + ",Invulnerable:1b")
    sheep = S.summon("sheep", 3.5, 0, 0.5, STILL)
    zombie = S.summon("zombie", -2.5, 0, 0.5, STILL)
    pig = S.summon("pig", -3.5, 0, 2.5, STILL + ',equipment:{saddle:{id:"minecraft:saddle",count:1}}')

    def act(tick, slot, item, fn):
        give(S, bot, f"hotbar.{slot}", item, tick=tick)
        S.at(tick + 2, lambda T: (T.bot(bot).hotbar(slot), fn(T)))

    act(4, 0, "fishing_rod", lambda T: (T.bot(bot).look_at_entity(T.eid(cow)), T.bot(bot).use_item()))
    S.at(20, lambda T: T.bot(bot).use_item())
    act(24, 1, "shears", lambda T: (T.bot(bot).look_at_entity(T.eid(sheep)), T.bot(bot).interact(T.eid(sheep))))
    S.at(28, lambda T: (T.bot(bot).look_at_entity(T.eid(pig)), T.bot(bot).interact(T.eid(pig))))   # shears still held
    act(30, 2, "golden_apple", lambda T: (T.bot(bot).look(0, -30), T.bot(bot).use_item()))
    act(80, 3, "iron_sword", lambda T: (T.bot(bot).look_at_entity(T.eid(zombie)), T.bot(bot).attack(T.eid(zombie))))
    S.cmd("damage %s 1000 minecraft:player_attack by {bot:Pb}" % U(zombie), tick=90)
    # the water within the 4.5 block interaction range (at (5, -1, 2) it was 5.3 away: never filled on vanilla)
    S.block(2, -1, -1, "water")
    act(94, 4, "bucket", lambda T: (T.bot(bot).look_at(S.ox + 2.5, L.Y0 - .1, S.oz - 0.5), T.bot(bot).use_item()))
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~ ~ cobweb", tick=100)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~ ~ air", tick=106)
    S.block(0, 0, -3, "red_bed[part=foot,facing=north]")
    S.block(0, 0, -4, "red_bed[part=head,facing=north]")
    S.cmd("kill @e[type=zombie,distance=..1]", tick=108)
    use_on(S, bot, 112, 0, 0, -3)
    # `bred_animals` (two fed cows) and `target_hit` (the bot's arrow); the bot gets up first
    cows = [S.summon("cow", 2.5 + i, 0, 2.5, "PersistenceRequired:1b,Silent:1b") for i in range(2)]
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Pb} ~2.5 ~ ~1", tick=132)
    give(S, bot, "hotbar.5", "wheat 4", tick=134)
    for i, c in enumerate(cows):
        S.at(137 + 3 * i, lambda T, c=c: (T.bot(bot).hotbar(5), T.bot(bot).look_at_entity(T.eid(c)), T.bot(bot).interact(T.eid(c))))
    S.block(-8, 0, 3, "target")
    # the bot shoots the target with a fully drawn bow (a summoned arrow stopped where it was summoned on both servers,
    # and only Pumpkin then powered the target); aimed a little high for the drop over ~10 blocks
    give(S, bot, "hotbar.6", "bow", tick=134)
    give(S, bot, "hotbar.7", "arrow 4", tick=134)
    TX, TY, TZ = S.abs(-7.5, 0.75, 3.5)
    S.at(144, lambda T: (T.bot(bot).hotbar(6), T.bot(bot).look_at(TX, TY, TZ), T.bot(bot).use_item()))
    S.at(168, lambda T: T.bot(bot).release_use())
    # did the arrow hit the target block (an arrow powers it for 20 ticks)? must=False: a diagnostic of the target_hit row
    B.store_probe(S, 175, "success", "if block {x} {y} {z} minecraft:target[power=0]".format(
        x=S.ox - 8, y=L.Y0, z=S.oz + 3))
    # OPEN: no arrow reaches the target on vanilla (neither a summoned one nor the bot's bow shot: the target stays at power 0),
    # so `target_hit` is compared but not required until the scenario lands a hit
    # the fed cows walk to each other and breed after a random wait: Pumpkin was not always done by tick 280
    for k in ("bred", "target"):
        has(S, 380, "if entity @a[name={bot:Pb},advancements={scn:%s=true}]" % k, must=k != "target")
    for k in ("hook", "chan", "interact", "enter", "bed", "consume", "use", "hurt", "killed", "bucket", "shear"):
        has(S, 130, "if entity @a[name={bot:Pb},advancements={scn:%s=true}]" % k, must=k != "chan")


def prog01_wind_charge_fall(S):
    """PROG-01 `fall_after_explosion` (vanilla `adventure/who_needs_rockets`): a wind charge at the bot's feet, then the bot
    (client authoritative) rises ten blocks and starts to fall."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Pg", 0.5, 0, 0.5, pitch=90)
    give(S, bot, "hotbar.0", "wind_charge 4")
    S.at(6, lambda T: (T.bot(bot).look(0, 90), T.bot(bot).use_item()))
    X, Y, Z = S.abs(0.5, 0, 0.5)
    for i, h in enumerate((1.5, 3.0, 4.5, 6.0, 7.5, 9.0, 10.0, 9.5, 8.5)):
        S.at(12 + i, lambda T, h=h: T.bot(bot).move(x=X, y=Y + h, z=Z, on_ground=False))
    S.at(22, lambda T: T.bot(bot).move(x=X, y=Y, z=Z, on_ground=True))
    # the wind charge's explosion reached the bot (`onExplosionHit` stores the impact position) before it rises
    has(S, 10, "if data entity {bot:Pg} current_explosion_impact_pos")
    has(S, 40, "if entity @a[name={bot:Pg},advancements={minecraft:adventure/who_needs_rockets=true}]")
    S.record(bot, "Pos", "fall_distance", window=(10, 24))


def prog06_team_ordering_and_columns(S):
    """PROG-06: what the tab list is told: team creation with colour, prefix and collision options, joining and leaving, list order
    objective, display objective in the list slot, game mode column change, header via `/team modify displayName`, and the skin
    properties of offline players (none)."""
    S.rules(**quiet())
    floor(S)
    a = S.bot("Pc", 0.5, 0, 0.5)
    S.bot("Pd", 3.5, 0, 0.5)
    obj, team = f"p6_{S.idx}", f"t{S.idx}"
    cmds = (f"team add z{team}", f"team add a{team}", f"team modify z{team} color red", f"team modify a{team} prefix \"[A] \"",
            f"team join z{team} {{bot:Pc}}", f"team join a{team} {{bot:Pd}}", f"team join a{team} {{bot:Pc}}",
            f"scoreboard objectives add {obj} dummy", f"scoreboard objectives setdisplay list {obj}",
            f"scoreboard players set {{bot:Pc}} {obj} 5", f"scoreboard players display name {{bot:Pc}} {obj} \"X\"",
            "gamemode spectator {bot:Pd}", "gamemode survival {bot:Pd}", f"team leave {{bot:Pc}}", f"team remove a{team}",
            "scoreboard objectives setdisplay list")
    for i, c in enumerate(cmds):
        S.cmd(c, tick=4 + 3 * i)
    S.watch(a, None, events=("set_player_team", "set_objective", "set_display_objective", "set_score", "reset_score", "player_info_update"),
            event_known=('"actions": 0', "D58: vanilla broadcasts every player's latency (`player_info_update` UPDATE_LATENCY, decoded as "
                         "actions 0) every 600 server ticks; its phase against the scenario differs between the runs"))


def cmd01_spreadplayers(S):
    """CMD-01 (`/spreadplayers`): both modes (teams or not) and `under <maxHeight>`: success, number spread, every entity inside the
    range, minimum distance kept, nobody above the height cap; impossible spreads fail."""
    S.rules(**quiet())
    floor(S, -24, -24, 24, 24)
    S.bot("Pe", 0.5, 0, 22.5, gamemode="spectator")
    S.fill(-12, 6, -12, 12, 6, 12, "glass")
    hs = [S.summon("armor_stand", i, 0, -20, 'Tags:["sp%d"]' % S.idx) for i in range(8)]
    sel = "@e[tag=sp%d]" % S.idx
    B.store_probe(S, 4, "result", f"run spreadplayers ~ ~ 3 10 false {sel}")
    env(S, 6, f"execute positioned ~ ~7 ~ if entity @e[tag=sp{S.idx},distance=..16]", 1, 8, "top")
    B.store_probe(S, 10, "result", f"run spreadplayers ~ ~ 3 10 under {L.Y0 + 5} true {sel}")
    env(S, 12, f"execute if entity @e[tag=sp{S.idx},x={S.ox - 11},y={L.Y0},z={S.oz - 11},dx=22,dy=3,dz=22]", 8, 8, "in")
    for h in hs:
        B.store_probe(S, 14, "success", f"as {U(h)} at @s unless entity @e[tag=sp{S.idx},distance=0.01..2.9]")
    B.store_probe(S, 18, "success", f"run spreadplayers ~ ~ 50 5 false {sel}")
    B.store_probe(S, 20, "success", f"run spreadplayers ~ ~ 3 10 under -64 false {sel}")


def cmd10_place_and_test(S):
    """CMD-10: success of `/place jigsaw`, `/place structure`, `/place feature` (and failures for unknown ids and unloaded positions),
    the blocks a placed igloo leaves, and the `/test` sub commands (create, locate, clearall, run of a missing test, stop)."""
    S.rules(**quiet())
    floor(S, -24, -8, 24, 24)
    S.extent = (-32, -32, 48, 48)
    S.bot("Pf", 0.5, 0, -6.5, gamemode="creative")
    cmds = ("place jigsaw minecraft:village/common/animals minecraft:bottom 1 ~-16 ~ ~12",
            "place jigsaw minecraft:bastion/starts minecraft:bottom 2 ~-16 ~20 ~12",
            "place structure minecraft:igloo ~8 ~ ~12", "place structure minecraft:nothing ~ ~ ~",
            "place structure minecraft:igloo 1000000 100 1000000", "place feature minecraft:oak ~ ~ ~16",
            "place feature minecraft:nothing ~ ~ ~", "place jigsaw minecraft:empty minecraft:bottom 1 ~ ~ ~",
            f"test create parity:scn{S.idx} 3", "test clearthat 5", "test locate parity:none", "test run parity:none", "test stop",
            "test clearall 8")
    for i, c in enumerate(cmds):
        B.store_probe(S, 6 + 4 * i, "success", "run " + c)


def prog01_brew_trade_eye_crafter(S):
    """PROG-01 `brewed_potion` (a water bottle shift-clicked out of a brewing stand: the potion slot's `onTake`), `villager_trade`
    (one trade bought), `used_ender_eye` (thrown only where a stronghold can be located, so not required), `crafter_recipe_crafted`
    (a powered crafter with two planks, the bot 7 blocks away) and `thrown_item_picked_up_by_entity` / `_by_player` (an allay takes
    the item the bot hands it, then the copy the bot drops, and throws it back)."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Ph", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 2, 'brewing_stand{Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}}]}')
    use_on(S, bot, 4, 0, 0, 2)
    S.at(8, lambda T: T.bot(bot).container_click(0, 0, 1))
    S.at(10, lambda T: T.bot(bot).close_container())
    v = S.summon("villager", -2.5, 0, 0.5, STILL + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:0,'
                 'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},maxUses:3,uses:0,xp:3}]}')
    give(S, bot, "hotbar.0", "emerald 2", tick=12)
    S.at(14, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).look_at_entity(T.eid(v)), T.bot(bot).interact(T.eid(v))))
    S.at(18, lambda T: T.bot(bot).send("select_trade", b"\x00"))
    S.at(20, lambda T: T.bot(bot).container_click(2, 0, 1))
    S.at(22, lambda T: T.bot(bot).close_container())
    give(S, bot, "hotbar.1", "ender_eye", tick=24)
    S.at(26, lambda T: (T.bot(bot).hotbar(1), T.bot(bot).look(0, -30), T.bot(bot).use_item()))
    S.block(0, 0, -7, 'crafter[orientation=north_up]{Items:[{Slot:0b,id:"minecraft:oak_planks",count:1},{Slot:3b,id:"minecraft:oak_planks",count:1}]}')
    cmd_at(S, 30, "setblock ~1 ~ ~-7 redstone_block")
    allay = S.summon("allay", 3.5, 0, 0.5, "PersistenceRequired:1b,Silent:1b")
    give(S, bot, "hotbar.2", "apple", tick=36)
    S.at(38, lambda T: (T.bot(bot).hotbar(2), T.bot(bot).look_at_entity(T.eid(allay)), T.bot(bot).interact(T.eid(allay))))
    # the bot's thrown copy lands on the allay with no pickup delay (`Thrower` = the bot): the allay (holding an apple, the bot
    # its liked player) picks it up (`thrown_item_picked_up_by_entity`) and later throws it to the bot (`_by_player`)
    ints = "[I;%s]" % ",".join(str(int(bot.uuid[i:i + 8], 16) - (1 << 32 if int(bot.uuid[i], 16) >= 8 else 0)) for i in range(0, 32, 8))
    S.cmd("execute as %s at @s run summon item ~ ~ ~ {Item:{id:\"minecraft:apple\",count:1},PickupDelay:0s,Thrower:%s}" % (U(allay), ints),
          tick=44)
    for k in ("potion", "trade", "crafter", "to_entity", "to_player", "ender"):
        has(S, 200, "if entity @a[name={bot:Ph},advancements={scn:%s=true}]" % k, must=k != "ender")


def prog01_hero_of_the_village(S):
    """PROG-01 / ENTITY-10 `hero_of_the_village`: the `entity10_raid_victory_by_commands` raid, every raider killed with player
    attributed damage, so the bot is a hero when the raid is won (trigger, effect and `raid_win` statistic)."""
    # time 5000: a server run of its own (as `entity10_raid_victory_by_commands`): waves spawn up to 98 blocks out, on the
    # platforms of neighbouring scenarios, and the kill radius must reach them
    S.rules(difficulty="normal", time=5000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    bot = E._village_for_raid(S)
    obj = f"hw{S.idx}"
    S.cmd(f"scoreboard objectives add {obj} minecraft.custom:minecraft.raid_win", tick=1)
    n = E.bn(S, bot)
    for t in range(1100, 3600, 20):
        S.cmd("execute positioned {x0} {y0} {z0} as @e[type=#minecraft:raiders,distance=..120] run damage @s 1000 "
              "minecraft:player_attack by {bot:%s}" % n, tick=t)
    has(S, 3590, "if entity @a[name={bot:%s},advancements={scn:hero=true}]" % n)
    has(S, 3592, "if entity @a[name={bot:%s},nbt={active_effects:[{id:\"minecraft:hero_of_the_village\"}]}]" % n)
    has(S, 3594, "if entity @a[name={bot:%s},scores={%s=1}]" % (n, obj))


def prog01_exact_conditions(S):
    """PROG-01 exact trigger conditions: `recipe_crafted` / `crafter_recipe_crafted` carry the recipe id (two bamboo make a stick
    by `minecraft:stick_from_bamboo_item`, so the `minecraft:stick` criteria stay ungranted), `villager_trade` evaluates its
    `villager` predicate (type and the distance from the player, the context origin) and `used_ender_eye` its squared horizontal
    `distance` (the eye is only thrown where a stronghold is located, so its grants are not required)."""
    S.rules(**quiet())
    floor(S)
    bot = S.bot("Pr", 0.5, 0, 0.5, yaw=0)
    # 2x2 grid of the inventory menu: slots 1 and 3 are the left column, 0 the result, 36.. the hotbar
    give(S, bot, "hotbar.0", "bamboo 2", tick=2)
    S.at(6, lambda T: T.bot(bot).container_click(36, 0, 0, container=0))
    S.at(7, lambda T: T.bot(bot).container_click(1, 1, 0, container=0))
    S.at(8, lambda T: T.bot(bot).container_click(3, 1, 0, container=0))
    S.at(10, lambda T: T.bot(bot).container_click(0, 0, 0, container=0))
    S.at(11, lambda T: T.bot(bot).container_click(37, 0, 0, container=0))
    S.at(12, lambda T: T.bot(bot).close_container(container=0))
    S.block(0, 0, -6, 'crafter[orientation=north_up]{Items:[{Slot:0b,id:"minecraft:bamboo",count:1},{Slot:3b,id:"minecraft:bamboo",count:1}]}')
    cmd_at(S, 16, "setblock ~1 ~ ~-6 redstone_block")
    v = S.summon("villager", -2.5, 0, 0.5, STILL + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:0,'
                 'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},maxUses:3,uses:0,xp:3}]}')
    give(S, bot, "hotbar.2", "emerald 2", tick=20)
    S.at(22, lambda T: (T.bot(bot).hotbar(2), T.bot(bot).look_at_entity(T.eid(v)), T.bot(bot).interact(T.eid(v))))
    S.at(26, lambda T: T.bot(bot).send("select_trade", b"\x00"))
    S.at(28, lambda T: T.bot(bot).container_click(2, 0, 1))
    S.at(30, lambda T: T.bot(bot).close_container())
    give(S, bot, "hotbar.3", "ender_eye", tick=32)
    S.at(34, lambda T: (T.bot(bot).hotbar(3), T.bot(bot).look(0, -30), T.bot(bot).use_item()))
    for k, granted in (("rc_bamboo", True), ("rc_stick", False), ("cr_bamboo", True), ("cr_stick", False),
                       ("tr_villager", True), ("tr_wandering", False), ("tr_near", True), ("tr_far", False),
                       ("eye_any", None), ("eye_near", False)):
        has(S, 80, "if entity @a[name={bot:Pr},advancements={scn:%s=true}]" % k, must=granted is True)
    has(S, 82, "if entity @a[name={bot:Pr},nbt={Inventory:[{Slot:1b,id:\"minecraft:stick\"}]}]")


def prog01_voluntary_exile_banner(S):
    """PROG-01 `adventure/voluntary_exile` with the exact ominous banner (`Raid.getOminousBannerInstance`): the criterion is a
    `#raiders` victim whose head item is a white banner with the listed `banner_patterns` and `item_name` (a partial component
    match, extra components allowed). Va kills a pillager with the exact banner (granted), Vb one whose banner has the ominous name
    as `custom_name` instead of `item_name` (not granted), Vc a vindicator with the exact banner plus a custom name (granted), Vd a
    zombie with the exact banner (not a raider, not granted). The head stacks are recorded so the component sets compare too."""
    S.rules(**quiet())
    floor(S)
    exact = OMINOUS_BANNER % ""
    renamed = ('{id:"minecraft:white_banner",count:1,components:{%s,"minecraft:custom_name":{translate:'
               '"block.minecraft.ominous_banner"}}}' % OMINOUS_PATTERNS)
    extra = OMINOUS_BANNER % ',"minecraft:custom_name":"x"'
    cases = (("Va", "pillager", exact, -9.0, True), ("Vb", "pillager", renamed, -3.0, False),
             ("Vc", "vindicator", extra, 3.0, True), ("Vd", "zombie", exact, 9.0, False))
    for name, kind, banner, x, granted in cases:
        S.bot(name, x + 0.5, 0, 0.5, yaw=0)
        m = S.summon(kind, x + 0.5, 0, 3.5, STILL + ",Health:1f,equipment:{head:%s},drop_chances:{head:0f}" % banner)
        S.record(m, "equipment.head")
        S.cmd("damage %s 1000 minecraft:player_attack by {bot:%s}" % (U(m), name), tick=8)
        has(S, 30, "if entity @a[name={bot:%s},advancements={minecraft:adventure/voluntary_exile=true}]" % name, must=granted)


SCENARIOS = [
    ("prog01_exact_conditions", prog01_exact_conditions, 90),
    ("prog01_voluntary_exile_banner", prog01_voluntary_exile_banner, 40),
    ("prog01_brew_trade_eye_crafter", prog01_brew_trade_eye_crafter, 204),
    ("prog01_hero_of_the_village", prog01_hero_of_the_village, 3600),
    ("player09_advancement_rewards_and_stats", player09_advancement_rewards_and_stats, 138),
    ("prog01_remaining_triggers", prog01_remaining_triggers, 384),
    ("prog01_wind_charge_fall", prog01_wind_charge_fall, 60),
    ("prog06_team_ordering_and_columns", prog06_team_ordering_and_columns, 56),
    ("cmd01_spreadplayers", cmd01_spreadplayers, 24),
    ("cmd10_place_and_test", cmd10_place_and_test, 64),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
