"""Live bot + entity traces (M3/M4, `tools/parity/live_lib.py`): scenarios with a headless player bot on a real vanilla
26.3 server and on Pumpkin, compared tick by tick. `LIVE_ONLY=<name,...>` selects scenarios, `LIVE_TICKS=n` overrides
the tick count, `LIVE_DUMP=<file>` writes both traces as JSON. Add scenarios to SCENARIOS (see METHODS.md)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_lib import F  # noqa: E402

NAME = "live_trace"
AREA = "player bot traces: mob melee vs player, projectile vs player, hunger/exhaustion (live vanilla server vs Pumpkin)"

# Open, documented differences (docs/parity/KNOWN_ISSUES.md, bullet "live_trace"); their mismatches print as KNOWN.
KI_ORDER = "D59: KI live_trace: player tick order"
KI_PHYS = "D2: KI live_trace: server-side player physics"
KI_TRACK = "D56: KI live_trace: entity tracker cadence"
KI_MELEE = "D52: KI live_trace: zombie melee"
KI_HURTYAW = "D52: KI live_trace: hurt_animation yaw"
KI_SAVE = "B8: KI live_trace: player equipment saved twice"


def zombie_attacks_bot(S):
    """A zombie walks to a standing bot and hits it; after the bot drops to 11 health the zombie gets NoAI so the end
    state does not depend on how many hits fit in the window. Target acquisition (`NearestAttackableTargetGoal` random
    interval) and path recalculation delays draw from Entity.random, which Pumpkin does not reproduce, so the target is
    compared as a sequence within 30 ticks; the walk itself is deterministic once the target is set."""
    S.rules(difficulty="normal", time=18000)
    bot = S.bot("Zb", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 6.5, "PersistenceRequired:1b,Rotation:[180f,0f]")

    def cap(T):
        if T.bot(bot).health is not None and T.bot(bot).health <= 11 and not getattr(T.run, "capped", False):
            T.run.capped = True
            T.cmd(f"data merge entity {L.hyphen(z.uuid)} {{NoAI:1b}}")
    S.every(1, 240, cap)
    S.record(z, "@target", mode="shift", shift=30)
    S.record(z, "Health", "HurtTime", "Motion[1]")
    S.record(z, "Pos", tol=1e-6, window=(0, 61))            # the walk up to the first hit
    S.record(z, "Pos", window=(0, 61), known=KI_MELEE)      # ... bit exact: drifts by up to 3e-7
    S.record(z, "Pos", tol=1.0, mode="final", known=KI_MELEE)
    S.record(bot, "Health", mode="shift", shift=30, known=KI_MELEE)
    S.exclude(z, "Rotation", "look goals and path timing draw from Entity.random")
    S.watch(bot, None, "health", "food", mode="shift", shift=30, events=("damage_event",), event_shift=30, known=KI_MELEE)
    S.watch(bot, None, events=("hurt_animation",), event_shift=30, known=KI_HURTYAW)


def arrow_hits_bot(S):
    """CMB-12. /summon arrow with explicit Motion flying into a standing bot (no owner, no crit, so damage = ceil(speed * 2)),
    plus one arrow into a wall (inGround, life counter). Flight physics and the hit are deterministic."""
    S.rules(difficulty="normal", time=6000)
    bot = S.bot("Ab", 0.5, 0, 0.5, yaw=0)
    S.fill(-3, 0, -6, 3, 3, -6, "stone")
    a = S.summon("arrow", 0.5, 1.2, 8.5, "pickup:0b,crit:0b,Motion:[0.0d,0.12d,-1.6d]")
    w = S.summon("arrow", -2.5, 2.0, 4.5, "pickup:0b,crit:0b,Motion:[0.0d,0.05d,-1.2d]")
    S.record(a, "Pos", "Motion", "inGround", "life")
    S.record(w, "Pos", "Motion", "inGround", "life", "shake")
    S.record(bot, "Health", mode="shift", shift=1)        # the hit is exact; regeneration runs 1 tick later (KI_ORDER)
    S.record(bot, "HurtTime", known=KI_ORDER)
    S.record(bot, "Motion", known=KI_PHYS)
    S.watch(bot, None, "health", mode="shift", shift=1, events=("damage_event",))
    S.watch(bot, None, "motion", known=KI_PHYS)
    S.watch(bot, None, events=("hurt_animation",), known=KI_HURTYAW)
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "pos"))   # arrow.hit pitch is a random draw
    S.watch(bot, a, "present")
    S.watch(bot, w, "present")
    S.watch(bot, a, "pos", known=KI_TRACK)
    S.watch(bot, w, "pos", known=KI_TRACK)


def _jump_arc():
    ys, y, vy = [], 0.0, 0.42
    while True:
        y += vy
        vy = (vy - 0.08) * 0.98
        if y <= 0:
            return ys
        ys.append(y)


def sprint_jump_hunger(S):
    """PLAYER-03: the bot sprints along +x (0.25 blocks/tick) and jumps every 16 ticks, with Hunger X so exhaustion
    rolls over into saturation and food within the run. Exhaustion from sprinting (`checkMovementStatistics`) and jumping
    (`jumpFromGround`) is computed by the server from the bot's own move packets."""
    S.rules(difficulty="normal", time=6000)
    S.extent = (-32, -32, 96, 32)
    S.fill(-8, -1, -2, 90, -1, 2, "stone")
    bot = S.bot("Hb", 0.5, 0, 0.5, yaw=-90)
    S.cmd("effect give {bot:Hb} hunger 60 9 true", tick=1)
    arc = _jump_arc()

    def move(T):
        b = T.bot(bot)
        t = T.tick
        phase = (t - 2) % 16
        y = arc[phase] if phase < len(arc) else 0.0
        X, Y0, _ = T.scen.abs(0.5 + 0.25 * (t - 1), 0, 0)
        b.move(x=X, y=Y0 + y, on_ground=phase >= len(arc))
    S.at(1, lambda T: T.bot(bot).sprint(True))
    S.every(1, 300, move)
    S.at(300, lambda T: T.bot(bot).sprint(False))
    S.record(bot, "foodExhaustionLevel", "foodSaturationLevel", "foodLevel", "foodTickTimer", "Health")
    S.record(bot, "active_effects")
    S.watch(bot, None, "health", "food", "saturation")


