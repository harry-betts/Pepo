"""Live L3 entity traces, round 7 (vanilla 26.3 server vs Pumpkin, bots): villager forced triggers (panic, gossip, food sharing, breeding,
farming) as statistical envelopes with probes. Machinery and conventions as `live_l3_ent4.py`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import probe, U, bn  # noqa: E402


def _ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16)) for i in range(0, 32, 8))


NAME = "live_l3_ent5"
AREA = "L3 entity traces round 7: villager panic, gossip, food sharing, breeding, farming (forced triggers, probes)"

DAY = dict(time=6000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
P = "PersistenceRequired:1b,Silent:1b"
D1 = "D1: the exact walk/timing follows Entity.random, the counts are compared"


def _count(S, tick, k, tol, selector, at=(0.0, 0.0), reason=D1):
    """A probe marker whose value is the number of entities matching `selector` (relative to `at`) at `tick`."""
    p = probe(S, k, x=-6.5, z=-9.5)
    S.cmd("execute positioned {x0} {y0} {z0} positioned ~%.1f ~ ~%.1f run execute store result entity %s AbsorptionAmount float 1 if entity %s" % (at[0], at[1], U(p), selector), tick=tick)
    S.record(p, "AbsorptionAmount", mode="final", tol=tol, reason=reason)


def mob26f_panic_forced(S):
    """MOB-26f: panic. Three villagers 2 blocks from a NoAI zombie each: the first is hurt by the zombie (`/damage ... mob_attack by`) at tick 3, the
    second only sees it, the third is hurt by a generic source (no attacker). After 80 ticks the number of villagers farther than 5 blocks from each
    zombie is stored (tolerance 1: a villager that has not left yet), and the hurt villager's `Brain.memories.minecraft:is_panicking` at tick 20 (`ever`)."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    pairs = []
    for i in range(3):
        x = -8.0 + i * 8.0
        z = S.summon("zombie", x + 0.5, 0, 6.5, P + ",NoAI:1b,Rotation:[0f,0f]", label=f"pz_{i}_{S.idx}")
        v = S.summon("villager", x + 0.5, 0, 4.5, P, label=f"pv_{i}_{S.idx}")
        pairs.append((v, z))
    S.cmd("damage %s 1 minecraft:mob_attack by %s" % (U(pairs[0][0]), U(pairs[0][1])), tick=3)
    S.cmd("damage %s 1 minecraft:generic" % U(pairs[2][0]), tick=3)
    for i in range(3):
        x = -8.0 + i * 8.0
        _count(S, 80, i, 1.0, "@e[type=villager,distance=5..14,x={x0},y={y0},z={z0}]", at=(x + 0.5, 6.5))
    S.record(pairs[0][0], "Brain.memories.minecraft:is_panicking.value", mode="ever")


def mob26k_food_sharing(S):
    """MOB-26k: inventory and food sharing. A farmer with 8 bread beside a villager with an empty inventory (both in a roofed pen, daytime), a second
    pair with a farmer carrying 8 carrots, and a control farmer alone with its bread: after 600 ticks the number of bread and carrot items inside the
    receiving villagers (their `Inventory` counts through `execute if data`) is stored; sharing is a random interval (D1) so the compared value is
    whether any food reached the receiver (0 or 1, tolerance 1 is not used: exact flag)."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    S.fill(-8, 0, -4, 8, 3, 4, "glass")
    S.fill(-7, 0, -3, 7, 2, 3, "air")
    S.fill(-8, 4, -4, 8, 4, 4, "stone")
    S.summon("villager", -4.5, 0, 0.5, P + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Inventory:[{id:"minecraft:bread",count:8}]', label=f"sg1_{S.idx}")
    r1 = S.summon("villager", -3.5, 0, 0.5, P + ',VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"sr1_{S.idx}")
    S.summon("villager", 3.5, 0, 0.5, P + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Inventory:[{id:"minecraft:carrot",count:8}]', label=f"sg2_{S.idx}")
    r2 = S.summon("villager", 4.5, 0, 0.5, P + ',VillagerData:{profession:"minecraft:none",level:1,type:"minecraft:plains"}', label=f"sr2_{S.idx}")
    for k, r in enumerate((r1, r2)):
        p = probe(S, k, x=-6.5, z=-9.5)
        S.cmd("execute store success entity %s AbsorptionAmount float 1 if data entity %s Inventory[0]" % (U(p), U(r)), tick=600)
        S.record(p, "AbsorptionAmount", mode="final", reason=D1)


def mob26d_gossip_spread(S):
    """MOB-26d: gossip spreading. Villager A holds `major_positive` gossip about a player UUID (value 20) and `minor_negative` about another (value 5), villager B
    none: they stand 1 block apart in a roofed pen for 1200 ticks; the number of entries of each villager's `Gossips` is stored (spreading is a
    random interval, D1: compared as the entry count of B, with tolerance 2). A's own list is exact."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    S.fill(-6, 0, -3, 6, 3, 3, "glass")
    S.fill(-5, 0, -2, 5, 2, 2, "air")
    S.fill(-6, 4, -3, 6, 4, 3, "stone")
    g = 'Gossips:[{Type:"major_positive",Target:[I;1,2,3,4],Value:20},{Type:"minor_negative",Target:[I;5,6,7,8],Value:5}]'
    a = S.summon("villager", -0.5, 0, 0.5, P + "," + g, label=f"ga_{S.idx}")
    b = S.summon("villager", 0.5, 0, 0.5, P, label=f"gb_{S.idx}")
    S.record(a, "Gossips", mode="final")
    pa = probe(S, 0, x=-6.5, z=-9.5)
    S.cmd("execute store result entity %s AbsorptionAmount float 1 run data get entity %s Gossips" % (U(pa), U(b)), tick=1190)
    S.record(pa, "AbsorptionAmount", mode="final", tol=2.0, reason=D1)


