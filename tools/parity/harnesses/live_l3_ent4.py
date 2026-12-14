"""Live L3 entity traces, round 6 (vanilla 26.3 server vs Pumpkin, bots): mob loot with looting (statistical).
Machinery and conventions as `live_l3_ent3.py`; markers cite DEVIATIONS.md ids."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import probe, U, bn, W  # noqa: E402

NAME = "live_l3_ent4"
AREA = "L3 entity traces round 6: mob loot with and without looting (statistical sums)"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:0b"
LOOT = (("cow", ("beef", "leather")), ("pig", ("porkchop",)), ("sheep", ("mutton",)), ("chicken", ("chicken", "feather")),
        ("skeleton", ("bone", "arrow")), ("zombie", ("rotten_flesh",)), ("creeper", ("gunpowder",)),
        ("spider", ("string", "spider_eye")), ("blaze", ("blaze_rod",)), ("witch", ("glowstone_dust", "sugar", "stick")))
N = 40


def mob29e_loot_sums(S):
    """MOB-29e: mob loot with looting (statistical). 40 mobs of each of cow, pig, sheep, chicken, skeleton, zombie, creeper, spider,
    blaze and witch stand 3 blocks apart in two groups (a bot with a Looting III sword kills the first, one with a plain sword the
    second; `/damage ... by` the bot, so the killer's weapon decides) and the summed item counts per item id are stored in probe
    markers with a scoreboard (`execute as <items> run scoreboard players operation`). Tolerance of the sums: 4 sigma of the
    difference of two independent sums of N drops. One drop has a variance of at most 1.6 (a uniform 1..3 base count, 0.67, plus
    the rounded uniform 0..3 looting bonus, 0.92), so sigma = sqrt(2 * N * 1.6) = 11.3 and the tolerance is 45; with and without
    looting the means differ by 1.5 * N = 60. The earlier 0.25 * N + 6 = 16 was 1.4 sigma for the looted drops: the pork sum
    differed by 18 in one pair of runs."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-40, -40, 40, 40)
    S.fill(-38, -1, -38, 38, -1, 38, "stone")
    obj = f"l{S.idx}"
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
    killer = {1: S.bot("Lk", 0.5, 0, 0.5, yaw=0), 0: S.bot("Lp", 2.5, 0, 0.5, yaw=0)}
    S.cmd("item replace entity {bot:%s} weapon.mainhand with diamond_sword[enchantments={looting:3}]" % bn(S, killer[1]), tick=1)
    S.cmd("item replace entity {bot:%s} weapon.mainhand with diamond_sword" % bn(S, killer[0]), tick=1)
    k = 0
    for ti, (ty, items) in enumerate(LOOT):
        for lvl in (1, 0):
            for i in range(N):
                x = -33 + ti * 6.5 + (i % 2) * 3.0
                z = (-30 if lvl else 6) + (i // 2) * 1.5
                h = S.summon(ty, x, 0, z, NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}', label=f"ll_{ty}_{lvl}_{i}_{S.idx}")
                S.cmd(f"damage {U(h)} 1000 minecraft:player_attack by {{bot:{bn(S, killer[lvl])}}}", tick=4)
    sel = "@e[type=item,x={x0},y={y0},z={z0},dx=%d,dy=3,dz=%d%s]"
    for ti, (ty, items) in enumerate(LOOT):
        for lvl in (1, 0):
            for it in items:
                x0 = -33 + ti * 6.5 - 1
                z0 = (-30 if lvl else 6) - 1
                s = ("@e[type=item,x={x0},y={y0},z={z0},dx=0,dy=0,dz=0]")
                # relative selection box: use positioned
                box = "@e[type=item,dx=%d,dy=4,dz=%d,nbt={Item:{id:\"minecraft:%s\"}}]" % (6, 30, it)
                pre = "execute positioned {x0} {y0} {z0} positioned ~%.1f ~-1 ~%.1f run " % (x0, z0)
                S.cmd(pre + "execute as %s store result score @s %s run data get entity @s Item.count" % (box, obj), tick=15)
                S.cmd(pre + "execute as %s run scoreboard players operation #s_%s_%d_%s %s += @s %s" % (box, ty, lvl, it, obj, obj), tick=16)
                p = probe(S, k, x=-6.5, z=36.5)
                k += 1
                S.cmd("execute store result entity %s AbsorptionAmount float 1 run scoreboard players get #s_%s_%d_%s %s" % (U(p), ty, lvl, it, obj), tick=17)
                S.record(p, "AbsorptionAmount", mode="final", tol=4.0 * (2 * N * 1.6) ** 0.5, reason="statistical sum of drops (looting adds 0..3 per kill)")


def _types():
    import os
    d = str(Path(__file__).resolve().parents[3] / "assets/datapack/data/minecraft/damage_type")
    return sorted(f[:-5] for f in os.listdir(d) if f[:-5] not in ("generic_kill", "out_of_world", "outside_border"))


def _cmb16(diff):
    def f(S):
        S.rules(difficulty=diff, **NIGHT)
        S.extent = (-16, -16, 16, 16)
        S.fill(-12, -1, -12, 12, -1, 12, "stone")
        bot = S.bot("Dm", 0.5, 0, 0.5, yaw=0)
        z = S.summon("zombie", 4.5, 0, 4.5, NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}')
        n = bn(S, bot)
        for i, t in enumerate(_types()):
            S.cmd(f"damage {{bot:{n}}} 6 minecraft:{t} by {U(z)}", tick=4 + 12 * i)
            S.cmd(f"effect give {{bot:{n}}} instant_health 1 3 true", tick=10 + 12 * i)
            S.cmd(f"effect clear {{bot:{n}}}", tick=12 + 12 * i)
            S.cmd(f"clear {{bot:{n}}}", tick=12 + 12 * i)
        S.record(bot, "Health", "Fire", tol=1e-4)
        S.watch(bot, None, "health", events=("damage_event",), event_self=True)
    f.__doc__ = ("CMB-16: difficulty scaling of damage, %s. Every damage type of the data pack except generic_kill, out_of_world and outside_border "
                 "hits a survival bot for 6 points with a zombie as the attacker (`/damage ... by`), 12 ticks apart, the bot is healed in between: Health, Fire "
                 "every tick and the damage_event packets (scaling `when_caused_by_living_non_player` and `always`: easy min(x/2+1, x), hard x*1.5)." % diff)
    return f


cmb16_difficulty_easy = _cmb16("easy")
cmb16_difficulty_normal = _cmb16("normal")
cmb16_difficulty_hard = _cmb16("hard")


def cmb04_riptide(S):
    """CMB-04: riptide launch. A bot standing in water with a riptide II trident uses it and releases after 15 ticks: the trident loses one durability,
    the riptide sound plays, the spin attack state (flag, SPIN_ATTACK pose) and the hit on a NoAI zombie 2 blocks ahead follow. The player's own
    movement is client driven (D2: vanilla's server moves the bot, the headless bot sends no positions) so the bot's position, motion and the hit
    on the zombie are compared under D2; the item (durability), sounds and the pose/flags the bot itself is sent are compared exactly. A second bot
    on dry land with the same trident does nothing (no launch, no damage)."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-16, -16, 16, 16)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    S.fill(-1, 0, -1, 1, 0, 1, "water")
    a = S.bot("Rw", 0.5, 0, 0.5, yaw=0)
    b = S.bot("Rd", 8.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 2.5, NOAI + ",NoGravity:1b,Health:100f,Rotation:[180f,0f]", tick=1)
    for bot in (a, b):
        S.cmd("item replace entity {bot:%s} hotbar.0 with trident[enchantments={riptide:2}]" % bn(S, bot), tick=1)
        S.at(3, lambda T, bot=bot: T.bot(bot).hotbar(0))
        S.at(5, lambda T, bot=bot: T.bot(bot).use_item())
        S.at(20, lambda T, bot=bot: T.bot(bot).release_use())
    D2 = "D2: client-authoritative movement: the vanilla server moves the bot itself and hits through the spin, Pumpkin's player movement is client driven"
    S.record(a, "Pos", "Motion", tol=1e-3, known=D2)
    S.record(z, "Health", "Pos", "Motion", tol=1e-3, known=D2)
    S.record(a, "Inventory", "equipment", mode="final", known=D2)   # the spin hit costs the second point of durability on vanilla
    S.record(b, "Pos", "Inventory", tol=1e-3)
    S.watch(a, None, "meta.DATA_POSE", "meta.DATA_LIVING_ENTITY_FLAGS", "health", known=D2, events=("sound",), event_ignore=("pitch", "seed", "pos"))
    S.watch(b, None, "meta.DATA_POSE", "meta.DATA_LIVING_ENTITY_FLAGS", "health", events=("sound",), event_ignore=("pitch", "seed", "pos"),
            event_known=[("attack.strong", D2), ("block.stone.step", D2)])   # sounds of the other bot's spin hit and steps


def effx01_death_triggers_statistical(S):
    """EFFX-01: infested / oozing / weaving triggers (statistical). 50 NoAI pigs with Weaving are killed (cobwebs appear around each corpse: the
    cobweb count of the region is stored with `execute store result ... run fill ... replace cobweb`, which also removes them), 50 with Oozing
    (slimes spawn: their count), and 50 with Infested are hurt five times 12 ticks apart (each hurt has a 10 percent chance to spawn a silverfish:
    the silverfish count). Counts are stored in probe markers; tolerance about 4 sigma of the difference of two draws."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-40, -40, 40, 40)
    S.fill(-38, -1, -38, 38, -1, 38, "stone")
    S.fill(-38, 0, -38, 38, 3, -37, "stone")
    for gi, eff in enumerate(("weaving", "oozing", "infested")):
        for i in range(50):
            x = -34 + (i % 10) * 7.0
            z = -30 + gi * 20 + (i // 10) * 4.0
            h = S.summon("pig", x, 0, z, NOAI + ",Health:200f,attributes:[{id:\"minecraft:max_health\",base:200d}]", label=f"ef_{eff}_{i}_{S.idx}")
            S.cmd(f"effect give {U(h)} {eff} 1000 0 true", tick=2)
            if eff == "infested":
                for t in range(5):
                    S.cmd(f"damage {U(h)} 1 minecraft:generic", tick=4 + 12 * t)
            else:
                S.cmd(f"kill {U(h)}", tick=4)
    pw, po, pi_ = probe(S, 0, x=-6.5, z=-36.5), probe(S, 1, x=-6.5, z=-36.5), probe(S, 2, x=-6.5, z=-36.5)
    pre = "execute positioned {x0} {y0} {z0} run "
    S.cmd(pre + "execute store result entity %s AbsorptionAmount float 1 run fill ~-38 ~ ~-38 ~38 ~3 ~-8 air replace cobweb" % U(pw), tick=30)
    S.cmd(pre + "execute store result entity %s AbsorptionAmount float 1 if entity @e[type=slime,dx=76,dy=4,dz=70,x={x0},y={y0},z={z0}]" % U(po), tick=30)
    S.cmd(pre + "execute store result entity %s AbsorptionAmount float 1 if entity @e[type=silverfish,x={x0},y={y0},z={z0},distance=..90]" % U(pi_), tick=68)
    S.record(pw, "AbsorptionAmount", mode="final", tol=40.0, reason="cobweb counts of 50 random weaving bursts (about 3 per death, sigma ~ 8)")
    S.record(po, "AbsorptionAmount", mode="final", tol=12.0, reason="slime counts of 50 oozing deaths (2..4 each)")
    S.record(pi_, "AbsorptionAmount", mode="final", tol=12.0, reason="silverfish of 250 infested hurts at 10 percent")


FLOORS13 = ("stone", "ice", "packed_ice", "blue_ice", "soul_sand", "honey_block", "slime_block", "sand", "mud", "snow_block", "netherrack",
            "magma_block", "cobweb")


def move12a_item_floors(S):
    """MOVE-12a: item drag and ground friction per floor type (13 floors). On each of stone, ice, packed ice, blue ice, soul sand, honey block,
    slime block, sand, mud, snow block, netherrack and magma block a row of 20 blocks lies under an item (dropped from 0.3 above, Motion 0.4
    along +x), and one lane has a 8 block cobweb corridor the item slides through (cobweb drift). A second item per lane is dropped from 3
    blocks onto the floor with no horizontal motion (bounce on slime). Pos of both items every tick for 22 ticks (the resting phase of an item
    depends on its entity id (B64), so only positions are compared)."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 40, 40)
    S.fill(-6, -1, -6, 30, -1, 40, "stone")
    obs = S.bot("Fl", -4.5, 0, -4.5, yaw=0)
    del obs
    for i, fl in enumerate(FLOORS13):
        z = i * 2.0
        zi = int(z)
        if fl == "cobweb":
            S.fill(-1, 0, zi, 20, 0, zi, "air")
            S.fill(4, 0, zi, 12, 1, zi, "cobweb")
        else:
            S.fill(-1, -1, zi, 20, -1, zi, fl)
        for k, (x, y, mx) in enumerate(((0.5, 0.3, 0.4), (16.5, 3.0, 0.0))):
            h = S.summon("item", x, y, z + 0.5, 'Item:{id:"minecraft:stone",count:1},Motion:[%sd,0.0d,0.0d],PickupDelay:32767s' % mx, label=f"fl_{fl}_{k}_{S.idx}")
            S.record(h, "Pos", tol=1e-9)


def move07_climbables_more(S):
    """MOVE-07: climbing and clinging beyond ladders/vines/scaffolding: NoAI pigs fall (from 6 blocks above) into 8 high columns of twisting
    vines, weeping vines, cave vines (berries and plain), glow lichen is not climbable (control: stone wall with lichen), powder snow
    (sinks, freezes) and a honey block wall (the pig falls past its side: slide-down speed and the reset fall distance). Pos, Motion, OnGround,
    fall_distance every tick. Sneaking on scaffolding is the player's own movement (D2: client-authoritative, not run server side)."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -6, 12, -1, 12, "stone")
    cols = [("twisting_vines", "twisting_vines[age=25]"), ("weeping_vines", "weeping_vines[age=25]"), ("cave_vines", "cave_vines[age=25,berries=false]"),
            ("cave_vines", "cave_vines[age=25,berries=true]"), ("honey_block", "honey_block"), ("powder_snow", "powder_snow"), ("glow_lichen", "glow_lichen[north=true]")]
    for i, (name, st) in enumerate(cols):
        x = -9 + i * 3
        if name == "honey_block":
            S.fill(x, 0, 3, x, 7, 3, "honey_block")
            h = S.summon("pig", x + 1.0, 8.0, 3.5, NOAI + ",Rotation:[0f,0f]")
        elif name == "powder_snow":
            S.fill(x, 0, 3, x, 3, 3, "powder_snow")
            h = S.summon("pig", x + 0.5, 6.0, 3.5, NOAI)
        elif name == "glow_lichen":
            S.fill(x, 0, 4, x, 7, 4, "stone")
            S.fill(x, 0, 3, x, 7, 3, st)
            h = S.summon("pig", x + 0.5, 8.0, 3.5, NOAI)
        else:
            S.fill(x, 0, 3, x, 7, 3, st)
            h = S.summon("pig", x + 0.5, 8.0, 3.5, NOAI)
        S.record(h, "Pos", "Motion", "OnGround", "fall_distance", "Health", tol=1e-4)


def entity04_attribute_matrix(S):
    """ENTITY-04: attributes and modifier application during behaviour. NoAI zombies get modifiers (all three operations, stacked and removed) on
    armor, armor_toughness, knockback_resistance, max_health, scale and gravity, then take `/damage 10 mob_attack by` another zombie: the final
    Health (armor and toughness reduction), the knockback Motion (knockback resistance), the max_health clamp (Health above the new maximum),
    the entity dimensions after `scale`, and the fall speed with a gravity modifier (a pig dropped from 6 blocks). Health, Motion, Pos and the saved
    `attributes` list every tick. The pigs need AI to fall (a NoAI mob does not move), so each lands in a 1x1 pit with walls 2 high: on open
    floor a random stroll (1 in 120 per tick, D1) moved the landed pig in some vanilla runs (from tick 22 in one, 34 in another)."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-16, -1, -8, 16, -1, 16, "stone")
    src = S.summon("zombie", -14.5, 0, -6.5, NOAI + ",NoGravity:1b")
    setups = [
        ("armor_add", ["attribute {t} minecraft:armor modifier add parity:a 10 add_value"]),
        ("armor_toughness", ["attribute {t} minecraft:armor modifier add parity:a 10 add_value", "attribute {t} minecraft:armor_toughness modifier add parity:b 8 add_value"]),
        ("armor_mult_base", ["attribute {t} minecraft:armor base set 4", "attribute {t} minecraft:armor modifier add parity:a 0.5 add_multiplied_base"]),
        ("armor_mult_total", ["attribute {t} minecraft:armor base set 4", "attribute {t} minecraft:armor modifier add parity:a 0.5 add_multiplied_total", "attribute {t} minecraft:armor modifier add parity:b 1 add_value"]),
        ("knockback_res", ["attribute {t} minecraft:knockback_resistance modifier add parity:a 1 add_value"]),
        ("knockback_half", ["attribute {t} minecraft:knockback_resistance base set 0.5"]),
        ("max_health_up", ["attribute {t} minecraft:max_health modifier add parity:a 20 add_value"]),
        ("max_health_down", ["attribute {t} minecraft:max_health modifier add parity:a -12 add_value"]),
        ("modifier_removed", ["attribute {t} minecraft:armor modifier add parity:a 10 add_value", "attribute {t} minecraft:armor modifier remove parity:a"]),
        ("scale_2", ["attribute {t} minecraft:scale base set 2"]),
        ("scale_half", ["attribute {t} minecraft:scale base set 0.5"]),
    ]
    for i, (name, cmds) in enumerate(setups):
        z = -4.0 + (i % 6) * 3.0
        x = -8.0 + (i // 6) * 6.0
        v = S.summon("zombie", x + 0.5, 0, z + 4.0, NOAI + ',equipment:{head:{id:"minecraft:stone",count:1}}', label=f"at_{name}_{S.idx}")
        for c in cmds:
            S.cmd(c.format(t=U(v)), tick=2)
        S.cmd(f"damage {U(v)} 10 minecraft:mob_attack by {U(src)}", tick=5)
        S.record(v, "Health", "Motion", "Pos", "attributes", tol=1e-5)
    # gravity modifier
    for k, g in enumerate((0.04, 0.16)):
        S.fill(7 + k * 3, 0, 7, 9 + k * 3, 1, 9, "stone")
        S.fill(8 + k * 3, 0, 8, 8 + k * 3, 1, 8, "air")
        h = S.summon("pig", 8.5 + k * 3, 6.0, 8.5, NOAI.replace("NoAI:1b,", ""), label=f"at_grav{k}_{S.idx}")
        S.cmd(f"attribute {U(h)} minecraft:gravity base set {g}", tick=1)
        S.record(h, "Pos", "Motion", "fall_distance", tol=1e-5)


def _ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16)) for i in range(0, 32, 8))


def entity17_follow_teleport(S):
    """ENTITY-17: following and owner teleport (statistical envelope). A standing owned wolf, cat and parrot-free control (a stranger wolf) with AI:
    the owner (a bot) moves 10 blocks away at tick 5 (the wolf follows on foot), at tick 40 it moves 40 blocks away (beyond the 12 block teleport
    distance: the wolf teleports next to the owner within the tick budget). A sitting owned wolf stays. Final position of each wolf within a 7 block
    envelope of the vanilla one (random path/landing point; the owner is the same on both), `Sitting` exact."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-48, -48, 64, 48)
    S.fill(-44, -1, -20, 60, -1, 20, "stone")
    bot = S.bot("Fo", 0.5, 0, 0.5, yaw=0)
    o = ",Owner:[I;%s]" % _ints(bot)
    foll = S.summon("wolf", 2.5, 0, 2.5, "PersistenceRequired:1b,Silent:1b" + o)
    sit = S.summon("wolf", -2.5, 0, 2.5, "PersistenceRequired:1b,Silent:1b,Sitting:1b" + o)
    stray = S.summon("wolf", 0.5, 0, -3.5, "PersistenceRequired:1b,Silent:1b")
    S.at(5, lambda T: T.bot(bot).move(x=S.abs(10.5, 0, 0.5)[0], y=S.abs(0, 0, 0)[1], z=S.abs(0, 0, 0.5)[2]))
    S.at(40, lambda T: T.bot(bot).move(x=S.abs(40.5, 0, 0.5)[0], y=S.abs(0, 0, 0)[1], z=S.abs(0, 0, 0.5)[2]))
    pr = probe(S, 0, x=-6.5, z=-8.5)
    # the follower must be within 10 blocks of the owner's final spot (teleport beside it), the sitting one stays far
    S.cmd("execute positioned {x0} {y0} {z0} positioned ~40.5 ~ ~0.5 run execute store result entity %s AbsorptionAmount float 1 if entity @e[type=wolf,distance=..10,nbt={Sitting:0b,Owner:[I;%s]}]" % (U(pr), _ints(bot)), tick=85)
    S.record(pr, "AbsorptionAmount", mode="final")
    S.record(sit, "Pos", "Sitting", tol=1e-3)
    S.record(foll, "Sitting", "Owner", tol=1e-3)


def entity11_hit_effects(S):
    """ENTITY-11: projectile hit effects. Arrows summoned with fixed Motion 1.5 along +x into pigs 4 blocks away: a tipped arrow of poison and one of
    slowness (the target's active effects, duration scaled 1/8 for arrows), a flame arrow (fire ticks of the target), a punch II arrow
    (knockback Motion), a power III arrow (damage from the weapon's enchantments), a spectral arrow (glowing), a thrown snowball (the egg spawns a random chicken that pushes the pig: CMB-09)
    (knockback, no damage); fireballs are CMB-10 (the explosion fire blocks are random). Target Health, Fire, active_effects, Motion every tick."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -4, 24, -1, 40, "stone")
    kinds = [
        ("arrow", 'item:{id:"minecraft:tipped_arrow",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:poison"}}}'),
        ("arrow", 'item:{id:"minecraft:tipped_arrow",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:slowness"}}}'),
        ("arrow", 'weapon:{id:"minecraft:bow",count:1,components:{"minecraft:enchantments":{flame:1}}}'),
        ("arrow", 'weapon:{id:"minecraft:bow",count:1,components:{"minecraft:enchantments":{punch:2}}}'),
        ("arrow", 'weapon:{id:"minecraft:bow",count:1,components:{"minecraft:enchantments":{power:3}}}'),
        ("spectral_arrow", ""),
        ("snowball", ""),
    ]
    for i, (ty, nbt) in enumerate(kinds):
        z = i * 3.0
        p = S.summon("pig", 4.5, 0, z + 0.5, NOAI + ",Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}]", label=f"eh_pig{i}_{S.idx}")
        a = S.summon(ty, 0.5, 0.5, z + 0.5, "Motion:[1.5d,0.0d,0.0d]" + ("," + nbt if nbt else ""), label=f"eh_proj{i}_{S.idx}")
        S.record(p, "Health", "Fire", "active_effects", "Motion", tol=1e-5)
        S.record(a, "Pos", tol=1e-5)


def mob26_schedule_envelope(S):
    """MOB-26b (statistical envelope): the villager schedule. Three farmers (VillagerData farmer level 1, Xp 1: profession locked) each with a
    bed, a composter (job site) and a bell (meeting point) 6 to 10 blocks apart, memories home / job_site / meeting_point preset in `Brain.memories`.
    The time is set to 6000 (work) at tick 1, to 10500 (meet) at tick 301 and to 14000 (rest) at tick 601, and at 290, 590 and 890 the
    number of villagers within 5 blocks of the composter, within 6 blocks of the bell and in an occupied bed is stored in probe markers. The
    exact walks are random strolls, so only these counts are compared (tolerance 1: a villager mid-walk at the probe tick)."""
    S.rules(difficulty="normal", time=1000, keep_inventory=True, respawn_radius=0)
    S.extent = (-40, -40, 40, 40)
    S.fill(-30, -1, -30, 30, -1, 30, "stone")
    bot = S.bot("Vs", 28.5, 0, 28.5, gamemode="creative")
    del bot
    def pos(x, y, z):
        X, Y, Z = S.abs(x, y, z)
        return '{dimension:"minecraft:overworld",pos:[I;%d,%d,%d]}' % (X, Y, Z)
    for i in range(3):
        bx = -24 + i * 16
        S.block(bx, 0, 0, "composter")
        S.block(bx + 8, 0, 4, "red_bed[facing=south,part=foot]")
        S.block(bx + 8, 0, 5, "red_bed[facing=south,part=head]")
        S.block(bx + 4, 0, -6, "bell[attachment=floor,facing=north]")
        mem = '"minecraft:job_site":{value:%s},"minecraft:home":{value:%s},"minecraft:meeting_point":{value:%s}' % (pos(bx, 0, 0), pos(bx + 8, 0, 4), pos(bx + 4, 0, -6))
        S.summon("villager", bx + 2.5, 0, 2.5, 'PersistenceRequired:1b,Silent:1b,VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:1,Brain:{memories:{%s}}' % mem,
                 label=f"vs_{i}_{S.idx}")
    S.cmd("time set 6000", tick=1)
    S.cmd("time set 10500", tick=301)
    S.cmd("time set 14000", tick=601)
    k = 0
    for t, kind in ((290, "job"), (590, "meet"), (890, "bed")):
        for i in range(3):
            bx = -24 + i * 16
            pr = probe(S, k, x=-6.5, z=-20.5)
            k += 1
            if kind == "job":
                expr = "positioned ~%d ~ ~ run execute store result entity %s AbsorptionAmount float 1 if entity @e[type=villager,distance=..5]" % (bx, U(pr))
            elif kind == "meet":
                expr = "positioned ~%d ~ ~-6 run execute store result entity %s AbsorptionAmount float 1 if entity @e[type=villager,distance=..6]" % (bx + 4, U(pr))
            else:
                expr = "positioned ~%d ~ ~4 run execute store result entity %s AbsorptionAmount float 1 if block ~8 ~ ~ minecraft:red_bed[occupied=true]" % (bx, U(pr))
            S.cmd("execute positioned {x0} {y0} {z0} %s" % expr, tick=t)
            S.record(pr, "AbsorptionAmount", mode="final", tol=1.0, reason="D1: the schedule is followed by random strolls inside the envelope")


# `data merge` that wakes a `NoAI,OnGround:1b` mob for a chase: the downward Motion makes its first physics tick collide with the floor.
# Without it that tick moves by (0, 0, 0), which is no vertical collision, so `onGround` turns false for one tick; a mob whose first
# full goal tick comes after that tick (`Mob.serverAiStep` selects goals only when `tickCount + id` is even) then cannot path
# (`GroundPathNavigation.canUpdatePath`), `MeleeAttackGoal.canUse` has used its 20 tick gate, and in the 20 idle ticks a random
# stroll (1 in 120 per tick) can start: one vanilla run of `entity05_mob_hurt_chase_gap` had the husk stroll off at tick 14.
WAKE = "{NoAI:0b,Motion:[0.0d,-0.0784d,0.0d]}"


def entity05_hurt_chase(S):
    """ENTITY-05/ENTITY-08 (random-free trigger): zombies and a husk with AI are hurt once by a bot with resistance V (`/damage ... by`
    at tick 3: the hurt-by target goal sets the target in the same tick). The bot is in creative mode until that tick (`/gamemode survival` right
    before the `/damage` commands): a survival player in sight is found by the zombies' own `NearestAttackableTargetGoal` scan, a 1 in 5 draw on
    every goal tick, which picked the bot at tick 1 on either server in some runs. The mobs are `NoAI,OnGround:1b` until the tick of the hit
    (`data merge` right before the `/damage`) and the damage type (`magic`) has no knockback: their first goal tick then finds the hurt-by target,
    passes `MeleeAttackGoal`'s 20 tick `canUse` gate and paths from the ground (see `WAKE`) at its first full goal tick. With AI from tick 0 that gate had been taken at the first
    goal tick and opened again 20 ticks later, and in the 18 idle ticks after the hit a random stroll (1 in 120 per tick) started on either server
    in some runs; a knocked-back or never-grounded mob cannot path at its first goal tick and waits the 20 ticks as well. Their
    positions every tick for 50 ticks: a straight chase, a chase around a 1x7 wall, a chase through a 1 wide gap and a chase up a 1 block step,
    with the target (`@target`) and Health each tick. Pathing is the A* result of the same start and goal, the walk speed is attribute driven."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-20, -1, -12, 20, -1, 24, "stone")
    bot = S.bot("Hc", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    S.cmd("effect give {bot:%s} resistance 99 4 true" % bn(S, bot), tick=1)
    S.cmd("effect give {bot:%s} regeneration 99 4 true" % bn(S, bot), tick=1)
    S.cmd("gamemode survival {bot:%s}" % bn(S, bot), tick=3)
    S.fill(3, 0, 8, 3, 3, 14, "stone")      # wall for the around-chase
    S.fill(-8, 0, 12, -4, 3, 12, "stone")   # wall with a gap
    S.block(-6, 0, 12, "air"); S.block(-6, 1, 12, "air")
    S.fill(8, 0, 6, 12, 0, 12, "stone")     # step block area
    spec = [("zombie", 0.5, 6.5), ("zombie", 3.5, 16.5), ("husk", -6.5, 18.5), ("zombie", 10.5, 14.5)]
    for i, (ty, x, z) in enumerate(spec):
        h = S.summon(ty, x, 0, z, 'PersistenceRequired:1b,NoAI:1b,OnGround:1b,Silent:1b,Rotation:[180f,0f],equipment:{head:{id:"minecraft:stone",count:1}}', label=f"hc_{ty}{i}_{S.idx}")
        S.cmd(f"data merge entity {U(h)} {WAKE}", tick=3)
        S.cmd(f"damage {U(h)} 0.1 minecraft:magic by {{bot:{bn(S, bot)}}}", tick=3)
        S.record(h, "Pos", "Health", "@target", tol=1e-4)


def _mob_hurt_chase(S, ty, x, z, ax, az, y=0.0):
    """One zombie/husk hurt once at tick 3 by a NoAI skeleton at (ax, az) (`/damage ... magic by <skeleton>`, no knockback): vanilla `HurtByTargetGoal` sets
    the skeleton as target in that tick and the zombie paths to it. No survival player is in range (the only bot is a spectator 30 blocks away),
    so no random target scan decides. The zombie is `NoAI,OnGround:1b` until that tick (see `entity05_hurt_chase`: no idle ticks for a random
    stroll before the chase starts; with AI from tick 0 a Pumpkin run had the straight-chase zombie stroll off at tick 20). Each case is its own scenario: `HurtByTargetGoal.setAlertOthers(Zombie)` hands the target to every zombie within
    the follow range, so cases in one arena would steer each other. The attacker must not be invulnerable: vanilla `LivingEntity.canBeSeenAsEnemy`
    is false for it, `HurtByTargetGoal` would never target it and the zombie would only take random strolls."""
    S.rules(difficulty="normal", **NIGHT)
    S.extent = (-32, -32, 32, 32)
    S.fill(-20, -1, -12, 20, -1, 24, "stone")
    S.bot("Hs", 0.5, 0, -10.5, yaw=0, gamemode="spectator")
    S.fill(3, 0, 8, 3, 3, 14, "stone")      # wall for the around-chase
    S.fill(-8, 0, 12, -4, 3, 12, "stone")   # wall with a gap
    S.block(-6, 0, 12, "air"); S.block(-6, 1, 12, "air")
    S.fill(8, 0, 6, 12, 0, 12, "stone")     # step block area
    base = 'PersistenceRequired:1b,NoAI:1b,OnGround:1b,Silent:1b,Rotation:[180f,0f],equipment:{head:{id:"minecraft:stone",count:1}}'
    sk = S.summon("skeleton", ax, 0, az, 'PersistenceRequired:1b,NoAI:1b,Silent:1b,equipment:{head:{id:"minecraft:iron_helmet",count:1}}', label=f"hm_sk_{S.idx}")
    h = S.summon(ty, x, y, z, base, label=f"hm_{ty}_{S.idx}")
    S.cmd(f"data merge entity {U(h)} {WAKE}", tick=3)
    S.cmd(f"damage {U(h)} 0.1 minecraft:magic by {U(sk)}", tick=3)
    S.record(h, "Pos", "Health", "@target", tol=1e-4)


def entity05_mob_hurt_chase_straight(S):
    """ENTITY-05/08: zombie hurt by a skeleton 10 blocks away, straight chase (see `_mob_hurt_chase`). The chase itself is compared: from 4
    blocks the zombie reached the skeleton at tick 35 and the two servers' push-apart / re-path jitter at the contact differs (open, see
    L3_BLOCKERS B113)."""
    _mob_hurt_chase(S, "zombie", 0.5, 12.5, 0.5, 2.5)


def entity05_mob_hurt_chase_wall(S):
    """ENTITY-05/08: the skeleton is 10 blocks away behind a 1x7 wall (the zombie paths around it). The zombie starts one block to the side of
    the wall's axis: from the axis both ways round cost the same and the two servers break that tie differently (vanilla +x, Pumpkin -x;
    open, see L3_BLOCKERS B113)."""
    _mob_hurt_chase(S, "zombie", 4.5, 16.5, 3.5, 6.5)


def entity05_mob_hurt_chase_gap(S):
    """ENTITY-05/08: a husk, the skeleton is behind a wall with a 1 wide gap."""
    _mob_hurt_chase(S, "husk", -6.5, 18.5, -6.5, 8.5)


def entity05_mob_hurt_chase_step(S):
    """ENTITY-05/08: the zombie must climb a 1 block step to reach the skeleton (it jumps at the ledge and moves over it while rising:
    `Entity.collideWithShapes` resolves Y before the horizontal axes)."""
    _mob_hurt_chase(S, "zombie", 10.5, 14.5, 10.5, 4.5)


def mob26j_level_up(S):
    """MOB-26j: villager level-up XP. A farmer (AI on, Xp 8 of the 10 needed for level 2, trade xp 3) is traded with twice by a bot (emerald -> bread):
    the first trade takes the villager's Xp to 11, which starts the level-up timer (`updateMerchantTimer` 40 ticks); after it the villager is level 2
    (VillagerData.level), keeps its Xp, and has the extra offers (their number; the offers themselves are random draws): `Xp`, `VillagerData` and the
    number of offers at tick 120, plus the first two offers (the NBT given) and the trade uses every tick. A second farmer with Xp 0 trades once and
    stays level 1 (the reward xp only)."""
    S.rules(difficulty="normal", time=6000, keep_inventory=True, respawn_radius=0)
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -12, 12, -1, 12, "stone")
    bots, vs = [], []
    for k, xp in enumerate((8, 0)):
        x = k * 6.0
        bot = S.bot(f"Vl{k}", x + 0.5, 0, 0.5)
        v = S.summon("villager", x + 0.5, 0, 2.5, 'PersistenceRequired:1b,Silent:1b,VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:%d,'
                     'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},maxUses:10,uses:0,xp:3,'
                     'priceMultiplier:0.05f,demand:0,specialPrice:0}]}' % xp, label=f"vl_{k}_{S.idx}")
        S.cmd("item replace entity {bot:%s} hotbar.0 with emerald 6" % bn(S, bot), tick=1)
        S.at(3, lambda T, bot=bot, v=v: (T.bot(bot).look_at_entity(T.eid(v)), T.bot(bot).interact(T.eid(v))))
        S.at(6, lambda T, bot=bot: T.bot(bot).send("select_trade", W().varint(0).bytes()))
        S.at(8, lambda T, bot=bot: T.bot(bot).container_click(2, 0, 1))
        S.at(12, lambda T, bot=bot: T.bot(bot).close_container())
        S.record(v, "Xp", "VillagerData", "Offers.Recipes[0]", tol=0.0)
        pr = probe(S, k, x=-6.5, z=-9.5)
        S.cmd("execute store result entity %s AbsorptionAmount float 1 run data get entity %s Offers.Recipes" % (U(pr), U(v)), tick=110)
        S.record(pr, "AbsorptionAmount", mode="final")
        bots.append(bot); vs.append(v)


SCENARIOS = [("mob26j_level_up", mob26j_level_up, 120), ("entity05_hurt_chase", entity05_hurt_chase, 50), ("entity05_mob_hurt_chase_straight", entity05_mob_hurt_chase_straight, 60), ("entity05_mob_hurt_chase_wall", entity05_mob_hurt_chase_wall, 60), ("entity05_mob_hurt_chase_gap", entity05_mob_hurt_chase_gap, 60), ("entity05_mob_hurt_chase_step", entity05_mob_hurt_chase_step, 60), ("mob26_schedule_envelope", mob26_schedule_envelope, 900), ("entity17_follow_teleport", entity17_follow_teleport, 90), ("entity11_hit_effects", entity11_hit_effects, 30), ("entity04_attribute_matrix", entity04_attribute_matrix, 40), ("move07_climbables_more", move07_climbables_more, 60), ("move12a_item_floors", move12a_item_floors, 22), ("effx01_death_triggers_statistical", effx01_death_triggers_statistical, 70), ("cmb04_riptide", cmb04_riptide, 60), ("mob29e_loot_sums", mob29e_loot_sums, 20)] + [(f"cmb16_difficulty_{d}", globals()[f"cmb16_difficulty_{d}"], 4 + 12 * 50 + 12) for d in ("easy", "normal", "hard")]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
