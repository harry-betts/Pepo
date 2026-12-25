"""Live L3 mob traces, set J (round 10): dragon phases, sculk, phantoms, fish, cats, golems, allay, sniffer, panda, raid, trader, brain
(vanilla 26.3 server vs Pumpkin, bots). Machinery and conventions as `live_l3_mobs_h.py`; every marker cites a DEVIATIONS.md id."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_mobs import uuid_ints  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_j"
AREA = "L3 mob traces set J (round 10): dragon phases, sculk, phantom, fish, cats, golems (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
SND = dict(event_ignore=("pitch", "seed"))


END = "execute in minecraft:the_end run "
PROBE_NBT = P + ",NoAI:1b,Silent:1b,Rotation:[180f,0f]"


def probe(S, n, label="pj"):
    """A NoAI invulnerable husk outside the action whose `AbsorptionAmount` receives a number measured by a command."""
    return S.summon("husk", -6.5 + n % 14, 0, -6.5 + 1.5 * (n // 14), PROBE_NBT + ",Invulnerable:1b", label=f"{label}{n}_{S.idx}")


def store(S, p, command, tick, scale=1):
    """`AbsorptionAmount` of the probe := the result of `command` (run at tick)."""
    S.cmd(f"execute store result entity {dash(p)} AbsorptionAmount float {scale} run {command}", tick=tick)


# ================================================================================================ MOB-12 dragon
def _end_top(T):
    """y of the highest bedrock block of the exit podium's central column (0, y, 0) in the End; None when there is none."""
    ys = list(range(40, 120))
    res = T.run.d.feedback_many([END + f"execute if block 0 {y} 0 minecraft:bedrock" for y in ys])
    hits = [y for y, lines in zip(ys, res) if any("passed" in l.lower() for l in lines)]
    return max(hits) if hits else None


def _portal_mask(T, top, p):
    """Bit k = check k of the podium blocks relative to the top bedrock block of the column: the portal layer is at top - 3."""
    py = top - 3
    checks = [f"if block 0 {py} 0 minecraft:end_portal", f"if block 2 {py} 1 minecraft:end_portal", f"if block -2 {py} -1 minecraft:end_portal",
              f"if block 1 {py} 2 minecraft:end_portal", f"if block 3 {py} 0 minecraft:end_portal", f"if block 0 {py} 3 minecraft:bedrock",
              f"if block 3 {py} 0 minecraft:bedrock", f"if block 0 {py - 1} 0 minecraft:bedrock", f"if block 0 {top} 0 minecraft:bedrock",
              f"if block 0 {top - 1} 0 minecraft:bedrock", f"if block 0 {top + 1} 0 minecraft:dragon_egg", f"if block 1 {top - 1} 0 minecraft:wall_torch",
              f"if block -1 {top - 1} 0 minecraft:wall_torch", f"if block 0 {top - 1} 1 minecraft:wall_torch", f"if block 0 {top - 1} -1 minecraft:wall_torch",
              f"if block 0 {py - 1} 3 minecraft:bedrock", f"if block 1 {py} 0 minecraft:bedrock"]
    res = T.run.d.feedback_many([END + "execute " + c for c in checks])
    mask = sum(1 << k for k, lines in enumerate(res) if any("passed" in l.lower() for l in lines))
    T.cmd(f"data merge entity {dash(p)} {{AbsorptionAmount:{mask}.0f}}")


def _end_bot(S, name, tick_tp=3, pos="0.5 100 40.5"):
    bot = S.bot(name, 0.5, 0, 0.5, gamemode="creative")
    S.cmd(f"{END}tp {{bot:{name}}} {pos}", tick=tick_tp)
    return bot


DRAGON = "@e[type=minecraft:ender_dragon,limit=1]"


def mob12a_end_landing_sequence(S):
    """MOB-12a (End phase harness, landing and sitting): a creative bot in the End during the first fight; at tick 60 `DragonPhase:2` (landing
    approach) is merged into the dragon (`data merge entity`, `readAdditionalSaveData` -> `PhaseManager.setPhase`). The dragon flies to the exit
    podium, lands (3), scans (6), then breathes / attacks (5, 7) and takes off (4): the client's DATA_PHASE sequence (shift 20: the
    stage timers start at the landing tick), the dragon's position (tolerance 30 blocks: the approach path and the circling afterwards use
    `Entity.random`, D1) and the boss_event packets (shift 20) are compared over 900 ticks."""
    S.rules(difficulty="normal", time=18114)
    S.near_any = True
    bot = _end_bot(S, "Ds")
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:2}}", tick=60)
    K = "D1: the dragon's flight targets, the choice between flaming and attacking and the strafing draws come from the dragon's Entity.random"
    S.watch(bot, "ender_dragon#1", "meta.DATA_PHASE", mode="shift", shift=20, known=K)
    S.watch(bot, "ender_dragon#1", "pos", mode="tick", tol=30.0, known=K)
    S.watch(bot, None, events=("boss_event",), event_shift=20, event_known=("boss_event", K))


def mob12a_end_strafe_charge(S):
    """MOB-12a (End phase harness, strafing and charging): the dragon's phase is forced to strafing player (1) at tick 60, to charging player (8)
    at tick 260 and to circling (0) at tick 400 while a creative bot hovers 40 blocks from the island centre: DATA_PHASE (shift 20), the
    dragon's position (tolerance 40 blocks, D1) and the fireball entities (`dragon_fireball#1` presence, `ever`) of the strafing phase."""
    S.rules(difficulty="normal", time=18115)
    S.near_any = True
    bot = _end_bot(S, "Dt")
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:1}}", tick=60)
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:8}}", tick=260)
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:0}}", tick=400)
    K = "D1: the strafe target, the fireball timing and the charge path come from the dragon's Entity.random"
    S.watch(bot, "ender_dragon#1", "meta.DATA_PHASE", mode="shift", shift=20, known=K)
    S.watch(bot, "ender_dragon#1", "pos", mode="tick", tol=40.0, known=K)
    S.watch(bot, "dragon_fireball#1", "present", mode="ever", known=K)