def mob26g_breed_farm(S):
    """MOB-26g: farming and breeding. Three pairs of willing villagers (6 bread each, a free bed each) in a roofed pen with two beds per pair: the
    number of villagers (adults and babies) in the pen at tick 1500 (tolerance 2: breeding is random, D1) and two farmer lanes: ripe wheat next to a
    composter is harvested and the farmland replanted from the seed inventory (at tick 1000 the crop block is wheat that is not ripe: the
    replanted `age=0` crop grows on with random ticks, about one stage in 10 per 1000 ticks, which made an `age=0` check fail on vanilla in
    one run)."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    for i in range(3):
        x = -20 + i * 14
        S.fill(x - 5, 0, -6, x + 5, 3, 6, "glass")
        S.fill(x - 4, 0, -5, x + 4, 2, 5, "air")
        S.fill(x - 5, 4, -6, x + 5, 4, 6, "stone")
        for bx in (-3, 3):
            S.block(x + bx, 0, 3, "red_bed[facing=south,part=foot]")
            S.block(x + bx, 0, 4, "red_bed[facing=south,part=head]")
        bread = 'Inventory:[{id:"minecraft:bread",count:6}]'
        S.summon("villager", x - 0.5, 0, 0.5, P + "," + bread, label=f"bv{i}a_{S.idx}")
        S.summon("villager", x + 0.5, 0, 0.5, P + "," + bread, label=f"bv{i}b_{S.idx}")
    for j in range(2):
        z = 12 + j * 6
        S.block(0, -1, z, "farmland[moisture=7]")
        S.block(0, 0, z, "wheat[age=7]")
        S.block(-2, 0, z, "composter")
        X, Y, Z = S.abs(-2, 0, z)
        js = '"minecraft:job_site":{value:{dimension:"minecraft:overworld",pos:[I;%d,%d,%d]}}' % (X, Y, Z)
        S.summon("villager", -1.5, 0, z + 0.5, P + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:1,Inventory:[{id:"minecraft:wheat_seeds",count:8}],Brain:{memories:{%s}}' % js, label=f"fv{j}_{S.idx}")
    _count(S, 1500, 0, 2.0, "@e[type=villager,x={x0},y={y0},z={z0},distance=..40]", at=(-6.0, 0.0))
    for j in range(2):
        z = 12 + j * 6
        p = probe(S, 1 + j, x=-6.5, z=-9.5)
        S.cmd("execute positioned {x0} {y0} {z0} run execute store success entity %s AbsorptionAmount float 1 if block ~ ~ ~%d minecraft:wheat unless block ~ ~ ~%d minecraft:wheat[age=7]" % (U(p), z, z), tick=1000)
        S.record(p, "AbsorptionAmount", mode="final", reason=D1)


def mob26h_raid_response(S):
    """MOB-26h: raid response. A villager with a preset home (bed 12 blocks away) stands beside a NoAI pillager (a raider); a creative bot rings the bell
    (`use_item_on`) at tick 5: the raider gets the Glowing effect (count of glowing raiders at tick 70, exact), the villager records `hear_bell_time`, and after 400 ticks the number of
    villagers within 3 blocks of the bed (they run home, tolerance 1: random walk speed) is stored; a control villager 40 blocks away (outside the 32 block
    bell range) keeps its schedule (it is not near the bed: count of villagers near the second bed 0)."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-48, -48, 48, 48)
    S.fill(-44, -1, -20, 44, -1, 20, "stone")
    bot = S.bot("Rb", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    S.block(0, 0, 3, "bell[attachment=floor,facing=north]")
    S.block(12, 0, 3, "red_bed[facing=south,part=foot]")
    S.block(12, 0, 4, "red_bed[facing=south,part=head]")
    S.block(-40, 0, 3, "red_bed[facing=south,part=foot]")
    S.block(-40, 0, 4, "red_bed[facing=south,part=head]")
    def home(x, z):
        X, Y, Z = S.abs(x, 0, z)
        return 'Brain:{memories:{"minecraft:home":{value:{dimension:"minecraft:overworld",pos:[I;%d,%d,%d]}}}}' % (X, Y, Z)
    v = S.summon("villager", 3.5, 0, 3.5, P + "," + home(12, 3), label=f"rv_{S.idx}")
    pil = S.summon("pillager", 8.5, 0, 3.5, P + ",NoAI:1b", label=f"rp_{S.idx}")
    S.summon("villager", -34.5, 0, 3.5, P + "," + home(-40, 3), label=f"rc_{S.idx}")
    X, Y, Z = S.abs(0, 0, 3)
    S.at(5, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=2, cursor=(0.5, 0.5, 0.0))))
    S.record(pil, "active_effects", mode="ever")
    S.record(v, "Brain.memories.minecraft:hear_bell_time", mode="ever")
    _count(S, 70, 0, 0.0, '@e[type=pillager,distance=..20,x={x0},y={y0},z={z0},nbt={active_effects:[{id:"minecraft:glowing"}]}]', at=(8.5, 3.5))
    _count(S, 400, 1, 1.0, "@e[type=villager,distance=..4,x={x0},y={y0},z={z0}]", at=(12.5, 3.5))
    _count(S, 400, 2, 0.0, "@e[type=villager,distance=..4,x={x0},y={y0},z={z0}]", at=(-40.0, 3.5))


