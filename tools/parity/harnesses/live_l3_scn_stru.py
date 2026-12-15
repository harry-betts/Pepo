"""Live L3 row scenarios, structure family (vanilla 26.3 server vs Pumpkin): STRU-01, 02, 03, 05, 08, 11, 13, 14 and DIMN-04 spawn rules.
Structure mobs are looked for at the structure `/locate` finds (`live_l1_extra4._structure_spawn`); chest loot is compared with fixed
loot seeds. Piece blocks are compared by `l2_stru`. Written code-only (2026-12-07, never run): expect harness tuning."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l1_extra4 as X  # noqa: E402
import live_l3_scn_blocks as B  # noqa: E402
import live_l3_blks4 as B4  # noqa: E402

NAME = "live_l3_scn_stru"
AREA = "L3 row scenarios: structure mobs and spawn overrides at located structures, structure chest loot with fixed seeds (live)"

floor, use_on, quiet, env, has, cmd_at = B.floor, B.use_on, B.quiet, B.env, B.has, B.cmd_at
spawns = X._structure_spawn
# the night monsters of the biomes around an overworld structure (they fill the monster cap; see `X._structure_spawn`)
OVERWORLD_FILLERS = ("zombie", "skeleton", "creeper", "spider", "enderman", "witch", "slime", "zombie_villager", "drowned")


def _near(S, cache, dim, tick, mob, radius, y=70, cmd=None, how="success", must=True, known=""):
    """A must-be-true probe: at `tick`, is there a `mob` within `radius` of the located structure (the vanilla `/locate` answer
    cached in `worlds/<cache>.json`)? Used where `present ever` depends on how fast each server generates and sends the far
    chunks (vanilla sent a village's golem and cats only after tick 300, though they exist from generation on)."""
    import json
    pr = B4.probe(S)

    def go(T):
        f = Path(T.run.d.root).parent / f"{cache}.json"
        if not f.exists():
            return
        j = json.loads(f.read_text())
        x, z = j["x"], j["z"]
        what = (cmd.format(x0=x - 15, z0=z - 15, x1=x + 15, z1=z + 15) if cmd
                else f"execute positioned {x} {y} {z} if entity @e[type={mob},distance=..{radius}]")
        T.cmd(f"execute store {how} entity {B.U(pr)} AbsorptionAmount float 1 run execute in minecraft:{dim} run {what}")
    S.at(tick, go)
    if known:
        for h, f in reversed(S.records):
            if h is pr:
                f.known = known
                break
    return L.must_true(S, pr) if must else pr


def _also(S, *mobs, known=None):
    bot = S.bots[0][0]
    for m in mobs:
        S.watch(bot, f"{m}#1", "present", mode="ever")
        if known:
            S.records[-1][1].known = known


def stru01_village_mobs(S):
    """STRU-01: a plains village found by `/locate` holds villagers, and its iron golem and cats (pool template entities) exist
    near the meeting point at tick 590 (vanilla may load the far village chunks late: its cat was missing at tick 290 once)."""
    spawns(S, "Sa", "village_plains", "overworld", 100, "villager", "scn_village")
    S.watches.pop()           # `villager#1 present ever`: vanilla sent no villager at all within 600 ticks in one run
    for mob in ("iron_golem", "cat", "villager"):
        _near(S, "scn_village", "overworld", 590, mob, 64)


def stru02_outpost_garrison(S):
    """STRU-02: a pillager outpost has pillagers (one the captain with the banner) and its cage pieces (allay or iron golem, depending
    on the pieces drawn): both are probed near the located outpost at tick 590 (vanilla may send far structure entities late, a
    `present ever` within 300 ticks differed between vanilla runs). The pillagers come from the structure's monster spawn
    override, not from the template: the ordinary night monsters around the outpost are culled every 40 ticks, else they fill
    the monster cap within seconds and whether one of the few early attempts landed in the outpost box was chance (vanilla's
    first pillager came at tick 3 in one run; Pumpkin's within the window in four cycles and at tick 697, after it, in a fifth)."""
    spawns(S, "Sb", "pillager_outpost", "overworld", 100, "pillager", "scn_outpost", cull=OVERWORLD_FILLERS, cull_until=560)
    # the caged iron golem is there in some vanilla runs and gone in others with the same harness source (probe 0 in two
    # runs of the whole harness, 1 in a fresh run of this scenario alone; the vanilla bot was sent the golem in one run of
    # six): vanilla loses structure template mobs now and then, as with the swamp hut's witch and cat (`stru13_swamp_hut`)
    for mob in ("allay", "iron_golem"):
        _near(S, "scn_outpost", "overworld", 590, mob, 64, must=False,
              known="D1: vanilla keeps or loses the outpost's cage mob between runs of the same world (chunk-load order)")


def stru03_mansion_illagers(S):
    """STRU-03: a woodland mansion is populated with vindicators and evokers (and allays in cells)."""
    spawns(S, "Sc", "mansion", "overworld", 90, "vindicator", "scn_mansion")
    # an evoker or allay is a template mob of one room; vanilla's bot saw no evoker in two runs where it did in the others
    _also(S, "evoker", "allay", known="D1: vanilla keeps or loses structure template mobs between runs of the same world (chunk-load order)")


def stru08_bastion_brutes(S):
    """STRU-08: a bastion remnant holds piglin brutes and piglins."""
    spawns(S, "Sd", "bastion_remnant", "the_nether", 70, "piglin_brute", "scn_bastion")
    _also(S, "piglin")


def stru08_fortress_overrides(S):
    """STRU-08 / DIMN-04: a nether fortress's spawn override brings wither skeletons and blazes. The other Nether mobs are
    culled every 40 ticks: with the monster cap full of them after the first seconds, a blaze within 1200 ticks was chance on
    either server (`live_l1_extra4._structure_spawn`)."""
    spawns(S, "Se", "fortress", "the_nether", 80, "wither_skeleton", "scn_fortress", cull=X.NETHER_FILLERS, cull_until=1200)
    _also(S, "blaze")


def stru11_end_city_shulkers(S):
    """STRU-11: an end city found by `/locate` holds shulkers; its ship (if the located city has one) holds the elytra item frame."""
    spawns(S, "Sf", "end_city", "the_end", 100, "shulker", "scn_endcity")
    _also(S, "item_frame")


def stru13_swamp_hut(S):
    """STRU-13: the swamp hut generates at the chunk vanilla's `/locate` names, on the water surface: its spruce planks are counted
    (y 60..75 around the located position, exact). The hut's witch and black cat are not compared: vanilla loses them at chunk
    load in some runs (`UUID of added entity already exists: Witch` / `Cat` in the log, neither at the hut afterwards; other runs
    kept the cat, or both)."""
    spawns(S, "Sg", "swamp_hut", "overworld", 90, "cat", "scn_hut")
    S.watches.pop()           # the `cat#1 present ever` watch of `spawns`: random on vanilla, see above
    _near(S, "scn_hut", "overworld", 590, "", 0,
          cmd="fill {x0} 60 {z0} {x1} 75 {z1} oak_planks replace spruce_planks", how="result")


def stru05_stronghold_portal_room(S):
    """STRU-05: the stronghold nearest the origin: twelve end portal frames, one silverfish spawner and library shelves are counted in
    the 16x16 chunks around the located start chunk (forceloaded at tick 1, counted at tick 600 once generated) (position taken from vanilla's `/locate`, which Pumpkin's answer must equal)."""
    S.rules(**quiet())        # not peaceful: that discards the zombie probes on vanilla
    S.near_any = True
    S.bot("Sh", 0.5, 0, 0.5, gamemode="spectator")
    obj = "st5"
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=0)
    found = {}

    def go(T):
        import json
        import re
        d = T.run.d
        f = Path(d.root).parent / "scn_stronghold.json"
        lines = d.feedback("locate structure minecraft:stronghold")
        T.run.notes.append(f"{d.side} locate stronghold: {lines}")
        m = re.search(r"\[(-?\d+), (?:~|-?\d+), (-?\d+)\]", " ".join(lines))
        pos = (int(m.group(1)), int(m.group(2))) if m else None
        if d.side == "vanilla" and pos:
            f.write_text(json.dumps(pos))
        elif f.exists():
            pos = tuple(json.loads(f.read_text()))
        found[d.side] = pos
        if pos:       # 16x16 chunks (the forceload limit, 256) centred on the start chunk: a stronghold stays within 112 blocks
            bx, bz = ((pos[0] >> 4) - 8) * 16, ((pos[1] >> 4) - 8) * 16
            T.cmd(f"forceload add {bx} {bz} {bx + 255} {bz + 255}")

    S.at(1, go)
    probes = []
    for k, (block, repl) in enumerate((("end_portal_frame", "glass"), ("spawner", "glass"), ("bookshelf", "glass"))):
        def count(T, k=k, block=block, repl=repl):
            pos = found.get(T.run.d.side)
            if not pos:
                return
            T.cmd(f"scoreboard players set #n{k} {obj} 0")
            bx, bz = ((pos[0] >> 4) - 8) * 16, ((pos[1] >> 4) - 8) * 16
            for i in range(8):
                for j in range(8):
                    x0, z0 = bx + 32 * i, bz + 32 * j
                    for y in range(-64, 96, 32):
                        T.cmd(f"execute store result score #t {obj} run fill {x0} {y} {z0} {x0 + 31} {y + 31} {z0 + 31} {repl} replace {block}")
                        T.cmd(f"scoreboard players operation #n{k} {obj} += #t {obj}")
            T.cmd(f"execute store result entity {B.U(probes[k])} AbsorptionAmount float 1 run scoreboard players get #n{k} {obj}")

        S.at(600 + k, count)
    for i in range(3):
        p = S.summon("zombie", i * 2, 0, 6, "NoAI:1b,PersistenceRequired:1b,Silent:1b,Invulnerable:1b")
        probes.append(p)
        S.record(p, "AbsorptionAmount", mode="final")
        L.must_true(S, p)


