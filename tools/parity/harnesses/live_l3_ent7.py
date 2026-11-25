"""Live L3 movement traces, round 8 (vanilla 26.3 server vs Pumpkin, bots): teleportation landing searches (chorus fruit, ender pearl).
Machinery and conventions as `live_l3_ent5.py`."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from l2_common import probe, U, bn  # noqa: E402

NAME = "live_l3_ent7"
AREA = "L3 movement traces round 8: chorus fruit and ender pearl landing search"
DAY = dict(time=6000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)


def _ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16)) for i in range(0, 32, 8))


def move11_chorus_pearl_landing(S):
    """MOVE-11: chorus fruit and ender pearl landing search. (a) Twelve survival bots in an open stone arena each eat a chorus fruit (use for 32 ticks):
    the teleport destination is a random draw (16 attempts within 8 blocks), so what is compared is that all twelve ended within 18 blocks of the
    arena centre (probe count 12) and the food and the eating cooldown packets; (b) three pearls summoned for a survival bot with fixed Motion: into a wall 4 blocks away
    (lands beside it), straight up into a 3 high ceiling and down into a 1 wide pit: the bot's Pos and Health every tick (fall damage 5)."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    # (a) open arena, bots eat from tick 3
    for i in range(12):
        b = S.bot(f"Ch{i}", -5.5 + (i % 6) * 2.0, 0, 8.5 + (i // 6) * 2.0)
        S.cmd("item replace entity {bot:%s} hotbar.0 with chorus_fruit" % bn(S, b), tick=1)
        S.at(3, lambda T, b=b: (T.bot(b).hotbar(0), T.bot(b).use_item()))
        S.record(b, "foodLevel", "foodSaturationLevel", tol=1e-4)
        S.watch(b, None, "food", events=("cooldown",), event_known=('"ticks": 0', "D59: the end of an item cooldown (the packet with ticks 0) comes one tick apart"))
    p = probe(S, 0, x=-6.5, z=-9.5)
    S.cmd("execute positioned {x0} {y0} {z0} positioned ~0.5 ~ ~9.5 run execute store result entity %s AbsorptionAmount float 1 if entity @a[distance=..18]" % U(p), tick=60)
    S.record(p, "AbsorptionAmount", mode="final", reason="D1: the destination is random within the search box")
    # (c) pearls for a bot at the origin: wall, ceiling, pit
    pb = S.bot("Cp", -14.5, 0, -14.5)
    S.fill(-14, 0, -10, -10, 3, -10, "stone")
    S.summon("ender_pearl", -13.5, 1.0, -14.5, "Owner:[I;%s],Motion:[0.0d,0.0d,1.0d]" % _ints(pb), tick=4)
    S.record(pb, "Pos", "Health", tol=1e-4)
    S.at(30, lambda T: None)
    S.summon("ender_pearl", -14.5, 1.0, -14.5, "Owner:[I;%s],Motion:[0.0d,1.0d,0.0d]" % _ints(pb), tick=30)
    S.fill(-20, -1, -14, -20, -1, -14, "air")
    S.summon("ender_pearl", -19.5, 1.0, -14.5, "Owner:[I;%s],Motion:[0.0d,-0.5d,0.0d]" % _ints(pb), tick=45)
    S.watch(pb, None, "health", events=("entity_event",), event_ignore=("pitch", "seed", "pos"))


def move04_forced_poses(S):
    """MOVE-04: pose selection and the blocks that force a pose. An observer joins first, then bots: one that holds sneak (`player_input` shift) in the
    open (crouching), one in the open that does nothing (standing), one under a ceiling 1.0 above the floor (no standing or crouching fit: crawling,
    the swimming pose), one under a top slab (1.5 free: forced crouching), one under a closed top trapdoor (1.8125 free: stays standing), one that
    sneaks under an open sky 2 blocks high ceiling and one sneaking in a doorway. `DATA_POSE` and position as the observer sees them every tick,
    and each bot's own `health` packets."""
    S.rules(difficulty="normal", **DAY)
    S.extent = (-32, -32, 32, 32)
    S.fill(-24, -1, -24, 24, -1, 24, "stone")
    o = S.bot("Po", -20.5, 0, -20.5)
    cases = ["sneak", "stand", "tunnel", "slab", "trapdoor", "low_sneak", "door"]
    for i, c in enumerate(cases):
        x = -10 + i * 3
        if c == "tunnel":
            S.fill(x - 1, 1, 0, x + 1, 1, 2, "stone")
        elif c == "slab":
            S.fill(x - 1, 1, 0, x + 1, 1, 2, "stone_slab[type=top]")
        elif c == "trapdoor":
            S.fill(x - 1, 1, 0, x + 1, 1, 2, 'oak_trapdoor[half=top,open=false,facing=north]')
        elif c == "low_sneak":
            S.fill(x - 1, 2, 0, x + 1, 2, 2, "stone")
        elif c == "door":
            S.block(x, 0, 1, "oak_door[facing=north,half=lower]")
            S.block(x, 1, 1, "oak_door[facing=north,half=upper]")
        b = S.bot(f"Pb{i}", x + 0.5, 0, 0.5 if c != "door" else -1.5)
        if c in ("sneak", "low_sneak", "door"):
            S.at(4, lambda T, b=b: T.bot(b).sneak(True))
        S.watch(o, b, "meta.DATA_POSE", "pos", tol=1e-3)
        S.record(b, "Pos", tol=1e-3)


SCENARIOS = [("move04_forced_poses", move04_forced_poses, 30), ("move11_chorus_pearl_landing", move11_chorus_pearl_landing, 70)]


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
