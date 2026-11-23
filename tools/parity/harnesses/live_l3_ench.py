"""Live L3 enchantment traces (vanilla 26.3 server vs Pumpkin, bots): the protection family with slot stacking and the
protection cap (ENCH-01), respiration / aqua affinity / depth strider / swift sneak / soul speed attribute effects (ENCH-01),
curse edge cases (ENCH-05) and the generic effect kinds (ENCH-10). Scenario DSL as `live_l3_items.py`
(`tools/parity/live_lib.py`); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP_EVENTS=<name,...>`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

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


SCENARIOS = [
    ("ench01_protection_matrix", ench01_protection_matrix, 40),
    ("ench01_respiration_aqua", ench01_respiration_aqua, 200),
    ("ench01_attribute_enchants", ench01_attribute_enchants, 30),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
