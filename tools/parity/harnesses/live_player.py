"""Live player-state smoke traces (pass A, L1): login state and game modes, xp-orb pickup, item pickup/despawn/drop,
effects on players and mobs (attributes, absorption, visibility flags), potion and milk consumption, splash potions,
beacon power, movement validation. Day, normal difficulty. `tools/parity/live_lib.py`, METHODS.md "Writing a live
scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>` as for live_trace."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_player"
AREA = "player login state, xp/item pickup, effects and potions, beacon, movement checks (live vanilla vs Pumpkin, bot)"

RULES = dict(difficulty="normal", time=6000)
KI_ORDER = "D59: KI live_trace: player tick order"
KI_SAVE = "B8: KI live_trace: player equipment saved twice"


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bot.label[:-len(str(S.idx))]}}} {slot} with {item}", tick=tick)


def login_state(S):
    """PLAYER-01: state after login (game mode, abilities, health, food, xp, selected slot) and the ability/game-event
    changes of `/gamemode` creative, adventure, spectator, survival."""
    S.rules(**RULES)
    bot = S.bot("Lg", 0.5, 0, 0.5)
    for t, gm in ((3, "creative"), (6, "adventure"), (9, "spectator"), (12, "survival")):
        S.cmd(f"gamemode {gm} {{bot:Lg}}", tick=t)
    S.record(bot, "abilities", "playerGameType", "Health", "foodLevel", "foodSaturationLevel", "XpLevel", "XpTotal",
             "SelectedItemSlot", "Dimension", "Air", "Fire", "Invulnerable")
    S.watch(bot, None, "health", "food", "saturation", "xp", "held", events=("game_event",))
    S.watch(bot, bot, "meta.DATA_SHARED_FLAGS_ID")


def xp_orb_pickup(S):
    """PLAYER-04/MOVE-13: a summoned 7-xp orb 3 blocks away is attracted to the bot and picked up (pickup delay, xp
    bar, level), then a 100-xp orb dropped onto the bot (level up)."""
    S.rules(**RULES)
    bot = S.bot("Xp", 0.5, 0, 0.5)
    o1 = S.summon("experience_orb", 0.5, 0, 3.5, "Value:7s,Motion:[0.0d,0.0d,0.0d]")
    o2 = S.summon("experience_orb", 0.5, 1.5, 0.5, "Value:100s,Motion:[0.0d,0.0d,0.0d]", tick=30)
    S.record(o1, "Pos", "Motion", tol=1e-6)
    S.record(o2, "Pos", mode="final")
    S.record(bot, "XpLevel", "XpTotal", "XpP")
    S.watch(bot, None, "xp", events=("take_item_entity",))


def item_pickup(S):
    """ENTITY-13/MOVE-12e/MOVE-12f: an item with a 10-tick pickup delay next to the bot is picked up when the delay
    ends; an item at Age 5990 despawns at 6000; the bot drops one item from its hand (random spawn velocity)."""
    S.rules(**RULES)
    bot = S.bot("It", 0.5, 0, 0.5)
    it = S.summon("item", 0.5, 0, 1.2, 'Item:{id:"minecraft:stone",count:5},PickupDelay:10s,Motion:[0.0d,0.0d,0.0d]')
    old = S.summon("item", 6.5, 0, 6.5, 'Item:{id:"minecraft:dirt",count:1},Age:5990s,PickupDelay:32767s')
    give(S, bot, "hotbar.0", "apple 3")
    S.at(20, lambda T: T.bot(bot).drop())
    S.record(it, "PickupDelay", "Age", "Pos")
    S.record(old, "Age")
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", events=("take_item_entity",))
    S.watch(bot, old, "present")
    S.watch(bot, "item#1", "present", mode="seq", reason="drop velocity is a random draw")


def player_effects(S):
    """PLAYER-08/EFFX-03/EFFX-04/ENTITY-15: speed II, health boost I, absorption II, invisibility, glowing, slowness,
    strength on the bot (attribute modifiers, max health, absorption amount, shared flags, effect packets), then
    `/effect clear`."""
    S.rules(**RULES)
    bot = S.bot("Ef", 0.5, 0, 0.5)
    for t, e in ((2, "speed 30 1"), (3, "health_boost 30 0"), (4, "absorption 30 1"), (5, "invisibility 30 0"),
                 (6, "glowing 30 0"), (7, "slowness 30 0"), (8, "strength 30 1")):
        S.cmd(f"effect give {{bot:Ef}} {e}", tick=t)
    S.cmd("effect clear {bot:Ef}", tick=20)
    # NBT `attributes`/`active_effects` lists come out in HashMap order (identity hashes of the registry holders): not
    # comparable by index; the client view below is keyed by id (scenario fix, debug16)
    S.record(bot, "AbsorptionAmount", "Health")
    S.watch(bot, None, "health", "effects", "attributes")
    S.watch(bot, bot, "meta.DATA_SHARED_FLAGS_ID")


def mob_effects(S):
    """EFFX-03/EFFX-04/ENTITY-04/ENTITY-15 on a mob: speed and weakness on a NoAI zombie, `/attribute` base set and
    modifier add/remove, invisibility/glowing flags as the bot sees them."""
    S.rules(**RULES)
    bot = S.bot("Me", 0.5, 0, 0.5)
    # a (non damageable) helmet: no random sun burn at noon (the burn draw is random on both sides; debug16)
    z = S.summon("zombie", 0.5, 0, 4.5, 'PersistenceRequired:1b,NoAI:1b,Silent:1b,equipment:{head:{id:"minecraft:stone",count:1}}')
    u = L.hyphen(z.uuid)
    S.cmd(f"effect give {u} speed 30 2", tick=2)
    S.cmd(f"effect give {u} weakness 30 0", tick=3)
    S.cmd(f"effect give {u} invisibility 30 0", tick=4)
    S.cmd(f"effect give {u} glowing 30 0", tick=5)
    S.cmd(f"attribute {u} minecraft:armor base set 7", tick=6)
    S.cmd(f"attribute {u} minecraft:max_health modifier add parity:hp 10 add_value", tick=7)
    S.cmd(f"attribute {u} minecraft:max_health modifier remove parity:hp", tick=12)
    S.cmd(f"effect clear {u} minecraft:speed", tick=14)
    # NBT attribute/effect lists are in HashMap (identity hash) order, not comparable by index; client view is keyed by id
    S.record(z, "Health")
    S.watch(bot, z, "meta.DATA_SHARED_FLAGS_ID", "attributes", "effects")


def potions(S):
    """EFFX-06/EFFX-07: drink a fire resistance potion (32 ticks, effect, glass bottle), drink milk (clears effects,
    bucket), throw a splash potion of regeneration straight down (effect on the thrower)."""
    S.rules(**RULES)
    bot = S.bot("Po", 0.5, 0, 0.5, pitch=90)
    give(S, bot, "hotbar.0", "potion[potion_contents={potion:\"minecraft:fire_resistance\"}]")
    give(S, bot, "hotbar.1", "milk_bucket")
    give(S, bot, "hotbar.2", "splash_potion[potion_contents={potion:\"minecraft:regeneration\"}]")
    S.at(2, lambda T: T.bot(bot).use_item())
    S.at(40, lambda T: T.bot(bot).hotbar(1))
    S.at(42, lambda T: T.bot(bot).use_item())
    S.at(80, lambda T: T.bot(bot).hotbar(2))
    S.at(82, lambda T: (T.bot(bot).look(0, 90), T.bot(bot).use_item()))
    S.record(bot, "Inventory", "SelectedItemSlot")
    S.record(bot, "active_effects[0].id", "active_effects[0].amplifier", mode="seq")
    S.exclude(bot, "active_effects", "splash duration depends on the landing distance (throw inaccuracy draw)")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38")


def beacon(S):
    """EFFX-05: a level-1 beacon (3x3 iron) with haste as primary power gives the bot haste on its 80-tick pulse. The
    pulse tick depends on the game time modulo 80, which differs between the runs: only the sequence is compared."""
    S.rules(**RULES)
    S.fill(2, 0, 2, 4, 0, 4, "iron_block")
    S.block(3, 1, 3, 'beacon{primary_effect:"minecraft:haste"}')
    bot = S.bot("Bc", 0.5, 0, 0.5)
    S.record(bot, "active_effects[0].id", "active_effects[0].amplifier", "active_effects[0].ambient", mode="seq")
    S.watch(bot, None, "effects", mode="random", reason="duration depends on the pulse tick")


def move_check(S):
    """PLAYER-02/MOVE-03: the bot walks 0.2 blocks/tick (accepted), then reports a 32-block jump in one tick (vanilla:
    "moved too quickly", position reset by a teleport)."""
    S.rules(**RULES)
    S.extent = (-48, -32, 48, 32)
    bot = S.bot("Mv", 0.5, 0, 0.5, yaw=-90)
    X, Y, Z = S.abs(0.5, 0, 0.5)
    S.every(2, 11, lambda T: T.bot(bot).move(x=X + 0.2 * (T.tick - 1), y=Y, z=Z, on_ground=True))
    S.at(14, lambda T: T.bot(bot).move(x=X + 32.0, y=Y, z=Z, on_ground=True))
    S.record(bot, "Pos")
    S.watch(bot, None, events=("player_position",))


def team_death_message(S):
    """PROG-04: a team with `deathMessageVisibility hideForOtherTeams` -- the bot on the team dies, so only the team
    mate (bot Tb) gets the death message in chat, the outsider (bot To) does not."""
    S.rules(**RULES)
    victim = S.bot("Tv", 0.5, 0, 0.5)
    mate = S.bot("Tb", 2.5, 0, 0.5)
    outsider = S.bot("To", 4.5, 0, 0.5)
    S.cmd("team add pv", tick=1)
    S.cmd("team modify pv deathMessageVisibility hideForOtherTeams", tick=2)
    S.cmd("team join pv {bot:Tv} {bot:Tb}", tick=3)
    S.cmd("kill {bot:Tv}", tick=6)
    S.watch(mate, None, events=("system_chat",))
    S.watch(outsider, None, events=("system_chat",))
    S.record(victim, "Health")


def honey_slide(S):
    """GAME-07/PROG-01: the bot falls from 12 blocks along the side of a honey block wall, which should award
    adventure/honey_block_slide (slide_down_block trigger) -- the announcement shows up as a chat message. If the
    bot cannot overlap the wall this scenario only checks that nothing is awarded on either server."""
    S.rules(**RULES)
    S.cmd("fill 0 0 1 0 14 1 honey_block", tick=0)
    bot = S.bot("Hs", 0.5, 0, 0.76)
    S.cmd("advancement revoke {bot:Hs} only minecraft:adventure/honey_block_slide", tick=1)
    X, Y, Z = S.abs(0.5, 6, 0.76)
    # client-side fall along the wall (bots do no physics), landing on the ground at the end
    S.every(3, 20, lambda T: T.bot(bot).move(x=X, y=Y - 0.3 * (T.tick - 3), z=Z, on_ground=False))
    S.at(22, lambda T: T.bot(bot).move(x=X, y=Y - 6.0, z=Z, on_ground=True))
    S.watch(bot, None, events=("system_chat",))
    S.record(bot, "Health", mode="final")


def advancement_grant(S):
    """PLAYER-09/PROG-01, CMD-07: `/advancement grant` of a criteria-free-ish advancement and a revoke; announcement chat."""
    S.rules(**RULES)
    bot = S.bot("Ag", 0.5, 0, 0.5)
    S.cmd("advancement grant {bot:Ag} only minecraft:story/mine_stone", tick=3)
    S.cmd("advancement revoke {bot:Ag} only minecraft:story/mine_stone", tick=8)
    S.watch(bot, None, events=("system_chat",))


def sleep_respawn(S):
    """PLAYER-07: `/spawnpoint` sets the respawn point, `/kill` then respawn: position, health, food after respawn."""
    # the level-spawn fallback (unsafe /spawnpoint) starts its column search at a random offset within respawn_radius
    S.rules(**RULES, respawn_radius=0)
    bot = S.bot("Sr", 0.5, 0, 0.5)
    S.cmd("spawnpoint {bot:Sr} 5 0 5", tick=2)
    S.cmd("kill {bot:Sr}", tick=5)
    S.at(10, lambda T: T.bot(bot).respawn())
    S.record(bot, "Health", "foodLevel", mode="final")
    S.record(bot, "Pos", mode="final",
             known="D3: respawn on the world-spawn column (radius 0): the surface there is 145 in vanilla and 136 in Pumpkin, i.e. terrain/feature height at that column differs (worldgen parity, not the spawn search; PlayerSpawnFinder radius 0 is a single column since round 5)")
    S.watch(bot, None, events=("player_combat_kill",))


def titles(S):
    """PROG-08: `/title` times, title, subtitle, actionbar and clear produce the same packets (system_chat for
    the action bar)."""
    S.rules(**RULES)
    bot = S.bot("Ti", 0.5, 0, 0.5)
    S.cmd("title {bot:Ti} times 5 20 5", tick=2)
    S.cmd('title {bot:Ti} title {"text":"Hello"}', tick=3)
    S.cmd('title {bot:Ti} subtitle {"text":"Sub"}', tick=3)
    S.cmd('title {bot:Ti} actionbar {"text":"Bar"}', tick=4)
    S.cmd("title {bot:Ti} clear", tick=15)
    S.watch(bot, None, events=("system_chat",))


SCENARIOS = [
    ("login_state", login_state, 20),
    ("xp_orb_pickup", xp_orb_pickup, 60),
    ("item_pickup", item_pickup, 40),
    ("player_effects", player_effects, 25),
    ("mob_effects", mob_effects, 20),
    ("potions", potions, 100),
    ("beacon", beacon, 100),
    ("move_check", move_check, 20),
    ("team_death_message", team_death_message, 20),
    ("honey_slide", honey_slide, 40),
    ("advancement_grant", advancement_grant, 20),
    ("sleep_respawn", sleep_respawn, 25),
    ("titles", titles, 25),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
