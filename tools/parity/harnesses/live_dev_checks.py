"""Live checks for former DEVIATIONS.md entries: scheduled ticks in the ring around a forced chunk, falling block
tracking, saved rotations, motionless projectiles, `if items` on an unopened loot container, `/give` advancements,
instant effects and the `/test` finders."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_dev_checks"
AREA = "former deviation entries (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
FAR = 4000


def U(h):
    return L.hyphen(h.uuid)


def ring_scheduled_ticks(S):
    """Sand in the air one, two and three chunks from a single forced chunk: which of them get their scheduled tick."""
    S.rules(**RULES)
    S.bot("Rs", 0.5, 0, 0.5, yaw=0)
    probes = [S.summon("zombie", 2.5 + 2 * i, 0, 4.5, NOAI) for i in range(3)]
    cx = FAR & ~15
    S.cmd("forceload add %d 0" % cx, tick=2)
    for i in range(3):
        S.cmd("setblock %d 200 8 minecraft:stone" % (cx + 8 + 16 * (i + 1)), tick=12)
        S.cmd("setblock %d 202 8 minecraft:sand" % (cx + 8 + 16 * (i + 1)), tick=14)
    for i, p in enumerate(probes):
        S.cmd("execute store success entity %s AbsorptionAmount float 1 if block %d 202 8 minecraft:sand" % (U(p), cx + 8 + 16 * (i + 1)), tick=40)
        S.record(p, "AbsorptionAmount", mode="final")
    S.cmd("forceload remove %d 0" % cx, tick=45)


def falling_block_tracking(S):
    """The positions and motions a client is sent for a long fall."""
    S.rules(**RULES)
    bot = S.bot("Fb", 0.5, 0, 0.5, yaw=0)
    e = S.summon("falling_block", 0.5, 30, 5.5, 'BlockState:{Name:"minecraft:sand"},Time:1', tick=4)
    # the positions per step depend on how many server ticks a frozen vanilla server ran between steps
    S.watch(bot, e, "present", mode="final")


def if_items_unpacks_loot(S):
    """`execute if items block` on a chest with a pending loot table sees the generated items."""
    S.rules(**RULES)
    S.bot("Il", 0.5, 0, 0.5, yaw=0)
    p = S.summon("zombie", 2.5, 0, 4.5, NOAI)
    S.block(0, 0, 3, 'minecraft:chest{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:42L}')
    S.cmd("execute store result entity %s AbsorptionAmount float 1 if items block %d %d %d container.* *" % ((U(p),) + S.abs(0, 0, 3)), tick=6)
    S.record(p, "AbsorptionAmount", mode="final")


def saved_rotation(S):
    """A `Rotation` that does not fit the motion or facing: what it becomes over the next ticks."""
    S.rules(**RULES)
    S.bot("Sr", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    for i, t in enumerate(("arrow", "trident", "snowball", "fireball", "small_fireball", "wither_skull", "wind_charge", "firework_rocket", "ender_pearl",
                           "experience_bottle", "llama_spit", "shulker_bullet")):
        e = S.summon(t, -12 + 2 * i, 4, 2.5, "NoGravity:1b,Motion:[0.0d,0.0d,0.05d],Rotation:[90f,30f]", tick=2)
        S.record(e, "Rotation", tol=0.01)
    for i, t in enumerate(("minecart", "oak_boat", "armor_stand")):
        e = S.summon(t, -6 + 4 * i, 0, 8.5, "Rotation:[90f,30f]", tick=2)
        S.record(e, "Rotation", tol=0.01)
    S.block(8, 1, 9, "stone")
    for i, t in enumerate(("item_frame", "painting")):
        e = S.summon(t, 8, 1 + i, 8, "Facing:%s,Rotation:[90f,30f]" % ("2b" if t == "item_frame" else "0b") if t == "item_frame" else "Rotation:[90f,30f]", tick=2)
        S.record(e, "Rotation", tol=0.01)


def motionless_projectile(S):
    """A thrown projectile that does not move (NoGravity, no motion) just above the floor and next to a mob stays."""
    S.rules(**RULES)
    S.bot("Mp", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    S.summon("zombie", 4.5, 0, 4.5, NOAI)
    probes = [S.summon("zombie", -6.5 + 2 * i, 0, -2.5, NOAI) for i in range(4)]
    spots = (("snowball", 0.5, 0.1), ("egg", 2.5, 0.1), ("snowball", 4.0, 1.0), ("snowball", 6.5, 0.0))
    for i, (t, x, y) in enumerate(spots):
        S.summon(t, x, y, 4.5, "NoGravity:1b", tick=2)
    for p, (t, x, y) in zip(probes, spots):
        a = S.abs(x, y, 4.5)
        S.cmd("execute positioned %s %s %s store success entity %s AbsorptionAmount float 1 if entity @e[type=minecraft:%s,distance=..0.3]" % (a + (U(p), t)), tick=12)
        S.record(p, "AbsorptionAmount", mode="final")


def saturation_and_give(S):
    """A hungry survival player under Saturation II, and an advancement granted by `/give` in the tick of the command."""
    S.rules(**{**RULES, "natural_health_regeneration": False})
    bot = S.bot("Sg", 0.5, 0, 0.5, yaw=0)
    name = "{bot:Sg}"
    S.cmd("effect give %s minecraft:hunger 20 200" % name, tick=1)
    S.cmd("effect clear %s" % name, tick=12)
    S.cmd("effect give %s minecraft:saturation 1 1" % name, tick=14)
    S.record(bot, "foodLevel", "foodSaturationLevel", tol=0.001)
    p = S.summon("zombie", 2.5, 0, 4.5, NOAI)
    S.cmd("give %s minecraft:crafting_table" % name, tick=40)
    S.cmd("execute store success entity %s AbsorptionAmount float 1 if entity %s[advancements={minecraft:story/root=true}]" % (U(p), name), tick=40)
    S.record(p, "AbsorptionAmount")


def instant_effects_with_duration(S):
    """Instant health and damage given for a few seconds, and the effects of a mob while it dies."""
    S.rules(**RULES)
    S.bot("Ie", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    a = S.summon("zombie", -2.5, 0, 2.5, NOAI)
    b = S.summon("husk", 0.5, 0, 2.5, NOAI + ",Health:3f")
    c = S.summon("cow", 2.5, 0, 2.5, NOAI + ",Health:2f")
    S.cmd("effect give %s minecraft:instant_health 1 0" % U(a), tick=4)
    S.cmd("effect give %s minecraft:instant_damage 1 0" % U(b), tick=4)
    S.cmd("effect give %s minecraft:poison 30 0" % U(c), tick=4)
    S.cmd("effect give %s minecraft:speed 30 0" % U(c), tick=4)
    for e in (a, b, c):
        S.record(e, "Health", "active_effects")


def test_command_finders(S):
    """`/test create`, then the finder subcommands on that structure: their command results."""
    S.rules(**RULES)
    S.bot("Tc", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    at = "execute positioned %d %d %d run " % S.abs(8, 0, 2)
    probes = [S.summon("zombie", -8.5 + 2 * i, 0, 2.5, NOAI) for i in range(6)]
    S.cmd(at + "test create minecraft:dev_checks 3", tick=4)
    steps = ("test resetclosest", "test resetthese", "test locate minecraft:always_pass", "test runfailed", "test clearthese", "test resetclosest")
    for i, (p, command) in enumerate(zip(probes, steps)):
        S.cmd("execute store success entity %s AbsorptionAmount float 1 run %s%s" % (U(p), at, command), tick=8 + 4 * i)
        S.record(p, "AbsorptionAmount", mode="final")
    for y in (-1, 0, 1):
        S.watch(S.bots[0][0], None, S.blk(8, y, 5), mode="final")


SCENARIOS = [
    ("ring_scheduled_ticks", ring_scheduled_ticks, 50),
    ("falling_block_tracking", falling_block_tracking, 50),
    ("if_items_unpacks_loot", if_items_unpacks_loot, 10),
    ("saved_rotation", saved_rotation, 14),
    ("motionless_projectile", motionless_projectile, 16),
    ("saturation_and_give", saturation_and_give, 46),
    ("instant_effects_with_duration", instant_effects_with_duration, 60),
    ("test_command_finders", test_command_finders, 36),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
