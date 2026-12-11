"""Packet-layout rows CONN-12d (26.2) and CONN-12f (26.1): every packet both versions have, checked four ways.

Per older version (26.2 for CONN-12d, 26.1.2 for CONN-12f) and its newer neighbour (26.3, 26.2):
  *_fuzz        canonical samples of every packet of the newer version (`wire.py <newer> gen`) decoded by the older jar. A
                sample the newer jar cannot read back itself is a fuzz artefact (random chunk-section bytes, set order) and
                is skipped; every other non-identical result must be a layout change listed in LAYOUT below with the
                Pumpkin code that handles it, and every packet only one side has must be listed in ONLY_NEWER.
  *_samples     Pumpkin-written packets (`pumpkin-parity clientbound` probe written in the older version) decoded by the
                older version's vanilla decoder (`tools/multiversion/samples.py`).
  *_serverbound vanilla serverbound samples of the older version read by Pumpkin's readers in that version
                (`tools/multiversion/serverbound.py`), every byte consumed.
  *_semantic    each probe packet written by Pumpkin in 26.3 and in the older version, decoded by each version's own
                decoder and compared by value (`tools/multiversion/semantic.py`; explained differences listed there).
Needs target/parity/pumpkin-parity (build -p pumpkin-parity) and java. The fuzz samples of a jar are cached under
.local/multiversion/<version>/fuzz_gen.txt (fresh=True regenerates them). See docs/parity/MULTIVERSION.md.
Run: python3 tools/parity/parity.py l3_mv_wire"""
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "l3_mv_wire"
AREA = "older-protocol packet layouts (26.2, 26.1): fuzz, Pumpkin-written samples, serverbound reads, semantic equality"

MV = lab.ROOT / "tools" / "multiversion"
sys.path.insert(0, str(MV))

# (direction, name in the newer version) -> where Pumpkin handles the layout change. Only these may decode differently.
LAYOUT = {
    "26.2": {
        ("clientbound", "entity_position_sync"): "entity_position_sync.rs (26.3 drops the delta movement)",
        ("clientbound", "explode"): "explode.rs (26.3 adds play_sound)",
        ("clientbound", "level_chunk_with_light"): "codec/bit_set.rs (26.3 light-mask BitSet layout)",
        ("clientbound", "light_update"): "codec/bit_set.rs (26.3 light-mask BitSet layout)",
        ("clientbound", "level_particles"): "particle.rs (26.3: particle first, per-axis speed, var-int count, randomization)",
        ("clientbound", "move_entity_pos"): "update_entity_pos.rs (26.3 packs on-ground)",
        ("clientbound", "move_entity_pos_rot"): "update_entity_pos_rot.rs (26.3 packs on-ground)",
        ("clientbound", "move_entity_rot"): "update_entity_rot.rs (26.3 packs on-ground)",
        ("clientbound", "place_ghost_recipe"): "only_with_component slot displays carry a data-component id (ids moved); Pumpkin never writes that display",
        ("serverbound", "accept_teleportation"): "confirm_teleport.rs (26.3 adds position and rotation)",
        ("serverbound", "sign_update"): "update_sign.rs (26.2 is_front_text before the lines, 26.3 SignTextSlot after them)",
    },
    "26.1.2": {
        ("clientbound", "login_finished"): "login_success.rs (26.2 adds the session id)",
        ("clientbound", "login"): "login.rs (26.2 adds online_mode)",
        ("clientbound", "level_particles"): "particle ids differ between the registries (Pumpkin remaps particle ids)",
        ("clientbound", "update_recipes"): "item-set order only",
    },
}
# Packets the newer version has and the older lacks (new packets, or renames handled by the codegen rename table).
ONLY_NEWER = {
    "26.2": {"add_transient_block", "post_effects", "swing_animation", "punch"},
    "26.1.2": {"spectator_action"},
}
NEWER = {"26.2": "26.3", "26.1.2": "26.2"}


def _gen(version, fresh):
    import wire
    out = lab.ROOT / ".local" / "multiversion" / version / "fuzz_gen.txt"
    if fresh or not out.exists() or out.stat().st_size == 0:
        out.parent.mkdir(parents=True, exist_ok=True)
        text = wire.run(version, "gen", capture=True)
        out.write_text("".join(l + "\n" for l in text.splitlines() if l.split(" ")[0] in ("clientbound", "serverbound")))
    return out


