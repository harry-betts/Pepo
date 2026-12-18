"""L2 evidence for the older-protocol rows CONN-12a/b/c/e/g (vanilla vs Pumpkin, one headless bot session per server and version).

`tools/multiversion/bot.py <version>` logs the mv_bot of that protocol into Pumpkin, and with `--vanilla` into the official
server of that version (jar fetched by `extract.fetch_jar`), and leaves `.local/multiversion/<version>/<side>/dump.txt` (every packet
as `direction phase name hex`). This harness runs both sides for 26.2 (776), 26.1.2 (775) and 1.21.11 (774) and compares:
  conn12a_<v>  login phase: clientbound packet names in order (compression, login_finished), the select_known_packs payload;
  conn12b_<v>  configuration phase: update_enabled_features payload, the ordered list of registry ids of registry_data, the
               number of update_tags packets and clientbound configuration packet names as a multiset;
  conn12<c|e|g>_<v>_session  both bots PASS (join, chunks, walk, place and break, chat, 0 decode errors by the version's vanilla
               decoder) and every core play packet (login, player_position, level_chunk_with_light, block_update, system_chat,
               game_event, player_info_update, set_default_spawn_position, set_time) appears on both servers.
Rows: CONN-12a, CONN-12b, CONN-12c (26.2), CONN-12e (26.1.2), CONN-12g (1.21.11); see docs/parity/own_harness_rows.json.
Run: python3 tools/parity/parity.py l2_mv (a few minutes per version; build first as in tools/multiversion/bot.py)."""
import collections
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "l2_mv"
AREA = "older-protocol sessions (26.2, 26.1.2, 1.21.11): login, configuration and play packets, vanilla vs Pumpkin"

VERSIONS = [("26.3", "i"), ("26.2", "c"), ("26.1.2", "e"), ("1.21.11", "g")]
CORE = ["login", "player_position", "level_chunk_with_light", "block_update", "system_chat", "game_event",
        "player_info_update", "set_default_spawn_position", "set_time"]


def _dump(version, side):
    rows = []
    for l in (lab.ROOT / ".local" / "multiversion" / version / side / "dump.txt").read_text().splitlines():
        p = l.split(" ")
        if len(p) >= 3:
            rows.append((p[0], p[1], p[2], p[3] if len(p) > 3 else ""))
    return rows


def _registry_id(hexs):
    b = bytes.fromhex(hexs)
    n = b[0]                                  # ids are shorter than 128 bytes: a one-byte varint
    return b[1:1 + n].decode("utf-8", "replace")


def _compare(version):
    d = {s: _dump(version, s) for s in ("pumpkin", "vanilla")}
    out = {}
    cb = lambda s, ph: [r for r in d[s] if r[0] == "clientbound" and r[1] == ph]
    # a: login phase
    a = []
    la, lb = [r[2] for r in cb("vanilla", "login")], [r[2] for r in cb("pumpkin", "login")]
    if la != lb:
        a.append(f"login packets vanilla {la} pumpkin {lb}")
    ka = [r[3] for r in cb("vanilla", "configuration") if r[2] == "select_known_packs"]
    kb = [r[3] for r in cb("pumpkin", "configuration") if r[2] == "select_known_packs"]
    if ka != kb:
        a.append(f"select_known_packs vanilla {ka} pumpkin {kb}")
    out["a"] = a
    # b: configuration phase
    b = []
    fa = [r[3] for r in cb("vanilla", "configuration") if r[2] == "update_enabled_features"]
    fb = [r[3] for r in cb("pumpkin", "configuration") if r[2] == "update_enabled_features"]
    if fa != fb:
        b.append(f"update_enabled_features vanilla {fa} pumpkin {fb}")
    ra = [_registry_id(r[3]) for r in cb("vanilla", "configuration") if r[2] == "registry_data"]
    rb = [_registry_id(r[3]) for r in cb("pumpkin", "configuration") if r[2] == "registry_data"]
    if sorted(ra) != sorted(rb):
        b.append(f"registry ids only on vanilla {sorted(set(ra) - set(rb))} only on pumpkin {sorted(set(rb) - set(ra))}")
    ta = sum(1 for r in cb("vanilla", "configuration") if r[2] == "update_tags")
    tb = sum(1 for r in cb("pumpkin", "configuration") if r[2] == "update_tags")
    if ta != tb:
        b.append(f"update_tags packets vanilla {ta} pumpkin {tb}")
    na = collections.Counter(r[2] for r in cb("vanilla", "configuration") if r[2] not in ("registry_data", "update_tags", "custom_payload"))
    nb = collections.Counter(r[2] for r in cb("pumpkin", "configuration") if r[2] not in ("registry_data", "update_tags", "custom_payload"))
    if na != nb:
        b.append(f"configuration packet names vanilla {dict(na)} pumpkin {dict(nb)}")
    out["b"] = b
    # play core packets
    s = []
    for side in ("vanilla", "pumpkin"):
        have = {r[2] for r in cb(side, "play")}
        miss = [c for c in CORE if c not in have]
        if miss:
            s.append(f"{side} never sent core packets {miss}")
    out["s"] = s
    return out


def run(lab_, fresh=False, show=8):
    cases = mism = 0
    for version, letter in VERSIONS:
        ok = {}
        for side in ("pumpkin", "vanilla"):
            cmd = [sys.executable, str(lab.ROOT / "tools" / "multiversion" / "bot.py"), version] + (["--vanilla"] if side == "vanilla" else [])
            r = subprocess.run(cmd, cwd=lab.ROOT, capture_output=True, text=True, timeout=1500)
            ok[side] = r.returncode == 0
            if r.returncode:
                print(f"    bot.py {version} {side} exit {r.returncode}: {(r.stdout + r.stderr)[-600:]}")
        try:
            res = _compare(version)
        except (OSError, ValueError) as e:
            res = {"a": [f"cannot compare dumps: {e}"], "b": [f"cannot compare dumps: {e}"], "s": [f"cannot compare dumps: {e}"]}
        sess = list(res["s"]) + [f"bot.py {version} {s} did not PASS" for s in ("pumpkin", "vanilla") if not ok[s]]
        for case, diffs in ((f"conn12a_{version.replace('.', '_')}", res["a"]), (f"conn12b_{version.replace('.', '_')}", res["b"]),
                            (f"conn12{letter}_{version.replace('.', '_')}_session", sess)):
            cases += 1
            if diffs:
                mism += 1
                print(f"  {case}: {len(diffs)} mismatch(es)")
                for x in diffs[:show]:
                    print(f"    {x[:300]}")
            else:
                print(f"  {case}: ok")
    return {"cases": cases, "mismatches": mism}
