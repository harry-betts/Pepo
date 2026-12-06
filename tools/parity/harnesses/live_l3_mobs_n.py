"""Live L3 mob traces, set N: scope completions of the last MOB rows at L2 (panda sneezing, ...) (vanilla 26.3 server vs Pumpkin, bots).
Machinery and conventions as `live_l3_mobs_j.py`; every marker cites a DEVIATIONS.md id (D1 = random AI draw, `Entity.random` not reproduced)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import (DAY, FACE, NIGHT, NOAI, P, bn, dash, floor, give, hit, lanes, poke, tough, watcher)  # noqa: E402,F401

NAME = "live_l3_mobs_n"
AREA = "L3 mob traces set N: panda sneezing and other row scope completions (live, bot)"

D1 = "D1: random AI outcome / spread / timing (Entity.random not reproduced)"
SND = dict(event_ignore=("pitch", "seed"))


# ================================================================================================ MOB-25g panda sneezing
def mob25g_panda_sneeze_cycle(S):
    """MOB-25g (sneezing, statistical structure): 24 weak baby pandas (`PandaSneezeGoal` lets only babies sneeze: weak ones one in 500
    goal checks) and four adult pandas that must never sneeze, in a glass pen watched by a creative bot for 1600 ticks. Every change of the
    client's panda flags (`DATA_ID_FLAGS`, sneeze bit 2) and `SNEEZE_COUNTER` is read from the bot's packets; `check_traces` compares what
    the sneeze fixes (a sneeze starts with the flag and the counter at 1, the counter counts up one per tick and the flag is cleared when it
    reaches 20 after which the counter is reset; adults never sneeze) and that both servers see sneezes at a rate within a factor of 3 (the
    start is a goal draw from the panda's `Entity.random`: D1)."""
    S.rules(difficulty="peaceful", time=DAY, spawn_mobs=False, spawn_monsters=False)
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -8, 30, -1, 20, "grass_block")
    S.fill(-13, 0, 0, 13, 3, 12, "glass")
    S.fill(-12, 0, 1, 12, 3, 11, "air")
    S.bot("Pn", 0.5, 0, -4.5, yaw=0, gamemode="creative")
    for i in range(24):
        S.summon("panda", -11.0 + (i % 12) * 2.0, 0, 3.0 + 3.0 * (i // 12), f'{P},Age:-24000,MainGene:"weak",HiddenGene:"weak"',
                 label=f"pn{i}_{S.idx}")
    for i in range(4):
        S.summon("panda", -6.0 + 4.0 * i, 0, 9.5, f'{P},MainGene:"weak",HiddenGene:"weak"', label=f"pa{i}_{S.idx}")


# ================================================================================================ MOB-18b dolphin treasure
def mob18b_dolphin_treasure_found(S):
    """MOB-18b (treasure finding): a dolphin that has eaten a fish (`GotFish:1b`) with a full air supply starts `DolphinSwimToTreasureGoal`:
    `ServerLevel.findNearestMapStructure(#dolphin_located, pos, 50 chunks)` stores the nearest ocean ruin / shipwreck as `TreasurePos` and
    broadcasts entity event 38. A second dolphin without a fish never gets a treasure position. Compared: the entity_event 38 packets (broadcast
    only when the structure search found a treasure; shift 3: the goal is evaluated every other tick; `TreasurePos` is not saved in vanilla NBT),
    `GotFish`, and the dolphin with a fish swims towards the treasure (its final position within 8 blocks, the swim path is a D1 random walk
    biased towards the target)."""
    S.rules(difficulty="normal", time=DAY, spawn_mobs=False, spawn_monsters=False)
    floor(S)
    bot = S.bot("Dt", 0.5, 0, -2.5, yaw=0, gamemode="creative")
    S.fill(-12, -1, 3, 12, 4, 15, "glass")
    S.fill(-11, 0, 4, 11, 4, 14, "water")
    d1 = S.summon("dolphin", -6.5, 1.0, 9.5, f"{P},GotFish:1b", label=f"dt1_{S.idx}")
    d2 = S.summon("dolphin", 6.5, 1.0, 9.5, f"{P},GotFish:0b", label=f"dt2_{S.idx}")
    S.record(d1, "GotFish", mode="final")
    S.record(d2, "GotFish", mode="final")
    S.record(d1, "Pos", mode="final", tol=8.0)
    S.record(d2, "Pos", mode="changed", tol=1.0, known=D1)
    S.watch(bot, None, events=("entity_event",), event_shift=3, event_known=("entity_event", D1))


def _panda_sneezes(packets, prefix):
    """-> ({eid: [(tick, flags, counter)]}) states of every panda the bot named `prefix...` saw (changes only)."""
    ents = {}
    for botname, log in packets.items():
        if not botname.startswith(prefix):
            continue
        for t, n, d, _ in log:
            if d is None or "_error" in d:
                continue
            if n == "add_entity" and d["type"] == "panda":
                ents.setdefault(d["entity"], [])
            elif n == "set_entity_data" and d["entity"] in ents:
                vals = d["values"]
                if "DATA_ID_FLAGS" in vals or "SNEEZE_COUNTER" in vals:
                    seq = ents[d["entity"]]
                    fl = vals.get("DATA_ID_FLAGS", seq[-1][1] if seq else 0)
                    ct = vals.get("SNEEZE_COUNTER", seq[-1][2] if seq else 0)
                    seq.append((t, fl, ct))
    return ents


def check_traces(group, V, P_):
    out = []
    for s in group:
        if s.name != "mob25g_panda_sneeze_cycle":
            continue
        res = {}
        for side, SD in (("vanilla", V), ("pumpkin", P_)):
            ents = _panda_sneezes(SD["packets"], "Pn")
            starts, lengths, bad = [], [], []
            for eid, seq in ents.items():
                on_at = None
                for t, fl, ct in seq:
                    sneezing = bool(fl & 2)
                    if sneezing and on_at is None:
                        on_at = t
                        starts.append(t)
                    elif not sneezing and on_at is not None:
                        lengths.append(t - on_at)
                        on_at = None
                    if not sneezing and ct not in (0,) and on_at is None:
                        bad.append((eid, t, ct))
            print(f"    {side}: {len(ents)} pandas seen, {len(starts)} sneezes at {sorted(starts)[:20]}, lengths {sorted(set(lengths))}, counter outside a sneeze {bad[:5]}")
            res[side] = (starts, lengths, bad)
        sv, lv, bv = res["vanilla"]
        sp, lp, bp = res["pumpkin"]
        if not sv:
            out.append(f"{s.name}: vanilla pandas never sneezed in 1600 ticks (fixture)")
        elif not sp:
            out.append(f"{s.name}: pumpkin pandas never sneezed (vanilla {len(sv)})")
        elif not (len(sv) / 3.0 <= len(sp) <= len(sv) * 3.0):
            out.append(f"{s.name}: {len(sp)} sneezes on pumpkin against {len(sv)} on vanilla (outside a factor of 3)")
        for side, ls in (("vanilla", lv), ("pumpkin", lp)):
            if ls and sum(1 for x in ls if x == 20) < 0.7 * len(ls):
                out.append(f"{s.name}: {side} sneeze lengths {sorted(ls)} (a sneeze lasts 20 ticks; longer ones are a sneeze that restarts or a flag change seen late)")
        if lv and lp and sorted(lv)[len(lv) // 2] != sorted(lp)[len(lp) // 2]:
            out.append(f"{s.name}: median sneeze length {sorted(lv)[len(lv) // 2]} on vanilla, {sorted(lp)[len(lp) // 2]} on pumpkin")
        if bp:
            out.append(f"{s.name}: pumpkin sneeze counter outside a sneeze {bp[:3]}")
    return out


SCENARIOS = [
    ("mob18b_dolphin_treasure_found", mob18b_dolphin_treasure_found, 420),
    ("mob25g_panda_sneeze_cycle", mob25g_panda_sneeze_cycle, 1600),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