def _check(version, path):
    import wire
    return wire.run(version, "check", str(path), capture=True).splitlines()


def fuzz(older, fresh):
    newer = NEWER[older]
    gen = _gen(newer, fresh)
    lines = gen.read_text().splitlines()
    own = _check(newer, gen)
    res = _check(older, gen)
    diffs, by_type = [], defaultdict(Counter)
    for line, s, r in zip(lines, own, res):
        d, _, name = line.split(" ")[:3]
        kind = r.split(" ")[0]
        if s.split(" ")[0] not in ("ok", "same") or kind in ("ok", "same"):
            continue        # identical ("same": equal values, only hash-collection order differs), or an artefact
        by_type[(d, name)][kind] += 1
    for (d, name), tally in sorted(by_type.items()):
        if set(tally) == {"MISSING"}:
            if name not in ONLY_NEWER[older]:
                diffs.append(f"{d} {name}: only in {newer} and not listed in ONLY_NEWER")
        elif (d, name) not in LAYOUT[older]:
            diffs.append(f"{d} {name}: decodes differently in {older} {dict(tally)} and is not a known layout change")
    for key in LAYOUT[older]:
        if key not in by_type:
            print(f"    note: {key[0]} {key[1]} decoded identically in this fuzz run")
    if len(lines) < 1000:
        diffs.append(f"only {len(lines)} fuzz samples")
    return diffs


def _tool(script, version):
    r = subprocess.run([sys.executable, str(MV / script), version], cwd=lab.ROOT, capture_output=True, text=True,
                       timeout=3000)
    out = (r.stdout + r.stderr).strip().splitlines()
    return [] if r.returncode == 0 else (out[-8:] or [f"{script} exit {r.returncode}"])


def conn12d_26_2_fuzz(fresh):
    """CONN-12d: 26.3 fuzz samples decoded by 26.2: every difference is a listed, handled layout change."""
    return fuzz("26.2", fresh)


def conn12d_26_2_samples(fresh):
    """CONN-12d: Pumpkin-written packets in 26.2 decoded by the 26.2 decoder, 0 errors."""
    return _tool("samples.py", "26.2")


def conn12d_26_2_serverbound(fresh):
    """CONN-12d: vanilla 26.2 serverbound samples read by Pumpkin, every byte consumed."""
    return _tool("serverbound.py", "26.2")


def conn12d_26_2_semantic(fresh):
    """CONN-12d: Pumpkin packets in 26.3 and 26.2 decode to the same values (explained differences listed)."""
    return _tool("semantic.py", "26.2")


def conn12f_26_1_2_fuzz(fresh):
    """CONN-12f: 26.2 fuzz samples decoded by 26.1.2: every difference is a listed, handled layout change."""
    return fuzz("26.1.2", fresh)


def conn12f_26_1_2_samples(fresh):
    """CONN-12f: Pumpkin-written packets in 26.1.2 decoded by the 26.1.2 decoder, 0 errors."""
    return _tool("samples.py", "26.1.2")


def conn12f_26_1_2_serverbound(fresh):
    """CONN-12f: vanilla 26.1.2 serverbound samples read by Pumpkin, every byte consumed."""
    return _tool("serverbound.py", "26.1.2")


def conn12f_26_1_2_semantic(fresh):
    """CONN-12f: Pumpkin packets in 26.3 and 26.1.2 decode to the same values (explained differences listed)."""
    return _tool("semantic.py", "26.1.2")


CASES = [conn12d_26_2_fuzz, conn12d_26_2_samples, conn12d_26_2_serverbound, conn12d_26_2_semantic,
         conn12f_26_1_2_fuzz, conn12f_26_1_2_samples, conn12f_26_1_2_serverbound, conn12f_26_1_2_semantic]


def run(lab_, fresh=False, show=8):
    cases = mism = 0
    for fn in CASES:
        cases += 1
        try:
            diffs = fn(fresh)
        except Exception as e:  # noqa: BLE001 - a crashed check is a mismatch, not a harness crash
            diffs = [f"{type(e).__name__}: {e}"]
        if diffs:
            mism += 1
            print(f"  {fn.__name__}: {len(diffs)} mismatch(es)")
            for x in diffs[:show]:
                print(f"    {x[:300]}")
        else:
            print(f"  {fn.__name__}: ok")
    return {"cases": cases, "mismatches": mism}
