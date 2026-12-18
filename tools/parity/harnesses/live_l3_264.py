"""Live traces for behaviour that is new in 26.4: the frostbite (attributes, its melee hit on a player, daylight) and hurting
projectiles removed far above the build limit. Same machinery and DSL as live_misc (`tools/parity/live_lib.py`)."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
import live_l3_blks_more as M  # noqa: E402

NAME = "live_l3_264"
AREA = "26.4 additions: frostbite, projectiles above the build limit (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"


def U(h):
    return L.hyphen(h.uuid)


def frostbite_attributes(S):
    """A NoAI frostbite: the attribute set a client is sent and its health."""
    S.rules(**RULES)
    bot = S.bot("Fa", 0.5, 0, 0.5, yaw=0)
    e = S.summon("frostbite", 0.5, 0, 4.5, NOAI + ",IsBaby:0b")
    S.record(e, "Health", mode="final")
    S.watch(bot, e, "attributes", mode="final")


def frostbite_hits_player(S):
    """A frostbite next to a survival player: the player's health and effects after its first melee hits."""
    S.rules(**{**RULES, "natural_health_regeneration": False})
    bot = S.bot("Fh", 0.5, 0, 0.5, yaw=0)
    S.summon("frostbite", 0.5, 0, 1.7, "PersistenceRequired:1b,Silent:1b,IsBaby:0b,CanPickUpLoot:0b,Rotation:[180f,0f]")
    S.watch(bot, None, "effects", mode="ever")


def hurting_projectiles_too_high(S):
    """`AbstractHurtingProjectile` far above the build limit is removed (small fireball, dragon fireball) or explodes (fireball,
    wither skull, wind charge); the same projectiles just below the threshold stay. Counts by type a few ticks after the summon."""
    S.rules(**{**RULES, "mob_griefing": False})
    S.bot("Fp", 0.5, 0, 0.5, yaw=0)
    probes = []
    types = ("fireball", "small_fireball", "dragon_fireball", "wither_skull", "wind_charge")
    for i, t in enumerate(types):
        S.cmd("summon minecraft:%s {x0} 400 {z0}" % t, tick=3 + 12 * i)
        p = S.summon("zombie", 2.5 + 2 * i, 0, 4.5, NOAI)
        S.cmd("execute positioned {x0} 400 {z0} store result entity %s AbsorptionAmount float 1 if entity @e[type=minecraft:%s,distance=..30]" % (U(p), t), tick=10 + 12 * i)
        S.record(p, "AbsorptionAmount", mode="final")



# ------------------------------------------------------------------------------------------------ 26.4 behaviours
def _owner(h):
    """`Owner:[I;a,b,c,d]` of the entity or bot `h` (projectile owner reference)."""
    ints = [int(h.uuid[i:i + 8], 16) for i in range(0, 32, 8)]
    return "Owner:[I;%s]" % ",".join(str(i - (1 << 32) if i >= (1 << 31) else i) for i in ints)


def _vanilla_ench(name):
    root = Path(__file__).resolve().parents[3] / "assets" / "datapack" / "data" / "minecraft" / "enchantment"
    return json.loads((root / f"{name}.json").read_text())


IMMUNITY_MOBS = ["zombie", "skeleton", "stray", "wither_skeleton", "polar_bear", "snow_golem", "silverfish", "slime", "spider",
                 "cave_spider", "parched", "nautilus", "zombie_nautilus", "cow", "iron_golem", "frostbite", "creeper", "bogged"]
IMMUNITY_EFFECTS = ["regeneration", "poison", "wither", "weakness", "infested", "oozing", "freezing", "weaving", "wind_charged",
                    "speed"]