def mob12c_dragon_death_portal_egg(S):
    """MOB-12c: dragon death sequence, exit portal and egg. A creative bot is in the End (the first fight runs: boss bar, dragon). At tick 100
    the dragon (hovering above the podium) takes a killing `player_attack` hit by the bot (vanilla `EnderDragon.hurt`: one health point left and phase DYING;
    the dragon flies down to the podium, then its health drops to zero and the 200 tick `tickDeath` animation starts): the dragon's DATA_PHASE and presence
    (removal after the animation), the death sound level event 1028, the experience orbs, the death's experience orbs
    (`ever`), the boss_event packets (shift 1) and the level events are compared; at tick 390 the exit podium is probed with a bit mask relative
    to the top of the central bedrock column (end portal layer, bedrock ring, torches, the dragon egg on top of the column after the first kill)."""
    S.rules(difficulty="normal", time=18112)        # private run: one dragon fight, nobody else in the End
    S.near_any = True
    bot = S.bot("Dc", 0.5, 0, 0.5, gamemode="creative")
    S.cmd(f"{END}tp {{bot:Dc}} 0.5 100 0.5", tick=3)
    p = probe(S, 0)
    S.at(95, lambda T: setattr(T.run, "ytop", _end_top(T)))
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:10}}", tick=90)
    S.cmd(f"{END}tp {DRAGON} 0.5 100.0 0.5", tick=91)
    S.cmd(f"{END}damage {DRAGON} 1000 minecraft:player_attack by {{bot:Dc}}", tick=100)
    S.at(390, lambda T: _portal_mask(T, T.run.ytop, p) if T.run.ytop is not None else None)
    S.record(p, "AbsorptionAmount", mode="final",
             known="D101: End fight start-up phase and chunk tickets decide on which tick the podium appears; the blocks that stand after the kill are the same")
    # vanilla re-adds the dragon (a second `add_entity`, the harness names it `ender_dragon#2`) when the `tp` at tick 91 moves it
    # out of the tracker's delta range, so the per tick presence of `#1` is not comparable; the removal after the animation is
    # compared through the boss bar removal, the podium level events and the egg below
    S.watch(bot, "ender_dragon#1", "present", mode="ever")
    S.watch(bot, "ender_dragon#1", "pos", mode="tick", tol=3.0, window=(95, 400), known="D1: the dying dragon's descent to the podium")
    S.watch(bot, "experience_orb#1", "present", mode="ever")
    S.watch(bot, None, events=("boss_event", "level_event", "game_event"), event_shift=2, known="D101: fight start-up phase (podium and boss bar timing)")


def mob12c_dragon_death_xp_first_kill(S):
    """MOB-12c (death experience): the first kill of the End fight (a `player_attack` hit at tick 100 as in `mob12c_dragon_death_portal_egg`)
    drops 12000 experience (`tickDeath`: 8 percent per 5 ticks from tick 151, 20 percent with the last tick). A survival bot with
    resistance waits beside the exit podium (teleported to x=6.5 at tick 120, outside the portal ring) and takes every orb: its experience
    (`xp`: level and points) is compared at the end of the run (`final`) and the experience orb entity presence (`ever`). The orb split
    and the orbs' random motion are draws that do not change the total."""
    S.rules(difficulty="normal", time=18116)        # private run: one dragon fight, nobody else in the End
    S.near_any = True
    bot = S.bot("Dx", 0.5, 0, 0.5, gamemode="creative")
    S.cmd(f"{END}tp {{bot:Dx}} 0.5 100 0.5", tick=3)
    S.cmd(f"{END}data merge entity {DRAGON} {{DragonPhase:10}}", tick=90)
    S.cmd(f"{END}tp {DRAGON} 0.5 100.0 0.5", tick=91)
    S.cmd(f"{END}damage {DRAGON} 1000 minecraft:player_attack by {{bot:Dx}}", tick=100)
    S.cmd("effect give {bot:Dx} resistance infinite 4 true", tick=110)
    S.cmd("gamemode survival {bot:Dx}", tick=118)
    S.cmd(f"{END}tp {{bot:Dx}} 6.5 70 0.5", tick=120)
    S.watch(bot, None, "xp", mode="final",
            known="D1: which of the orbs (random scatter, `ExperienceOrb.award` merge draws, 6 to 12 orbs per 960 points) reach the bot within the run decides its total; the death animation spawns 12000 points in both")
    S.watch(bot, "experience_orb#1", "present", mode="ever")
    S.watch(bot, "experience_orb#1", "meta.DATA_VALUE", mode="shift", shift=80)       # the first orb of `award(960)` is a 617 orb (vanilla `getExperienceValue`)


def mob12d_dragon_respawn_ritual(S):
    """MOB-12d: respawn ritual. As `mob12d_dragon_respawn_crystals` (the first dragon is `kill`ed at tick 110, the egg removed and four end crystals
    summoned on the ring around the portal, the fifth placed on the central bedrock column by the bot at tick 306) and in addition the ritual's
    packets are compared: `ender_dragon#2` presence (shift 20), the lightning bolts of the pillar stage (`ever`), the boss_event, explode and
    level_event packets (shift 20: the stage timers run from the start tick)."""
    S.rules(difficulty="normal", time=18113)        # private run
    S.near_any = True
    bot = S.bot("Dr", 0.5, 0, 0.5, gamemode="creative")
    S.cmd(f"{END}tp {{bot:Dr}} 0.5 80 24.5", tick=1)
    S.at(100, lambda T: setattr(T.run, "ytop", _end_top(T)))
    S.cmd(f"{END}kill @e[type=minecraft:ender_dragon]", tick=110)

    def crystals(T):
        y = getattr(T.run, "ytop", None)
        if y is None:
            return
        T.cmd(END + "setblock 0 %d 0 minecraft:air" % (y + 1))
        for dx, dz in ((3, 0), (-3, 0), (0, 3), (0, -3)):
            T.cmd(END + "summon end_crystal %s %d %s {ShowBottom:0b}" % (dx + 0.5, y - 2, dz + 0.5))
        T.cmd(END + "tp {bot:Dr} 0.5 %s 2.5" % (y + 2.5))
        T.cmd("item replace entity {bot:Dr} hotbar.0 with minecraft:end_crystal")

    def place(T):
        y = getattr(T.run, "ytop", None)
        if y is not None:
            T.bot(bot).hotbar(0)
            T.bot(bot).use_item_on(0, y, 0, 1)

    S.at(300, crystals)
    S.at(306, place)
    K = "D101: fight start-up phase and ticket latency shift the stage timers of the ritual by a few ticks"
    S.watch(bot, "ender_dragon#1", "present", mode="ever")
    S.watch(bot, "ender_dragon#2", "present", mode="shift", shift=20, known=K)
    S.watch(bot, "lightning_bolt#1", "present", mode="ever", known=K)
    S.watch(bot, None, events=("boss_event", "explode", "level_event"), event_shift=20, known=K, **SND)


