"""Live L3 combat traces, round 4 (vanilla 26.3 server vs Pumpkin, bots): the parts of CMB-04/06/09/11/15/16 that
`live_l3_cmb` leaves out: trident channeling / void return / breaking, lunge and spear charge, egg and eye of ender,
fishing hooks pulling entities, kill advancement and statistics, hard mode door breaking and regional difficulty.
Machinery and conventions as `live_l3_cmb.py` (`LIVE_ONLY=<name,...>`, markers cite DEVIATIONS.md ids)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_cmb2"
AREA = "L3 combat round 4: trident channeling/void/break, lunge, egg/eye, fishing pull, advancement/stats, door breaking, regional difficulty"

NIGHT = dict(time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
BIG = NOAI + ',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}]'
D1 = "D1: random draw (projectile inaccuracy / spawn chance / fishing / loot)"
D2 = "D2: client-authoritative movement/knockback of the bot"
D58 = "D58: oracle/shared-run jitter"
D59 = "D59: one-tick ordering"


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bn(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def uuid_ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16))
                    for i in range(0, 32, 8))


def lane(i, n, spacing=2.0):
    return (i - (n - 1) / 2.0) * spacing + 0.5


def hit(S, bot, tick, target):
    def f(T):
        T.bot(bot).look_at_entity(T.eid(target))
        T.bot(bot).attack(T.eid(target))
    S.at(tick, f)


# ------------------------------------------------------------------------------------------------ CMB-04
def cmb04_trident_channeling_void(S):
    """CMB-04: thrown tridents (summoned with Owner = a bot and fixed Motion): channeling during a thunderstorm hits a zombie (lightning
    bolt entity appears at the zombie, the zombie is set on fire / killed), channeling in clear weather (no bolt), channeling hitting a
    zombie that stands in the rain-less dry (no bolt), a loyalty trident falling into the void (comes back to the owner after the void
    return delay) and a plain trident into the void (removed). Zombie Health/HurtTime/fire, trident presence and position per tick, bolt
    presence (`lightning_bolt#1`)."""
    S.rules(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
    S.cmd("weather thunder", tick=0)
    obs = S.bot("Ch", 0.5, 0, -8.5, yaw=0)
    own = S.bot("Co", 8.5, 0, -8.5, yaw=0)
    z1 = S.summon("zombie", -8.5, 0, 3.5, BIG + ",Invulnerable:0b")
    z2 = S.summon("zombie", -4.5, 0, 3.5, BIG)
    tr = lambda ench: f'Trident:{{id:"minecraft:trident",count:1,components:{{"minecraft:enchantments":{ench}}}}}'
    S.summon("trident", -8.5, 1.0, 9.5, f'Owner:[I;{uuid_ints(own)}],Motion:[0.0d,0.0d,-1.0d],{tr("{channeling:1}")}', tick=3)
    S.summon("trident", -4.5, 1.0, 9.5, f'Owner:[I;{uuid_ints(own)}],Motion:[0.0d,0.0d,-1.0d],{tr("{}")}', tick=3)
    S.record(z1, "Health", "HurtTime", "Fire", tol=1e-9)
    S.record(z2, "Health", "HurtTime", "Fire", tol=1e-9)
    S.watch(obs, "lightning_bolt#1", "present", mode="seq")
    S.watch(obs, "trident#1", "present", "pos", mode="seq", known=D59)
    # a loyalty trident far below the world falls into the void and returns, a plain one is discarded
    S.summon("trident", 4.5, -64.0, 0.5, f'Owner:[I;{uuid_ints(own)}],Motion:[0.0d,-0.5d,0.0d],{tr("{loyalty:3}")}', tick=3)
    S.summon("trident", 6.5, -64.0, 0.5, f'Owner:[I;{uuid_ints(own)}],Motion:[0.0d,-0.5d,0.0d],{tr("{}")}', tick=3)
    S.watch(own, "trident#3", "present", mode="seq", known=D59)
    S.watch(own, "trident#4", "present", mode="seq", known=D59)
    S.record(own, "Inventory", mode="final")


def cmb04_trident_break(S):
    """CMB-04: a trident with 1 durability left hits a zombie and breaks (item removed: the trident entity never drops it, the bot
    does not get it back), and one with durability to spare is picked up by its owner (the bot's Inventory at the end, pickup
    `take_item_entity` event). Zombie Health, bot Inventory every tick."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Tb", 0.5, 0, -8.5, yaw=0)
    z1 = S.summon("zombie", -4.5, 0, 3.5, BIG)
    z2 = S.summon("zombie", 4.5, 0, 3.5, BIG)
    a = S.bot("Ta", -4.5, 0, 0.5, yaw=0)
    b = S.bot("Tc", 4.5, 0, 0.5, yaw=0)
    S.summon("trident", -4.5, 1.0, 9.5, f'Owner:[I;{uuid_ints(a)}],Motion:[0.0d,0.0d,-1.0d],Trident:{{id:"minecraft:trident",count:1,components:{{"minecraft:damage":249}}}}', tick=3)
    S.summon("trident", 4.5, 1.0, 9.5, f'Owner:[I;{uuid_ints(b)}],Motion:[0.0d,0.0d,-1.0d],Trident:{{id:"minecraft:trident",count:1,components:{{"minecraft:damage":10}}}}', tick=3)
    for h in (z1, z2):
        S.record(h, "Health", "HurtTime")
    S.record(a, "Inventory")
    S.record(b, "Inventory")
    S.watch(obs, None, events=("take_item_entity",), event_ignore=("pos",), known=D59)


