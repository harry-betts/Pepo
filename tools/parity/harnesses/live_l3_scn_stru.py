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

NAME = "live_l3_scn_stru"
AREA = "L3 row scenarios: structure mobs and spawn overrides at located structures, structure chest loot with fixed seeds (live)"

floor, use_on, quiet = B.floor, B.use_on, B.quiet
spawns = X._structure_spawn


def _also(S, *mobs):
    bot = S.bots[0][0]
    for m in mobs:
        S.watch(bot, f"{m}#1", "present", mode="ever")


def stru01_village_mobs(S):
    """STRU-01: a plains village found by `/locate` holds villagers, and an iron golem and cats appear."""
    spawns(S, "Sa", "village_plains", "overworld", 100, "villager", "scn_village")
    _also(S, "iron_golem", "cat")


def stru02_outpost_garrison(S):
    """STRU-02: a pillager outpost has pillagers (one the captain with the banner) and its cage pieces (allay or iron golem, depending
    on the pieces drawn)."""
    spawns(S, "Sb", "pillager_outpost", "overworld", 100, "pillager", "scn_outpost")
    _also(S, "allay", "iron_golem")


def stru03_mansion_illagers(S):
    """STRU-03: a woodland mansion is populated with vindicators and evokers (and allays in cells)."""
    spawns(S, "Sc", "mansion", "overworld", 90, "vindicator", "scn_mansion")
    _also(S, "evoker", "allay")


def stru08_bastion_brutes(S):
    """STRU-08: a bastion remnant holds piglin brutes and piglins."""
    spawns(S, "Sd", "bastion_remnant", "the_nether", 70, "piglin_brute", "scn_bastion")
    _also(S, "piglin")


def stru08_fortress_overrides(S):
    """STRU-08 / DIMN-04: a nether fortress's spawn override brings wither skeletons and blazes."""
    spawns(S, "Se", "fortress", "the_nether", 80, "wither_skeleton", "scn_fortress")
    _also(S, "blaze")


def stru11_end_city_shulkers(S):
    """STRU-11: an end city found by `/locate` holds shulkers; its ship (if the located city has one) holds the elytra item frame."""
    spawns(S, "Sf", "end_city", "the_end", 100, "shulker", "scn_endcity")
    _also(S, "item_frame")


def stru13_swamp_hut(S):
    """STRU-13: the swamp hut override: a witch and a black cat at the located hut."""
    spawns(S, "Sg", "swamp_hut", "overworld", 90, "witch", "scn_hut")
    _also(S, "cat")


def stru05_stronghold_portal_room(S):
    """STRU-05: the stronghold nearest the origin: twelve end portal frames, one silverfish spawner and library shelves are counted in
    the 5x5 chunks around the located position (position taken from vanilla's `/locate`, which Pumpkin's answer must equal)."""
    S.rules(**quiet(difficulty="peaceful"))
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
        if pos:
            T.cmd(f"forceload add {pos[0] - 48} {pos[1] - 48} {pos[0] + 48} {pos[1] + 48}")

    S.at(1, go)
    probes = []
    for k, (block, repl) in enumerate((("end_portal_frame", "glass"), ("spawner", "glass"), ("bookshelf", "glass"))):
        def count(T, k=k, block=block, repl=repl):
            pos = found.get(T.run.d.side)
            if not pos:
                return
            T.cmd(f"scoreboard players set #n{k} {obj} 0")
            for cx in range(-2, 3):
                for cz in range(-2, 3):
                    x0, z0 = ((pos[0] >> 4) + cx) * 16, ((pos[1] >> 4) + cz) * 16
                    for y in range(-56, 72, 16):
                        T.cmd(f"execute store result score #t {obj} run fill {x0} {y} {z0} {x0 + 15} {y + 15} {z0 + 15} {repl} replace {block}")
                        T.cmd(f"scoreboard players operation #n{k} {obj} += #t {obj}")
            T.cmd(f"execute store result entity {B.U(probes[k])} AbsorptionAmount float 1 run scoreboard players get #n{k} {obj}")

        S.at(60 + k, count)
    for i in range(3):
        p = S.summon("zombie", i * 2, 0, 6, "NoAI:1b,PersistenceRequired:1b,Silent:1b,Invulnerable:1b")
        probes.append(p)
        S.record(p, "AbsorptionAmount", mode="final")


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
    ("stru01_village_mobs", stru01_village_mobs, 300),
    ("stru02_outpost_garrison", stru02_outpost_garrison, 300),
    ("stru03_mansion_illagers", stru03_mansion_illagers, 200),
    ("stru08_bastion_brutes", stru08_bastion_brutes, 200),
    ("stru08_fortress_overrides", stru08_fortress_overrides, 600),
    ("stru11_end_city_shulkers", stru11_end_city_shulkers, 200),
    ("stru13_swamp_hut", stru13_swamp_hut, 600),
    ("stru05_stronghold_portal_room", stru05_stronghold_portal_room, 66),
    ("stru14_village_chests", stru14_village_chests, 136),
    ("stru14_chests_b", stru14_chests_b, 136),
    ("stru14_chests_c", stru14_chests_c, 114),
    ("stru14_trial_chests", stru14_trial_chests, 114),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