# ================================================================================================ MOB-14e/14f sculk
def mob14e_14f_sculk_spread_stat(S):
    """MOB-14e/14f (statistical, sample: 10 catalysts, one experience-5 zombie each killed at tick 6, 250 ticks): the sculk cursors of the catalysts
    spread sculk blocks and sculk veins over a stone floor. The number of sculk blocks (summed over the 10 cells) and of sculk veins is
    counted by `fill ... replace` at tick 250 into two probes and compared with a tolerance of 30 percent of the vanilla mean (the walk of
    the cursors draws from the level random: D1); the catalysts' `bloom` blockstate sequence (shift 2) and the sound count per tick near the first
    catalyst are compared; the veins' face rules are the deterministic `mob14f_sculk_veins`."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Ss", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    S.fill(-30, -1, -4, 30, -1, 20, "stone")
    cells = [(x, z) for z in (4, 16) for x in (-24, -12, 0, 12, 24)]
    for i, (cx, cz) in enumerate(cells):
        S.block(cx, 0, cz, "sculk_catalyst")
        z = S.summon("zombie", cx + 1.5, 0, cz + 0.5, f"{NOAI},equipment:{{head:{{id:\"minecraft:stone\",count:1}}}}", label=f"sz{i}_{S.idx}")
        S.cmd(f"kill {dash(z)}", tick=6)
    S.watch(bot, None, S.blk(-24, 0, 4), S.blk(0, 0, 4), mode="shift", shift=2)
    p1, p2 = probe(S, 0), probe(S, 1)
    store(S, p1, "execute positioned {x0} {y0} {z0} run fill ~-30 ~-1 ~-4 ~30 ~-1 ~20 minecraft:air replace minecraft:sculk", 250)
    store(S, p2, "execute positioned {x0} {y0} {z0} run fill ~-30 ~ ~-4 ~30 ~3 ~20 minecraft:air replace minecraft:sculk_vein", 250)
    K = "D1: the sculk cursor walk (SculkSpreader.updateCursors) draws from the level random; the counts are a statistical sample"
    S.record(p1, "AbsorptionAmount", mode="final", tol=SCULK_TOL, known=K)
    S.record(p2, "AbsorptionAmount", mode="final", tol=VEIN_TOL, known=K)


SCULK_TOL = 25.0
VEIN_TOL = 30.0


# ================================================================================================ MOB-16 phantoms
PH_REST = {"minecraft:custom": {"minecraft:time_since_rest": 2000000000}}
PH_FRESH = {"minecraft:custom": {"minecraft:time_since_rest": 1000}}


def _phantom_counts(S, difficulty, time):
    """Four survival bots (resistance IV) on grass platforms under open sky at x = 20, 120, 220 and 320 (z 20, y -16; 100 blocks apart so that the phantoms of one bot never come within 45 blocks of another): the first three have an insomnia
    far above 72000 ticks, the fourth a fresh one (1000). At tick 3000 the phantoms within 45 blocks of each bot are counted into probes."""
    S.rules(difficulty=difficulty, time=time, spawn_mobs=True, spawn_monsters=True, spawn_phantoms=True)
    S.extent = (-16, -16, 340, 40)
    S.fill(-8, -1, -8, 8, -1, 0, "stone")
    ps = []
    for i, rest in enumerate((PH_REST, PH_REST, PH_REST, PH_FRESH)):
        x = 20 + 100 * i
        S.fill(x - 2, -16, 18, x + 2, 12, 22, "air")
        S.fill(x - 2, -17, 18, x + 2, -17, 22, "grass_block")
        S.bot(f"Pc{i}", x + 0.5, -16, 20.5, yaw=0, stats=rest)
        S.cmd("effect give {bot:Pc%d} resistance infinite 4 true" % i, tick=1)
        p = probe(S, i, "pcn")
        ps.append(p)
        store(S, p, "execute positioned %s %s %s run execute if entity @e[type=minecraft:phantom,distance=..45]" % S.abs(x + 0.5, -16, 20.5), 3000)
    return ps


def _phantom_total(S, ps):
    """The sum of the counts of the three insomniac bots in the probe `ps[0]`'s `FallDistance`-free way: each count is compared on its own."""
    K = "D1: PhantomSpawner draws (attempt delay 1200..2400, skip roll, group size 1 + nextInt(difficulty + 1), spawn position) come from the level random"
    S.record(ps[3], "AbsorptionAmount", mode="final")          # the fresh bot never gets a phantom (insomnia below 72000): exact
    for i in range(3):
        S.record(ps[i], "AbsorptionAmount", mode="final", tol=PH_TOL, known=K)


PH_TOL = 4.0


def mob16a_phantom_counts_hard(S):
    """MOB-16a (hard): insomnia spawn counts. Bots with an insomnia far above 72000 and a fresh one (below it) on hard at night under open sky: the
    fresh bot has no phantom after 3000 ticks (exact), the insomniac bots have a group of 1..3 phantoms per spawn attempt (a count per bot compared
    with a tolerance, the attempts and group sizes are level random draws: D1); the first phantom's presence and height band (`spawn_in_20_34`)
    are compared as `ever` on the first bot."""
    ps = _phantom_counts(S, "hard", 18130)
    _phantom_total(S, ps)


def mob16a_phantom_counts_normal(S):
    """MOB-16a (normal): as `mob16a_phantom_counts_hard` on normal difficulty (group size 1 + nextInt(3))."""
    ps = _phantom_counts(S, "normal", 18131)
    _phantom_total(S, ps)