def bot_actions(S):
    """Exercises the bot's action API: hotbar selection, throwing a snowball (use item in air), placing a block (use
    item on block), swapping hands, sneaking, and milking a cow (use item on entity)."""
    S.rules(difficulty="normal", time=6000)
    bot = S.bot("Ac", 0.5, 0, 0.5, yaw=0)
    cow = S.summon("cow", 0.5, 0, 3.5, "PersistenceRequired:1b,NoAI:1b,Age:0")
    for slot, item in (("hotbar.0", "stone 5"), ("hotbar.1", "snowball 4"), ("hotbar.2", "bucket")):
        S.cmd(f"item replace entity {{bot:Ac}} {slot} with {item}", tick=1)
    X, Y, Z = S.abs(1, -1, 1)
    S.at(3, lambda T: T.bot(bot).hotbar(1))
    S.at(5, lambda T: (T.bot(bot).look(0, -20), T.bot(bot).use_item()))
    S.at(8, lambda T: T.bot(bot).hotbar(0))
    S.at(9, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1)))
    S.at(12, lambda T: T.bot(bot).swap_hands())
    S.at(15, lambda T: T.bot(bot).sneak(True))
    S.at(25, lambda T: T.bot(bot).sneak(False))
    S.at(26, lambda T: T.bot(bot).hotbar(2))
    S.at(28, lambda T: (T.bot(bot).look_at_entity(T.eid(cow)), T.bot(bot).interact(T.eid(cow))))
    S.record(bot, "SelectedItemSlot", "equipment")
    S.record(bot, "Inventory", known=KI_SAVE)
    S.record(cow, "Health", "Pos")
    S.watch(bot, None, "held", "slot", "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID")
    S.watch(bot, "snowball#1", "present", mode="seq", reason="throw inaccuracy is a random draw: flight time differs")


SCENARIOS = [
    ("zombie_attacks_bot", zombie_attacks_bot, 240),
    ("arrow_hits_bot", arrow_hits_bot, 40),
    ("sprint_jump_hunger", sprint_jump_hunger, 300),
    ("bot_actions", bot_actions, 40),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