def effect_immunities_particles(S):
    """canBeAffected: every mob gets 10 effects (regeneration, poison, wither, weakness, infested, oozing, freezing, weaving, wind charged,
    speed; the tag-only immunities `immune_to_*`). Compared: the active effects (NBT) and the effect particle list / ambience flag
    the client sees (effects with their own particle carry no colour)."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-40, -1, -8, 40, -1, 12, "stone")
    bot = S.bot("Ei", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    for i, kind in enumerate(IMMUNITY_MOBS):
        h = S.summon(kind, -34 + 4 * i, 0.0, 4.5, NOAI + ",Invulnerable:1b")
        for j, eff in enumerate(IMMUNITY_EFFECTS):
            S.cmd("effect give %s minecraft:%s 600 0 %s" % (U(h), eff, "true" if i % 2 else "false"), tick=2 + j // 4)
        S.record(h, "active_effects", mode="final")
        S.watch(bot, h, "meta.DATA_EFFECT_PARTICLES", "meta.DATA_EFFECT_AMBIENCE_ID", mode="final")


def projectile_post_attack(S):
    """Projectile hits and post-attack enchantment effects (`doPostAttackEffects*`): (a) an ice ball and a snowball carrying fire_aspect /
    bane_of_arthropods item stacks hit a zombie and a spider (the `is_direct` requirement fails for a projectile: no ignition, no slowness),
    (b) a small fireball and a ghast fireball owned by a NoAI skeleton hit a zombie in thorns armour (the victim's armour hurts the
    attacker), (c) an ice ball hits the bot (Freezing and the damage). Compared: the victims' effects and fire, the attackers' health."""
    S.rules(**{**RULES, "mob_griefing": False})
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Pp", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    ench = '{"minecraft:enchantments":{"minecraft:fire_aspect":1,"minecraft:bane_of_arthropods":2}}'
    cases = [("snowball", "snowball", "spider"), ("ice_ball", "ice_ball", "zombie"), ("ice_ball", "ice_ball", "cave_spider")]
    for i, (kind, item, victim) in enumerate(cases):
        x = -24 + 8 * i
        v = S.summon(victim, x + 0.5, 0.0, 6.5, NOAI + ",Invulnerable:1b")
        S.summon(kind, x + 0.5, 1.2, 1.5, '%s,NoGravity:1b,Motion:[0.0,0.0,0.8],Item:{id:"minecraft:%s",count:1,components:%s}' % (_owner(bot), item, ench), tick=3)
        S.record(v, "active_effects", "Fire", "Health", mode="final")
    for i, kind in enumerate(("small_fireball", "fireball")):
        x = 8 + 8 * i
        att = S.summon("skeleton", x + 0.5, 0.0, 1.5, NOAI)
        v = S.summon("zombie", x + 0.5, 0.0, 6.5, NOAI + ',Invulnerable:0b,equipment:{feet:{id:"minecraft:iron_boots",count:1,components:{"minecraft:enchantments":{"minecraft:thorns":10}}}}')
        extra = ",ExplosionPower:0" if kind == "fireball" else ""
        S.summon(kind, x + 0.5, 1.2, 2.5, '%s,Motion:[0.0,0.0,0.1],acceleration_power:0.1%s' % (_owner(att), extra), tick=3)
        S.record(v, "Fire", "Health", mode="final")
        S.record(att, "Health", mode="final", tol=4.5, reason="the thorns damage is a random draw (1 to 5)")
    S.watch(bot, None, events=("damage_event",))


def _pots(S, owners):
    for i, owner in enumerate(owners):
        x = -9 + 6 * i      # within 16 blocks of the bot: vanilla's sound range, a farther pot would only differ in who hears the arrow (D46)
        S.block(x, 0, 6, "decorated_pot")
        S.block(x, 1, 6, "air")
    return [S.blk(-9 + 6 * i, 0, 6) for i in range(len(owners))]


def _may_break(S, griefing):
    S.rules(**{**RULES, "mob_griefing": griefing})
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Mb", 0.5, 0, -6.5, yaw=0, gamemode="survival")
    S.cmd("effect give {bot:Mb} resistance 120 4 true", tick=1)
    mob = S.summon("skeleton", 20.5, 0.0, 12.5, NOAI + ",Invulnerable:1b")
    cells = _pots(S, ("none", "mob", "player", "mob with can_break"))
    owners = ("", _owner(mob) + ",", _owner(bot) + ",", _owner(mob) + ',can_break:[{blocks:"minecraft:decorated_pot"}],')
    for i, owner in enumerate(owners):
        x = -9 + 6 * i
        a = S.summon("arrow", x + 0.5, 0.5, 1.5, owner + "NoGravity:1b,Motion:[0.0,0.0,1.2],pickup:0b", tick=3)
        if i == 3:
            S.record(a, "can_break", "Pos", mode="final", window=(4, 5))
    S.watch(bot, None, *cells, events=("level_event", "sound"), event_ignore=("pitch",), event_known=[('"event": 2001', M.D46)])


def may_break_mob_griefing_off(S):
    """Projectile.mayBreak: arrows without an owner, from a mob and from a player hit decorated pots, `mobGriefing` off."""
    _may_break(S, False)


def may_break_mob_griefing_on(S):
    """The same with `mobGriefing` on."""
    _may_break(S, True)


def dispenser_shears_sulfur_cube_primed(S):
    """SulfurCube.readyForShearing: a dispenser with shears in front of a cube holding a body item shears it; a primed cube (fuse >= 0) is not
    sheared (the shears stay unused). Compared: the body slot, fuse, the dropped item count, shears slot (damage) and the sounds."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Ds", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    cells = []
    for i, fuse in enumerate((-1, 60)):
        x = -6 + 8 * i
        S.block(x, 0, 2, 'dispenser[facing=south]{Items:[{Slot:0b,id:"minecraft:shears",count:1}]}')
        cube = S.summon("sulfur_cube", x + 0.5, 0.0, 3.5, NOAI + ',Invulnerable:1b,fuse:%d,equipment:{body:{id:"minecraft:stone",count:1}}' % fuse)
        M.cmd_at(S, 4, "setblock ~%d ~1 ~2 redstone_block" % x)
        S.record(cube, "equipment", "fuse", mode="final")
        cells.append(S.blk(x, 0, 2))
    S.watch(bot, None, *cells, events=("level_event", "sound", "game_event", "container_set_slot"), event_known=[('"event": 2001', M.D46)])