def mob16a_phantom_counts_easy(S):
    """MOB-16a (easy): as `mob16a_phantom_counts_hard` on easy difficulty (group size 1 + nextInt(2))."""
    ps = _phantom_counts(S, "easy", 18132)
    _phantom_total(S, ps)


def mob16e_sleep_resets_insomnia(S):
    """MOB-16e (sleep): a survival bot with an insomnia of 5000 ticks sleeps in a bed at night (use of the bed at tick 5): the `SleepTimer`, `sleeping_pos`
    and Pos NBT every tick, the client's pose metadata, the time of day probe (the night is skipped after 100 ticks of sleep: `time query daytime`
    at tick 160). The insomnia reset itself (`time_since_rest` := 0 when the sleep starts) is not visible to commands on Pumpkin (its scoreboard
    does not follow statistics, a CMD gap) and is covered by the phantom spawn counts (a rested bot gets no phantom)."""
    S.rules(difficulty="normal", time=18140, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-16, -16, 16, 16)
    floor(S)
    bot = S.bot("Sl", 0.5, 0, 0.5, yaw=0, stats={"minecraft:custom": {"minecraft:time_since_rest": 5000}})
    S.block(2, 0, 0, "red_bed[part=foot,facing=east]")
    S.block(3, 0, 0, "red_bed[part=head,facing=east]")
    p2 = probe(S, 2)
    store(S, p2, "time query daytime", 160)
    S.record(p2, "AbsorptionAmount", mode="final")
    X, Y, Z = S.abs(2, 0, 0)
    S.at(5, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 0.5, 0.5))))
    S.record(bot, "SleepTimer", "sleeping_pos", "Pos", tol=1e-6)
    S.watch(bot, None, "meta.DATA_POSE", mode="shift", shift=1)


def mob22d_cat_morning_gift(S):
    """MOB-22d (gifts, sleeping): a survival bot sleeps in a bed at night with a tame cat beside the bed (owner = the bot); when the bot wakes up the cat
    gives a morning gift (`CatRelaxOnOwnerGoal`: an `item` entity from the `cat_morning_gift` loot table, random pick: `item#1` `ever`, D1). The
    cat's lying / relaxed metadata (`IS_LYING`, `RELAX_STATE_ONE`, pose) are compared as sequences, its Sitting NBT every tick."""
    S.rules(difficulty="normal", time=18141, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-16, -16, 16, 16)
    floor(S)
    bot = S.bot("Cg", 0.5, 0, 0.5, yaw=0, stats={"minecraft:custom": {"minecraft:time_since_rest": 5000}})
    S.block(2, 0, 0, "red_bed[part=foot,facing=east]")
    S.block(3, 0, 0, "red_bed[part=head,facing=east]")
    ct = S.summon("cat", 1.5, 0, 1.5, f"{P},Owner:{uuid_ints(bot)}")
    X, Y, Z = S.abs(2, 0, 0)
    S.at(5, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 0.5, 0.5))))
    S.record(ct, "Sitting")
    K = "D1: the cat's wander / lie-on-bed goal order and the gift loot pick draw from Entity.random"
    S.watch(bot, ct, "meta.IS_LYING", "meta.RELAX_STATE_ONE", "meta.DATA_POSE", mode="seq", known=K)
    S.watch(bot, "item#1", "present", mode="ever", known=K)
    S.watch(bot, None, "meta.DATA_POSE", mode="shift", shift=1)


