"""Live L3 traces for the dimension family (vanilla 26.3 server vs Pumpkin, bots): Nether portal frame validation, ignition and
destruction (DIMN-01). Everything is read back through probes (`execute store result entity <probe> AbsorptionAmount float 1 ...`, the probe
is an invulnerable NoAI zombie): the number of portal blocks that exist inside every frame after ignition, and after one frame
block was broken.

Frames are built 8 blocks above the arena in the overworld, one per plane (3 blocks apart), and lit with `setblock fire` at the inner
bottom corner (vanilla `FireBlock.onPlace` -> `PortalShape.findEmptyPortalShape`). Probes: the portal block count (`fill ... glass replace
nether_portal`), then the number of fire blocks left (`fill ... air replace fire`). The `PortalShape` rules compared: inner width 2..21 and
height 3..21, obsidian frame (crying obsidian is not a frame block), a missing frame block, corners are not needed, a solid or water block
inside blocks the portal, fire inside does not, x and z axis.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_dimn"
AREA = "L3 dimension traces: portal frame validation, ignition methods and destruction (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
P = "execute positioned {x0} {y0} {z0} run "


def U(h):
    return L.hyphen(h.uuid)


def probes(S, n):
    nbt = NOAI + ",Invulnerable:1b"
    return [S.summon("zombie", -6.5 + i % 14, 0, 6.5 + (i // 14), nbt, label=f"dp{i}_{S.idx}") for i in range(n)]


def store(S, p, tick, expr, how="result", known=""):
    S.cmd(f"execute store {how} entity {U(p)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final", known=known)


class Frame:
    """A frame in the plane z = pz (axis x, u along x) or x = pz (axis z, u along z) 8 blocks above the origin; (u, v) = (0, 0) is the
    inner bottom corner."""

    def __init__(self, axis, base, plane, w, h):
        self.axis, self.base, self.plane, self.w, self.h = axis, base, plane, w, h

    def at(self, u, v):
        if self.axis == "x":
            return (self.base + u, 8 + v, self.plane)
        return (self.plane, 8 + v, self.base + u)

    def rect(self, u0, v0, u1, v1, block, cmd="fill"):
        a, b = self.at(u0, v0), self.at(u1, v1)
        return "execute positioned {x0} {y0} {z0} run fill ~%d ~%d ~%d ~%d ~%d ~%d %s" % (*a, *b, block)

    def set(self, u, v, block):
        a = self.at(u, v)
        return "execute positioned {x0} {y0} {z0} run setblock ~%d ~%d ~%d %s" % (*a, block)

    def count(self, u0, v0, u1, v1, filt, to):
        a, b = self.at(u0, v0), self.at(u1, v1)
        return ("run execute positioned {x0} {y0} {z0} run fill ~%d ~%d ~%d ~%d ~%d ~%d %s replace %s" % (*a, *b, to, filt))


def dimn01_frame_validation(S):
    """DIMN-01 (frame validation, portal block creation, destruction): fifteen obsidian frames lit with fire: 2x3, 3x3 and 21x21 (valid),
    1x3, 2x2, 22x3, 2x22 (too small or large), a frame without corners (valid), with a missing bottom block, with dirt inside, with water
    inside, with fire already inside, with a crying obsidian bottom block, and two frames on the z axis (2x3 and 4x5). Per frame the portal
    blocks inside and the fire left; then the 2x3, 3x3 and 4x5(z) frames lose one bottom block and the portal blocks left are counted."""
    S.rules(**RULES)
    S.bot("Fv", 0.5, 0, 0.5)
    S.extent = (-32, -32, 40, 64)
    plane = 6
    frames = []
    spec = [("x", 2, 3, ""), ("x", 3, 3, ""), ("x", 21, 21, ""), ("x", 1, 3, ""), ("x", 2, 2, ""), ("x", 22, 3, ""), ("x", 2, 22, ""),
            ("x", 2, 3, "nocorner"), ("x", 2, 3, "hole"), ("x", 2, 3, "dirt"), ("x", 2, 3, "water"), ("x", 2, 3, "prefire"),
            ("x", 2, 3, "crying"), ("z", 2, 3, ""), ("z", 4, 5, "")]
    zi = 0
    for axis, w, h, mut in spec:
        if axis == "x":
            base, pl = (-13 if w >= 20 else -3), 6 + 3 * zi
            zi += 1
        else:
            base, pl = 6 + 6 * (zi % 3), 32 + 3 * (zi - 12)
            zi += 1
        f = Frame(axis, base, pl, w, h)
        frames.append((f, mut))
        S.cmd(f.rect(-1, -1, w, h, "minecraft:obsidian"), tick=3)
        S.cmd(f.rect(0, 0, w - 1, h - 1, "minecraft:air"), tick=3)
        if mut == "nocorner":
            for u, v in ((-1, -1), (w, -1), (-1, h), (w, h)):
                S.cmd(f.set(u, v, "minecraft:air"), tick=4)
        elif mut == "hole":
            S.cmd(f.set(0, -1, "minecraft:air"), tick=4)
        elif mut == "dirt":
            S.cmd(f.set(0, 1, "minecraft:dirt"), tick=4)
        elif mut == "water":
            S.cmd(f.set(1, 1, "minecraft:water"), tick=4)
        elif mut == "prefire":
            S.cmd(f.set(w - 1, 0, "minecraft:fire"), tick=4)
        elif mut == "crying":
            S.cmd(f.set(0, -1, "minecraft:crying_obsidian"), tick=4)
    ps = probes(S, len(frames) * 2 + 3)
    for i, (f, mut) in enumerate(frames):
        S.cmd(f.set(0, 0, "minecraft:fire"), tick=6)
        store(S, ps[2 * i], 9, f.count(0, 0, f.w - 1, f.h - 1, "minecraft:nether_portal", "minecraft:glass"))
        store(S, ps[2 * i + 1], 10, f.count(0, 0, f.w - 1, f.h - 1, "minecraft:fire", "minecraft:air"))
    # destruction: a bottom block of three frames is broken, the portal blocks must vanish with it (before the glass fill of the first
    # count the portal blocks were replaced, so the frames are re-lit first)
    k = len(frames) * 2
    for n, idx in enumerate((0, 1, 14)):
        f, _ = frames[idx]
        S.cmd(f.rect(0, 0, f.w - 1, f.h - 1, "minecraft:air"), tick=12)
        S.cmd(f.set(0, 0, "minecraft:fire"), tick=13)
        S.cmd(f.set(f.w // 2, -1, "minecraft:air"), tick=15)
        store(S, ps[k + n], 18, f.count(0, 0, f.w - 1, f.h - 1, "minecraft:nether_portal", "minecraft:glass"))


def dimn01_ignition_methods(S):
    """DIMN-01 (ignition by fire / charge): a survival bot lights one frame with flint and steel and another with a fire charge; two
    dispensers (one with flint and steel, one with a fire charge) light two more frames when powered; a fifth frame gets a lava bucket
    placement and a sixth only a placed fire block on the side of the frame (the wrong cell). Compared: the portal blocks of every
    frame (probes), the bot's inventory (flint and steel durability, fire charge count) and the fire blocks left."""
    S.rules(**RULES)
    bot = S.bot("Fi", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)

    def frame(x0):
        S.fill(x0, 0, 3, x0 + 3, 4, 3, "obsidian")
        S.fill(x0 + 1, 1, 3, x0 + 2, 3, 3, "air")
    for x0 in (0, -4, 5, -9, 10, -14):
        frame(x0)
    S.cmd("item replace entity {bot:Fi} hotbar.0 with flint_and_steel", tick=1)
    S.cmd("item replace entity {bot:Fi} hotbar.1 with fire_charge 3", tick=1)
    A = S.abs(1, 0, 3)
    B = S.abs(-3, 0, 3)
    S.at(4, lambda T: T.bot(bot).use_item_on(A[0], A[1], A[2], face=1))
    S.at(6, lambda T: T.bot(bot).hotbar(1))
    S.at(8, lambda T: T.bot(bot).use_item_on(B[0], B[1], B[2], face=1))
    # dispensers in front of the frames at x0 = 5 and -9, powered at tick 5
    S.cmd("setblock %d %d %d minecraft:dispenser[facing=south]{Items:[{Slot:0b,id:\"minecraft:flint_and_steel\",count:1}]}" % S.abs(6, 1, 2), tick=2)
    S.cmd("setblock %d %d %d minecraft:dispenser[facing=south]{Items:[{Slot:0b,id:\"minecraft:fire_charge\",count:2}]}" % S.abs(-8, 1, 2), tick=2)
    S.cmd("setblock %d %d %d minecraft:redstone_block" % S.abs(5, 1, 2), tick=10)
    S.cmd("setblock %d %d %d minecraft:redstone_block" % S.abs(-9, 1, 2), tick=10)
    # frame at x0 = 10: lava poured inside does not light; frame at -14: a fire block next to the frame (outside the interior)
    S.cmd("setblock %d %d %d minecraft:lava" % S.abs(11, 3, 3), tick=6)
    S.cmd("setblock %d %d %d minecraft:fire" % S.abs(-15, 1, 3), tick=6)
    ps = probes(S, 12)
    for i, x0 in enumerate((0, -4, 5, -9, 10, -14)):
        a = S.abs(x0 + 1, 1, 3)
        b = S.abs(x0 + 2, 3, 3)
        cnt = "run fill %d %d %d %d %d %d glass replace nether_portal" % (*a, *b)
        store(S, ps[i], 20, cnt)
        fire = "run fill %d %d %d %d %d %d air replace fire" % (*S.abs(x0 - 1, 0, 2), *S.abs(x0 + 4, 4, 4))
        store(S, ps[6 + i], 21, fire)
    S.record(bot, "Inventory", mode="final")


SCENARIOS = [
    ("dimn01_frame_validation", dimn01_frame_validation, 24),
    ("dimn01_ignition_methods", dimn01_ignition_methods, 26),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
