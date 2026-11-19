"""Mob smoke scenarios, set C (Pass A round 29, L0 -> L1 rows with no earlier corpus). Same method as `live_mobs_b.py`.
`LIVE_ONLY=<name,...>` selects."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
from live_mobs import DAY, NIGHT, P, eq, ground, use_on, uuid_ints, watcher  # noqa: E402

NAME = "live_mobs_c"
AREA = "mob behaviour smoke scenarios, set C (MOB/BIOM sub-rows, L1): live vanilla server vs Pumpkin with a bot"


def biom02h_snow_golem_melts_in_desert(S):
    """BIOM-02h. A snow golem standing in a desert biome takes fire damage (`snow_golem_melts`) and loses health."""
    S.rules(difficulty="normal", time=DAY)
    S.cmd("execute positioned {x0} {y0} {z0} run fillbiome ~-4 ~-2 ~-4 ~4 ~4 ~4 minecraft:desert", tick=0)
    g = S.summon("snow_golem", 0.5, 0, 0.5, f"{P},NoAI:1b", tick=2)
    S.record(g, "Health", mode="final", tol=0.01)


def mob11f_dragon_boss_bar(S):
    """MOB-11f. An ender dragon and a wither show a boss bar (add event) to a nearby player."""
    S.rules(difficulty="normal", time=NIGHT)
    S.extent = (-64, -64, 64, 64)
    w = watcher(S, 0.5, -7.5, "Bb")
    S.summon("ender_dragon", 0.5, 20, 20.5, f"{P}")
    S.summon("wither", 10.5, 0, 10.5, f"{P},Invul:0")
    S.watch(w, None, events=("boss_event",), event_shift=1)


def entity19_display_and_stands(S):
    """ENTITY-19. Armor stand pose/equipment/flags and display entity (item/block/text) fields round trip through
    summon and tick; an interaction entity keeps its size."""
    S.rules(difficulty="peaceful", time=DAY)
    a = S.summon("armor_stand", 0.5, 0, 0.5, f"{P},ShowArms:1b,Small:1b,Pose:{{Head:[10f,20f,30f],LeftArm:[0f,45f,0f]}},"
                 f"equipment:{{{eq('head', 'iron_helmet')},{eq('mainhand', 'stick')}}}")
    i = S.summon("item_display", 3.5, 1, 0.5, f"{P},item:{{id:\"minecraft:diamond\",count:1}},item_display:\"head\","
                 "transformation:{left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],translation:[0f,1f,0f]},"
                 "billboard:\"center\",brightness:{sky:7,block:3},view_range:2f,glow_color_override:16711680")
    b = S.summon("block_display", -3.5, 1, 0.5, f"{P},block_state:{{Name:\"minecraft:stone\"}},shadow_radius:0.5f")
    t = S.summon("text_display", 0.5, 1, 3.5, f"{P},text:'\"hi\"',line_width:100,background:1073741824,alignment:\"left\","
                 "text_opacity:200,see_through:1b,default_background:0b")
    n = S.summon("interaction", 0.5, 0, -3.5, f"{P},width:1.5f,height:2.5f,response:1b")
    S.record(a, "Pose", "ShowArms", "Small", "equipment", "Invisible", "DisabledSlots", "Marker", mode="final")
    S.record(i, "item.id", "item.count", "item_display", "transformation", "billboard", "brightness", "view_range", "glow_color_override", mode="final")
    S.record(b, "shadow_radius", "transformation", mode="final")   # block_state: KNOWN_ISSUES (vanilla keeps air)
    S.record(t, "text", "line_width", "background", "alignment", "text_opacity", "see_through", "default_background", mode="final")
    S.record(n, "width", "height", "response", mode="final")


COMMON = ('CustomName:\'"Bob"\',CustomNameVisible:1b,Silent:1b,NoGravity:1b,Glowing:1b,Invulnerable:1b,Tags:["a","b"],'
          'PersistenceRequired:1b,LeftHanded:1b,Health:7f,NoAI:1b,'
          'active_effects:[{id:"minecraft:speed",amplifier:1b,duration:2000,show_particles:0b}],'
          'equipment:{head:{id:"minecraft:iron_helmet",count:1},mainhand:{id:"minecraft:stick",count:1}},'
          'drop_chances:{head:0.5f,mainhand:0.25f}')
COMMON_PATHS = ("CustomName", "CustomNameVisible", "Silent", "NoGravity", "Glowing", "Invulnerable", "Tags",
                "PersistenceRequired", "LeftHanded", "Health", "NoAI", "active_effects", "equipment", "drop_chances")


def entity16_nbt_round_trip(S):
    """ENTITY-16. Common entity/mob NBT given to `/summon` is read back unchanged (name, flags, tags, effects, gear,
    drop chances) for a spread of mob types."""
    S.rules(difficulty="normal", time=NIGHT)
    x = -12.5
    for kind in ("zombie", "skeleton", "creeper", "pig", "cow", "sheep", "villager", "wolf", "horse", "bat", "spider",
                 "enderman", "iron_golem", "piglin", "phantom"):
        h = S.summon(kind, x, 0, 0.5, f"{COMMON}".replace("PersistenceRequired:1b,", "PersistenceRequired:1b,") )
        S.record(h, *COMMON_PATHS, mode="final")
        x += 1.5 if x < 11 else 0


SCENARIOS = [(n, ground(f), t) for n, f, t in [
    ("entity16_nbt_round_trip", entity16_nbt_round_trip, 10),
    ("entity19_display_and_stands", entity19_display_and_stands, 10),
    ("mob11f_dragon_boss_bar", mob11f_dragon_boss_bar, 40),
    ("biom02h_snow_golem_melts_in_desert", biom02h_snow_golem_melts_in_desert, 20),
]]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