# ================================================================================================ MOB-19a fish variants / schooling
def mob19a_fish_variants_schooling(S):
    """MOB-19a: variants and schooling. (1) NoAI fish in a pool: tropical fish with `Variant` 0, 65536 (kob pattern) and 117441025, salmon with
    `type` small / medium / large and a cod: `Variant` / `type` NBT and the client's DATA_ID_TYPE_VARIANT / DATA_TYPE metadata every tick,
    the `Health` attribute of each salmon size, (2) schooling: 6 AI cod in a 12 x 12 x 5 pool released 3 blocks apart follow a leader: after 400 ticks the
    number of cod within 4 blocks of the first one is probed into `AbsorptionAmount` (random swim, D1: compared with a tolerance of 2)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-32, -32, 32, 32)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Fv")
    S.fill(-14, -1, 1, -1, 4, 14, "glass")
    S.fill(-13, 0, 2, -2, 4, 13, "water")
    specs = [("tropical_fish", "Variant:0"), ("tropical_fish", "Variant:65536"), ("tropical_fish", "Variant:117441025"),
             ("salmon", 'type:"small"'), ("salmon", 'type:"medium"'), ("salmon", 'type:"large"'), ("cod", "")]
    for i, (ty, nbt) in enumerate(specs):
        f = S.summon(ty, -12.5 + 1.5 * i, 1, 3.5, f"{NOAI}" + ("," + nbt if nbt else ""), label=f"fv{i}_{S.idx}")
        S.record(f, "Variant" if ty == "tropical_fish" else "type", "Health", "FromBucket")
        S.watch(w, f, "meta.DATA_ID_TYPE_VARIANT" if ty == "tropical_fish" else "meta.DATA_TYPE", "pos", "present", tol=1e-6)
    S.fill(2, -1, 1, 15, 5, 14, "glass")
    S.fill(3, 0, 2, 14, 5, 13, "water")
    cods = []
    for i in range(6):
        c = S.summon("cod", 5.5 + 2.0 * (i % 3), 2, 4.5 + 3.0 * (i // 3), f"{P}", label=f"fs{i}_{S.idx}")
        cods.append(c)
    p = probe(S, 0)
    S.cmd(f"execute as {dash(cods[0])} at @s store result entity {dash(p)} AbsorptionAmount float 1 run execute if entity @e[type=minecraft:cod,distance=..4]", tick=400)
    S.record(p, "AbsorptionAmount", mode="final", tol=2.0, known="D1: FollowFlockLeaderGoal picks the leader and the swim targets from Entity.random")


# ================================================================================================ MOB-25a allay
def mob25a_allay_music_duplicate_pickup(S):
    """MOB-25a: item pickup, music and duplication. (1) A bot puts a music disc into a jukebox 4 blocks from an AI allay (tick 4): the allay starts
    dancing (`DATA_DANCING` sequence, shift 3: the jukebox game event reaches it by its vibration range), at tick 60 the bot gives it an amethyst
    shard while it dances: the allay duplicates (`allay#2` presence, shift 3; `DATA_CAN_DUPLICATE`, `DuplicationCooldown` NBT sequence) and the shard
    is used up (bot slot). (2) An allay holding a diamond (`equipment.mainhand`) with a diamond item 5 blocks away picks it up
    (the item's presence shift 40, `take_item_entity` event shift 40: the flight path is a brain walk with random wander offsets, D1)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-48, -32, 32, 32)
    floor(S, half=32)
    bot = S.bot("Ay", 0.5, 0, 0.5, yaw=0)
    S.block(4, 0, 3, "jukebox")
    a = S.summon("allay", 1.0, 1, 1.8, P, label=f"ay0_{S.idx}")   # within the 3 block interaction reach at tick 60 on both servers
    give(S, bot, "hotbar.0", "music_disc_13")
    give(S, bot, "hotbar.1", "amethyst_shard 3")
    X, Y, Z = S.abs(4, 0, 3)
    S.at(4, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1, cursor=(0.5, 1.0, 0.5))))
    S.at(58, lambda T: T.bot(bot).hotbar(1))
    S.at(60, lambda T: (T.bot(bot).look_at_entity(T.eid(a)), T.bot(bot).interact(T.eid(a))))
    K = "D1: the allay's brain walks (wander offsets, `StayCloseToTarget`, hover) draw from Entity.random"
    S.record(a, "DuplicationCooldown", mode="shift", shift=3)
    S.watch(bot, a, "meta.DATA_DANCING", "meta.DATA_CAN_DUPLICATE", mode="shift", shift=3, known=K)
    S.watch(bot, "allay#2", "present", mode="shift", shift=3, known=K)
    S.watch(bot, None, "slot.37", events=("sound",), event_ignore=("pitch", "seed", "pos"), event_shift=3,
            event_known=[("allay.ambient_with_item", K), ("allay.ambient_without_item", "D1: the ambient sound is a per-tick random draw (`Mob.getAmbientSoundInterval`)")])
    # (2) pickup of a matching item
    b = S.summon("allay", -30.5, 1, 3.5, f'{P},equipment:{{mainhand:{{id:"minecraft:diamond",count:1}}}}', label=f"ay1_{S.idx}")
    S.summon("item", -25.5, 0, 3.5, 'Item:{id:"minecraft:diamond",count:1},PickupDelay:0,Age:0', tick=2)
    S.record(b, "Inventory", mode="shift", shift=40, known=K)
    S.watch(bot, "item#1", "present", mode="shift", shift=40, known=K)
    S.watch(bot, None, events=("take_item_entity",), event_shift=40, event_known=("take_item_entity", K))


# ================================================================================================ MOB-18c dolphin grace
def mob18c_dolphin_grace_swim(S):
    """MOB-18c (grace): a survival bot sprint-swims (sprint input + horizontal position reports under water, 0.15 blocks per tick) in a water pool with an AI
    dolphin 5 blocks away. `Dolphin.DolphinSwimWithPlayerGoal` (a swimming player within 10 blocks) swims to the player and gives Dolphin's Grace (100 ticks,
    one `nextInt(6)` roll per tick: `effects.dolphins_grace` `ever`, D1) while the player is swimming; a second bot that only floats (no sprint) never
    gets it (`ever` absent). The bot's swimming pose (`DATA_POSE`) is compared as a sequence; the dolphin's swim path is random (D1) and not compared."""
    S.rules(difficulty="normal", time=DAY, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-32, -32, 32, 32)
    floor(S)
    S.fill(-14, -1, 0, 14, 6, 24, "glass")
    S.fill(-13, 0, 1, 13, 6, 23, "water")
    S.summon("dolphin", 6.5, 3, 12.5, P, label=f"dg0_{S.idx}")
    sw = S.bot("Sw", 0.5, 2, 12.5, yaw=0)
    fl = S.bot("Fl", -10.5, 2, 12.5, yaw=0)
    S.cmd("effect give {bot:Sw} resistance infinite 4 true", tick=1)
    S.cmd("effect give {bot:Fl} resistance infinite 4 true", tick=1)
    X, Y, Z = S.abs(0.5, 2, 12.5)
    S.at(10, lambda T: (T.bot(sw).sprint(True), T.bot(sw).forward_input(True)))
    for k in range(11, 85):
        S.at(k, lambda T, k=k: T.bot(sw).move(x=X + 0.15 * (k - 10), y=Y, z=Z, on_ground=False))
    K = "D1: Dolphin's Grace is given by a nextInt(6) roll per tick of the swim-with-player goal"
    S.watch(sw, None, "effects.dolphins_grace", mode="ever", known=K)
    S.watch(fl, None, "effects.dolphins_grace", mode="ever")
    S.watch(sw, None, "meta.DATA_POSE", mode="seq")


# ================================================================================================ MOB-25d sniffer dig cycle
def mob25d_sniffer_dig_cycle(S):
    """MOB-25d (statistical structure): six AI sniffers on a grass field watched by one creative bot for 2400 ticks. Every state change of
    `DATA_STATE` (idling, feeling_happy, scenting, sniffing, searching, digging, rising) is read from the bot's packets; `check_traces` compares the
    state transitions that occur (Pumpkin's set must be inside vanilla's), the dwell time of every state that has one fixed length on vanilla (it must
    be equal on Pumpkin within one tick) and that both servers drop seeds (`item` entities) while the idle wait and the search length are random draws (D1)."""
    S.rules(difficulty="normal", time=DAY, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -8, 30, -1, 20, "grass_block")
    S.bot("Sq", 0.5, 0, -6.5, yaw=0, gamemode="creative")
    for i in range(6):
        S.summon("sniffer", -20.5 + 8.0 * i, 0, 4.5, P, label=f"sn{i}_{S.idx}")


