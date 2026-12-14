"""Live L3 enchantment traces (vanilla 26.3 server vs Pumpkin, bots): the protection family with slot stacking and the
protection cap (ENCH-01), respiration / aqua affinity / depth strider / swift sneak / soul speed attribute effects (ENCH-01),
curse edge cases (ENCH-05) and the generic effect kinds (ENCH-10). Scenario DSL as `live_l3_items.py`
(`tools/parity/live_lib.py`); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP_EVENTS=<name,...>`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
from proto import W  # noqa: E402

NAME = "live_l3_ench"
AREA = "L3 enchantment traces: protection family, attribute enchantments, curses, effect runner (live, bot)"

RULES = dict(difficulty="normal", time=6000, players_sleeping_percentage=100)
D1 = "D1: random draw"
D1_RESP = "D1: respiration skips an air decrement with probability level/(level+1) (Entity.random draw)"


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def floor(S, x0=-24, z0=-8, x1=24, z1=12):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


# ------------------------------------------------------------------------------------------------ ENCH-01
def ench01_protection_matrix(S):
    """ENCH-01: protection family through `/damage` (so only the damage pipeline is exercised): one bot per case in iron armor
    with the enchantments spread over the pieces, 10 points of damage at tick 4: protection I..IV on one piece, protection IV on
    all four pieces (the per-piece sum is capped at 20 enchantment protection points), fire protection IV vs in_fire and
    on_fire, blast protection IV vs explosion, projectile protection IV vs arrow, feather falling IV (and III on boots) vs
    fall, protection plus fire protection on different pieces vs in_fire, blast protection on the helmet only, protection IV
    vs magic, protection IV vs out_of_world (bypasses enchantments), protection IV vs starve (bypasses armor and
    enchantments). Health after every hit and the armor durability."""
    S.rules(**RULES)
    floor(S)
    legs = ("head", "chest", "legs", "feet")
    pieces = {"head": "helmet", "chest": "chestplate", "legs": "leggings", "feet": "boots"}

    def case(i, spec, dmg):
        n = f"Ep{i}"
        b = S.bot(n, -23.5 + 1.3 * i, 0, 0.5)
        for slot in legs:
            ench = spec.get(slot)
            comp = f"[enchantments={{{ench}}}]" if ench else ""
            give(S, b, f"armor.{slot}", f"iron_{pieces[slot]}{comp}")
        S.cmd("effect give {bot:%s} minecraft:instant_health 1 3" % n, tick=30)
        S.cmd("damage {bot:%s} 10 minecraft:%s" % (n, dmg), tick=4)
        S.cmd("damage {bot:%s} 10 minecraft:%s" % (n, dmg), tick=22)
        S.record(b, "Health", tol=1e-4)
        S.record(b, "Inventory", mode="final")
        S.watch(b, None, "health", events=("damage_event",), event_self=True)

    cases = [
        ({"chest": "protection:1"}, "generic"), ({"chest": "protection:2"}, "generic"),
        ({"chest": "protection:3"}, "generic"), ({"chest": "protection:4"}, "generic"),
        ({s: "protection:4" for s in legs}, "generic"),
        ({s: "protection:4" for s in legs}, "mob_attack"),
        ({"chest": "fire_protection:4"}, "in_fire"), ({"chest": "fire_protection:4"}, "on_fire"),
        ({s: "fire_protection:4" for s in legs}, "in_fire"),
        ({"chest": "blast_protection:4"}, "explosion"), ({s: "blast_protection:4" for s in legs}, "explosion"),
        ({"head": "blast_protection:4"}, "explosion"),
        ({"chest": "projectile_protection:4"}, "arrow"), ({s: "projectile_protection:4" for s in legs}, "arrow"),
        ({"feet": "feather_falling:4"}, "fall"), ({"feet": "feather_falling:3"}, "fall"),
        ({"feet": "feather_falling:4", "chest": "protection:4"}, "fall"),
        ({"chest": "protection:4", "head": "fire_protection:4", "legs": "blast_protection:4", "feet": "projectile_protection:4"}, "in_fire"),
        ({"chest": "protection:4", "head": "fire_protection:4", "legs": "blast_protection:4", "feet": "projectile_protection:4"}, "explosion"),
        ({"chest": "protection:4"}, "magic"), ({"chest": "protection:4"}, "out_of_world"),
        ({"chest": "protection:4"}, "starve"), ({"chest": "fire_protection:4"}, "lava"),
        ({"chest": "protection:4"}, "fall"), ({"chest": "blast_protection:4"}, "fireball"),
        ({"chest": "projectile_protection:4"}, "fireball"), ({"chest": "projectile_protection:4"}, "thrown"),
        ({"chest": "protection:4"}, "cactus"), ({"chest": "protection:4"}, "freeze"),
        ({"chest": "protection:4"}, "lightning_bolt"), ({"chest": "protection:4"}, "hot_floor"),
        ({"chest": "fire_protection:4"}, "hot_floor"),
    ]
    for i, (spec, dmg) in enumerate(cases):
        case(i, spec, dmg)


def ench01_respiration_aqua(S):
    """ENCH-01: respiration and aqua affinity underwater. Four bots stand with their heads in a water pool (no movement packets,
    so the server keeps them there): no helmet, respiration I, II and III. The `Air` of every bot is recorded per tick: plain
    drowning loses one air per tick (exact), respiration skips a decrement with probability level/(level+1) (D1, so the
    envelope is compared with a tolerance). A fifth and sixth bot dig a stone cell with an iron pickaxe under water without and
    with an aqua affinity helmet (stop packets after 10, 30 and 60 ticks): the tick the block is destroyed is exact."""
    S.rules(**RULES)
    floor(S)
    S.fill(-12, -2, 2, 12, -2, 12, "stone")
    # the pool is filled at tick 3 (after both servers finished the joins) so every bot starts drowning on the same tick
    S.cmd("execute positioned {x0} {y0} {z0} run fill ~-12 ~-1 ~2 ~12 ~4 ~12 water", tick=3)
    for i, lvl in enumerate((0, 1, 2, 3)):
        n = f"Er{i}"
        b = S.bot(n, -9.5 + 2 * i, 0, 6.5)
        if lvl:
            give(S, b, "armor.head", f"iron_helmet[enchantments={{respiration:{lvl}}}]")
        S.record(b, "Air", tol=0 if lvl == 0 else 24, mode="tick",
                 known=D1_RESP if lvl else "")
    for j, aff in enumerate((False, True)):
        n = f"Ea{j}"
        bx = 4 + 4 * j
        b = S.bot(n, bx + 0.5, 0, 6.5)
        S.block(bx, -2, 8, "stone")
        S.block(bx + 1, -2, 8, "stone")
        S.block(bx + 2, -2, 8, "stone")
        give(S, b, "hotbar.0", "iron_pickaxe")
        if aff:
            give(S, b, "armor.head", "iron_helmet[enchantments={aqua_affinity:1}]")
        S.at(2, lambda T, b=b: T.bot(b).hotbar(0))
        cells = []
        t = 5
        for k, stop in enumerate((10, 30, 60)):
            X, Y, Z = S.abs(bx + k, -2, 8)
            S.at(t, lambda T, X=X, Y=Y, Z=Z, b=b: (T.bot(b).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(b).dig(X, Y, Z, 1, 0)))
            S.at(t + stop, lambda T, X=X, Y=Y, Z=Z, b=b: T.bot(b).dig(X, Y, Z, 1, 2))
            cells.append(S.blk(bx + k, -2, 8))
            t += stop + 4
        S.watch(b, None, *cells)
        S.record(b, "Inventory", mode="final")


def ench01_attribute_enchants(S):
    """ENCH-01: enchantments that act through attribute modifiers: depth strider III boots (`water_movement_efficiency`),
    swift sneak III leggings (`sneaking_speed`, applied when sneaking only? the modifier is always present on the attribute),
    soul speed III boots standing and moving on soul sand (movement speed modifier added by the location_changed effect,
    removed again on plain stone; the boots lose durability by a random draw: D1), and a plain control. The bot's `attributes`
    NBT is recorded per tick and the client's attribute view (`attributes.<id>`)."""
    S.rules(**RULES)
    floor(S)
    S.fill(-12, -1, 2, 12, -1, 6, "stone")
    S.fill(-6, -1, 2, 6, -1, 6, "soul_sand")
    specs = [("Eb0", "feet", "iron_boots[enchantments={depth_strider:3}]"),
             ("Eb1", "legs", "iron_leggings[enchantments={swift_sneak:3}]"),
             ("Eb2", "feet", "iron_boots[enchantments={soul_speed:3}]"),
             ("Eb3", "feet", "iron_boots"),
             ("Eb4", "feet", "iron_boots[enchantments={soul_speed:1}]")]
    for i, (n, slot, item) in enumerate(specs):
        b = S.bot(n, -4.5 + 2 * i, 0, 3.5)
        give(S, b, f"armor.{slot}", item)
        X, Y, Z = S.abs(-4.5 + 2 * i, 0, 3.5)
        # a bot standing on soul sand keeps sending its position so the location_changed effect runs every tick
        S.every(3, 20, lambda T, b=b, X=X, Y=Y, Z=Z: T.bot(b).move(x=X + 0.01 * (T.tick % 2), y=Y, z=Z, on_ground=True))
        S.record(b, "attributes", tol=1e-9)
        S.watch(b, None, "attributes.minecraft:movement_speed", "attributes.minecraft:water_movement_efficiency",
                "attributes.minecraft:sneaking_speed", tol=1e-9)
        S.record(b, "Inventory", mode="final", known=D1 if i in (2, 4) else "")
        for k, attr in enumerate(("water_movement_efficiency", "sneaking_speed", "movement_efficiency", "movement_speed")):
            pr = S.summon("zombie", -23.5 + 4 * i + 0.8 * k, 0, 15.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
            S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run attribute {{bot:{n}}} minecraft:{attr} get 100000", tick=12)
            S.record(pr, "AbsorptionAmount", mode="final")
    # one bot walks off the soul sand onto stone: the modifier is removed
    b = S.bot("Eb5", 5.5, 0, 3.5)
    give(S, b, "armor.feet", "iron_boots[enchantments={soul_speed:2}]")
    X, Y, Z = S.abs(5.5, 0, 3.5)
    S.every(3, 10, lambda T: T.bot(b).move(x=X, y=Y, z=Z, on_ground=True))
    S.every(11, 25, lambda T: T.bot(b).move(x=X + 2.0, y=Y, z=Z, on_ground=True))
    S.record(b, "attributes", tol=1e-9)
    S.record(b, "Inventory", mode="final", known=D1)


# ------------------------------------------------------------------------------------------------ ENCH-05
def ench05_vanishing_drops(S):
    """ENCH-05/ENCH-10: vanishing curse and `prevent_equipment_drop` without keepInventory: a bot with a vanishing sword,
    plain sword, vanishing helmet, plain chestplate, vanishing shield (offhand) and dirt dies by `/kill`: item entities of each
    kind near the death point are counted (the vanishing items are destroyed, the others drop); a NoAI zombie with a
    vanishing helmet and a plain chestplate (drop chance 1.0) is killed: the chestplate drops, the helmet does not. A plain
    mob equipment drop (zombie without curse, both pieces) is the control."""
    S.rules(**RULES)
    floor(S)
    S.cmd("gamerule keep_inventory false", tick=0)
    bot = S.bot("Ev", -11.5, 0, 0.5)
    give(S, bot, "hotbar.0", "iron_sword[enchantments={vanishing_curse:1}]")
    give(S, bot, "hotbar.1", "diamond_sword")
    give(S, bot, "armor.head", "iron_helmet[enchantments={vanishing_curse:1}]")
    give(S, bot, "armor.chest", "iron_chestplate")
    give(S, bot, "weapon.offhand", "shield[enchantments={vanishing_curse:1}]")
    give(S, bot, "container.0", "dirt 5")
    S.cmd("kill {bot:Ev}", tick=4)
    base = "PersistenceRequired:1b,NoAI:1b,Silent:1b"
    z1 = S.summon("zombie", 0.5, 0, 0.5, base + ',equipment:{head:{id:"minecraft:iron_helmet",count:1,components:{enchantments:{vanishing_curse:1}}},chest:{id:"minecraft:iron_chestplate",count:1}},drop_chances:{head:1.0f,chest:1.0f}')
    z2 = S.summon("zombie", 12.5, 0, 0.5, base + ',equipment:{head:{id:"minecraft:iron_helmet",count:1},chest:{id:"minecraft:iron_chestplate",count:1}},drop_chances:{head:1.0f,chest:1.0f}')
    S.cmd(f"kill {U(z1)}", tick=6)
    S.cmd(f"kill {U(z2)}", tick=6)
    for gi, cx in enumerate((-11.5, 0.5, 12.5)):
        for k, item in enumerate(("iron_sword", "diamond_sword", "iron_helmet", "iron_chestplate", "shield", "dirt")):
            pr = S.summon("zombie", -22.5 + 0.9 * (gi * 6 + k), 0, 10.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
            S.cmd("execute positioned {x0} {y0} {z0} run execute positioned ~%s ~ ~ run execute store result entity %s AbsorptionAmount float 1 "
                  "if entity @e[type=item,distance=..5,nbt={Item:{id:\"minecraft:%s\"}}]" % (cx, U(pr), item), tick=12)
            S.record(pr, "AbsorptionAmount", mode="final")


def ench05_binding_curse(S):
    """ENCH-05: binding curse (`prevent_armor_change`): a survival bot wearing a cursed chestplate tries to take it off with a shift click,
    a pickup click, a swap click with a plain chestplate in hotbar 0, a throw click and a right click equip of a plain chestplate;
    a cursed helmet is replaced by a plain one with a pickup of the plain helmet onto the helmet slot (all refused); a creative bot
    removes its cursed boots with a pickup click (allowed); `/item replace` ignores the curse; a plain control chestplate is
    taken off by a shift click. Slots per tick and the container packets."""
    S.rules(**RULES)
    floor(S)
    # survival bot: cursed chestplate
    a = S.bot("Ba", -10.5, 0, 0.5)
    give(S, a, "armor.chest", "iron_chestplate[enchantments={binding_curse:1}]")
    give(S, a, "hotbar.0", "diamond_chestplate")
    give(S, a, "armor.head", "iron_helmet[enchantments={binding_curse:1}]")
    give(S, a, "hotbar.1", "diamond_helmet")
    for t, args in ((4, (6, 0, 1)), (6, (6, 0, 0)), (8, (6, 0, 2)), (10, (6, 1, 4)), (12, (6, 0, 4)), (14, (36, 0, 1))):
        S.at(t, lambda T, args=args: T.bot(a).container_click(args[0], args[1], args[2], 0))
    S.at(16, lambda T: T.bot(a).container_click(37, 0, 0, 0))      # pick up the diamond helmet
    S.at(17, lambda T: T.bot(a).container_click(5, 0, 0, 0))       # onto the cursed helmet slot
    S.at(19, lambda T: T.bot(a).container_click(-999, 0, 0, 0))    # drop what is left on the cursor outside
    S.at(21, lambda T: (T.bot(a).hotbar(0), T.bot(a).use_item()))  # right click equip of the diamond chestplate
    S.watch(a, None, "slot.5", "slot.6", "slot.36", "slot.37", "held", mode="tick",
            events=("container_set_slot", "set_equipment", "sound"), event_ignore=("pitch", "seed", "pos", "state"), event_self=True)
    S.record(a, "Inventory", mode="tick")
    # creative bot: cursed boots come off with a pickup click
    c = S.bot("Bc", -6.5, 0, 0.5, gamemode="creative")
    give(S, c, "armor.feet", "iron_boots[enchantments={binding_curse:1}]")
    S.at(5, lambda T: T.bot(c).container_click(8, 0, 0, 0))
    S.at(7, lambda T: T.bot(c).container_click(36, 0, 0, 0))
    S.watch(c, None, "slot.8", "slot.36", mode="tick", events=("container_set_slot", "set_equipment"), event_ignore=("pitch", "seed", "pos", "state"), event_self=True)
    # `/item replace` removes a cursed piece, a plain piece is taken off by a shift click (control)
    d = S.bot("Bd", -2.5, 0, 0.5)
    give(S, d, "armor.legs", "iron_leggings[enchantments={binding_curse:1}]")
    give(S, d, "armor.feet", "iron_boots")
    S.cmd("item replace entity {bot:Bd} armor.legs with air", tick=6)
    S.at(9, lambda T: T.bot(d).container_click(8, 0, 1, 0))
    S.watch(d, None, "slot.7", "slot.8", mode="tick", events=("container_set_slot", "set_equipment"), event_ignore=("pitch", "seed", "pos", "state"), event_self=True)
    S.record(d, "Inventory", mode="final")
    # dispensers equip armor on a bot with a free slot, never over a cursed piece (`Equippable.dispense` needs an empty slot)
    for i, (nm, cursed) in enumerate((("Be", True), ("Bf", False))):
        x = 2 + 4 * i
        b = S.bot(nm, x + 0.5, 0, 2.5)
        if cursed:
            give(S, b, "armor.chest", "iron_chestplate[enchantments={binding_curse:1}]")
        S.block(x, 0, 3, "dispenser[facing=north]{Items:[{Slot:0b,id:\"minecraft:diamond_chestplate\",count:1}]}")
        S.cmd("execute positioned {x0} {y0} {z0} run setblock ~%d ~ ~4 redstone_block" % x, tick=8)
        S.watch(b, None, "slot.6", mode="tick", events=("container_set_slot", "set_equipment", "sound"),
                event_ignore=("pitch", "seed", "pos", "state"), event_self=True)


def ench02_melee_matrix(S):
    """ENCH-02 (sharpness, smite, bane of arthropods, knockback, fire aspect, sweeping edge, impaling): one bot per case hits a 100 HP NoAI
    mob at ticks 20 and 40 (full attack cooldown; difficulty hard so the damage is not scaled): sharpness III, smite V against a zombie
    and a cow (no bonus), bane of arthropods V against a spider (bonus damage and slowness) and a zombie, knockback I and II, fire
    aspect II, a sweeping edge III sword hitting a zombie with two zombies next to it (sweep damage on the neighbours, none on a
    far one) and without the enchantment, impaling V trident melee against a guardian (aquatic: bonus) and a zombie. Target Health,
    HurtTime, Fire, Motion and active_effects per tick (random mob scale: none), plus the bot's own damage / sound packets."""
    S.rules(difficulty="hard", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    floor(S, -30, -8, 30, 16)
    noai = 'PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f],Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'
    cases = [
        ("diamond_sword[enchantments={sharpness:3}]", ["zombie"]),
        ("diamond_sword[enchantments={smite:5}]", ["zombie"]),
        ("diamond_sword[enchantments={smite:5}]", ["cow"]),
        ("diamond_sword[enchantments={bane_of_arthropods:5}]", ["spider"]),
        ("diamond_sword[enchantments={bane_of_arthropods:5}]", ["zombie"]),
        ("diamond_sword[enchantments={knockback:1}]", ["zombie"]),
        ("diamond_sword[enchantments={knockback:2}]", ["zombie"]),
        ("diamond_sword[enchantments={fire_aspect:2}]", ["zombie"]),
        ("diamond_sword[enchantments={sweeping_edge:3}]", ["zombie", "zombie@1.0,0", "zombie@-1.0,0", "zombie@3.5,0"]),
        ("diamond_sword", ["zombie", "zombie@1.0,0", "zombie@-1.0,0"]),
        ("trident[enchantments={impaling:5}]", ["guardian"]),
        ("trident[enchantments={impaling:5}]", ["zombie"]),
        ("diamond_axe[enchantments={sharpness:5,smite:5,bane_of_arthropods:5}]", ["zombie"]),
    ]
    obs = None
    for i, (item, mobs) in enumerate(cases):
        x = -29 + 6 * (i % 10)
        rz = 10.0 * (i // 10)
        b = S.bot(f"Em{i}", x + 0.5, 0, 0.5 + rz, yaw=0)
        obs = obs or b
        give(S, b, "hotbar.0", item)
        S.at(2, lambda T, b=b: T.bot(b).hotbar(0))
        zs = []
        for k, m in enumerate(mobs):
            ox_, _, oz_ = (m.split("@")[1] + ",0").split(",")[:3] if "@" in m else ("0", "0", "0")
            etype = m.split("@")[0]
            zs.append(S.summon(etype, x + 0.5 + float(ox_), 0, 2.5 + rz + (float(oz_) if "@" in m else 0.0), noai))
        main = zs[0]

        def hit(T, b=b, z=main):
            T.bot(b).look_at_entity(T.eid(z))
            T.bot(b).attack(T.eid(z))
        S.at(20, hit)
        S.at(40, hit)
        for z in zs:
            S.record(z, "Health", "HurtTime", "Fire", "Motion", tol=1e-4)
            # bane of arthropods: the slowness duration is a uniform draw between 1.5 s and 1.5 + 0.5 * (level - 1) s (D1)
            S.record(z, "active_effects", tol=1e-4, known="D1: random draw (bane of arthropods slowness duration, `apply_mob_effect` min/max duration)" if "spider" in mobs[0] else "")
    S.watch(obs, None, events=("damage_event", "hurt_animation", "entity_event"), event_self=False,
            event_ignore=("pitch", "seed"),
            known="")


def ench02_mace_smash(S):
    """ENCH-02 (density, breach, wind burst; the bot hovers 1.0 block beside the target so no player body push, B25): density, breach and wind burst on a mace smash attack: five bots with a mace (plain, density V, breach IV, plain
    against an armored target, wind burst III) are teleported 9 blocks above a NoAI zombie and walk down one block per tick (client
    positions, falling), then hit the zombie at tick 14 (fall distance 7). Zombie health, Motion and the attacker's own motion /
    explosion / sound events per tick. Plain mace and breach mace face the same diamond armor."""
    S.rules(**RULES)
    floor(S, -24, -8, 24, 12)
    S.cmd("effect give @e[type=zombie] minecraft:fire_resistance 1000 0 true", tick=0)
    base = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}],active_effects:[{id:\"minecraft:fire_resistance\",duration:100000,show_particles:0b}]"
    armor = ',equipment:{head:{id:"minecraft:diamond_helmet",count:1},chest:{id:"minecraft:diamond_chestplate",count:1},legs:{id:"minecraft:diamond_leggings",count:1},feet:{id:"minecraft:diamond_boots",count:1}}'
    cases = (("mace", False), ("mace[enchantments={density:5}]", False), ("mace[enchantments={breach:4}]", True),
             ("mace", True), ("mace[enchantments={wind_burst:3}]", False))
    for i, (item, armored) in enumerate(cases):
        bx = -20 + 8 * i
        b = S.bot(f"Mc{i}", bx + 0.5, 0, 0.5)
        give(S, b, "hotbar.0", item)
        S.at(2, lambda T, b=b: T.bot(b).hotbar(0))
        z = S.summon("zombie", bx + 0.5, 0, 4.5, base + (armor if armored else ""))
        X, Y, Z = S.abs(bx + 0.5, 0, 4.5)
        S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Mc%d} ~%.1f ~9.4 ~4.5" % (i, bx + 1.5), tick=3)
        for k in range(8):
            S.at(6 + k, lambda T, b=b, X=X, Y=Y, Z=Z, k=k: T.bot(b).move(x=X + 1.0, y=Y + 9.4 - k, z=Z, on_ground=False))
        S.at(14, lambda T, b=b, X=X, Y=Y, Z=Z, z=z: (T.bot(b).move(x=X + 1.0, y=Y + 2.4, z=Z, on_ground=False), T.bot(b).look_at_entity(T.eid(z)), T.bot(b).attack(T.eid(z))))
        S.record(z, "Health", "Motion", tol=1e-4)
        S.watch(b, None, "slot.36", mode="tick", events=("set_entity_motion", "explosion", "sound", "damage_event", "level_event"),
                event_ignore=("pitch", "seed", "pos"), event_self=True,
                event_known=('"event": 2001', "D46: block-break level events (2001) of neighbouring scenarios: vanilla sends them to players within 64 blocks, Pumpkin's chunk broadcast reaches the whole view distance (performance/view distance deviation)"))
        S.record(b, "Inventory", mode="final")


def probe_soul_speed_tick(S):
    """PROBE (D117, not claimed for a row): the `minecraft:tick` effect (soul speed: `particle.soul_escape` sound and a `soul` particle every 5th tick while walking on
    soul sand / soil): a bot with soul speed III boots walks 0.1 blocks per tick (client positions, on the ground) over soul sand for
    30 ticks, a second one stands still on soul sand and a third one with plain boots walks over soul soil. Sound and particle
    events per tick (the pitch, the particle position and velocity are random draws, D1)."""
    S.rules(**RULES)
    floor(S)
    S.fill(-10, -1, -2, 10, -1, 12, "soul_sand")
    S.fill(12, -1, -2, 20, -1, 12, "soul_soil")
    for i, (boots, walk, bx) in enumerate((("iron_boots[enchantments={soul_speed:3}]", True, -8.5), ("iron_boots[enchantments={soul_speed:3}]", False, -4.5),
                                           ("iron_boots", True, 14.5), ("iron_boots[enchantments={soul_speed:2}]", True, 0.5))):
        b = S.bot(f"Ss{i}", bx, 0, 0.5)
        give(S, b, "armor.feet", boots)
        X, Y, Z = S.abs(bx, 0, 0.5)
        if walk:
            for k in range(30):
                S.at(8 + k, lambda T, b=b, X=X, Y=Y, Z=Z, k=k: T.bot(b).move(x=X + 0.1 * (k + 1), y=Y, z=Z, on_ground=True))
        S.watch(b, None, "slot.8", mode="tick", events=("sound", "level_particles"),
                event_ignore=("pitch", "seed", "pos", "x", "y", "z", "count", "dist", "speed", "options", "particle", "always_show", "long_distance"),
                event_self=True, event_known=("particle.soul_escape", "D1: the soul_escape sound entry has random_chance 0.35 (Entity.random draw per periodic tick)"))
        S.record(b, "Inventory", mode="final")


def ench04_bow_crossbow_shots(S):
    """ENCH-04 (power, punch, flame, infinity, multishot, piercing): bots shoot real arrows at 100 HP NoAI cows 4 blocks ahead (the first arrow step ends 3.3 blocks ahead and the second inside or behind the cow, so no hit sits on a tick boundary): a bow
    drawn for 19 ticks (power 0.93: no crit, so no random bonus damage; the inaccuracy draw moves the arrow by about 0.03 blocks, far
    inside the cow) plain, with power III, punch II, flame, infinity (the arrow count stays), a crossbow with multishot (three arrows
    spread by 10 degrees hit three cows side by side) and with piercing III (three cows in line are hit). Target Health, HurtTime, Fire
    and Motion per tick, the shooter's slots (arrow / ammo counts) per tick and the observer's damage events."""
    S.rules(difficulty="hard", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    floor(S, -30, -8, 30, 16)
    noai = 'PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[0f,0f],Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'
    cases = [("bow", "arrow 8", 1), ("bow[enchantments={power:3}]", "arrow 8", 1), ("bow[enchantments={punch:2}]", "arrow 8", 1),
             ("bow[enchantments={flame:1}]", "arrow 8", 1), ("bow[enchantments={infinity:1}]", "arrow 8", 1),
             ("crossbow[enchantments={multishot:1}]", "arrow 8", 3), ("crossbow[enchantments={piercing:3}]", "arrow 8", 3)]
    for i, (item, ammo, n) in enumerate(cases):
        x = -27 + 8 * i
        b = S.bot(f"Eb{i}", x + 0.5, 0, 0.5, yaw=0, pitch=3)
        give(S, b, "hotbar.0", item)
        give(S, b, "hotbar.1", ammo)
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        S.at(4, lambda T, b=b: T.bot(b).use_item())
        if item.startswith("crossbow"):
            S.at(4 + 26, lambda T, b=b: T.bot(b).release_use())
            S.at(4 + 32, lambda T, b=b: T.bot(b).use_item())        # fire the loaded crossbow
        else:
            # Power III is drawn for 18 ticks: at 19 the hit is 4.0 * 2.78 = 11.1 points before `ceil`, and the shot inaccuracy
            # (speed +-1.7 %) takes it below 11.0 in about one run of ten on either server (11 instead of 12 damage: vanilla 89 HP
            # against Pumpkin's 88 in one cycle). At 18 ticks it is 10.35 (10.17..10.53): always 11.
            draw = 18 if "power" in item else 19
            S.at(4 + draw, lambda T, b=b: T.bot(b).release_use())
        zs = []
        for k in range(n):
            if "multishot" in item:
                zs.append(S.summon("cow", x + 0.5 + (k - 1) * 1.67, 0, 9.5, noai))
            elif "piercing" in item:
                zs.append(S.summon("cow", x + 0.5, 0, 4.5 + 1.5 * k, noai))
            else:
                zs.append(S.summon("cow", x + 0.5, 0, 4.5, noai))
                break
        for z in zs:
            if item.startswith("crossbow"):
                # a crossbow arrow is always a crit arrow: a random bonus of 0..(damage / 2 + 1) points (D1), so the health is
                # compared within the bonus, the hit itself (HurtTime, Fire) exactly
                S.record(z, "Health", tol=7.0)
                S.record(z, "HurtTime", "Fire", tol=1e-4)
                S.record(z, "Motion[1]", "Motion[2]", tol=0.5)
            else:
                S.record(z, "Health", "HurtTime", "Fire", "Motion[1]", "Motion[2]", tol=1e-4)
            # the horizontal knock-back follows the arrow direction, which carries the random shot inaccuracy (D1)
            S.record(z, "Motion[0]", tol=0.05)
        S.watch(b, None, "slot.36", "slot.37", "slot.38", mode="tick")
        S.record(b, "Inventory", mode="final")


def probe_bow_pull_sweep(S):
    """PROBE (ENCH-04): a plain bow drawn for 8..19 ticks (one bot each) shoots a 100 HP cow 4 blocks ahead; the arrow damage is
    ceil(2 * speed), so the health of the cows shows the pull the server counted (the pull difference found by `ench04_bow_crossbow_shots`)."""
    S.rules(difficulty="hard", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    floor(S, -30, -8, 30, 16)
    noai = 'PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[0f,0f],Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'
    for i, n in enumerate(range(8, 20)):
        x = -29 + 5 * i
        b = S.bot(f"Ep{i}", x + 0.5, 0, 0.5, yaw=0, pitch=3)
        give(S, b, "hotbar.0", "bow")
        give(S, b, "hotbar.1", "arrow 8")
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        S.at(4, lambda T, b=b: T.bot(b).use_item())
        S.at(4 + n, lambda T, b=b: T.bot(b).release_use())
        z = S.summon("cow", x + 0.5, 0, 4.5, noai)
        S.record(z, "Health", mode="final")


def ench04_riptide(S):
    """ENCH-04 (riptide): trident riptide I..III used by a bot standing in a closed water pool (still water: no flow current): the trident is not
    thrown, the user is launched (a trident without riptide is thrown, a riptide trident out of the water is refused: a bot on the dry
    floor). One bot per case holds the use for 12 ticks and releases. The bot's own `set_entity_motion`, sounds (`sound` and
    `sound_entity`: `item.trident.riptide_1..3` or `item.trident.throw`), entity data flags, the inventory (durability) and the slot
    packets per tick."""
    S.rules(difficulty="normal", time=6000, players_sleeping_percentage=100)
    floor(S, -30, -8, 30, 12)
    for i, (item, wet) in enumerate((("trident[enchantments={riptide:1}]", True), ("trident[enchantments={riptide:2}]", True),
                                     ("trident[enchantments={riptide:3}]", True), ("trident", True),
                                     ("trident[enchantments={riptide:3}]", False))):
        x = -26 + 10 * i
        if wet:
            S.fill(x - 3, -4, 0, x + 3, -4, 6, "stone")
            S.fill(x - 3, -3, -1, x + 3, 1, -1, "stone")
            S.fill(x - 3, -3, 7, x + 3, 1, 7, "stone")
            S.fill(x - 4, -3, 0, x - 4, 1, 6, "stone")
            S.fill(x + 4, -3, 0, x + 4, 1, 6, "stone")
            S.fill(x - 3, -3, 0, x + 3, 0, 6, "water")
        b = S.bot(f"Er{i}", x + 0.5, -2.0 if wet else 0.0, 3.5, yaw=0, pitch=-20)
        give(S, b, "hotbar.0", item)
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        S.at(10, lambda T, b=b: T.bot(b).use_item())
        S.at(22, lambda T, b=b: T.bot(b).release_use())
        # the entity data of the bot (living flags #8, pose #6) is compared as state; its air supply (#1) drains in the pool at a
        # different phase on the two servers and is not part of this row
        S.watch(b, None, "slot.36", "meta.#8", "meta.#6", mode="tick", events=("set_entity_motion", "sound", "sound_entity", "entity_event", "animate"),
                event_ignore=("pitch", "seed", "pos"), event_self=True,
                event_known=(('"event": 2001', "D46: block-break level events (2001) of neighbouring scenarios: vanilla sends them to players within 64 blocks, Pumpkin's chunk broadcast reaches the whole view distance (performance/view distance deviation)"),
                             ("item.trident.hit_ground", "D46: the landing sound of a neighbouring bot's thrown trident: Pumpkin's chunk broadcast reaches further than vanilla's 16 block sound range"),
                             ("entity.player.swim", "D2: the server does not simulate the player's spin attack movement through the water, vanilla's swim sounds follow its server side velocity")))
        S.record(b, "Inventory", mode="final")


def ench09_enchant_loot_chests(S):
    """ENCH-09 (enchant_randomly / enchant_with_levels loot functions, treasure books in loot): ten chests with fixed loot seeds of tables
    that enchant items (end city treasure and bastion treasure: `enchant_with_levels` on tools, armor and books; stronghold library:
    enchanted books; ancient city: `enchant_randomly` books; woodland mansion, shipwreck treasure, buried treasure, nether bridge, igloo
    and desert pyramid) are opened by one bot each; the generated stacks (item, count and the enchantment components) are compared
    byte for byte (`container_set_content`) together with the inventory of the bot (nothing taken)."""
    S.rules(**RULES)
    floor(S, -30, -8, 30, 12)
    tables = ("end_city_treasure", "bastion_treasure", "stronghold_library", "ancient_city", "woodland_mansion",
              "shipwreck_treasure", "buried_treasure", "nether_bridge", "igloo_chest", "desert_pyramid")
    for i, t in enumerate(tables):
        x = -27 + 6 * i
        S.block(x, 0, 3, f'chest[facing=north]{{LootTable:"minecraft:chests/{t}",LootTableSeed:{1000 + 17 * i}L}}')
        b = S.bot(f"Ec{i}", x + 0.5, 0, 0.5)
        S.at(3, lambda T, b=b, x=x: (lambda X, Y, Z: (T.bot(b).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(b).use_item_on(X, Y, Z, 2)))(*S.abs(x, 0, 3)))
        S.at(10, lambda T, b=b: T.bot(b).close_container())
        # D60: the entries of an enchantment map are written in vanilla's hash order, Pumpkin's order differs (the same enchantments)
        S.watch(b, None, events=("open_screen", "container_set_content", "container_close"), event_ignore=("state",),
                event_known=("container_set_content", "D60: enchantment map entry order of stacks with several enchantments (wire-equivalent encoding)") if t == "ancient_city" else None)
        S.record(b, "Inventory", mode="final")


def ench02_looting(S):
    """ENCH-02: looting on mob drops (`enchanted_count_increase`): two bots, one with a looting III sword and one with a plain sword,
    each kill 30 NoAI zombies (`/damage ... player_attack by <bot>`, night so nothing burns); the zombies drop 0-2 rotten flesh
    (+ 0-3 with looting III): the total of rotten flesh items (sum of the stack counts, scoreboard) of each group is compared
    within +-30 (random drops, D1: each group sum has a standard deviation of 5 / 8). The plain group must stay below 60 and
    the looting group above 40 on both servers (probe flags)."""
    S.rules(difficulty="normal", time=18000, players_sleeping_percentage=100)
    floor(S, -24, -8, 24, 12)
    S.cmd("scoreboard objectives add l3loot dummy", tick=0)
    base = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}]"
    for g, (item, name, gx) in enumerate((("diamond_sword[enchantments={looting:3}]", "Lg0", -14.0), ("diamond_sword", "Lg1", 12.0))):
        b = S.bot(name, gx + 0.5, 0, -3.5)
        give(S, b, "hotbar.0", item)
        S.at(2, lambda T, b=b: T.bot(b).hotbar(0))
        zs = [S.summon("zombie", gx + 0.5 + (i % 6) * 1.5, 0, 2.5 + (i // 6) * 1.5, base) for i in range(30)]
        for z in zs:
            S.cmd(f"damage {U(z)} 1000 minecraft:player_attack by {{bot:{name}}}", tick=6)
        S.cmd("scoreboard players set #g%d l3loot 0" % g, tick=1)
        sel = "@e[type=item,distance=..14,nbt={Item:{id:\"minecraft:rotten_flesh\"}}]"
        S.cmd("execute positioned {x0} {y0} {z0} run execute positioned ~%.1f ~ ~5 as %s store result score @s l3loot run data get entity @s Item.count" % (gx, sel), tick=14)
        S.cmd("execute positioned {x0} {y0} {z0} run execute positioned ~%.1f ~ ~5 as %s run scoreboard players operation #g%d l3loot += @s l3loot" % (gx, sel, g), tick=14)
        pr = S.summon("zombie", -22.5 + 3 * g, 0, 10.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
        S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run scoreboard players get #g{g} l3loot", tick=16)
        S.record(pr, "AbsorptionAmount", mode="final", tol=30.0)


# ------------------------------------------------------------------------------------------------ ITMS-12
def itms12_tool_component(S):
    """ITMS-12: the `tool` component on a stick (`max_damage` 50, `damage_per_block` 3, a rule for `#mineable/pickaxe` with speed 30
    and drops, a rule for dirt with speed 2 and no drops, `default_mining_speed` 1): a bot digs stone, dirt, oak log and
    sand (stop packets 4 / 8 / 20 ticks after the start) and the block cells are compared per tick together with the
    stick's durability (3 per broken block) and the inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("It", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", 'stick[max_stack_size=1,max_damage=50,damage=0,tool={rules:[{blocks:"#minecraft:mineable/pickaxe",speed:30.0,correct_for_drops:true},'
                             '{blocks:"minecraft:dirt",speed:2.0,correct_for_drops:false}],default_mining_speed:1.0,damage_per_block:3}]')
    S.at(2, lambda T: T.bot(bot).hotbar(0))
    cells = []
    t = 4
    for k, (blk, stop) in enumerate((("stone", 4), ("stone", 1), ("dirt", 8), ("dirt", 30), ("oak_log[axis=y]", 20), ("sand", 12), ("netherrack", 20))):
        bx = -9 + 3 * k
        S.block(bx, 0, 2, blk)
        X, Y, Z = S.abs(bx, 0, 2)
        S.at(t, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).dig(X, Y, Z, 1, 0)))
        S.at(t + stop, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 1, 2))
        cells.append(S.blk(bx, 0, 2))
        t += stop + 4
    S.watch(bot, None, *cells, "slot.36")
    S.record(bot, "Inventory")


def itms12_blocks_attacks_and_glider(S):
    """ITMS-12: `blocks_attacks` on a shield (the only item with the component: the vanilla values; custom values are D102): the bot raises it (use held) and a zombie's
    `mob_attack` damage of 6 and 2 is dealt from the front (blocked: no health loss, item damage 1 + (6 - 3) when above the
    threshold), the use is released and 6 damage lands (health drops); `glider` on an iron chestplate: a bot airborne
    (client says not on ground) sends START_FALL_FLYING (pose and shared flags change, durability -1 per 20 ticks), a
    control bot with the plain chestplate does not glide; `death_protection` on a totem of undying in the hand (custom death effects are D102): 1000 damage leaves 1 health,
    clears effects and applies the totem effects, the totem is consumed; `charged_projectiles` on a crossbow: a use fires the
    arrow (arrow entity present, component cleared, durability -1)."""
    S.rules(**RULES)
    floor(S)
    sh = S.bot("Is", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 3.0, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b,equipment:{head:{id:\"minecraft:stone\",count:1}}")
    give(S, sh, "hotbar.0", "shield")
    S.at(2, lambda T: T.bot(sh).hotbar(0))
    S.at(3, lambda T: T.bot(sh).use_item())
    S.cmd(f"damage {{bot:Is}} 6 minecraft:mob_attack by {U(z)}", tick=14)
    S.cmd(f"damage {{bot:Is}} 2 minecraft:mob_attack by {U(z)}", tick=20)
    S.at(24, lambda T: T.bot(sh).release_use())
    S.cmd(f"damage {{bot:Is}} 6 minecraft:mob_attack by {U(z)}", tick=30)
    S.record(sh, "Health", mode="shift", shift=1)
    S.record(sh, "Inventory", mode="final")
    S.watch(sh, None, "health", "slot.36", mode="tick", events=("damage_event", "sound", "hurt_animation"), event_ignore=("pitch", "seed", "pos"), event_self=True)

    # a second and third shield bot separate the two causes of the missing second block sound: a lone 2-damage hit, and two 6-damage hits 6 ticks apart
    for j, hits in enumerate(((14, 2), (14, 6), (20, 6))):
        n = f"Iq{j}"
        q = S.bot(n, 17.5 + 2 * j, 0, 0.5, yaw=0)
        zq = S.summon("zombie", 17.5 + 2 * j, 0, 3.0, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b,equipment:{head:{id:\"minecraft:stone\",count:1}}")
        give(S, q, "hotbar.0", "shield")
        S.at(2, lambda T, q=q: T.bot(q).hotbar(0))
        S.at(3, lambda T, q=q: T.bot(q).use_item())
        S.cmd(f"damage {{bot:{n}}} {hits[1]} minecraft:mob_attack by {U(zq)}", tick=hits[0])
        if j == 1:
            S.cmd(f"damage {{bot:{n}}} 6 minecraft:mob_attack by {U(zq)}", tick=20)
        S.record(q, "Health", mode="shift", shift=1)
        S.watch(q, None, "health", mode="tick", events=("damage_event", "sound", "hurt_animation"), event_ignore=("pitch", "seed", "pos"), event_self=True)

    glide = []
    for i, item in enumerate(("iron_chestplate[glider={},max_damage=40]", "iron_chestplate[max_damage=40]")):
        b = S.bot(f"Ig{i}", 4.5 + 2 * i, 0, 0.5)
        give(S, b, "armor.chest", item)
        X, Y, Z = S.abs(4.5 + 2 * i, 4, 0.5)
        S.every(3, 50, lambda T, b=b, X=X, Y=Y, Z=Z: T.bot(b).move(x=X, y=Y - 0.02 * (T.tick - 3), z=Z, on_ground=False))
        S.at(6, lambda T, b=b: T.bot(b).send("player_command", W().varint(T.bot(b).entity_id).varint(6).varint(0).bytes()))
        S.record(b, "Inventory", mode="final")
        S.watch(b, b, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", mode="seq")
        S.watch(b, None, "slot.6", mode="tick")
        glide.append(b)

    dp = S.bot("Id", 9.5, 0, 0.5)
    give(S, dp, "hotbar.0", "totem_of_undying")
    S.cmd("effect give {bot:Id} minecraft:speed 100 0 true", tick=2)
    S.at(3, lambda T: T.bot(dp).hotbar(0))
    S.cmd("damage {bot:Id} 1000 minecraft:generic", tick=8)
    S.record(dp, "Health", "active_effects", mode="tick")
    S.record(dp, "Inventory", mode="final")
    S.watch(dp, None, "health", "slot.36", mode="tick", events=("entity_event", "damage_event"), event_self=True)

    cb = S.bot("Ic", 13.5, 0, 0.5, yaw=0, pitch=-10)
    give(S, cb, "hotbar.0", 'crossbow[charged_projectiles=[{id:"minecraft:arrow",count:1}]]')
    S.at(2, lambda T: T.bot(cb).hotbar(0))
    S.at(5, lambda T: T.bot(cb).use_item())
    S.record(cb, "Inventory", mode="final")
    S.watch(cb, None, "slot.36", mode="tick", events=("sound",), event_ignore=("pitch", "seed", "pos"))
    S.watch(cb, "arrow#1", "present", mode="seq")


def ench01_thorns_frost_walker(S):
    """ENCH-01: thorns and frost walker. Thorns III on a chestplate (chance 45 % per hit, damage 1..4 and 2 durability when it
    triggers: random draws, D1): a bot is hurt 14 times by a NoAI zombie (`/damage ... by`), the zombie's health and the
    chestplate durability are only compared as `ever changed`; thorns XI (always triggers, fixed damage 1) is compared exactly.
    Frost walker II boots: a bot walks (client positions, on ground) one block every 3 ticks over a water strip; the frosted ice
    cells appear around it (radius 4 disk of the water below, state age 0: compared per tick up to tick 16, the later age
    growth and melting are random block ticks: D1)."""
    S.rules(**RULES)
    floor(S)
    base = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}]"
    for i, (lvl, n) in enumerate(((3, "Et3"), (11, "Et11"))):
        b = S.bot(n, -20.5 + 3 * i, 0, 0.5)
        z = S.summon("zombie", -20.5 + 3 * i, 0, 3.5, base + ',equipment:{head:{id:"minecraft:stone",count:1}}')
        give(S, b, "armor.chest", f"iron_chestplate[enchantments={{thorns:{lvl}}}]")
        for k in range(14):
            S.cmd(f"damage {{bot:{n}}} 1 minecraft:mob_attack by {U(z)}", tick=4 + 11 * k)
        S.cmd("effect give {bot:%s} minecraft:instant_health 1 3" % n, tick=8)
        S.record(z, "Health", tol=1e-4, mode="ever" if lvl == 3 else "tick", known=D1 if lvl == 3 else "")
        S.watch(b, None, "slot.6", mode="changed" if lvl == 3 else "tick", known=D1 if lvl == 3 else "")
    S.fill(-6, -2, 2, 6, -2, 8, "stone")
    S.fill(-6, -1, 2, 6, -1, 8, "water")
    fw = S.bot("Ef", 0.5, 0, 0.5, yaw=0)
    give(S, fw, "armor.feet", "iron_boots[enchantments={frost_walker:2}]")
    X, Y, Z = S.abs(-4.5, 0, 5.5)
    S.every(5, 40, lambda T: T.bot(fw).move(x=X + (T.tick - 5) // 3, y=Y, z=Z, on_ground=True))
    S.watch(fw, fw, *[S.blk(x, -1, z) for x in range(-9, 6) for z in range(2, 9)], window=(1, 16))



def probe_b16_snowflow(S):
    """PROBE B16: water spreading towards powder snow, a cobweb, a bush, a sign and a ladder (must the fluid replace them?)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ib", 0.5, 0, 0.5, yaw=0)
    for i, blk in enumerate(("powder_snow", "cobweb", "oak_sapling", "oak_sign[rotation=0,waterlogged=false]", "ladder[facing=south,waterlogged=false]", "short_grass")):
        z = 2 + 2 * i
        S.block(-1, 0, z, blk)
        cmd_ = "execute positioned {x0} {y0} {z0} run setblock ~0 ~ ~%d water" % z
        S.cmd(cmd_, tick=4)
    S.watch(bot, None, *[S.blk(x, 0, 2 + 2 * i) for i in range(6) for x in (-2, -1, 0)])


# ------------------------------------------------------------------------------------------------ ENCH-03 (audit of the lure group)
def ench03_lure_distribution(S):
    """ENCH-03: lure, as a distribution check that cannot pass vacuously. Ten bots with a lure V + luck of the sea III rod and four
    with a plain rod (fewer bots keep the run under the 6 GB cap) cast into a pond (pitch 20, the hook lands 5..8 blocks away) and
    reel in 60 ticks later, three cast / reel cycles of 62 ticks each. A plain rod cannot bite before 100 (lure wait
    `nextInt(100, 600)`) + 20 (hook wait `nextInt(20, 80)`) ticks, so the plain group catches nothing on both servers (exact). A lure V
    rod waits `nextInt(100, 600) - 500` (<= 100 ticks) + 20..80 and bites for `nextInt(20, 40)` ticks, so a reel at +60 catches
    with about 50 % (D1): the group total (items found by `clear <bot> * 0` beyond the rod, summed in a scoreboard) is compared
    within +-10. Both servers catch only 1 or 2 items per run (a weak statistic: B8b), so the at-least-one flag is not compared (it flaked at about 13 %)."""
    S.rules(**RULES)
    floor(S, -24, -8, 24, 14)
    # vanilla `FishingHook.isOpenWaterFishing` needs a 5x5 area of water in the two layers around the hook (a one block deep strip is not open water)
    S.fill(-24, -5, 1, 24, -5, 12, "stone")
    S.fill(-24, -4, 1, 24, -1, 12, "water")
    S.cmd("scoreboard objectives add l3fish dummy", tick=0)
    S.cmd("scoreboard players set #lure l3fish 0", tick=1)
    S.cmd("scoreboard players set #plain l3fish 0", tick=1)
    for g, (rod, n) in enumerate((("fishing_rod[enchantments={lure:5,luck_of_the_sea:3}]", "L"), ("fishing_rod", "P"))):
        for k in range(10 if g == 0 else 4):
            name = f"F{n}{k}"
            bot = S.bot(name, -22.5 + 4 * k, 0, -1.5 - g * 2, pitch=20)
            give(S, bot, "hotbar.0", rod)
            S.at(3, lambda T, bot=bot: T.bot(bot).hotbar(0))
            # three cast / reel cycles of 62 ticks (reel 60 ticks after the cast): a lure V hook bites 25..85 ticks after the cast
            # for 20..40 ticks, so a reel at +60 catches with about 50 %; a plain rod cannot bite before 120 ticks (exact 0)
            t = 5 + k
            for _ in range(3):
                S.at(t, lambda T, bot=bot: T.bot(bot).use_item())
                S.at(t + 60, lambda T, bot=bot: T.bot(bot).use_item())
                t += 62
            S.cmd(f"execute store result score #t l3fish run clear {{bot:{name}}} * 0", tick=210)
            S.cmd(f"scoreboard players remove #t l3fish 1", tick=210)
            S.cmd(f"scoreboard players operation #{'lure' if g == 0 else 'plain'} l3fish += #t l3fish", tick=210)
    for key, tol, label in (("lure", 10, "L"), ("plain", 0, "P")):
        pr = S.summon("zombie", -22.5 + (0 if key == "lure" else 1), 0, 13.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
        S.cmd(f"execute store result entity {U(pr)} AbsorptionAmount float 1 run scoreboard players get #{key} l3fish", tick=215)
        S.record(pr, "AbsorptionAmount", tol=tol, mode="final")


def _bite_pond(S, rod, tag):
    S.rules(**RULES)
    floor(S, -24, -8, 24, 14)
    # vanilla `FishingHook.isOpenWaterFishing` needs a 5x5 area of water in the two layers around the hook (a one block deep strip is not open water)
    S.fill(-24, -5, 1, 24, -5, 12, "stone")
    S.fill(-24, -4, 1, 24, -1, 12, "water")
    for k in range(4):
        bot = S.bot(f"{tag}{k}", -22.5 + 6 * k, 0, -1.5, pitch=20)
        give(S, bot, "hotbar.0", rod)
        S.at(3, lambda T, bot=bot: T.bot(bot).hotbar(0))
        S.at(5, lambda T, bot=bot: T.bot(bot).use_item())


def ench03_lure_bite_rate(S):
    """ENCH-03: how often a lure V bobber bites. Four bots cast a lure V rod at tick 5 and never reel in; the bites (bobber metadata
    `DATA_BITING` turning true, as the first bot receives it for all four bobbers) of 295 ticks are counted in `check_traces`:
    vanilla waits `nextInt(100, 600) - 500` ticks (mostly none), 20..80 ticks of approach and bites for 20..40 ticks, about three
    bites per bobber. When and where is a random draw (D1), so the count is an envelope (LURE_BITES on each server)."""
    _bite_pond(S, "fishing_rod[enchantments={lure:5}]", "Fq")


def ench03_plain_bite_rate(S):
    """ENCH-03: the same four casts with a plain rod: the first bite cannot come before tick 125 (100..600 ticks of waiting, then
    20..80 of approach), so 295 ticks hold at most a few bites (envelope PLAIN_BITES on each server, and not more than the lure V group
    of `ench03_lure_bite_rate` has on the same server)."""
    _bite_pond(S, "fishing_rod", "Fr")


LURE_BITES = (3, 16)     # of 4 lure V bobbers in 295 ticks (2026-12-14 run: vanilla 7, Pumpkin 9; about 8 expected)
PLAIN_BITES = (0, 5)     # of 4 plain bobbers (2026-12-14 run: vanilla 3, Pumpkin 2)


def _bites(SD, s):
    """Bite starts the scenario's first bot saw: `set_entity_data` of a fishing bobber with `DATA_BITING` true."""
    n = 0
    for _m, name, d, _raw in SD["packets"].get(s.bots[0][0].label, []):
        if name == "set_entity_data" and isinstance(d, dict) and dict(d.get("values") or {}).get("DATA_BITING") is True:
            n += 1
    return n


def check_traces(group, V, P):
    out, seen = [], {}
    for s in group:
        if s.name not in ("ench03_lure_bite_rate", "ench03_plain_bite_rate"):
            continue
        lo, hi = LURE_BITES if "lure" in s.name else PLAIN_BITES
        v, p = _bites(V, s), _bites(P, s)
        seen[s.name] = (v, p)
        print(f"    {s.name}: bites in 295 ticks vanilla {v} / pumpkin {p} (envelope {lo}..{hi})")
        for side, n in (("vanilla", v), ("pumpkin", p)):
            if not lo <= n <= hi:
                out.append(f"{s.name}: {side} {n} bites, outside {lo}..{hi}")
    if len(seen) == 2:
        for i, side in enumerate(("vanilla", "pumpkin")):
            if seen["ench03_lure_bite_rate"][i] < seen["ench03_plain_bite_rate"][i]:
                out.append(f"ench03_lure_bite_rate: {side} lure V {seen['ench03_lure_bite_rate'][i]} bites is fewer than plain {seen['ench03_plain_bite_rate'][i]}")
    return out


def probe_b16_bucket_water_spread(S):
    """PROBE B16: a water bucket placed at tick 4 (the scoop at tick 7 does not hit the source: the water spreads), the cells around
    watched per tick: vanilla's first ring appears one tick before Pumpkin's (the `setblock` source of `probe_b16_setblock_water_spread` is exact)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ib", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "water_bucket")
    X, Y, Z = S.abs(0, -1, 3)
    S.at(3, lambda T: T.bot(bot).hotbar(0))
    S.at(4, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, 1)))
    S.at(6, lambda T: T.bot(bot).look_at(X + 0.5, Y + 1.2, Z + 0.5))
    S.at(7, lambda T: T.bot(bot).use_item())
    S.watch(bot, None, *[S.blk(x, 0, 3) for x in range(-4, 3)], *[S.blk(x, 0, 2) for x in range(-2, 2)],
            known="B16: the first spread of a bucket-placed water source is one tick later on Pumpkin than on vanilla (a `setblock` source is exact)")


def probe_b16_setblock_water_spread(S):
    """PROBE B16: a water source placed with setblock at tick 4, the cells around watched per tick (exact on both servers)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ib", 0.5, 0, 0.5, yaw=0)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~ ~3 water", tick=4)
    S.watch(bot, None, *[S.blk(x, 0, 3) for x in range(-4, 3)], *[S.blk(x, 0, 2) for x in range(-2, 2)])


def probe_b21_stand_fall(S):
    """PROBE B21: an armor stand loses its support (stone removed at tick 4): NBT position vs the position the bot sees per tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ib", 0.5, 0, -2.5, yaw=0)
    S.block(0, 0, 4, "stone")
    e = S.summon("armor_stand", 0.5, 1, 4.5, "")
    S.record(e, "Pos", "Motion", tol=1e-6)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~ ~4 air", tick=4)
    S.watch(bot, e, "pos", mode="tick", tol=1e-6)


def probe_b16_button(S):
    """PROBE B16: a bot presses a stone button at tick 4: when does it release (block tick scheduled from a player action)?"""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ib", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "stone")
    S.block(0, 0, 2, "stone_button[face=floor,facing=north,powered=false]")
    X, Y, Z = S.abs(0, 0, 2)
    S.at(4, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.2, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, 1)))
    pr = S.summon("zombie", 0.5, 0, 12.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
    for t in range(2, 40):
        S.cmd("execute store result entity %s AbsorptionAmount float 1 if block %d %d %d stone_button[powered=true]" % (U(pr), X, Y, Z), tick=t)
    S.record(pr, "AbsorptionAmount", mode="tick")
    S.watch(bot, None, S.blk(0, 0, 2))


SCENARIOS = [
    ("ench01_protection_matrix", ench01_protection_matrix, 40),
    ("ench01_respiration_aqua", ench01_respiration_aqua, 200),
    ("ench01_attribute_enchants", ench01_attribute_enchants, 30),
    ("ench05_vanishing_drops", ench05_vanishing_drops, 20),
    ("ench05_binding_curse", ench05_binding_curse, 30),
    ("ench02_melee_matrix", ench02_melee_matrix, 50),
    ("ench02_mace_smash", ench02_mace_smash, 24),
    ("ench02_looting", ench02_looting, 20),
    ("ench04_bow_crossbow_shots", ench04_bow_crossbow_shots, 60),
    ("ench04_riptide", ench04_riptide, 40),
    ("ench09_enchant_loot_chests", ench09_enchant_loot_chests, 16),
    ("probe_bow_pull_sweep", probe_bow_pull_sweep, 40),
    ("probe_soul_speed_tick", probe_soul_speed_tick, 45),
    ("itms12_tool_component", itms12_tool_component, 140),
    ("itms12_blocks_attacks_and_glider", itms12_blocks_attacks_and_glider, 60),
    ("ench01_thorns_frost_walker", ench01_thorns_frost_walker, 160),
    ("ench03_lure_distribution", ench03_lure_distribution, 220),
    ("probe_b16_snowflow", probe_b16_snowflow, 30),
    ("ench03_lure_bite_rate", ench03_lure_bite_rate, 300),
    ("ench03_plain_bite_rate", ench03_plain_bite_rate, 300),
    ("probe_b16_bucket_water_spread", probe_b16_bucket_water_spread, 30),
    ("probe_b16_setblock_water_spread", probe_b16_setblock_water_spread, 30),
    ("probe_b16_button", probe_b16_button, 40),
    ("probe_b21_stand_fall", probe_b21_stand_fall, 20),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
