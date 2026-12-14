"""Live L3 row scenarios, entity / villager / orb family (vanilla 26.3 server vs Pumpkin): ENTITY-06f, ENTITY-09, ITEM-16c, ITEM-16d,
ITEM-16e, ITEM-16f, MOVE-13. Written code-only (2026-12-07, never run): expect harness tuning on the first run. Random outcomes are envelopes."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_scn_blocks as B  # noqa: E402

NAME = "live_l3_scn_entity"
AREA = "L3 row scenarios: despawn rules, villager schedule/gossip/trades/restock, experience orb splitting (live)"

give, U, floor, cmd_at, env, has, store_probe, quiet, RULES = B.give, B.U, B.floor, B.cmd_at, B.env, B.has, B.store_probe, B.quiet, B.RULES
STILL = "NoAI:1b,PersistenceRequired:1b,Silent:1b"


def villager(S, x, z, prof, level=1, extra="", y=0):
    return S.summon("villager", x, y, z, 'PersistenceRequired:1b,Silent:1b,VillagerData:{profession:"minecraft:%s",level:%d,type:"minecraft:plains"}%s'
                    % (prof, level, "," + extra if extra else ""))


def summon_riding(S, kind, nbt, vehicle, x, y, z, vehicle_nbt, tick=0):
    """A `kind` with a fixed UUID spawned as the passenger of a new `vehicle` (handle of the passenger)."""
    ints = [0x5000 + S.idx, S.n, 0x1234, 0x5678]
    S.n += 1
    h = L.Handle(f"{kind}{S.n - 1}_{S.idx}", "".join(f"{i & 0xffffffff:08x}" for i in ints), "entity", kind)
    rider = '{id:"minecraft:%s",UUID:[I;%s]%s}' % (kind, ",".join(map(str, ints)), "," + nbt if nbt else "")
    S.summon(vehicle, x, y, z, f"{vehicle_nbt},Passengers:[{rider}]", tick=tick)
    return h


def entity06f_despawn_rules(S):
    """ENTITY-06f: which mobs despawn: more than 128 blocks away at once (plain zombie and a zombie carrying a chicken yes;
    persistent, riding a chicken, villager, animal, bucket fish no); within 32 blocks never; between 32 and 128 only after 600
    idle ticks and then at random (24 penned zombies at 44 blocks: all left at tick 500, 7..23 left at tick 900)."""
    S.rules(**quiet(time=18000))
    floor(S, -12, -4, 12, 8)
    S.extent = (-16, -16, 16, 160)
    S.bot("Ea", 0.5, 0, 0.5, gamemode="creative")
    S.fill(-12, -1, 136, 12, -1, 144, "stone")
    # `Mob.requiresCustomPersistence` = isPassenger || isLeashed: the zombie RIDING a chicken stays (a zombie that only carries a
    # passenger despawns); a zombie carrying a chicken is the second "plain" case. Pumpkin has no leads yet: no leashed case.
    far = {"plain": ("zombie", ""), "persist": ("zombie", "PersistenceRequired:1b"), "villager": ("villager", ""), "cow": ("cow", ""),
           "rider": ("zombie", ""), "fish": ("cod", "FromBucket:1b"), "carrier": ("zombie", 'Passengers:[{id:"minecraft:chicken",NoAI:1b}]')}
    for i, (key, (kind, extra)) in enumerate(far.items()):
        nbt = "NoAI:1b,Silent:1b" + ("," + extra if extra else "")
        if key == "rider":     # spawned already riding: a far mob is checked on its first tick
            h = summon_riding(S, kind, nbt, "chicken", -9.5 + 3 * i, 0, 140.5, "NoAI:1b,Silent:1b", tick=4)
        else:
            h = S.summon(kind, -9.5 + 3 * i, 0, 140.5, nbt, tick=4)
        has(S, 40, f"if entity {U(h)}", must=key not in ("plain", "carrier"))   # the plain far zombies despawn
    S.fill(-12, -1, 40, 12, -1, 48, "stone")
    S.fill(-12, 0, 43, 12, 2, 45, "glass")
    for i in range(12):
        S.fill(-11 + 2 * i, 0, 44, -11 + 2 * i, 1, 44, "air")
    near = [S.summon("zombie", -5.5 + i, 0, 6.5, "Silent:1b", tick=4) for i in range(0, 12, 3)]
    for i in range(24):
        S.summon("zombie", -10.5 + 2 * (i % 12), 0, 44.5, 'Silent:1b,Tags:["mid"],attributes:[{id:"minecraft:movement_speed",base:0.0d}]', tick=4)
    sel = "execute positioned ~ ~ ~44 if entity @e[tag=mid,distance=..16]"
    env(S, 500, sel, 24, 24, "m0")
    env(S, 900, sel, 7, 23, "m1")
    for h in near:
        has(S, 900, f"if entity {U(h)}")


def entity09_schedule_sleep_work(S):
    """ENTITY-09: schedule: a villager with a bed and a lectern claims both by day, sleeps in the bed after night falls and gets up in
    the morning (profession kept, memories `home` and `job_site`)."""
    S.rules(**quiet(time=3000))
    floor(S)
    S.bot("Eb", 0.5, 0, -6.5, gamemode="spectator")
    S.fill(-5, 0, 2, 5, 2, 8, "glass")
    S.fill(-4, 0, 3, 4, 2, 7, "air")
    S.block(-4, 0, 5, "white_bed[part=head,facing=west]")
    S.block(-3, 0, 5, "white_bed[part=foot,facing=west]")
    S.block(4, 0, 5, "lectern")
    v = villager(S, 0.5, 5.5, "none")
    has(S, 300, f'if data entity {U(v)} {{VillagerData:{{profession:"minecraft:librarian"}}}}')
    has(S, 300, f'if data entity {U(v)} Brain.memories."minecraft:home"')
    has(S, 300, f'if data entity {U(v)} Brain.memories."minecraft:job_site"')
    S.cmd("time set 13000", tick=310)
    has(S, 760, f"if data entity {U(v)} sleeping_pos")
    S.cmd("time set 1000", tick=770)
    has(S, 900, f"unless data entity {U(v)} sleeping_pos")


def entity09_gossip(S):
    """ENTITY-09: gossip: hitting a villager records `minor_negative` about the player, killing one records `major_negative` in a
    witness; a villager shut in with the hurt one hears of it (gossip transfer during the day, envelope: at least one entry)."""
    S.rules(**quiet(time=9500))
    floor(S)
    bot = S.bot("Ec", 0.5, 0, 0.5, yaw=0)
    S.fill(-3, 0, 2, 3, 2, 6, "glass")
    S.fill(-2, 0, 2, 2, 2, 5, "air")
    a = villager(S, -0.5, 3.0, "nitwit")
    b = villager(S, 1.5, 4.5, "nitwit")
    # the victim needs its brain: `Villager.tellWitnessesThatIWasMurdered` reads its NEAREST_VISIBLE_LIVING_ENTITIES memory (sensed
    # every 20 ticks), so it is killed only at tick 40
    victim = villager(S, 7.5, 3.5, "nitwit")
    witness = villager(S, 9.5, 3.5, "nitwit")
    S.at(5, lambda T: (T.bot(bot).look_at_entity(T.eid(a)), T.bot(bot).attack(T.eid(a))))
    cmd_at(S, 8, "fill ~-3 ~ ~1 ~3 ~2 ~1 glass")             # shut the box once the hit landed
    cmd_at(S, 40, "damage %s 1000 minecraft:player_attack by %s" % (U(victim), "{bot:Ec}"))
    has(S, 10, f'if data entity {U(a)} Gossips[{{Type:"minor_negative"}}]')
    env(S, 10, f'data get entity {U(a)} Gossips[{{Type:"minor_negative"}}].Value', 20, 25, "g")
    has(S, 44, f'if data entity {U(witness)} Gossips[{{Type:"major_negative"}}]')
    has(S, 1400, f"if data entity {U(b)} Gossips[0]")


def item16c_trade_draw(S):
    """ITEM-16c: 24 fresh farmers: each gets exactly two of the five level-1 trades, never the same trade twice, and every trade of
    the set shows up in a plausible share (expected 9.6 of 24, envelope 2..18)."""
    S.rules(**quiet())   # not peaceful: the probes are zombies
    floor(S)
    bot = S.bot("Ed", 0.5, 0, -2.5, gamemode="creative")
    vs = []
    for i in range(24):
        v = villager(S, -5.5 + (i % 12), 1.5 + (i // 12), "farmer", extra="NoAI:1b,Xp:1")
        vs.append(v)
        S.at(4 + 3 * i, lambda T, v=v, i=i: (T.bot(bot).move(x=S.ox - 5.5 + (i % 12), y=L.Y0, z=S.oz - 1.5), T.bot(bot).look_at_entity(T.eid(v)),
                                             T.bot(bot).interact(T.eid(v))))
        S.at(5 + 3 * i, lambda T: T.bot(bot).close_container())
    for v in vs:
        has(S, 82, f"if data entity {U(v)} Offers.Recipes[1]")
        has(S, 82, f"unless data entity {U(v)} Offers.Recipes[2]")
    S.cmd("scoreboard objectives add e16 dummy", tick=0)
    trades = [("buy", "wheat"), ("buy", "potato"), ("buy", "carrot"), ("buy", "beetroot"), ("sell", "bread")]
    for k, (side, item) in enumerate(trades):
        S.cmd(f"scoreboard players set #t{k} e16 0", tick=83)
        for v in vs:
            S.cmd(f'execute if data entity {U(v)} Offers.Recipes[{{{side}:{{id:"minecraft:{item}"}}}}] run scoreboard players add #t{k} e16 1', tick=84)
        env(S, 86, f"scoreboard players get #t{k} e16", 2, 18, f"t{k}")


def item16d_trade_modifiers(S):
    """ITEM-16d: generated items carry their modifier: leatherworker armour is dyed, librarians offer enchanted books with stored
    enchantments, a fletcher master sells tipped arrows with a potion, an expert farmer suspicious stew with effects and a
    journeyman cartographer an exploration map. Several villagers each so that every random trade is drawn."""
    S.rules(**quiet())   # not peaceful: the probes are zombies
    floor(S)
    bot = S.bot("Ee", 0.5, 0, -2.5, gamemode="creative")
    wanted = (("leatherworker", 1, "minecraft:dyed_color"), ("librarian", 1, "minecraft:stored_enchantments"),
              ("fletcher", 5, "minecraft:potion_contents"), ("farmer", 4, "minecraft:suspicious_stew_effects"),
              ("cartographer", 2, "minecraft:map_id"))
    S.cmd("scoreboard objectives add e16m dummy", tick=0)
    tick = 4
    for k, (prof, level, comp) in enumerate(wanted):
        S.cmd(f"scoreboard players set #m{k} e16m 0", tick=1)
        vs = []
        for i in range(6):
            x, z = -9.5 + 4 * k, 1.5 + i
            v = villager(S, x, z, prof, level, "NoAI:1b,Xp:300")
            vs.append(v)
            S.at(tick, lambda T, v=v, x=x, z=z: (T.bot(bot).move(x=S.ox + x, y=L.Y0 + 1, z=S.oz + z - 2, on_ground=False),
                                                  T.bot(bot).look_at_entity(T.eid(v)), T.bot(bot).interact(T.eid(v))))
            S.at(tick + 2, lambda T: T.bot(bot).close_container())
            tick += 4
        for v in vs:
            S.cmd(f'execute if data entity {U(v)} Offers.Recipes[].sell.components."{comp}" run scoreboard players add #m{k} e16m 1', tick=130)
        env(S, 132, f"scoreboard players get #m{k} e16m", 1, 6, f"m{k}")


def item16e_restock(S):
    """ITEM-16e: a farmer whose offer is sold out walks to its composter during work hours and restocks (`uses` back to 0, restock
    count and time stored); a jobless-time copy (night) does not."""
    S.rules(**quiet(time=2500))
    floor(S)
    S.bot("Ef", 0.5, 0, -6.5, gamemode="spectator")
    offer = ('Offers:{Recipes:[{buy:{id:"minecraft:wheat",count:20},sell:{id:"minecraft:emerald",count:1},uses:16,maxUses:16,xp:2,'
             'priceMultiplier:0.05f}]},Xp:10')
    S.fill(-4, 0, 2, 4, 2, 6, "glass")
    S.fill(-3, 0, 3, 3, 2, 5, "air")
    S.block(3, 0, 4, "composter")
    v = villager(S, -2.5, 4.5, "farmer", extra=offer)
    env(S, 10, f"data get entity {U(v)} Offers.Recipes[0].uses", 16, 16, "u0")
    env(S, 1200, f"data get entity {U(v)} Offers.Recipes[0].uses", 0, 0, "u1")
    env(S, 1202, f"data get entity {U(v)} RestocksToday", 1, 2, "r")
    has(S, 1204, f"if data entity {U(v)} LastRestock")


def item16f_level_up_timing(S):
    """ITEM-16f: the career level rises inside the trade that reaches the xp threshold (vanilla 26.3 `Villager.rewardTradeXp`
    calls `increaseMerchantCareer` and adds Regeneration at once). A level 1 farmer with one custom offer (xp 6, threshold 10)
    and a bot that pays one emerald per trade: the first trade leaves level 1 and one offer, the second one gives level 2, two
    new offers and Regeneration (200 ticks) in the same tick with the merchant menu still open, and a third trade through the
    open menu still works. Compared every tick: villager Xp, VillagerData and active effects from the save data, the villager's
    level and effects as the bot sees them (metadata and effect packets), the bot's inventory."""
    from proto import W
    S.rules(**quiet())   # not peaceful: the probes are zombies
    floor(S)
    bot = S.bot("Eg", 0.5, 0, 0.5)
    v = villager(S, 0.5, 2.5, "farmer", 1, 'NoAI:1b,Xp:0,Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},'
                 'maxUses:12,uses:0,xp:6,rewardExp:0b,priceMultiplier:0.05f,demand:0,specialPrice:0}]}')
    S.at(3, lambda T: (T.bot(bot).look_at_entity(T.eid(v)), T.bot(bot).interact(T.eid(v))))
    for t in (6, 12, 18):
        give(S, bot, "hotbar.0", "emerald 1", tick=t - 1)     # one emerald per trade: the shift-click cannot trade twice
        S.at(t, lambda T: T.bot(bot).send("select_trade", W().varint(0).bytes()))
        S.at(t + 2, lambda T: T.bot(bot).container_click(2, 0, 1))
    S.at(24, lambda T: T.bot(bot).close_container())
    has(S, 10, f"unless data entity {U(v)} Offers.Recipes[1]")
    has(S, 16, f"if data entity {U(v)} Offers.Recipes[2]")
    has(S, 16, f"unless data entity {U(v)} Offers.Recipes[3]")
    has(S, 26, f"if data entity {U(v)} Offers.Recipes[{{uses:3}}]")
    S.record(v, "Xp", "VillagerData", "active_effects", tol=0.0)
    S.record(bot, "Inventory", tol=0.0)
    S.watch(bot, v, "meta.DATA_VILLAGER_DATA", "effects", "present")