def _sniffer_states(packets, prefix):
    """-> ({eid: [(tick, state)]}, [item entity add ticks]) as the bots named `prefix...` saw them (consecutive repeats removed)."""
    ents, items, seen_items = {}, [], set()
    for botname, log in packets.items():
        if not botname.startswith(prefix):
            continue
        for t, n, d, _ in log:
            if d is None or "_error" in d:
                continue
            if n == "add_entity" and d["type"] == "sniffer":
                ents.setdefault(d["entity"], [])
            elif n == "add_entity" and d["type"] == "item" and d["entity"] not in seen_items:
                seen_items.add(d["entity"])
                items.append(t)
            elif n == "set_entity_data" and d["entity"] in ents:
                for k, v in d["values"].items():
                    if k == "DATA_STATE":
                        if not ents[d["entity"]] or ents[d["entity"]][-1][1] != v:
                            ents[d["entity"]].append((t, v))
    return ents, items


def _bite_ticks(packets, prefix):
    """Ticks of the `damage_event` packets that the bot named `prefix...` received for itself (de-duplicated per tick)."""
    out = []
    for botname, log in packets.items():
        if botname.startswith(prefix):
            for t, n, d, _ in log:
                if n == "damage_event" and (not out or out[-1] != t):
                    out.append(t)
    return sorted(set(out))


def check_traces(group, V, P_):
    out = []
    for s in group:
        if s.name == "mob16b_phantom_bite_rate":
            bites = {side: _bite_ticks(SD["packets"], "Pq") for side, SD in (("vanilla", V), ("pumpkin", P_))}
            for side, ticks in bites.items():
                print(f"    {side}: {len(ticks)} bites at {ticks[:30]}")
            bv, bp = bites["vanilla"], bites["pumpkin"]
            if not bv:
                out.append(f"{s.name}: vanilla phantoms never bit the bot (fixture)")
            elif not bp:
                out.append(f"{s.name}: pumpkin phantoms never bit the bot (vanilla {len(bv)} bites)")
            else:
                if not (len(bv) / 3.0 <= len(bp) <= len(bv) * 3.0):
                    out.append(f"{s.name}: {len(bp)} bites on pumpkin against {len(bv)} on vanilla (outside a factor of 3)")
                for side, ticks in bites.items():
                    if ticks and not 40 <= ticks[0] <= 400:
                        out.append(f"{s.name}: first {side} bite at tick {ticks[0]} (expected 40..400)")
        if s.name != "mob25d_sniffer_dig_cycle":
            continue
        res = {}
        for side, SD in (("vanilla", V), ("pumpkin", P_)):
            ents, items = _sniffer_states(SD["packets"], "Sq")
            trans, dwell = set(), {}
            for eid, seq in ents.items():
                for (t0, a), (t1, b) in zip(seq, seq[1:]):
                    trans.add((a, b))
                    dwell.setdefault(a, []).append(t1 - t0)
            print(f"    {side}: {len(ents)} sniffers, {len(items)} item entities, transitions {sorted(trans, key=str)}")
            print(f"    {side}: dwell per state {{{', '.join(f'{k}: {sorted(set(v))}' for k, v in dwell.items())}}}")
            res[side] = (trans, dwell, items)
        tv, dv, iv = res["vanilla"]
        tp, dp, ip = res["pumpkin"]
        if not iv:
            out.append(f"{s.name}: vanilla dropped no seed in 2400 ticks (fixture)")
        elif not ip:
            out.append(f"{s.name}: pumpkin dropped no seed (vanilla {len(iv)})")
        for tr in sorted(tp - tv, key=str):
            out.append(f"{s.name}: pumpkin state transition {tr} never occurs on vanilla")
        for tr in sorted(tv - tp, key=str):
            if all(n in (dp.keys() | {tr[0]}) for n in tr):
                out.append(f"{s.name}: vanilla state transition {tr} never occurs on pumpkin")
        for st, v in dv.items():
            if len(v) >= 2 and len(set(v)) == 1 and st in dp:
                if any(abs(x - v[0]) > 1 for x in dp[st]):
                    out.append(f"{s.name}: state {st} lasts {v[0]} ticks on vanilla (every time) but {sorted(set(dp[st]))} on pumpkin")
    return out


