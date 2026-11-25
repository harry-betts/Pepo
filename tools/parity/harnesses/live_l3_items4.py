"""Live L3 item scenarios 4 (vanilla 26.3 vs Pumpkin, bot): ITMS-11d per-action durability call sites. Complements
`live_misc3.m3_durability_sites` (flint and steel, shears on a sheep, hoe, bow) with crossbow, trident, fishing rod, brush and goat horn,
for a survival bot and a creative twin. Final inventories (damage components) and the per-tick view of the first slots."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_blocks2 as B  # noqa: E402

NAME = "live_l3_items4"
AREA = "L3 per-action durability call sites: crossbow, trident, fishing rod, brush, goat horn (live, bot)"

RULES = B.RULES
give, use_on, floor = B.give, B.use_on, B.floor


def itms11d_ranged_tools(S):
    """ITMS-11d: a survival and a creative bot each (1) charge a crossbow for 30 ticks and shoot it (one durability), (2) charge and throw
    a trident (one durability, `Loyalty` none), (3) cast a fishing rod at the floor and reel it in again (hook on the ground: 2 durability),
    (4) brush suspicious sand (one durability per completed brushing stage), (5) blow a goat horn (no durability, cooldown only).
    Final inventories (damage, count) of both bots; creative must stay at damage 0."""
    S.rules(**RULES)
    floor(S)
    bots = [S.bot("Ds", 0.5, 0, 0.5, pitch=60.0), S.bot("Dc", -4.5, 0, 0.5, gamemode="creative", pitch=60.0)]
    for b, sx in zip(bots, (0, -5)):
        S.block(sx + 0, 0, 3, 'suspicious_sand{LootTable:"minecraft:archaeology/desert_pyramid",LootTableSeed:5L}')
        give(S, b, "hotbar.0", "crossbow")
        give(S, b, "hotbar.1", "trident")
        give(S, b, "hotbar.2", "fishing_rod")
        give(S, b, "hotbar.3", "brush")
        give(S, b, "hotbar.4", "goat_horn[instrument=\"minecraft:ponder_goat_horn\"]")
        give(S, b, "inventory.0", "arrow 16")
    for b, sx in zip(bots, (0, -5)):
        S.at(3, lambda T, b=b: T.bot(b).hotbar(0))
        S.at(4, lambda T, b=b: T.bot(b).use_item())
        S.at(36, lambda T, b=b: T.bot(b).release_use())
        S.at(40, lambda T, b=b: T.bot(b).use_item())        # fire the loaded crossbow
        S.at(41, lambda T, b=b: T.bot(b).release_use())
        S.at(44, lambda T, b=b: T.bot(b).hotbar(1))
        S.at(45, lambda T, b=b: T.bot(b).use_item())
        S.at(65, lambda T, b=b: T.bot(b).release_use())
        S.at(70, lambda T, b=b: T.bot(b).hotbar(2))
        S.at(71, lambda T, b=b: T.bot(b).use_item())         # cast
        S.at(85, lambda T, b=b: T.bot(b).use_item())         # reel in
        X, Y, Z = S.abs(sx, 0, 3)
        S.at(90, lambda T, b=b, X=X, Y=Y, Z=Z: (T.bot(b).hotbar(3), T.bot(b).look_at(X + 0.5, Y + 0.9, Z + 0.5)))
        S.at(91, lambda T, b=b, X=X, Y=Y, Z=Z: T.bot(b).use_item_on(X, Y, Z, 1))
        S.at(215, lambda T, b=b: T.bot(b).release_use())
        S.at(218, lambda T, b=b: T.bot(b).hotbar(4))
        S.at(219, lambda T, b=b: T.bot(b).use_item())
        S.at(225, lambda T, b=b: T.bot(b).release_use())
        S.record(b, "Inventory", mode="final")
        S.record(b, "Inventory", mode="changed")


def itms11d_elytra(S):
    """ITMS-11d: gliding with an elytra costs one durability every 20 ticks of `fall_flying` (`LivingEntity.updateFallFlying`: every 10th tick
    the counter is odd/even checked) for a survival bot, nothing for a creative bot. Each bot is lifted 40 blocks (position packet with
    `on_ground` false), starts gliding with the `start_fall_flying` player command and keeps sending glide positions for 70 ticks. Final
    inventories and the elytra slot every tick."""
    from proto import W
    S.rules(**RULES)
    floor(S)
    S.extent = (-32, -32, 32, 32)
    bots = [S.bot("Es", 0.5, 0, 0.5), S.bot("Ec", -4.5, 0, 0.5, gamemode="creative")]
    for b in bots:
        give(S, b, "armor.chest", "elytra")
    for b in bots:
        def lift(T, b=b):
            bt = T.bot(b)
            bt.move(dy=40.0, on_ground=False)
        def glide(T, b=b):
            bt = T.bot(b)
            bt.send("player_command", W().varint(bt.entity_id).varint(6).varint(0).bytes())
        S.at(4, lift)
        S.at(6, glide)
        for t in range(8, 80, 2):
            S.at(t, lambda T, b=b: T.bot(b).move(on_ground=False))
        S.record(b, "equipment", mode="final")
        S.record(b, "FallFlying", mode="changed")


def itms13d_container_items_destroyed(S):
    """ITMS-13d: a bundle and a shulker box item entity destroyed by damage (item entity health 5, `/damage` 100) drop their contents as item
    entities at the item's position (`ItemUtils.onContainerDestroyed`): per item id the number of item entities nearby every tick (the
    original container is counted too) and the first drop's `Pos` at the tick it appears (the random motion is a D1 draw)."""
    S.rules(**RULES)
    floor(S)
    w = S.bot("Wd", 0.5, 0, -4.5, gamemode="creative")
    S.watch(w, None, "pos")
    B_ = 'Item:{id:"minecraft:bundle",count:1,components:{"minecraft:bundle_contents":[{id:"minecraft:stone",count:5},{id:"minecraft:apple",count:2},{id:"minecraft:stick",count:7}]}}'
    S_ = 'Item:{id:"minecraft:shulker_box",count:1,components:{"minecraft:container":[{slot:0,item:{id:"minecraft:dirt",count:3}},{slot:5,item:{id:"minecraft:cobblestone",count:64}}]}}'
    S.summon("item", 0.5, 0.5, 3.5, B_ + ",Motion:[0.0d,0.0d,0.0d],NoGravity:1b")
    S.summon("item", 4.5, 0.5, 3.5, S_ + ",Motion:[0.0d,0.0d,0.0d],NoGravity:1b")
    S.cmd("damage @e[type=item,x={x0},y={y0},z={z0},distance=..8,nbt={Item:{id:\"minecraft:bundle\"}}] 100 minecraft:out_of_world", tick=4)
    S.cmd("damage @e[type=item,x={x0},y={y0},z={z0},distance=..8,nbt={Item:{id:\"minecraft:shulker_box\"}}] 100 minecraft:out_of_world", tick=4)
    pr = S.summon("zombie", -6.5, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label="cnt_%d" % S.idx)
    for item in ("stone", "apple", "stick", "dirt", "cobblestone", "bundle", "shulker_box"):
        pj = S.summon("zombie", -6.5, 0, -3.5 - 0.0, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"c_{item}_{S.idx}")
        for t in range(2, 12):
            S.cmd("execute store result entity %s AbsorptionAmount float 1 if entity @e[type=item,x={x0},y={y0},z={z0},distance=..10,nbt={Item:{id:\"minecraft:%s\"}}]" % (L.hyphen(pj.uuid), item), tick=t)
        S.record(pj, "AbsorptionAmount", window=(3, 11))
    for item in ("stone", "dirt"):
        h = S.select("@e[type=item,x={x0},y={y0},z={z0},distance=..10,nbt={Item:{id:\"minecraft:%s\"}},limit=1]" % item, "d_%s_%d" % (item, S.idx))
        S.record(h, "Pos", window=(5, 5), tol=0.5)


SCENARIOS = [
    ("itms13d_container_items_destroyed", itms13d_container_items_destroyed, 14),
    ("itms11d_elytra", itms11d_elytra, 90),
    ("itms11d_ranged_tools", itms11d_ranged_tools, 240),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