def cmb15_totem_keep_inventory(S):
    """CMB-15: totem timing and keepInventory. Bots with a totem of undying in the offhand, in the main hand and in the hotbar only (not held) are
    killed by `/damage 100 generic` at tick 5 (the first two survive with 1 health, Regeneration II 900 ticks, Absorption II 100 ticks, Fire
    Resistance 800 ticks, the totem consumed, entity event 35 and the totem sound; the third dies), a creative bot with a totem is not
    consumed (`/damage` is ignored); a zombie holding a totem in the offhand survives too (mobs use totems); bots with keepInventory on keep stone,
    a sword and their levels after dying (respawn at tick 40). Health, active effects, the hand slots, damage_event/entity_event packets, XpLevel and
    Inventory every tick."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    S.extent = (-32, -32, 32, 32)
    S.fill(-16, -1, -8, 16, -1, 16, "stone")
    obs = S.bot("To", -12.5, 0, -6.5, yaw=0)
    cfg = [("off", "weapon.offhand"), ("main", "weapon.mainhand"), ("hot", "hotbar.4")]
    bots = []
    for i, (nm, slot) in enumerate(cfg):
        b = S.bot(f"Tt{nm}", -6.0 + i * 3.0, 0, 0.5)
        S.cmd("item replace entity {bot:%s} %s with totem_of_undying" % (bn(S, b), slot), tick=1)
        S.cmd("damage {bot:%s} 100 minecraft:generic" % bn(S, b), tick=5)
        bots.append(b)
    kb = S.bot("Tk", 6.5, 0, 0.5)
    S.cmd("item replace entity {bot:%s} hotbar.0 with stone 5" % bn(S, kb), tick=1)
    S.cmd("item replace entity {bot:%s} hotbar.1 with iron_sword" % bn(S, kb), tick=1)
    S.cmd("xp set {bot:%s} 7 levels" % bn(S, kb), tick=1)
    S.cmd("kill {bot:%s}" % bn(S, kb), tick=5)
    S.at(30, lambda T: T.bot(kb).respawn())
    S.at(30, lambda T: T.bot(bots[2]).respawn())
    cb = S.bot("Tc", 9.5, 0, 0.5, gamemode="creative")
    S.cmd("item replace entity {bot:%s} weapon.offhand with totem_of_undying" % bn(S, cb), tick=1)
    S.cmd("damage {bot:%s} 100 minecraft:generic" % bn(S, cb), tick=5)
    z = S.summon("zombie", 0.5, 0, 6.5, 'PersistenceRequired:1b,NoAI:1b,Silent:1b,equipment:{head:{id:"minecraft:stone",count:1},offhand:{id:"minecraft:totem_of_undying",count:1}}')
    S.cmd("damage %s 100 minecraft:generic" % U(z), tick=5)
    for b in bots + [cb]:
        # D80: vanilla removes a dead player entity at DeathTime 20, Pumpkin keeps it until the respawn: compare up to tick 22 and after the respawn
        S.record(b, "Health", "active_effects", "Inventory", tol=1e-4, window=(0, 22))
        S.record(b, "Health", "active_effects", "Inventory", tol=1e-4, window=(33, 44))
        S.watch(b, None, "health", "effects", events=("damage_event", "entity_event", "sound", "update_mob_effect"), event_ignore=("pitch", "seed", "pos"), event_self=True,
                event_known=('"event": 60', "D80: vanilla removes the dead player entity at DeathTime 20 (death poof, entity event 60), Pumpkin keeps it until the respawn"))
    S.record(kb, "Health", "XpLevel", "Inventory", "DeathTime", tol=1e-4, window=(0, 22))
    S.record(kb, "Health", "XpLevel", "Inventory", tol=1e-4, window=(33, 44))
    for b in bots + [kb]:
        S.exclude(b, "Pos", "respawn point search draws from the level random")
    S.record(z, "Health", "active_effects", "equipment", tol=1e-4)


def cmb15_totem_keep_inventory(S):
    """CMB-15: totem timing and keepInventory. Bots with a totem of undying in the offhand, in the main hand and in the hotbar only (not held) are
    killed by `/damage 100 generic` at tick 5 (the first two survive with 1 health, Regeneration II 900 ticks, Absorption II 100 ticks, Fire
    Resistance 800 ticks, the totem consumed, entity event 35 and the totem sound; the third dies), a creative bot with a totem is not
    consumed (`/damage` is ignored); a zombie holding a totem in the offhand survives too (mobs use totems); bots with keepInventory on keep stone,
    a sword and their levels after dying (respawn at tick 40). Health, active effects, the hand slots, damage_event/entity_event packets, XpLevel and
    Inventory every tick."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    S.extent = (-32, -32, 32, 32)
    S.fill(-16, -1, -8, 16, -1, 16, "stone")
    obs = S.bot("To", -12.5, 0, -6.5, yaw=0)
    cfg = [("off", "weapon.offhand"), ("main", "weapon.mainhand"), ("hot", "hotbar.4")]
    bots = []
    for i, (nm, slot) in enumerate(cfg):
        b = S.bot(f"Tt{nm}", -6.0 + i * 3.0, 0, 0.5)
        S.cmd("item replace entity {bot:%s} %s with totem_of_undying" % (bn(S, b), slot), tick=1)
        S.cmd("damage {bot:%s} 100 minecraft:generic" % bn(S, b), tick=5)
        bots.append(b)
    kb = S.bot("Tk", 6.5, 0, 0.5)
    S.cmd("item replace entity {bot:%s} hotbar.0 with stone 5" % bn(S, kb), tick=1)
    S.cmd("item replace entity {bot:%s} hotbar.1 with iron_sword" % bn(S, kb), tick=1)
    S.cmd("xp set {bot:%s} 7 levels" % bn(S, kb), tick=1)
    S.cmd("kill {bot:%s}" % bn(S, kb), tick=5)
    S.at(30, lambda T: T.bot(kb).respawn())
    S.at(30, lambda T: T.bot(bots[2]).respawn())
    cb = S.bot("Tc", 9.5, 0, 0.5, gamemode="creative")
    S.cmd("item replace entity {bot:%s} weapon.offhand with totem_of_undying" % bn(S, cb), tick=1)
    S.cmd("damage {bot:%s} 100 minecraft:generic" % bn(S, cb), tick=5)
    z = S.summon("zombie", 0.5, 0, 6.5, 'PersistenceRequired:1b,NoAI:1b,Silent:1b,equipment:{head:{id:"minecraft:stone",count:1},offhand:{id:"minecraft:totem_of_undying",count:1}}')
    S.cmd("damage %s 100 minecraft:generic" % U(z), tick=5)
    for b in bots + [cb]:
        # D80: vanilla removes a dead player entity at DeathTime 20, Pumpkin keeps it until the respawn: compare up to tick 22 and after the respawn
        S.record(b, "Health", "active_effects", "Inventory", tol=1e-4, window=(0, 22))
        S.record(b, "Health", "active_effects", "Inventory", tol=1e-4, window=(33, 44))
        S.watch(b, None, "health", "effects", events=("damage_event", "entity_event", "sound", "update_mob_effect"), event_ignore=("pitch", "seed", "pos"), event_self=True,
                event_known=('"event": 60', "D80: vanilla removes the dead player entity at DeathTime 20 (death poof, entity event 60), Pumpkin keeps it until the respawn"))
    S.record(kb, "Health", "XpLevel", "Inventory", "DeathTime", tol=1e-4, window=(0, 22))
    S.record(kb, "Health", "XpLevel", "Inventory", tol=1e-4, window=(33, 44))
    for b in bots + [kb]:
        S.exclude(b, "Pos", "respawn point search draws from the level random")
    S.record(z, "Health", "active_effects", "equipment", tol=1e-4)


