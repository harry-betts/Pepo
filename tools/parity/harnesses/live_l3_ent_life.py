"""Live L3 entity lifecycle (ENTITY-01): spawn / removal registration of every summonable entity class as the bot sees it, the tracking cycle across a
chunk unload / reload.

* `entity01_spawn_remove_<i>`: every type of the entity zoo (`live_l3_zoo.TYPES`, NoAI / silent / no gravity) is summoned at tick 2 near the bot (the `add_entity`
  packet: type, position, velocity, rotation, data; ids aligned to vanilla's by the harness) and killed at tick 12 (`remove_entities` for non-living
  entities at once, living ones after the death animation); `present`, `pos` and `yaw` of each are compared every tick, and the packets themselves.
* `entity01_unload_reload_<i>`: the same entities stay; the bot is teleported 4000 blocks away at tick 8 (the chunks unload: `remove_entities`) and back at tick 340
  (the chunks reload: `add_entity` again); the sequence of `present` values of each entity is compared (timing of the unload is chunk-system dependent).
Entity id allocation is `live_l3_ent_ids.py`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
import live_l3_zoo as Z  # noqa: E402
from l2_common import U  # noqa: E402

NAME = "live_l3_ent_life"
AREA = "L3 entity lifecycle: spawn / removal / unload tracking of every entity class, entity id allocation"
CHUNK = 34
NCH = Z.NCH
AWAY, BACK, END_UL = 8, 340, 400
BASE = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b"


def _spawn(S, types, tick=2):
    out = []
    for j, t in enumerate(types):
        x = -26.5 + 6.0 * (j % 9)
        z = -2.5 + 4.5 * (j // 9)
        extra = Z.EXTRA.get(t)
        out.append((t, S.summon(t, x, 0, z, BASE if extra is None else extra, tick=tick, label=f"{t}_{S.idx}")))
    return out


def _spawn_remove(S, i):
    S.rules(difficulty="normal", time=6000, mob_drops=False, entity_drops=False)   # no loot entities (random uuids and motion) from the kills
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -10, 30, -1, 12, "stone")
    bot = S.bot("Zs", 0.5, 0, -8.5, yaw=0, gamemode="creative")
    for t, h in _spawn(S, Z.TYPES[i * CHUNK:(i + 1) * CHUNK]):
        S.cmd(f"kill {U(h)}", tick=12)
        # Shulker.hurt: a hit that leaves it under half health teleports it with probability 1/4 (random draw on both servers: D1), also the lethal /kill
        S.watch(bot, h, "present", "yaw", tol=1e-4)
        S.watch(bot, h, "pos", tol=1e-4, known="D1: Shulker.hurt random teleport (1/4)" if t == "shulker" else "")
    S.watch(bot, None, events=("add_entity", "remove_entities"), event_ignore=(),
            event_known=("item@", "D58: an item of the vanilla world's own terrain (leaf decay, far from the scenario) reaches the bot"))


def _unload(S, i):
    S.rules(difficulty="normal", time=18000)
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -10, 30, -1, 12, "stone")
    bot = S.bot("Zu", 0.5, 0, -8.5, yaw=0, gamemode="creative")
    for t, h in _spawn(S, Z.TYPES[i * CHUNK:(i + 1) * CHUNK]):
        S.watch(bot, h, "present", mode="seq")
        S.record(h, "Pos[0]", mode="seq")      # the entity itself (server side) stays loaded across the cycle on both servers: the scenario chunks are force-loaded
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Zu} ~4000 ~ ~4000", tick=AWAY)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Zu} ~0.5 ~ ~-8.5", tick=BACK)
    # vanilla re-tracks entities for a player that moved: a few steps after the return
    for k, t in enumerate((BACK + 20, BACK + 40)):
        S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Zu} ~%.1f ~ ~-8.5" % (1.5 + k, ), tick=t)


def entity01_spawn_remove_0(S):
    """ENTITY-01: spawn and removal registration of every entity class as the bot sees it (add_entity: type, position, velocity, rotation, data; remove_entities; present / pos / yaw per tick), zoo part 0: types acacia_boat, acacia_chest_boat, allay, armadillo, armor_stand, arrow, axolotl, bamboo_chest_raft, bamboo_raft, bat, bee, birch_boat, birch_chest_boat, blaze, block_display, bogged, breeze, breeze_wind_charge, camel, camel_husk, cat, cave_spider, cherry_boat, cherry_chest_boat, chest_minecart, chicken, cod, command_block_minecart, copper_golem, cow, creaking, creeper, cushion, dark_oak_boat."""
    _spawn_remove(S, 0)


def entity01_spawn_remove_1(S):
    """ENTITY-01: spawn and removal registration of every entity class as the bot sees it (add_entity: type, position, velocity, rotation, data; remove_entities; present / pos / yaw per tick), zoo part 1: types dark_oak_chest_boat, dolphin, donkey, dragon_fireball, drowned, egg, elder_guardian, ender_pearl, enderman, endermite, evoker, experience_bottle, experience_orb, eye_of_ender, fireball, fox, frog, furnace_minecart, ghast, giant, glow_item_frame, glow_squid, goat, guardian, happy_ghast, hoglin, hopper_minecart, horse, husk, illusioner, iron_golem, item_display, item_frame, jungle_boat."""
    _spawn_remove(S, 1)


def entity01_spawn_remove_2(S):
    """ENTITY-01: spawn and removal registration of every entity class as the bot sees it (add_entity: type, position, velocity, rotation, data; remove_entities; present / pos / yaw per tick), zoo part 2: types jungle_chest_boat, leash_knot, lingering_potion, llama, llama_spit, magma_cube, mangrove_boat, mangrove_chest_boat, mannequin, minecart, mooshroom, mule, nautilus, oak_boat, oak_chest_boat, ocelot, ominous_item_spawner, painting, pale_oak_boat, pale_oak_chest_boat, panda, parched, parrot, phantom, pig, piglin, piglin_brute, pillager, polar_bear, poplar_boat, poplar_chest_boat, pufferfish, rabbit, ravager."""
    _spawn_remove(S, 2)


def entity01_spawn_remove_3(S):
    """ENTITY-01: spawn and removal registration of every entity class as the bot sees it (add_entity: type, position, velocity, rotation, data; remove_entities; present / pos / yaw per tick), zoo part 3: types salmon, sheep, shulker, shulker_bullet, silverfish, skeleton, skeleton_horse, slime, small_fireball, sniffer, snow_golem, snowball, spawner_minecart, spectral_arrow, spider, splash_potion, spruce_boat, spruce_chest_boat, squid, stray, strider, sulfur_cube, tadpole, text_display, tnt_minecart, trader_llama, trident, tropical_fish, turtle, vex, villager, vindicator, wandering_trader, warden."""
    _spawn_remove(S, 3)


def entity01_spawn_remove_4(S):
    """ENTITY-01: spawn and removal registration of every entity class as the bot sees it (add_entity: type, position, velocity, rotation, data; remove_entities; present / pos / yaw per tick), zoo part 4: types wind_charge, witch, wither_skeleton, wither_skull, wolf, zoglin, zombie, zombie_horse, zombie_nautilus, zombie_villager, zombified_piglin."""
    _spawn_remove(S, 4)


def entity01_unload_reload_0(S):
    """ENTITY-01: tracking across a chunk unload / reload (the bot leaves 4000 blocks away and returns: remove_entities, then add_entity again; the sequence of `present` values per entity), zoo part 0: types acacia_boat, acacia_chest_boat, allay, armadillo, armor_stand, arrow, axolotl, bamboo_chest_raft, bamboo_raft, bat, bee, birch_boat, birch_chest_boat, blaze, block_display, bogged, breeze, breeze_wind_charge, camel, camel_husk, cat, cave_spider, cherry_boat, cherry_chest_boat, chest_minecart, chicken, cod, command_block_minecart, copper_golem, cow, creaking, creeper, cushion, dark_oak_boat."""
    _unload(S, 0)


def entity01_unload_reload_1(S):
    """ENTITY-01: tracking across a chunk unload / reload (the bot leaves 4000 blocks away and returns: remove_entities, then add_entity again; the sequence of `present` values per entity), zoo part 1: types dark_oak_chest_boat, dolphin, donkey, dragon_fireball, drowned, egg, elder_guardian, ender_pearl, enderman, endermite, evoker, experience_bottle, experience_orb, eye_of_ender, fireball, fox, frog, furnace_minecart, ghast, giant, glow_item_frame, glow_squid, goat, guardian, happy_ghast, hoglin, hopper_minecart, horse, husk, illusioner, iron_golem, item_display, item_frame, jungle_boat."""
    _unload(S, 1)


def entity01_unload_reload_2(S):
    """ENTITY-01: tracking across a chunk unload / reload (the bot leaves 4000 blocks away and returns: remove_entities, then add_entity again; the sequence of `present` values per entity), zoo part 2: types jungle_chest_boat, leash_knot, lingering_potion, llama, llama_spit, magma_cube, mangrove_boat, mangrove_chest_boat, mannequin, minecart, mooshroom, mule, nautilus, oak_boat, oak_chest_boat, ocelot, ominous_item_spawner, painting, pale_oak_boat, pale_oak_chest_boat, panda, parched, parrot, phantom, pig, piglin, piglin_brute, pillager, polar_bear, poplar_boat, poplar_chest_boat, pufferfish, rabbit, ravager."""
    _unload(S, 2)


def entity01_unload_reload_3(S):
    """ENTITY-01: tracking across a chunk unload / reload (the bot leaves 4000 blocks away and returns: remove_entities, then add_entity again; the sequence of `present` values per entity), zoo part 3: types salmon, sheep, shulker, shulker_bullet, silverfish, skeleton, skeleton_horse, slime, small_fireball, sniffer, snow_golem, snowball, spawner_minecart, spectral_arrow, spider, splash_potion, spruce_boat, spruce_chest_boat, squid, stray, strider, sulfur_cube, tadpole, text_display, tnt_minecart, trader_llama, trident, tropical_fish, turtle, vex, villager, vindicator, wandering_trader, warden."""
    _unload(S, 3)


def entity01_unload_reload_4(S):
    """ENTITY-01: tracking across a chunk unload / reload (the bot leaves 4000 blocks away and returns: remove_entities, then add_entity again; the sequence of `present` values per entity), zoo part 4: types wind_charge, witch, wither_skeleton, wither_skull, wolf, zoglin, zombie, zombie_horse, zombie_nautilus, zombie_villager, zombified_piglin."""
    _unload(S, 4)


SCENARIOS = ([(f"entity01_spawn_remove_{i}", globals()[f"entity01_spawn_remove_{i}"], 40) for i in range(NCH)]
             + [(f"entity01_unload_reload_{i}", globals()[f"entity01_unload_reload_{i}"], END_UL) for i in range(NCH)])


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
