"""Mount inventory menus: vanilla HorseInventoryMenu (horse, donkey/mule, llama chest) and NautilusInventoryMenu driven through
AbstractContainerMenu.clicked against Pumpkin's MountScreenHandler / NautilusInventoryScreenHandler. Same ClickOracle / `clicks` probe.

The mount is a real vanilla Horse/Donkey/Llama/Nautilus object allocated without a constructor (alive/baby/tamed come from the case,
equipment sounds dropped); vanilla's canUseSlot, isEquippableInSlot (Equippable slot + allowed_entities), createEquipmentSlotContainer,
ArmorSlot.mayPlace/mayPickup and quickMoveStack are unmodified. Pumpkin's equipment containers are a stack-backed stand-in whose accepted
items are Pumpkin's own `equipment::is_equippable_in_slot` plus the per-kind `can_use_slot` rule (read from the Pumpkin mob impls).
Case: {"menu":"mount","kind":"horse|donkey|llama|nautilus","cols":0..5,"alive","baby","tamed", setup/cursor/clicks as clicks.py}.
Not compared: stillValid (interaction distance), equip sounds, packets, opening rules (`open_custom_inventory_screen`), chest drop.
"""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402,F401
from clicks import stk  # noqa: E402

NAME = "mount_menu"
AREA = "pumpkin-inventory mount menus (HorseInventoryMenu / NautilusInventoryMenu / AbstractMountInventoryMenu)"
ORACLE = "ClickOracle"
PROBE = "clicks"

KINDS = [("horse", 0), ("horse", 0), ("donkey", 0), ("donkey", 5), ("donkey", 3), ("llama", 0), ("llama", 1), ("llama", 5), ("nautilus", 0)]
SADDLES = [stk("saddle")]
ARMOR = [stk(n) for n in ("iron_horse_armor", "diamond_horse_armor", "leather_horse_armor", "golden_horse_armor", "copper_horse_armor",
                          "white_carpet", "red_carpet", "black_carpet", "iron_nautilus_armor", "diamond_nautilus_armor",
                          "copper_nautilus_armor", "wolf_armor")]
MISC = [None, stk("dirt", 20), stk("dirt", 64), stk("apple", 3), stk("diamond_sword"), stk("iron_helmet"), stk("carved_pumpkin"),
        stk("elytra"), stk("shield"), stk("ender_pearl", 9), stk("white_carpet", 4), stk("saddle", 1, custom_name={"text": "S"}),
        stk("iron_horse_armor", 1, damage=3),
        stk("iron_helmet", 1, enchantments={"minecraft:binding_curse": 1}),
        stk("iron_horse_armor", 1, enchantments={"minecraft:binding_curse": 1})]
ITEMS = SADDLES + ARMOR + MISC


def case(kind, cols, alive, baby, tamed, setup, cursor, clicks, creative):
    return json.dumps({"menu": "mount", "kind": kind, "cols": cols, "alive": alive, "baby": baby, "tamed": tamed, "creative": creative,
                       "setup": setup, "cursor": cursor, "clicks": clicks}, separators=(",", ":"), sort_keys=True)


def corpus():
    rng = random.Random(0x40A7)
    out = []
    flags = [(a, b, t) for a in (True, False) for b in (False, True) for t in (False, True)]
    # 1. exhaustive: every kind x flag combination x item in cursor, clicked onto the saddle / armor / first chest / first player slot
    for kind, cols in KINDS:
        n = 2 + cols * 3
        for a, b, t in flags:
            for it in ITEMS:
                for slot in sorted({0, 1, 2, n - 1, n, n + 26, n + 27, n + 35}):
                    if slot < 0:
                        continue
                    for btn in (0, 1):
                        out.append(case(kind, cols, a, b, t, [], it, [[slot, btn, "PICKUP"]], False))
                    # quick move from the player inventory / hotbar and from the mount slots
                    if slot >= n:
                        out.append(case(kind, cols, a, b, t, [{"i": (slot - n + 9) if slot - n < 27 else (slot - n - 27), "s": it}] if it else [], None, [[slot, 0, "QUICK_MOVE"]], False))
                    else:
                        out.append(case(kind, cols, a, b, t, [{"m": slot, "s": it}] if it else [], None, [[slot, 0, "QUICK_MOVE"]], False))
    # 2. random sequences
    for _ in range(40000):
        kind, cols = rng.choice(KINDS)
        n = 2 + cols * 3
        total = n + 36
        a, b, t = rng.choice(flags)
        setup = []
        for _ in range(rng.randint(0, 8)):
            if rng.random() < .5:
                s = rng.choice([0, 1, rng.randrange(0, total)])
                it = rng.choice(ITEMS)
                if it is not None and s < total - 36 and s >= 2 and it.get("count", 1) > 1 and False:
                    continue
                if it is not None:
                    # the menu slot setup bypasses mayPlace but armor/saddle slots hold one item
                    setup.append({"m": s, "s": dict(it, count=1) if s < 2 else it})
            else:
                it = rng.choice(ITEMS)
                if it is not None:
                    setup.append({"i": rng.randrange(0, 36), "s": it})
        cursor = rng.choice(ITEMS) if rng.random() < .35 else None
        cl = []
        for _ in range(rng.randint(1, 6)):
            r = rng.random()
            slot = rng.choice([0, 1, rng.randrange(0, total), rng.randrange(0, total)])
            if r < .3:
                cl.append([rng.choice([slot, -999]), rng.choice([0, 1]), "PICKUP"])
            elif r < .6:
                cl.append([slot, rng.choice([0, 1]), "QUICK_MOVE"])
            elif r < .68:
                cl.append([slot, rng.choice([0, 1, 8, 40]), "SWAP"])
            elif r < .73:
                cl.append([slot, rng.choice([0, 1]), "THROW"])
            elif r < .79:
                cl.append([slot, rng.choice([0, 1]), "PICKUP_ALL"])
            elif r < .82:
                cl.append([slot, 2, "CLONE"])
            elif r < .92:
                typ = rng.choice([0, 1, 2])
                cl.append([-999, typ << 2, "QUICK_CRAFT"])
                for x in [rng.choice([0, 1, 2, rng.randrange(0, total)]) for _ in range(rng.randint(1, 4))]:
                    cl.append([x, (typ << 2) | 1, "QUICK_CRAFT"])
                cl.append([-999, (typ << 2) | 2, "QUICK_CRAFT"])
            else:
                cl.append([slot, rng.choice([0, 1]), "PICKUP"])
        if rng.random() < .1:
            cl.append([0, 0, "CLOSE"])
        out.append(case(kind, cols, a, b, t, setup, cursor, cl, rng.random() < .12))
    return out