def move13_orb_split_sizes(S):
    """MOVE-13: split sizes of awarded experience: a blaze (10 = 7+3), a ravager (20 = 17+3), a wither (50 = 37+7+3+3) killed by a
    player, and the 100 point cap of a player death (73+17+7+3); counted per orb value, far from any player pickup. A new orb
    flies off at up to 0.2 blocks/tick and keeps most of it while airborne (it lands up to ~5 blocks away): the four sites are
    16 blocks apart and counted within 7 blocks, on a floor reaching at least 7 blocks past every site."""
    S.rules(**quiet(immediate_respawn=True))
    floor(S, -31, -8, 31, 32)
    S.bot("Eg", 0.5, 0, -6.5)
    S.bot("Eh", 14.5, 0, 24.5)
    mobs = (("blaze", (-14, 8), {7: 1, 3: 1}), ("ravager", (14, 8), {17: 1, 3: 1}), ("wither", (-14, 24), {37: 1, 7: 1, 3: 2}))
    for kind, (x, z), _ in mobs:
        h = S.summon(kind, x + 0.5, 0, z + 0.5, "NoAI:1b,Silent:1b,PersistenceRequired:1b")
        S.cmd(f"damage {U(h)} 10000 minecraft:player_attack by {{bot:Eg}}", tick=6)
    S.cmd("xp set {bot:Eh} 30 levels", tick=3)
    S.cmd("damage {bot:Eh} 10000 minecraft:generic", tick=6)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Eh} ~28 ~ ~-6", tick=9)   # the respawned victim stays away from the orbs
    for kind, (x, z), values in mobs + (("death", (14, 24), {73: 1, 17: 1, 7: 1, 3: 1}),):
        for value, n in values.items():
            env(S, 40, f"execute positioned ~{x + 0.5} ~ ~{z + 0.5} if entity @e[type=experience_orb,distance=..7,nbt={{Value:{value}s}}]", 1, n,
                f"{kind[0]}{value}")


SCENARIOS = [
    ("entity06f_despawn_rules", entity06f_despawn_rules, 905),
    ("entity09_schedule_sleep_work", entity09_schedule_sleep_work, 905),
    ("entity09_gossip", entity09_gossip, 1405),
    ("item16c_trade_draw", item16c_trade_draw, 90),
    ("item16d_trade_modifiers", item16d_trade_modifiers, 136),
    ("item16e_restock", item16e_restock, 1208),
    ("item16f_level_up_timing", item16f_level_up_timing, 30),
    ("move13_orb_split_sizes", move13_orb_split_sizes, 44),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