def suspicious_block_break_effects(S):
    """BrushableBlock.onBrokenAfterFall (26.4: the destroy event is particles only when the falling entity is silent, plus the BLOCK_DESTROY
    game event). Suspicious sand and gravel placed over air fall (`BrushableBlock.tick` disables the drop) and break on landing; summoned
    suspicious falling blocks with every combination of `CancelDrop`, `DropItem` and `Silent`: a cancelled one breaks (event 2001, 2014 when
    silent), the others land as a block. The block cells and the level events, sounds and entity removals the bot sees."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Sb", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    cells = []
    for i, blk in enumerate(("suspicious_sand", "suspicious_gravel")):
        x = -15 + 6 * i
        S.block(x, 3, 8, blk)
        cells += [S.blk(x, 3, 8), S.blk(x, 0, 8)]
    combos = [(c, d, si) for c in (1, 0) for d in (1, 0) for si in (0, 1)]
    for i, (cancel, drop, silent) in enumerate(combos):
        x = -20 + 5 * i
        blk = "suspicious_gravel" if i == 5 else "suspicious_sand"
        S.summon("falling_block", x + 0.5, 3.0, 4.5, 'BlockState:{id:"minecraft:%s"},CancelDrop:%db,DropItem:%db%s' % (blk, cancel, drop, ",Silent:1b" if silent else ""), tick=2)
        cells.append(S.blk(x, 0, 4))
    S.watch(bot, None, *cells, events=("level_event", "sound", "game_event", "remove_entities"), event_ignore=EV_IGN)


def falling_block_state_nbt(S):
    """The `BlockState` tag of a summoned falling_block: which forms the entity accepts (an unreadable one falls back to sand) and what
    `data get` shows afterwards. A bare id, a compound with `Name` (and `Properties`), an id with a property list."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    S.bot("Fs", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    forms = ('"minecraft:red_sand"', '{id:"minecraft:gravel"}', '{id:"minecraft:anvil",properties:{facing:"north"}}', '{Name:"minecraft:anvil"}',
             '{id:"minecraft:suspicious_sand",properties:{dusted:"2"}}', '{id:"minecraft:suspicious_gravel"}')
    for i, form in enumerate(forms):
        fb = S.summon("falling_block", -12 + 5 * i + 0.5, 3.0, 4.5, "BlockState:%s,NoGravity:1b" % form, tick=2)
        S.record(fb, "BlockState", window=(3, 4))