def stru01_zombie_village_pools(S):
    """STRU-01 (abandoned villages): the zombie villager pools of all five village types place zombie villagers, and the normal
    pool of one type places villagers."""
    S.rules(**quiet())
    floor(S, -32, -8, 32, 16)
    S.bot("Sm", 0.5, 0, -6.5, gamemode="creative")
    for i, kind in enumerate(("plains", "desert", "savanna", "snowy", "taiga")):
        x = -24 + 8 * i
        cmd_at(S, 4, f"place jigsaw minecraft:village/{kind}/zombie/villagers minecraft:bottom 1 ~{x} ~ ~6")
        has(S, 20, f"positioned ~{x} ~ ~6 if entity @e[type=zombie_villager,distance=..3]")
    cmd_at(S, 4, "place jigsaw minecraft:village/plains/villagers minecraft:bottom 1 ~24 ~ ~6")
    has(S, 20, "positioned ~24 ~ ~6 if entity @e[type=villager,distance=..3]")


def stru01_zombie_siege(S):
    """STRU-01 (`VillageSiege`): with the clock held on the roll marker (18000) every tick rolls 1 in 10, so within 1200 ticks a
    siege spawns zombies in a village. Natural spawning is blocked by 100 tagged NoAI zombies (mob cap); the siege ignores it."""
    S.rules(**quiet(time=18000, spawn_mobs=True, spawn_monsters=True))
    S.extent = (-64, -64, 64, 64)
    S.fill(-48, -1, -48, 48, -1, 48, "stone")
    S.bot("Sn", 0.5, 0, 0.5, gamemode="creative")
    for i, (x, z) in enumerate(((3, 0), (32, 0), (-32, 0), (0, 32), (0, -32), (23, 23), (-23, 23), (23, -23), (-23, -23))):
        S.fill(x - 2, 0, z - 2, x + 2, 2, z + 2, "glass")
        S.fill(x - 1, 0, z - 1, x + 1, 2, z + 1, "air")
        S.block(x, 0, z, "red_bed[facing=south,part=foot]")
        S.block(x, 0, z + 1, "red_bed[facing=south,part=head]")
        S.summon("villager", x - 0.5, 0, z + 0.5, "PersistenceRequired:1b,Silent:1b", tick=2)
    for i in range(100):
        S.summon("zombie", -5.5 + i % 10, 0, 4.5 + i // 10, 'NoAI:1b,Silent:1b,Invulnerable:1b,Tags:["cap"]', tick=3)
    env(S, 1200, "execute if entity @e[type=zombie,tag=!cap,distance=..90]", 1, 60, "siege")


def stru02_captain_rules(S):
    """STRU-02: about 6 percent of summoned pillagers are patrol leaders and wear the ominous banner (envelope 1..18 of 100);
    killing such a captain drops an ominous bottle; `patrol_target` survives the entity data round trip."""
    S.rules(**quiet())
    floor(S, -16, -8, 16, 24)
    S.bot("So", 0.5, 0, -6.5, gamemode="creative")
    for i in range(100):
        cmd_at(S, 3, f"summon pillager ~{-4.5 + i % 10} ~ ~{4.5 + i // 10}")     # no NBT: `finalizeSpawn` runs
    env(S, 10, "execute if entity @e[type=pillager,nbt={PatrolLeader:1b},distance=..40]", 1, 18, "lead")
    env(S, 11, 'execute if entity @e[type=pillager,nbt={equipment:{head:{id:"minecraft:white_banner"}}},distance=..40]', 1, 18, "flag")
    S.cmd("execute positioned {x0} {y0} {z0} run damage @e[type=pillager,nbt={PatrolLeader:1b},distance=..40,limit=1] 100 "
          "minecraft:player_attack by {bot:So}", tick=16)
    env(S, 20, 'execute if entity @e[type=item,distance=..40,nbt={Item:{id:"minecraft:ominous_bottle"}}]', 1, 1, "bottle")
    p = S.summon("pillager", 12.5, 0, 4.5, "NoAI:1b,PersistenceRequired:1b,patrol_target:[I;5,64,7]", tick=3)
    has(S, 12, f"if data entity {B.U(p)} {{patrol_target:[I;5,64,7]}}")


V = "village/village_"
CHESTS = {
    "a": [V + n for n in ("armorer", "butcher", "cartographer", "desert_house", "fisher", "fletcher", "mason", "plains_house",
                          "savanna_house", "shepherd", "snowy_house", "taiga_house", "tannery", "temple", "toolsmith", "weaponsmith")],
    "b": ["abandoned_camp_common_chest", "abandoned_camp_secret_chest", "abandoned_mineshaft", "ancient_city", "ancient_city_ice_box",
          "bastion_bridge", "bastion_hoglin_stable", "bastion_other", "bastion_treasure", "buried_treasure", "desert_pyramid",
          "end_city_treasure", "igloo_chest", "jungle_temple", "jungle_temple_dispenser", "nether_bridge"],
    "c": ["pillager_outpost", "ruined_portal", "shipwreck_map", "shipwreck_supply", "shipwreck_treasure", "simple_dungeon",
          "spawn_bonus_chest", "stronghold_corridor", "stronghold_crossing", "stronghold_library", "underwater_ruin_big",
          "underwater_ruin_small", "woodland_mansion"],
    "d": ["trial_chambers/" + n for n in ("corridor", "entrance", "intersection", "intersection_barrel", "reward", "reward_common",
                                          "reward_ominous", "reward_ominous_common", "reward_ominous_rare", "reward_ominous_unique",
                                          "reward_rare", "reward_unique", "supply")],
}


def _chests(S, label, tables):
    S.rules(**quiet())
    floor(S, -24, -8, 24, 12)
    bot = S.bot(label, -20.5, 0, 1.5, yaw=0)
    for i, table in enumerate(tables):
        x = -20 + 2 * i if i < 20 else -20
        S.block(x, 0, 3, f'chest{{LootTable:"minecraft:chests/{table}",LootTableSeed:{1000 + i}L}}')
        S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:%s} ~%s ~ ~1.5" % (label, x + 0.5), tick=4 + 8 * i)
        use_on(S, bot, 8 + 8 * i, x, 0, 3, 2)
        S.at(11 + 8 * i, lambda T: T.bot(bot).close_container())
    S.watch(bot, None, events=("container_set_content",), event_ignore=("state", "container"), event_shift=1)