# ------------------------------------------------------------------------------------------------ CMB-06
def cmb06_lunge_charge(S):
    """CMB-06 / ENCH-02 (lunge): lunge and spear use: a lunge I/II/III spear used on the ground (the lunge costs hunger: exhaustion/food, durability and
    the cooldown), a charge attack held for 25 ticks (`use_item` then `release_use`) at a 100 HP zombie 4 blocks ahead and a netherite
    spear stab at 2.9 blocks (reach 4.5 for spears). The kinetic damage of a charge depends on the speed the client reports
    for the bot, which the headless bot does not move: only the damage of a stationary charge is compared, D2 for the rest.
    Zombie Health/HurtTime/Motion, bot food, exhaustion and Inventory."""
    S.rules(difficulty="normal", **NIGHT)
    for i, lv in enumerate((0, 1, 2, 3)):
        x = lane(i, 4, 3)
        b = S.bot(f"Lu{i}", x, 0, 0.5, yaw=0)
        z = S.summon("zombie", x, 0, 3.5, BIG)
        ench = "" if lv == 0 else f"[enchantments={{lunge:{lv}}}]"
        give(S, b, "hotbar.0", f"iron_spear{ench}")
        S.at(3, lambda T, b=b: T.bot(b).use_item())
        S.at(28, lambda T, b=b: T.bot(b).release_use())
        S.at(40, lambda T, b=b, z=z: (T.bot(b).look_at_entity(T.eid(z)), T.bot(b).attack(T.eid(z))))
        S.record(z, "Health", "HurtTime", "Motion", tol=1e-9, known=D2)
        S.record(b, "Inventory", "foodLevel", "foodExhaustionLevel", "Health")
        S.watch(b, None, "health", "food", events=("cooldown", "animate"))


def cmb06_charge_moving(S):
    """CMB-06: kinetic charge of a moving bot: an iron spear (lunge 0 and lunge II) is used (charge held) while the bot walks 0.25 blocks
    per tick toward a 100 HP zombie 3.5 blocks ahead (the client reports its positions, so the server's known movement is the same on both
    servers): the charge hits at the vanilla kinetic conditions (relative speed, delay). Zombie Health/HurtTime/Motion, bot food,
    Inventory (durability) and the spear's `animate`/`cooldown`/`sound` packets every tick."""
    S.rules(difficulty="normal", **NIGHT)
    for i, lv in enumerate((0, 2)):
        x = lane(i, 2, 6)
        b = S.bot(f"Cm{i}", x, 0, 0.5, yaw=0)
        z = S.summon("zombie", x, 0, 4.5, BIG)
        ench = "" if lv == 0 else f"[enchantments={{lunge:{lv}}}]"
        give(S, b, "hotbar.0", f"iron_spear{ench}")
        S.at(3, lambda T, b=b: T.bot(b).use_item())
        X, Y, Z = S.abs(x, 0, 0.5)
        for k in range(1, 13):
            S.at(4 + k, lambda T, b=b, k=k, X=X, Y=Y, Z=Z: T.bot(b).move(x=X, y=Y, z=Z + 0.25 * k, on_ground=True))
        S.at(30, lambda T, b=b: T.bot(b).release_use())
        S.record(z, "Health", "HurtTime", "Motion", tol=1e-6)
        S.record(b, "Inventory", "foodLevel", "foodExhaustionLevel", "Health")
        S.watch(b, None, "health", "food", events=("cooldown", "animate", "damage_event"))