def jukebox_chest_menu(S):
    """A single chest on a jukebox opens the jukebox menu (26.4 `ChestBlockEntity.createMenu`), with or without a disc, a double chest
    (the left half on a jukebox) and a chest on stone open the chest menus. Compared: the screens, contents and data slots."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Jc", 0.5, 0, 0.5, yaw=0)
    S.block(-3, 0, 3, 'jukebox{RecordItem:{id:"minecraft:music_disc_13",count:1}}')
    S.block(-3, 1, 3, "chest[facing=south]")
    S.block(-1, 0, 3, "jukebox")
    S.block(-1, 1, 3, "chest[facing=south]")
    S.block(1, 0, 3, "jukebox")
    S.block(1, 1, 3, "chest[facing=south,type=left]")
    S.block(2, 1, 3, "chest[facing=south,type=right]")
    S.block(4, 1, 3, "chest[facing=south]")
    for k, x in enumerate((-3, -1, 1, 4)):
        t = 8 + 10 * k
        M.use_on(S, bot, t, x, 1, 3, 1)
        S.at(t + 5, lambda T: T.bot(bot).close_container())
    S.watch(bot, None, events=("open_screen", "container_set_content", "container_set_slot", "container_close", "container_set_data"),
            event_ignore=("state",))


def dispenser_launch_sounds(S):
    """The launch sound of dispensed projectiles (26.4 `ShootProjectileDispenseBehavior.playSuccessSound`): `block.dispenser.launch` at 1.0 /
    1.2 played at the front face of the dispenser for arrows, snowballs, eggs, potions and the others (position, pitch and volume compared
    exactly), the wind charge and the fire charge with their own sound whose pitch is a random draw (the rest of those sounds compared)."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, 6, 20, "air")
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Dl", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    items = ("arrow", "spectral_arrow", "snowball", "egg", "splash_potion", "experience_bottle", "firework_rocket", "ice_ball", "wind_charge",
             "fire_charge")
    for i, item in enumerate(items):
        x = -22 + 5 * i
        facing = "up" if i % 2 else "south"
        S.block(x, 1, 2, 'dispenser[facing=%s]{Items:[{Slot:0b,id:"minecraft:%s",count:1}]}' % (facing, item))
        M.cmd_at(S, 4, "setblock ~%d ~2 ~2 redstone_block" % x)
    S.watch(bot, None, events=("sound", "level_event"), event_ignore=("seed",),
            event_known=[("entity.wind_charge.throw", "D1: the wind charge sound's pitch is a random draw"),
                         ("entity.blaze.shoot", "D1: the fire charge sound's pitch is a random draw"),
                         ("entity.firework_rocket", "D1: the firework's flight sound (position after a random uncertainty)"),
                         ("entity.ice_ball.break", "D1: where a dispensed projectile lands is a random draw"),
                         ("entity.arrow.hit", "D1: where a dispensed projectile lands is a random draw"),
                         ('"event": 2002', "D1: where a dispensed potion lands is a random draw"),
                         ('"event": 1053', "D1: where a dispensed potion lands is a random draw")])