def mob26h_active_raid(S):
    """MOB-26h: villagers during an active raid. A village (beds, a bell, a composter) with two villagers (home memory = a bed 10 blocks away) and a
    creative bot standing inside it: `raid start 1` as the bot at tick 5; at tick 100 the raid exists (`raid check`-like: the bot's boss bar
    packet `boss_event` is compared), the number of villagers within 3 blocks of their bed at tick 700 is stored (villagers go home during a raid;
    tolerance 1 for a villager mid-walk) together with the number of pillagers that spawned (tolerance 3, random spawn spread D1)."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    bot = S.bot("Ra", 0.5, 0, 0.5, gamemode="creative")
    for i in range(2):
        bx = -8 + i * 16
        S.block(bx, 0, 6, "red_bed[facing=south,part=foot]")
        S.block(bx, 0, 7, "red_bed[facing=south,part=head]")
        X, Y, Z = S.abs(bx, 0, 6)
        S.summon("villager", bx + 4.5, 0, 0.5, P + ',Brain:{memories:{"minecraft:home":{value:{dimension:"minecraft:overworld",pos:[I;%d,%d,%d]}}}}' % (X, Y, Z), label=f"ra{i}_{S.idx}")
    S.block(0, 0, 3, "bell[attachment=floor,facing=north]")
    S.block(3, 0, 3, "composter")
    S.block(-3, 0, 3, "lectern[facing=south]")
    S.cmd("execute as {bot:%s} at @s run raid start 1" % bn(S, bot), tick=5)
    S.watch(bot, None, events=("boss_event",), event_ignore=("uuid", "id"))
    _count(S, 700, 0, 1.0, "@e[type=villager,distance=..4,x={x0},y={y0},z={z0}]", at=(-8.0, 6.5))
    _count(S, 700, 1, 1.0, "@e[type=villager,distance=..4,x={x0},y={y0},z={z0}]", at=(8.0, 6.5))
    _count(S, 700, 2, 3.0, "@e[type=pillager,distance=..60,x={x0},y={y0},z={z0}]")


def cmb09_pearl_endermites(S):
    """CMB-09: ender pearl landings and endermites. Ender pearls owned by a creative bot land on the floor 400 times (one per tick from tick 3, each beside
    the previous landing so the bot is teleported every tick). Vanilla 26.3 spawns no endermite from a landing (400 of 400 landings gave none in the
    probe run, where the old 5 percent chance would give about 20): the endermite count at tick 430 is compared exactly (0 on both servers), and the bot's
    final health (creative: no fall damage)."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    bot = S.bot("Pe", 0.5, 0, 0.5, gamemode="creative")
    for k in range(400):
        x = -10.0 + (k % 20)
        z = -10.0 + (k // 20) % 20 * 1.0
        S.summon("ender_pearl", x + 0.5, 0.3, z + 0.5, "Owner:[I;%s],Motion:[0.0d,-0.3d,0.0d]" % _ints(bot), tick=3 + k, label=f"ep{k}_{S.idx}")
    _count(S, 430, 0, 0.0, "@e[type=endermite,x={x0},y={y0},z={z0},distance=..80]")
    S.record(bot, "Health", mode="final", tol=1e-4)


def cmb15_kill_credit_message(S):
    """CMB-15: the death message names the kill credit. Four bots die from a source-less `/damage 100 generic` (tick 20): the first was hurt by a NoAI zombie
    (`/damage ... mob_attack by`) at tick 19 (the zombie is the kill credit for 100 ticks: `death.attack.generic.player`), the second at tick 19 by a
    `thorns` source of the zombie, the third never hurt (plain message), the fourth hurt by the zombie at tick 3, 137 ticks before dying
    (expired: plain message; scenario time shortened by dying at tick 140). player_combat_kill message and Health each tick (D80 window).
    The credited hit is one tick before the death because the oracle's player clock is not the stepped tick: under `tick freeze` the vanilla
    level still raises a player's `tickCount` on every server loop pass (20 per second of wall time; the agent's `parity.playerstep` guard only
    skips the bodies of `ServerPlayer.tick` / `doTick`), and `LivingEntity.baseTick` drops `lastHurtByMob` once `tickCount` is 100 past the
    hit. With the hit at tick 3 the 17 stepped ticks took more than 5 seconds in every full harness run (plain message on vanilla) and less
    in a run of this scenario alone (`.player` message).
    The zombie wears a stone block as helmet: in daylight a bare one burns from a random tick on, and a dead attacker is no kill
    credit (`LivingEntity.baseTick` clears `lastHurtByMob` once it is not alive): one vanilla run had the plain message for the
    first two bots, the next one the `.player` message."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-16, -16, 16, 16)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    z = S.summon("zombie", 0.5, 0, 8.5, P + ',NoAI:1b,equipment:{head:{id:"minecraft:stone",count:1}}', label=f"kz_{S.idx}")
    for i in range(4):
        b = S.bot(f"Km{i}", -6.0 + i * 4.0, 0, 0.5)
        n = bn(S, b)
        if i in (0, 3):
            S.cmd("damage {bot:%s} 1 minecraft:mob_attack by %s" % (n, U(z)), tick=19 if i == 0 else 3)
        if i == 1:
            S.cmd("damage {bot:%s} 1 minecraft:thorns by %s" % (n, U(z)), tick=19)
        S.cmd("damage {bot:%s} 100 minecraft:generic" % n, tick=20 if i < 3 else 140)
        S.watch(b, None, "health", events=("player_combat_kill",), event_self=True,
                event_known=('"event": 60', "D80: vanilla removes the dead player entity at DeathTime 20"))


def cmb06_riding_charge(S):
    """CMB-06 (riding): a bot mounted on a saddled tame horse (`/ride ... mount`) holds an iron spear charge while it reports the horse's position every
    tick (`move_vehicle`, 0.5 blocks per tick toward a 100 HP zombie 6 blocks ahead): the kinetic damage of a charge uses the mount's speed. A second bot
    does the same on foot at the same speed. Zombie Health/HurtTime/Motion, the spears' durability (Inventory) and the horse's Pos every tick."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-32, -32, 32, 32)
    S.fill(-16, -1, -8, 16, -1, 24, "stone")
    BIG = P + ',NoAI:1b,Health:100f,attributes:[{id:"minecraft:max_health",base:100d}],equipment:{head:{id:"minecraft:stone",count:1}}'   # a helmet: no random sun burn
    for i, mounted in enumerate((True, False)):
        x = -5.0 + i * 10.0
        b = S.bot(f"Rc{i}", x, 0, 0.5, yaw=0)
        n = bn(S, b)
        z = S.summon("zombie", x, 0, 8.5, BIG, label=f"rz{i}_{S.idx}")
        S.cmd("item replace entity {bot:%s} weapon.mainhand with iron_spear" % n, tick=1)
        X, Y, Z = S.abs(x, 0, 0.5)
        if mounted:
            h = S.summon("horse", x, 0, 0.5, 'PersistenceRequired:1b,Silent:1b,Tame:1b,NoAI:1b,Variant:0,equipment:{saddle:{id:"minecraft:saddle",count:1}}', label=f"rh_{S.idx}")
            S.cmd("ride {bot:%s} mount %s" % (n, U(h)), tick=2)
            S.record(h, "Pos", tol=1e-3)
        S.at(5, lambda T, b=b: T.bot(b).use_item())
        for k in range(1, 13):
            if mounted:
                S.at(5 + k, lambda T, b=b, k=k, X=X, Y=Y, Z=Z: T.bot(b).move_vehicle(X, Y, Z + 0.5 * k, 0.0, 0.0, True))
            else:
                S.at(5 + k, lambda T, b=b, k=k, X=X, Y=Y, Z=Z: T.bot(b).move(x=X, y=Y, z=Z + 0.5 * k, on_ground=True))
        S.at(32, lambda T, b=b: T.bot(b).release_use())
        S.record(z, "Health", "HurtTime", "Motion", tol=1e-6)
        S.record(b, "Inventory", "foodLevel", tol=1e-6)


def mob_steering(S):
    """MOB-09d / MOB-10c (B53): mounts steered through the rider's input (the pig MOB-20d and the camel MOB-21e moved to `live_l3_mobs_i`).
    A strider on lava with a saddle in its 26.3 equipment slot (vanilla's /summon ignores the legacy `Saddle:1b`: the first fixture was unsaddled on
    vanilla and its strider kept its own AI) and a warped fungus on a stick in the rider's hand, and a happy ghast with a harness, are each ridden by a
    bot (`/ride mount` at tick 1, before the mount's first AI tick: the pre-mount wander is a random draw) that holds the forward key (`player_input`)
    from tick 6: the mount's Pos, Motion and rotation every tick. Vanilla takes a player-controlled mount's position from the rider's vehicle packets and
    runs no travel for it; Pumpkin runs the ridden physics on the server (D251, as in `live_l3_mobs_i`)."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    S.fill(0, -1, 10, 8, -1, 14, "lava")
    specs = [
        ("strider", 2.5, 12.0, 'equipment:{saddle:{id:"minecraft:saddle",count:1}}', "warped_fungus_on_a_stick"),
        ("happy_ghast", 14.0, -8.0, 'equipment:{body:{id:"minecraft:blue_harness",count:1}}', None),
    ]
    for i, (ty, x, z, nbt, item) in enumerate(specs):
        b = S.bot(f"St{i}", x - 3.0, 0, z - 3.0)
        n = bn(S, b)
        m = S.summon(ty, x, 3.0 if ty == "happy_ghast" else 0.0, z, f"PersistenceRequired:1b,Silent:1b,{nbt}", label=f"sm_{ty}_{S.idx}")
        if item:
            S.cmd("item replace entity {bot:%s} weapon.mainhand with %s" % (n, item), tick=1)
        S.at(1, lambda T, b=b: T.bot(b).look(0.0, 20.0))
        S.cmd("ride {bot:%s} mount %s" % (n, U(m)), tick=1)
        S.at(6, lambda T, b=b: T.bot(b).forward_input(True))
        if ty == "camel":
            S.at(30, lambda T, b=b: (T.bot(b).jump_input(True), T.bot(b).riding_jump(True)))
            S.at(42, lambda T, b=b: (T.bot(b).jump_input(False), T.bot(b).riding_jump(False, 100)))
        d251 = "D251: a %s ridden by a player is client controlled on vanilla (server takes the reported position) and server simulated on Pumpkin (D240 class)" % ty.replace("_", " ")
        S.record(m, "Pos", "Motion", "Rotation", tol=1e-4, known=d251)
        S.record(b, "Pos", "Rotation", tol=1e-4, known=d251)


SCENARIOS = [("mob_steering", mob_steering, 60), ("cmb06_riding_charge", cmb06_riding_charge, 45), ("cmb15_kill_credit_message", cmb15_kill_credit_message, 145), ("cmb09_pearl_endermites", cmb09_pearl_endermites, 435), ("cmb15_totem_keep_inventory", cmb15_totem_keep_inventory, 45), ("mob26h_raid_response", mob26h_raid_response, 410), ("mob26f_panic_forced", mob26f_panic_forced, 90), ("mob26k_food_sharing", mob26k_food_sharing, 610),
             ("mob26d_gossip_spread", mob26d_gossip_spread, 1200), ("mob26g_breed_farm", mob26g_breed_farm, 1510)]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