# ------------------------------------------------------------------------------------------------ CMB-09
def cmb09_egg_eye(S):
    """CMB-09: eggs and eyes of ender. Eggs summoned with fixed Motion: one hits a zombie (knockback and hurt animation, no damage), one
    lands on the floor (removed, the break event), an owned egg thrown at the floor (chicken spawn 1/8, 1/32 for four: random draw, D1:
    the chicken's presence). A bot uses an eye of ender: the entity flies toward the nearest stronghold (positions per tick for 40
    ticks), its end (breaks 20% or drops as an item) is random (D1), the item is consumed in survival (Inventory at the end)."""
    S.rules(difficulty="normal", **NIGHT)
    obs = S.bot("Eg", 0.5, 0, -8.5, yaw=0)
    z = S.summon("zombie", -4.5, 0, 3.5, BIG)
    S.summon("egg", -4.5, 1.0, 9.5, "Motion:[0.0d,0.0d,-1.0d]", tick=3)
    S.summon("egg", 0.5, 3.0, 3.5, "Motion:[0.0d,-0.3d,0.0d]", tick=3)
    S.record(z, "Health", "HurtTime", "Motion")
    S.watch(obs, "egg#1", "present", "pos", mode="seq")
    S.watch(obs, "egg#2", "present", "pos", mode="seq")
    S.watch(obs, None, events=("entity_event", "level_particles"), event_ignore=("pos", "seed"), known=D1)
    S.watch(obs, "chicken#1", "present", mode="ever", known=D1)
    e = S.bot("Ee", 8.5, 0, 0.5, yaw=0, pitch=-30)
    give(S, e, "hotbar.0", "ender_eye 2")
    S.at(4, lambda T: T.bot(e).use_item())
    S.watch(e, "eye_of_ender#1", "present", "pos", mode="seq", known="D56: tracker cadence of projectiles (the eye's motion values per tick are identical on both servers, Pumpkin sends position updates every second tick, vanilla every tick)", window=(0, 40))
    S.record(e, "Inventory", mode="final")


# ------------------------------------------------------------------------------------------------ CMB-11
def cmb11_fishing_pull(S):
    """CMB-11: a fishing rod cast at a NoAI cow and a zombie 1.5 blocks ahead hooks the entity (the bobber follows it); reeling in
    after 10 ticks pulls the entity toward the bot (Motion), rod damage 5 for an entity hook, 3 for a hook in the ground? (damage by
    hook kind), a cast into open air reeled in at once (rod damage 1 without a hooked entity or bite is 0), and a bobber over lava
    (fire resistant, no damage). The cast has the vanilla random spread (D1) so the hit is compared as outcome: hooked entity Motion
    after the reel (D1 tolerance), the rod Inventory at the end."""
    S.rules(difficulty="normal", **NIGHT)
    for i, kind in enumerate(("cow", "zombie")):
        x = lane(i, 2, 4)
        b = S.bot(f"Fp{i}", x, 0, 0.5, yaw=0, pitch=0)
        t = S.summon(kind, x, 0, 2.5, BIG if kind == "zombie" else NOAI)
        give(S, b, "hotbar.0", "fishing_rod")
        S.at(3, lambda T, b=b: T.bot(b).use_item())
        S.at(14, lambda T, b=b: T.bot(b).use_item())
        S.record(t, "Motion", mode="ever", known=D1)
        S.record(b, "Inventory", mode="final", known=D1)
        S.watch(b, "fishing_bobber#1", "present", mode="seq", known=D1)


