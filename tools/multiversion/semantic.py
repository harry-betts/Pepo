#!/usr/bin/env python3
"""Does an older client read the same thing a 26.3 client reads? Pumpkin writes every packet of the
`protocol_clientbound` probe twice, in 26.3 and in <version>; each copy is decoded by its own version's vanilla
decoder (`MvWireOracle show`, registry entries by name) and the two decodings are compared field by field.

  python3 tools/multiversion/semantic.py <version> [--all]

A sample whose decodings differ is listed with both texts; differences that are expected (content the older version
lacks, fields the older layout does not have) are accepted by EXPECTED below with a reason. --all prints every pair.
Build the probe first: tools/parity/cargo_locked.sh build --profile parity -p pumpkin-parity
"""
import gzip
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import wire  # noqa: E402
from samples import PROBE, varint  # noqa: E402

CURRENT = "26.3"

# 26.3 renderings rewritten into the older shape: (regex, replacement). Applied to the 26.3 text.
REWRITE_CURRENT = [
    # chunk block entities: 26.3 made the tag optional.
    (r"tag=Optional\[(\{[^\]]*\})\]", r"tag=\1"),
    (None, lambda s: particles_26_3(s)),
]
# Older renderings: a nullable field that 26.3 decodes as an Optional.
REWRITE_OLD = [
    (r"previousGameType=null", "previousGameType=Optional.empty"),
]

# (version prefix, sample label) -> reason the decodings may differ. Keep reasons concrete.
EXPECTED = {}
for _v in ("26.2", "26.1", "1.21"):
    EXPECTED.update({
        (_v, "explode"): "26.3 added play_sound (true in 26.3, absent before)",
        (_v, "explode2"): "26.3 added play_sound",
        (_v, "explode_tnt"): "26.3 added play_sound",
        (_v, "animate"): "26.3 renumbered the animate actions (leave_bed is 0 in 26.3, 2 before); same action",
        (_v, "swing_animation"): "no swing_animation packet before 26.3: Pumpkin sends animate swing_off_hand (3)",
        (_v, "swing_animation_stab"): "no swing_animation packet before 26.3: Pumpkin sends animate swing_main_hand (0)",
        (_v, "open_sign_editor"): "26.3 sends a SignTextSlot (FRONT) instead of is_front_text (true); same side",
        (_v, "move_vehicle"): "26.3 wraps position and rotation in a movement record; same values",
        (_v, "move_entity_pos"): "26.3 wraps the deltas in a Linear movement; same entity, deltas, rotation, on-ground",
        (_v, "move_entity_pos_rot"): "26.3 wraps the deltas in a Linear movement; same values",
        (_v, "move_entity_rot"): "26.3 wraps the deltas in a Linear movement; same values",
        (_v, "entity_position_sync"): "26.3 dropped the delta movement (Pumpkin sends its velocity to older clients); "
                                      "same position, rotation, on-ground",
    })
for _v in ("26.1", "1.21"):
    EXPECTED[(_v, "login_finished")] = "26.2 added the session id"
    EXPECTED[(_v, "set_player_team_create")] = "26.2 made the team colour optional (Optional[RED] vs RED); same values"
    EXPECTED[(_v, "set_player_team_update")] = "26.2 made the team colour optional; same values"
    for _d in range(4):
        EXPECTED[(_v, f"login_dim{_d}")] = "26.2 added online_mode to login; every other field the same"


def write(version):
    data = json.loads(gzip.open(ROOT / "assets" / "multiversion" / f"{version}.json.gz").read())
    out = subprocess.run([str(PROBE), "clientbound"], capture_output=True, text=True, check=True,
                         env=dict(os.environ, PARITY_MV_PROTOCOL=str(data["protocol"]))).stdout
    rows = {}
    for line in out.splitlines():
        d, state, h, label = line.split(" ")[:4]
        if h == "-":
            continue
        raw = bytes.fromhex(h)
        pid, n = varint(raw)
        rows[label] = (d, state, data["packets"][d][state][pid], raw[n:].hex())
    return rows


def show(version, rows, labels):
    tmp = ROOT / ".local" / "multiversion" / version / "semantic.txt"
    tmp.parent.mkdir(parents=True, exist_ok=True)
    tmp.write_text("".join(f"{rows[l][0]} {rows[l][1]} {rows[l][2]} {rows[l][3]}\n" for l in labels))
    res = wire.run(version, "show", str(tmp), capture=True).splitlines()
    return dict(zip(labels, res))


def particles_26_3(s):
    """level_particles of 26.3 in the older shape: one max speed (Pumpkin writes the same value on every axis) and
    no randomization type (Pumpkin always sends the default)."""
    m = re.match(r"(ClientboundLevelParticlesPacket\[alwaysShow=\w+, count=-?\d+, )(.*)$", s)
    speeds = re.findall(r"([xyz])MaxSpeed=([^,\]]*)", s)
    if not m or len(speeds) != 3 or len({v for _, v in speeds}) != 1 or "randomizationType=DEFAULT" not in s:
        return s
    rest = re.sub(r", [xyz]MaxSpeed=[^,\]]*", "", m.group(2)).replace("randomizationType=DEFAULT, ", "")
    return f"{m.group(1)}maxSpeed={speeds[0][1]}, {rest}"


def norm(s, rewrites=()):
    s = re.sub(r"(/0x[0-9a-f]+)?@[0-9a-f]{4,}", "@", s)
    for pat, rep in rewrites:
        s = rep(s) if callable(rep) and pat is None else re.sub(pat, rep, s)
    return s


def first_diff(x, y, ctx=150):
    """The two texts around their first difference."""
    i = 0
    while i < min(len(x), len(y)) and x[i] == y[i]:
        i += 1
    lo = max(0, i - ctx)
    pre = "..." if lo else ""
    return pre + x[lo:i + ctx], pre + y[lo:i + ctx]


def main():
    version = sys.argv[1]
    show_all = "--all" in sys.argv
    old, new = write(version), write(CURRENT)
    labels = [l for l in new if l in old]
    a, b = show(CURRENT, new, labels), show(version, old, labels)
    same = expected = 0
    bad = []
    for l in labels:
        x, y = norm(a[l], REWRITE_CURRENT), norm(b[l], REWRITE_OLD)
        if x == y:
            same += 1
            if show_all:
                print(f"  same {l}: {x[:200]}")
            continue
        reason = next((r for (v, lab), r in EXPECTED.items() if version.startswith(v) and lab == l), None)
        if reason:
            expected += 1
            dx, dy = first_diff(x, y)
            print(f"  expected {l} ({reason})\n    {CURRENT}: {dx}\n    {version}: {dy}")
        else:
            bad.append(l)
            dx, dy = first_diff(x, y)
            print(f"  DIFF {l} ({new[l][2]})\n    {CURRENT}: {dx}\n    {version}: {dy}")
    only_new = [l for l in new if l not in old]
    print(f"{version}: {len(labels)} samples written in both versions: {same} read the same, {expected} expected "
          f"differences, {len(bad)} unexplained; not sent to {version}: {only_new}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