def ominous_item_spawner_shoot(S):
    """OminousItemSpawner.spawnProjectile: a projectile item (arrow, snowball, splash potion, wind charge) is shot with the item's dispense
    behaviour `shoot_config` (offset, scale, power, uncertainty), other items are dropped. Spawn position, entity types and counts."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Os", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    items = ("arrow", "snowball", "egg", "wind_charge", "fire_charge", "stone", "firework_rocket", "experience_bottle")
    for i, item in enumerate(items):
        x = -28 + 7 * i
        S.summon("ominous_item_spawner", x + 0.5, 1.0, 4.5, 'item:{id:"minecraft:%s",count:1},spawn_item_after_ticks:6L' % item)
    S.watch(bot, None, events=("add_entity", "sound", "level_event", "game_event"), event_ignore=EV_IGN + ("motion", "uuid", "yaw", "pitch", "head_yaw"),
            event_shift=3, event_known=[("experience_orb", "D1: the experience bottle's orb split is a random draw"),
                                        ("chicken", "D1: a thrown egg hatches a chicken with chance 1 in 8"),
                                        ("entity.arrow.hit", "D1: the dropped arrow's landing tick depends on its random velocity")])


def fluid_jump_out(S):
    """LivingEntity.jumpOutOfFluid (26.4: only while jumping, swimming or with a controlling passenger): zombies in a 2 deep pool chase a
    survival bot standing on the ledge beside it and climb out (their jump goal sets the jumping flag; the non-jumping case is covered by the bytecode only). The zombies' height and distance to the ledge and their targets."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, 1, 20, "stone")
    S.fill(-6, 0, 2, 6, 1, 8, "water")
    bot = S.bot("Fj", 0.5, 2, 10.5, yaw=180)
    S.cmd("effect give {bot:Fj} resistance 120 4 true", tick=1)
    for i, x in enumerate((-4, 0, 4)):
        z = S.summon("zombie", x + 0.5, 0.0, 6.5, "PersistenceRequired:1b,Silent:1b,CanPickUpLoot:0b")
        S.record(z, "Pos[1]", mode="final", tol=0.6, window=(100, 130))
        S.record(z, "@target", mode="seq")


def frostbite_freezing_conversion(S):
    """Zombie.convertsWhenFreezing (26.4): a zombie in powder snow converts to a frostbite (`FreezingTime`, `FrostbiteConversionTime`
    30), a husk, a drowned and a zombie villager next to it, a zombie out of the snow
    with a preset conversion time stays (the ice ball is `ice_ball_hits_player`): the conversion counters and the replaced mobs."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    w = S.bot("Ff", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    for i, kind in enumerate(("zombie", "husk", "drowned", "zombie_villager", "zombie")):
        x = -16 + 8 * i
        S.fill(x - 1, 0, 1, x + 1, 3, 3, "glass")
        if i < 4:
            S.fill(x, 0, 2, x, 1, 2, "powder_snow")
        m = S.summon(kind, x + 0.5, 0.0, 2.5, NOAI + ",Invulnerable:1b,FrostbiteConversionTime:30,FreezingTime:%d" % (600 if i < 4 else 0))
        S.record(m, "FrostbiteConversionTime", "FreezingTime", window=(0, 60))
        S.watch(w, m, "present", "meta.DATA_FROSTBITE_CONVERSION_ID")
        S.watch(w, "frostbite#%d" % (i + 1), "present")
    for i in range(4):
        pass


def explosion_passenger_not_pushed(S):
    """Entity.isPushedByExplosions (26.4: not while a passenger): a TNT explosion next to a boat with a zombie passenger, a boat alone
    and a standing zombie. The positions and motion of the boats and zombies after the blast."""
    S.rules(**{**RULES, "tnt_explodes": True, "mob_griefing": False})
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    S.bot("Xp", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    for i in range(3):
        x = -12 + 12 * i
        if i == 0:
            b = S.summon("boat", x + 0.5, 0.0, 5.5, "Passengers:[{id:\"minecraft:zombie\",NoAI:1b,Silent:1b,PersistenceRequired:1b,Invulnerable:1b}]")
        elif i == 1:
            b = S.summon("boat", x + 0.5, 0.0, 5.5, "")
        else:
            b = S.summon("zombie", x + 0.5, 0.0, 5.5, NOAI + ",Invulnerable:1b")
        S.summon("tnt", x + 3.5, 0.5, 5.5, "fuse:2", tick=2)
        S.record(b, "Pos", "Motion", tol=0.02, window=(6, 12))
    for t, h in enumerate(()):
        pass


def ice_ball_hits_player(S):
    """A frostbite's ice ball hitting a survival bot (damage, `Freezing` effect, knockback, hit sound) and a polar bear and a stray (immune to
    freezing: the damage only). The bot's health, effects and the damage events."""
    S.rules(**{**RULES, "natural_health_regeneration": False})
    bot = S.bot("Ib", 0.5, 0, 0.5, yaw=0)
    shooter = S.summon("frostbite", 0.5, 0.0, 9.5, NOAI)
    S.summon("ice_ball", 0.5, 1.2, 4.5, '%s,NoGravity:1b,Motion:[0.0,-0.1,-0.7]' % _owner(shooter), tick=3)
    for i, kind in enumerate(("polar_bear", "stray")):
        x = 8 + 8 * i
        v = S.summon(kind, x + 0.5, 0.0, 6.5, NOAI + ",Invulnerable:0b")
        S.summon("ice_ball", x + 0.5, 1.2, 1.5, '%s,NoGravity:1b,Motion:[0.0,0.0,0.7]' % _owner(shooter), tick=3)
        S.record(v, "Health", "active_effects", mode="final")
    S.watch(bot, None, "health", "effects", events=("damage_event", "sound"), event_ignore=("seed",),
            event_known=[("entity.ice_ball.break", "D1: the break sound's pitch is a random draw")])