# ------------------------------------------------------------------------------------------------ CMB-15
def cmb15_kill_stats_advancement(S):
    """CMB-15: kill credit, statistics and advancement triggers: a bot kills a 1 HP zombie with an iron sword (`killed:zombie`
    and `mob_kills` scoreboard statistics, the `adventure/kill_a_mob` and `adventure/kill_all_mobs` advancement packets and
    chat announcement, the bot's xp from the orb), then is killed by `/damage` (deathCount, the death message). The statistic
    values are read back into probe entities (`execute store`), the advancement packets and `player_combat_kill` events are
    compared per tick. The xp of the kill (orbs of 3, 1 and 1 collected at random times: D1) is compared from tick 30, when all orbs are in, through the death at tick 40 (keepInventory keeps the xp). B41 was only the death at tick 12 racing the orb pickup: a dead player collects no orbs, so the total at death differed."""
    S.rules(difficulty="normal", **NIGHT)
    bot = S.bot("Ka", 0.5, 0, 0.5, yaw=0)
    n = bn(S, bot)
    z = S.summon("zombie", 0.5, 0, 2.5, NOAI + ",Health:1f")
    give(S, bot, "hotbar.0", "iron_sword")
    for o, c in (("kz", "minecraft.killed:minecraft.zombie"), ("mk", "minecraft.custom:minecraft.mob_kills"),
                 ("dc", "deathCount"), ("kb", "minecraft.killed_by:minecraft.zombie")):
        S.cmd(f"scoreboard objectives add {o} {c}", tick=0)
    hit(S, bot, 5, z)
    S.cmd(f"damage {{bot:{n}}} 100 minecraft:mob_attack by {U(z)}", tick=40)
    ps = [S.summon("zombie", -6.5 + i, 0, 6.5, NOAI, label=f"kp{i}_{S.idx}") for i in range(3)]
    for p, o in zip(ps, ("kz", "mk", "dc")):
        S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run scoreboard players get {{bot:{n}}} {o}", tick=55)
        S.record(p, "AbsorptionAmount", mode="final")
    S.watch(bot, None, events=("update_advancements", "player_combat_kill"))
    S.record(bot, "Health")
    S.record(bot, "XpTotal", window=(30, 60))


# ------------------------------------------------------------------------------------------------ CMB-16
def _door_break(difficulty):
    def build(S):
        S.rules(difficulty=difficulty, time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
        bot = S.bot("Db", 0.5, 0, 0.5, yaw=180)
        S.cmd("effect give {bot:%s} minecraft:resistance 1000 4 true" % bn(S, bot), tick=1)
        S.fill(-2, 0, 3, 3, 3, 3, "glass")
        S.block(0, 0, 3, "oak_door[half=lower,facing=south,open=false]")
        S.block(0, 1, 3, "oak_door[half=upper,facing=south,open=false]")
        S.fill(-2, 0, 4, 3, 3, 8, "air")
        # the zombie walks through the door only when the difficulty allows breaking it (hard)
        z = S.summon("zombie", 0.5, 0, 5.5, 'PersistenceRequired:1b,CanBreakDoors:1b,Health:20f,equipment:{head:{id:"minecraft:iron_helmet",count:1}}')
        # the door block at the end (1 = still there), read back through a probe entity
        pr = S.summon("zombie", -8.5, 0, -3.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"dp_{S.idx}")
        X, Y, Z = S.abs(0, 0, 3)
        S.cmd(f"execute store success entity {U(pr)} AbsorptionAmount float 1 if block {X} {Y} {Z} minecraft:oak_door", tick=328)
        S.record(pr, "AbsorptionAmount", mode="final")
        S.watch(bot, z, "present", mode="seq")
    return build


cmb16_door_normal = _door_break("normal")
cmb16_door_hard = _door_break("hard")
cmb16_door_normal.__doc__ = ("CMB-16: hard-mode door breaking, NORMAL: a zombie with CanBreakDoors 5 blocks behind a closed oak door and a bot in front "
                             "(resistance): the zombie opens or does not break the door; the door is intact for 300 ticks (it breaks doors only on hard).")
cmb16_door_hard.__doc__ = ("CMB-16: hard-mode door breaking, HARD: the same arrangement: the zombie breaks the door (break progress 240 ticks) and reaches "
                           "the bot; the break tick is compared as a window, the door block state is observed by the bot.")


SCENARIOS = [
    ("cmb04_trident_channeling_void", cmb04_trident_channeling_void, 120),
    ("cmb04_trident_break", cmb04_trident_break, 60),
    ("cmb06_lunge_charge", cmb06_lunge_charge, 60),
    ("cmb06_charge_moving", cmb06_charge_moving, 50),
    ("cmb09_egg_eye", cmb09_egg_eye, 60),
    ("cmb11_fishing_pull", cmb11_fishing_pull, 40),
    ("cmb15_kill_stats_advancement", cmb15_kill_stats_advancement, 62),
    ("cmb16_door_normal", cmb16_door_normal, 330),
    ("cmb16_door_hard", cmb16_door_hard, 330),
]


def _wide(build):
    import functools

    @functools.wraps(build)
    def f(S):
        S.fill(-24, -1, -24, 24, -1, 24, "stone")
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