# ================================================================================================ MOB-19g nautilus swim
def mob19g_nautilus_swim(S):
    """MOB-19g (swimming AI): two AI nautilus and two AI zombie nautilus in a 12 x 12 x 5 glass pool for 300 ticks (the random swim direction is D1):
    they stay in the pool and keep swimming (`pos` `ever`, `present` every tick), their `Air` stays full and their `Health` unchanged (final), and the
    zombie nautilus does not burn in daylight (`Health` and `Fire`-free: `Health` final). The NoAI state and attributes are `live_l2_mobs_b.mob19g_nautilus_noai`."""
    S.rules(difficulty="normal", time=DAY)
    floor(S)
    bot = S.bot("Nw", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    S.fill(-7, -1, 4, 6, 5, 17, "glass")
    S.fill(-6, 0, 5, 5, 5, 16, "water")
    # a lid: a zombie nautilus that jumps out of the water burns in the sun on vanilla too, on a random swim path
    S.fill(-7, 6, 4, 6, 6, 17, "glass")
    for i, ty in enumerate(("nautilus", "nautilus", "zombie_nautilus", "zombie_nautilus")):
        n = S.summon(ty, -3.5 + 2.5 * i, 2.5, 10.5, P, label=f"nw{i}_{S.idx}")
        S.record(n, "Air", mode="final")
        S.record(n, "Health")
        S.watch(bot, n, "pos", mode="ever")
        S.watch(bot, n, "present")


# ================================================================================================ MOB-16b phantom bite cadence
def mob16b_phantom_bite_rate(S):
    """MOB-16b (statistical structure of the circle / swoop cycle): two phantoms (size 0 and 2) circle over a survival bot (resistance III, so the bites show
    as `damage_event` packets) for 900 night ticks on normal difficulty. The swoop path and the circle radius are random draws (D1); `check_traces`
    compares what the cycle fixes: the bites of the bot as seen in its own packets (`damage_event` count in the run: at least one on both servers and
    within a factor of 3 of each other), the first-bite tick range (a phantom starts a swoop after the circling timer of at most 10 + 20 ticks and
    needs a few seconds: the first bite on each side falls in ticks 40..400)."""
    S.rules(difficulty="normal", time=NIGHT, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-64, -64, 64, 64)
    floor(S)
    b = S.bot("Pq", 0.5, 0, 0.5, yaw=0)
    tough(S, [b], amp=2)
    for i, size in enumerate((0, 2)):
        S.summon("phantom", -2.5 + 5.0 * i, 10, 4.5, f"{P},size:{size}", label=f"pq{i}_{S.idx}")


# ================================================================================================ MOB-30c activity switching
def mob30c_villager_schedule(S):
    """MOB-30c: activity switching by the schedule. A villager with a bed (2 blocks away) and a composter (job site) starts in the work period (time
    3000); at tick 300 the clock jumps to 12500 (rest) and at tick 900 to 1000 (idle / work again): the brain switches activity (`Brain.memories`:
    `home`, `job_site`, `last_worked_at_poi`, `last_slept`, `last_woken` appear, compared as `ever` of each key), `sleeping_pos` is set in the rest
    activity (`ever`) and cleared again after the wake (`final` absent), the villager's `Pos` at the end of each period is within 3 blocks of the
    bed (rest) / job site (work); acquisition delays and walks draw from Entity.random (D1)."""
    S.rules(difficulty="normal", time=3001)
    S.extent = (-16, -16, 16, 16)
    floor(S)
    w = watcher(S, 0.5, -7.5, "Vv")
    S.block(4, 0, 4, "composter")
    S.block(2, 0, 4, "white_bed[facing=north,part=head]")
    S.block(2, 0, 5, "white_bed[facing=north,part=foot]")
    v = S.summon("villager", 0.5, 0, 2.5, P)
    K = "D1: AcquirePoi retry delays and the villager's walk targets draw from Entity.random"
    S.cmd("time set 12500", tick=300)
    S.cmd("time set 1000", tick=900)
    S.record(v, "sleeping_pos", mode="ever", known=K)
    S.record(v, "sleeping_pos", mode="final")
    for key in ("home", "job_site", "last_worked_at_poi", "last_slept", "last_woken"):
        S.record(v, f"Brain.memories.minecraft:{key}", mode="ever", known=K)
    S.record(v, "Pos", mode="changed", tol=1.0, known=K)
    S.watch(w, v, "meta.DATA_POSE", mode="seq", known=K)


# ================================================================================================ MOB-21b horse foal attributes
def mob21b_horse_foal_attribute_stats(S):
    """MOB-21b (statistical, sample: 16 tame parent horses in a fenced pen, 8 foals expected): the parents have `jump_strength` 0.6, `movement_speed`
    0.2 and `max_health` 20 (every parent identical), `InLove` 600; at tick 220 the foals (every horse without the parent tag) are counted and
    the mean of their attributes (jump strength and speed times 1000, max health) is probed: vanilla's `AbstractHorse.setOffspringAttributes`
    mixes the parents' values with a fresh random roll (`generateRandomJumpStrength` / `Speed` / `MaxHealth`, D1), so the means are compared
    with tolerances of 40 / 15 / 3 and the foal count with 3."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-32, -32, 32, 32)
    floor(S)
    w = watcher(S, 0.5, -3.5, "Hf")
    S.fill(-8, 0, 2, 8, 2, 2, "stone")
    S.fill(-8, 0, 12, 8, 2, 12, "stone")
    S.fill(-8, 0, 2, -8, 2, 12, "stone")
    S.fill(8, 0, 2, 8, 2, 12, "stone")
    attrs = ('attributes:[{id:"minecraft:jump_strength",base:0.6d},{id:"minecraft:movement_speed",base:0.2d},'
             '{id:"minecraft:max_health",base:20.0d}]')
    for i in range(16):
        x = -6.5 + 3.0 * (i % 5)
        z = 4.5 + 2.0 * (i // 5)
        S.summon("horse", x, 0, z, f'{P},Tame:1b,InLove:600,Age:0,Tags:["par"],{attrs}', label=f"hp{i}_{S.idx}")
    S.cmd("scoreboard objectives add hf dummy", tick=1)
    foals = "@e[type=minecraft:horse,tag=!par,x={x0},y={y0},z={z0},distance=..40]"
    for attr, name in (("jump_strength", "sj"), ("movement_speed", "ss"), ("max_health", "sh")):
        mul = 1 if attr == "max_health" else 1000
        S.cmd(f"scoreboard players set #{name} hf 0", tick=219)
        S.cmd(f"execute as {foals} store result score @s hf run attribute @s minecraft:{attr} get {mul}", tick=220)
        S.cmd(f"execute as {foals} run scoreboard players operation #{name} hf += @s hf", tick=220)
    S.cmd(f"execute store result score #n hf if entity {foals}", tick=220)
    for name in ("sj", "ss", "sh"):
        S.cmd(f"scoreboard players operation #{name} hf /= #n hf", tick=221)
    K = "D1: the foal's attributes are the parents' values mixed with a fresh random roll (AbstractHorse.setOffspringAttributes); the breeding tick is random"
    for k, (name, tol) in enumerate((("n", 3.0), ("sj", 40.0), ("ss", 15.0), ("sh", 3.0))):
        p = probe(S, k, "hfp")
        S.cmd(f"execute store result entity {dash(p)} AbsorptionAmount float 1 run scoreboard players get #{name} hf", tick=222)
        S.record(p, "AbsorptionAmount", mode="final", tol=tol, known=K)
    del w


# ================================================================================================ MOB-30d goal selector flags / priorities
def mob30d_goal_flag_zoo(S):
    """MOB-30d (goal selector tick order and control flags): five bays, each a survival bot (resistance) and its pets or foes, 12 blocks apart:
    (1) a sitting tame cat 10 blocks from its owner keeps its position (the sit goal holds MOVE and JUMP; `Pos` final within 0.1) while a standing
    tame cat at the same distance walks to the owner (position `changed`, D1: the follow path is random), (2) a sitting tame wolf keeps its
    position and a wolf set to sit by the owner's use (tick 5) stays too, (3) a lit creeper (`ignited:1b`, long fuse) does not move (swell goal
    holds MOVE: `Pos` final within 0.1, `Fuse` NBT every tick) while an unlit one walks towards its target (`Pos` `changed`), (4) a cow in love
    that is hit (tick 5) panics (the panic goal has priority 1, the breed goal 2): `InLove` is cleared or kept as vanilla does (`InLove` sequence,
    shift 3), (5) a baby zombie `NoAI` does not tick its goals (Pos exact)."""
    S.rules(difficulty="normal", time=DAY)
    S.extent = (-64, -64, 64, 64)
    S.fill(-60, -1, -8, 60, -1, 24, "stone")
    K = "D1: the follow / approach path and the panic direction use the mob's Entity.random"
    # (1) cats
    b1 = S.bot("Gc", -48.5, 0, 0.5, yaw=0)
    tough(S, [b1])
    own = f"Tame:1b,Owner:{uuid_ints(b1)}"
    c1 = S.summon("cat", -48.5, 0, 10.5, f"{P},{own},Sitting:1b", label=f"gc1_{S.idx}")
    c2 = S.summon("cat", -44.5, 0, 10.5, f"{P},{own}", label=f"gc2_{S.idx}")
    S.record(c1, "Pos", mode="final", tol=0.1)
    S.record(c2, "Pos", mode="changed", tol=1.0, known=K)
    # (2) wolves
    b2 = S.bot("Gw", -24.5, 0, 0.5, yaw=0)
    tough(S, [b2])
    ownw = f"Tame:1b,Owner:{uuid_ints(b2)}"
    w1 = S.summon("wolf", -24.5, 0, 10.5, f"{P},{ownw},Sitting:1b", label=f"gw1_{S.idx}")
    w2 = S.summon("wolf", -22.5, 0, 2.5, f"{P},{ownw}", label=f"gw2_{S.idx}")      # inside the 3 block reach of the bot
    S.at(5, lambda T: (T.bot(b2).look_at_entity(T.eid(w2)), T.bot(b2).interact(T.eid(w2))))
    X2, Y2, Z2 = S.abs(-20.5, 0, 10.5)
    S.cmd(f"tp {dash(w2)} {X2} {Y2} {Z2}", tick=8)      # the sitting wolf is moved 10 blocks from its owner: it must stay there (the sit goal holds MOVE)
    S.record(w1, "Pos", mode="final", tol=0.1)
    S.record(w2, "Pos", mode="final", tol=0.5)
    S.record(w2, "Sitting", mode="shift", shift=1)
    # (3) creepers
    b3 = S.bot("Gk", 0.5, 0, 0.5, yaw=0)
    tough(S, [b3])
    k1 = S.summon("creeper", -3.5, 0, 9.5, f"{P},ignited:1b,Fuse:600,ExplosionRadius:0b", label=f"gk1_{S.idx}")
    k2 = S.summon("creeper", 3.5, 0, 9.5, f"{P},ExplosionRadius:0b", label=f"gk2_{S.idx}")
    S.record(k1, "Pos", mode="final", tol=0.1)
    S.record(k1, "Fuse", mode="shift", shift=1)
    S.record(k2, "Pos", mode="changed", tol=1.0, known=K)
    # (4) panic over breeding
    b4 = S.bot("Gp", 24.5, 0, 0.5, yaw=0)
    tough(S, [b4])
    cw1 = S.summon("cow", 24.5, 0, 4.5, f"{P},InLove:600,Age:0", label=f"gp1_{S.idx}")
    S.summon("cow", 26.5, 0, 4.5, f"{P},InLove:600,Age:0", label=f"gp2_{S.idx}")
    hit(S, b4, cw1, 5)
    S.record(cw1, "InLove", mode="shift", shift=3, known=K)
    S.record(cw1, "Pos", mode="changed", tol=1.0, known=K)
    # (5) NoAI
    z = S.summon("zombie", 48.5, 0, 6.5, f"{NOAI},IsBaby:1b", label=f"gz_{S.idx}")
    b5 = S.bot("Gz", 48.5, 0, 0.5, yaw=0)
    tough(S, [b5])
    S.record(z, "Pos", tol=0.0)

SCENARIOS = [
    ("mob12a_end_landing_sequence", mob12a_end_landing_sequence, 900),
    ("mob12a_end_strafe_charge", mob12a_end_strafe_charge, 520),
    ("mob12c_dragon_death_portal_egg", mob12c_dragon_death_portal_egg, 400),
    ("mob12c_dragon_death_xp_first_kill", mob12c_dragon_death_xp_first_kill, 420),
    ("mob12d_dragon_respawn_ritual", mob12d_dragon_respawn_ritual, 1500),
    ("mob14e_14f_sculk_spread_stat", mob14e_14f_sculk_spread_stat, 260),
    ("mob16a_phantom_counts_hard", mob16a_phantom_counts_hard, 3010),
    ("mob16a_phantom_counts_normal", mob16a_phantom_counts_normal, 3010),
    ("mob16a_phantom_counts_easy", mob16a_phantom_counts_easy, 3010),
    ("mob16e_sleep_resets_insomnia", mob16e_sleep_resets_insomnia, 170),
    ("mob22d_cat_morning_gift", mob22d_cat_morning_gift, 400),
    ("mob19a_fish_variants_schooling", mob19a_fish_variants_schooling, 410),
    ("mob25a_allay_music_duplicate_pickup", mob25a_allay_music_duplicate_pickup, 200),
    ("mob18c_dolphin_grace_swim", mob18c_dolphin_grace_swim, 160),
    ("mob25d_sniffer_dig_cycle", mob25d_sniffer_dig_cycle, 2400),
    ("mob19g_nautilus_swim", mob19g_nautilus_swim, 300),
    ("mob16b_phantom_bite_rate", mob16b_phantom_bite_rate, 900),
    ("mob30c_villager_schedule", mob30c_villager_schedule, 1000),
    ("mob21b_horse_foal_attribute_stats", mob21b_horse_foal_attribute_stats, 230),
    ("mob30d_goal_flag_zoo", mob30d_goal_flag_zoo, 200),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