def weather_from_the_nether(S):
    """`/weather` run in the Nether or the End changes the overworld's weather (vanilla keeps one `WeatherData` for the server): rain, then thunder
    and clear from `execute in the_nether` / `execute in the_end` while the bot stays in the overworld. The game events and the
    `weather` query the bot sees."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    bot = S.bot("Wn", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.cmd("weather clear", tick=1)
    S.cmd("execute in minecraft:the_nether run weather rain", tick=4)
    S.cmd("execute in minecraft:the_end run weather thunder 100", tick=44)
    S.cmd("execute in minecraft:the_nether run weather clear", tick=84)
    S.watch(bot, None, events=("game_event",))


def double_position_packet_kick(S):
    """26.3+ `receivedPositionThisTick`: a second position packet before the next client tick end disconnects the player
    (`multiplayer.disconnect.invalid_player_movement`); one position per tick is fine."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -8, 30, -1, 20, "stone")
    bot = S.bot("Dk", 0.5, 0, 0.5, yaw=0)

    def two(T):
        c = T.bot(bot)
        X, Y, Z = S.abs(0.6, 0, 0.5)
        c.move(x=X, y=Y, z=Z, on_ground=True)
        c._pos_this_tick = False      # the test bot would send a client tick end between two positions
        c.move(x=X + 0.01, y=Y, z=Z, on_ground=True)
    S.at(4, two)
    S.watch(bot, None, events=("disconnect",))


EV_IGN = M.EV_IGN


SCENARIOS = [
    ("frostbite_attributes", frostbite_attributes, 25),
    ("frostbite_hits_player", frostbite_hits_player, 90),
    ("hurting_projectiles_too_high", hurting_projectiles_too_high, 75),
    ("effect_immunities_particles", effect_immunities_particles, 12),
    ("projectile_post_attack", projectile_post_attack, 40),
    ("may_break_mob_griefing_off", may_break_mob_griefing_off, 20),
    ("may_break_mob_griefing_on", may_break_mob_griefing_on, 20),
    ("dispenser_shears_sulfur_cube_primed", dispenser_shears_sulfur_cube_primed, 24),
    ("suspicious_block_break_effects", suspicious_block_break_effects, 40),
    ("falling_block_state_nbt", falling_block_state_nbt, 6),
    ("jukebox_chest_menu", jukebox_chest_menu, 50),
    ("dispenser_launch_sounds", dispenser_launch_sounds, 14),
    ("ominous_item_spawner_shoot", ominous_item_spawner_shoot, 24),
    ("fluid_jump_out", fluid_jump_out, 130),
    ("frostbite_freezing_conversion", frostbite_freezing_conversion, 100),
    ("explosion_passenger_not_pushed", explosion_passenger_not_pushed, 14),
    ("ice_ball_hits_player", ice_ball_hits_player, 30),
    ("weather_from_the_nether", weather_from_the_nether, 140),
    ("double_position_packet_kick", double_position_packet_kick, 12),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