def stru14_village_chests(S):
    """STRU-14: every village chest table with a fixed loot seed: slot layout, stacks and components as sent on opening."""
    _chests(S, "Si", CHESTS["a"])


def stru14_chests_b(S):
    """STRU-14: camp, mineshaft, city, bastion, temple, end city, igloo and fortress chest tables with fixed seeds."""
    _chests(S, "Sj", CHESTS["b"])


def stru14_chests_c(S):
    """STRU-14: outpost, portal, shipwreck (exploration map), dungeon, stronghold, ruin and mansion chest tables with fixed seeds."""
    _chests(S, "Sk", CHESTS["c"])


def stru14_trial_chests(S):
    """STRU-14: the trial chamber chest, barrel and vault reward tables (ominous included) with fixed seeds."""
    _chests(S, "Sl", CHESTS["d"])


SCENARIOS = [
    ("stru01_village_mobs", stru01_village_mobs, 600),
    ("stru02_outpost_garrison", stru02_outpost_garrison, 600),
    ("stru03_mansion_illagers", stru03_mansion_illagers, 200),
    ("stru08_bastion_brutes", stru08_bastion_brutes, 200),
    ("stru08_fortress_overrides", stru08_fortress_overrides, 1200),
    ("stru11_end_city_shulkers", stru11_end_city_shulkers, 200),
    ("stru13_swamp_hut", stru13_swamp_hut, 600),
    ("stru05_stronghold_portal_room", stru05_stronghold_portal_room, 606),
    ("stru01_zombie_village_pools", stru01_zombie_village_pools, 24),
    ("stru01_zombie_siege", stru01_zombie_siege, 1204),
    ("stru02_captain_rules", stru02_captain_rules, 24),
    ("stru14_village_chests", stru14_village_chests, 136),
    ("stru14_chests_b", stru14_chests_b, 136),
    ("stru14_chests_c", stru14_chests_c, 114),
    ("stru14_trial_chests", stru14_trial_chests, 114),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
