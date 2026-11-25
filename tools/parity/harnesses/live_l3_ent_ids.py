"""Live L3 entity id allocation (ENTITY-01): Pumpkin runs WITHOUT the id alignment of the harness (`NO_ID_PLAN`) and allocates its own entity ids. 60 summons of
mixed types (20 types in 3 rounds, a few per tick, the first round's entities killed at tick 12 before the third round is summoned) are compared in
`check_traces` as the differences between the consecutive ids the bot saw in the `add_entity` packets (vanilla: one global counter, ids never reused)."""
import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
import live_l3_zoo as Z  # noqa: E402
from l2_common import U  # noqa: E402

NAME = "live_l3_ent_ids"
AREA = "L3 entity id allocation (Pumpkin without the harness id alignment)"
NO_ID_PLAN = True
BASE = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b"
ID_TYPES = ["pig", "cow", "item_frame", "armor_stand", "zombie", "minecart", "oak_boat", "sheep", "creeper", "villager", "chicken", "skeleton", "spider",
            "bat", "glow_item_frame", "horse", "cat", "wolf", "rabbit", "slime"]


def entity01_id_allocation(S):
    """ENTITY-01 id allocation: 60 summons (3 rounds of 20 types, four per tick, the first round's entities killed at tick 12 before the third round), the ids the bot
    saw in the `add_entity` packets are compared as differences (`check_traces`)."""
    S.rules(difficulty="normal", time=6000)
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -10, 30, -1, 12, "stone")
    S.bot("Zi", 0.5, 0, -8.5, yaw=0, gamemode="creative")
    first = []
    for rnd in range(3):
        for k, t in enumerate(ID_TYPES):
            assert t in Z.TYPES, t
            h = S.summon(t, -20.5 + 2.0 * k, 0, 4.5 + 3.0 * rnd, BASE, tick=2 + 8 * rnd + k // 4, label=f"id{rnd}_{k}_{S.idx}")
            if rnd == 0:
                first.append(h)
    for h in first:
        S.cmd(f"kill {U(h)}", tick=12)


SCENARIOS = [("entity01_id_allocation", entity01_id_allocation, 30)]


def check_traces(group, V, P):
    """Entity ids of the 60 summons as the bot saw them: (a) strictly increasing in spawn order on both servers (one counter, an id of a killed entity is never reused),
    (b) the summons of one tick get consecutive ids (difference 1) on both servers. Across ticks only the order is compared: vanilla's counter also advances for the
    transient entity objects the server creates and discards between ticks (the ids 36..40 between the first two summon ticks of the vanilla run), which Pumpkin does not
    create (docs/parity/DEVIATIONS.md, entity id allocation)."""
    out = []
    for s in group:
        if s.name != "entity01_id_allocation":
            continue
        seqs = {}
        for side, SD in (("vanilla", V), ("pumpkin", P)):
            ids = []
            for botname, log in SD["packets"].items():
                if not botname.startswith("Zi"):
                    continue
                for t, n, d, _ in log:
                    if n == "add_entity" and d and d["uuid"].startswith(f"{0x5000 + s.idx:08x}"):
                        ids.append((d["uuid"], t, d["entity"]))
            ids.sort(key=lambda x: x[0])        # spawn order = the scenario's uuid counter (second int)
            seqs[side] = ids
        for side, ids in seqs.items():
            if len(ids) != 60:
                out.append(f"{s.name} {side}: the bot saw {len(ids)} of 60 summoned entities")
            eids = [e for _, _, e in ids]
            if any(b <= a for a, b in zip(eids, eids[1:])):
                out.append(f"{s.name} {side}: entity ids are not strictly increasing in spawn order: {eids}")
            for (_, t1, e1), (_, t2, e2) in zip(ids, ids[1:]):
                if t1 == t2 and e2 - e1 != 1:
                    out.append(f"{s.name} {side}: two summons of tick {t1} got ids {e1} and {e2} (not consecutive)")
        dv = [b[2] - a[2] for a, b in zip(seqs["vanilla"], seqs["vanilla"][1:])]
        dp = [b[2] - a[2] for a, b in zip(seqs["pumpkin"], seqs["pumpkin"][1:])]
        print(f"    id allocation: vanilla {len(seqs['vanilla'])} entities, pumpkin {len(seqs['pumpkin'])}; id differences between consecutive summons:")
        print(f"      vanilla {dv}")
        print(f"      pumpkin {dp}")
    return out


def _wide(build):
    @functools.wraps(build)
    def f(S):
        S.drop_foreign_events = True
        return build(S)
    return f


SCENARIOS = [(n, _wide(b), t) for n, b, t in SCENARIOS]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
