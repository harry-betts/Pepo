"""L2 evidence for E2EX-08 (compatibility matrix): the `e2e_modes` sessions (same bot session per server-mode variant on real
vanilla 26.3 and the real `pumpkin` binary) re-judged with the L2 rule: the COMMON PATH must match exactly and every
remaining difference must be listed.

Per variant (compress_-1/0/64/256, status_off) the checks are:
  joined, compression_threshold, chat_echo, block_update_state (state id of the setblock update, packet kind ignored),
  disconnect_clean, status_ping            exact equality (booleans / numbers)
  play_packets                             the SET of clientbound play packet names in the first 40 ticks: names present on
                                           only one side must be in ALLOWED_ONLY_VANILLA / ALLOWED_ONLY_PUMPKIN (the
                                           documented packet-set differences); any other name is a mismatch
  status_ping (status_off variant)         documented: Pumpkin has no `enable-status` option (DOCUMENTED below)
L3 additions: the login-phase variants `online_hello` (online mode: the encryption request has the same fields) and `encryption_offline`
(offline mode with Pumpkin's default `encryption = true`), see `e2e_modes.hello_probe`; every documented difference below cites a D id.
Not runnable (printed from e2e_modes.SKIPPED): the Mojang `hasJoined` round trip, BungeeCord / Velocity / HAProxy forwarding and
prevent-proxy-connections have no vanilla 26.3 counterpart (D187) or need a real account.

PASS MARK: 0 mismatches. A row reaches L2 when this passes and the ALLOWED_* lists are cited in the row note / KNOWN_ISSUES.
Run: python3 tools/parity/parity.py l2_e2e_modes     (about 3-4 minutes: 10 short server runs)
Env: PUMPKIN_BIN, PARITY_XMX, E2E_MODES_ONLY=<variant,...> (same as e2e_modes). Result: .local/parity/l2_e2e_modes/last.json
"""
import json
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import e2e_modes as em  # noqa: E402

NAME = "l2_e2e_modes"
AREA = "E2EX-08 L2: server-mode matrix (compression thresholds, status), exact join/chat/block-update/disconnect plus documented packet-set differences"

# Documented packet-set differences of the first 40 ticks (D185). Anything else is a mismatch.
# section_blocks_update: vanilla batches terrain/fluid ticks near spawn into it in some runs (timing noise, seen in one of five variants)
# block_update: the same terrain/fluid tick noise as a single block change (the scenario's own setblock is compared by `block_update_state`)
ALLOWED_ONLY_VANILLA = {"add_entity", "block_update", "bundle_delimiter", "light_update", "section_blocks_update"}
ALLOWED_ONLY_PUMPKIN = {"block_entity_data", "level_event", "system_chat"}
DOCUMENTED = {
    ("status_off", "status_ping"): "D158: Pumpkin has no `enable-status` key; it keeps answering the server-list ping (vanilla stops)",
    ("encryption_offline", "hello_sent"): "D186: Pumpkin's default `encryption = true` sends the encryption request (should_authenticate = false) in offline mode; vanilla sends none",
    ("encryption_offline", "first_final"): "D186: Pumpkin's default `encryption = true` sends the encryption request (should_authenticate = false) in offline mode; vanilla sends none",
    ("encryption_offline", "packets_before_hello"): "D186: Pumpkin sends login_compression before the encryption request (vanilla: after the encryption handshake)",
    ("online_hello", "packets_before_hello"): "D186: Pumpkin sends login_compression before the encryption request (vanilla: after the encryption handshake)",
}
for _k in ("hello_sent", "server_id", "public_key_len", "verify_token_len", "should_authenticate"):
    DOCUMENTED.setdefault(("encryption_offline", _k), DOCUMENTED[("encryption_offline", "hello_sent")])
HELLO_CHECKS = ("hello_sent", "first_final", "server_id", "public_key_len", "verify_token_len", "should_authenticate", "packets_before_hello", "error")


def block_state(obs):
    v = obs.get("block_update")
    return None if not v else v[1]


def judge(variant, v, p):
    """-> list of (check, vanilla, pumpkin, verdict) with verdict in same / DIFF / documented."""
    rows = []
    for k in ("joined", "compression_threshold", "chat_echo", "disconnect_clean", "status_ping"):
        a, b = v.get(k), p.get(k)
        if a == b:
            rows.append((k, a, b, "same"))
        elif (variant, k) in DOCUMENTED:
            rows.append((k, a, b, "documented: " + DOCUMENTED[(variant, k)]))
        else:
            rows.append((k, a, b, "DIFF"))
    a, b = block_state(v), block_state(p)
    rows.append(("block_update_state", a, b, "same" if a == b else "DIFF"))
    pa, pb = set(v.get("play_packets") or []), set(p.get("play_packets") or [])
    only_v, only_p = pa - pb, pb - pa
    bad_v, bad_p = only_v - ALLOWED_ONLY_VANILLA, only_p - ALLOWED_ONLY_PUMPKIN
    if not only_v and not only_p:
        verdict = "same"
    elif not bad_v and not bad_p:
        verdict = f"documented: D185: only vanilla {sorted(only_v)}, only pumpkin {sorted(only_p)}"
    else:
        verdict = f"DIFF unexpected only-vanilla {sorted(bad_v)}, only-pumpkin {sorted(bad_p)}"
    rows.append(("play_packets", len(pa), len(pb), verdict))
    return rows


def run(lab, fresh=False, show=8):
    import perf
    import e2e_import
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    only = {x.strip() for x in os.environ.get("E2E_MODES_ONLY", "").split(",") if x.strip()}
    out = lab.LOCAL / "l2_e2e_modes"
    out.mkdir(parents=True, exist_ok=True)
    results, cases, mism, doc = {}, 0, 0, 0
    for name, var in em.VARIANTS:
        if only and name not in only:
            continue
        res = {}
        for kind in ("vanilla", "pumpkin"):
            t0 = time.time()
            try:
                res[kind], _ = em.run_variant(perf, lab, e2e_import, kind, var)
            except Exception as e:  # noqa: BLE001
                res[kind] = {"_failure": f"{type(e).__name__}: {str(e)[:300]}"}
            print(f"[l2_e2e_modes] {name} {kind} done in {time.time() - t0:.0f}s", flush=True)
        results[name] = res
        v, p = res["vanilla"], res["pumpkin"]
        if "_failure" in v or "_failure" in p:
            cases += 1
            mism += 1
            print(f"  {name}: FAILURE vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
            continue
        for k, a, b, verdict in judge(name, v, p):
            cases += 1
            if verdict.startswith("DIFF"):
                mism += 1
            elif verdict.startswith("documented"):
                doc += 1
            print(f"  {name:13} {k:22} vanilla={str(a)[:30]:30} pumpkin={str(b)[:30]:30} {verdict[:300]}")
        if v.get("status_ping_error") or p.get("status_ping_error"):
            print(f"  {name}: status ping failed: vanilla={v.get('status_ping_error')} pumpkin={p.get('status_ping_error')}")
        if v.get("join_error") or p.get("join_error"):
            print(f"  {name}: join errors vanilla={v.get('join_error')} pumpkin={p.get('join_error')}")
    for name, var in em.HELLO_VARIANTS:
        if only and name not in only:
            continue
        res = {}
        for kind in ("vanilla", "pumpkin"):
            t0 = time.time()
            try:
                res[kind] = em.run_hello(perf, lab, e2e_import, kind, var)
            except Exception as e:  # noqa: BLE001
                res[kind] = {"error": f"{type(e).__name__}: {str(e)[:300]}"}
            print(f"[l2_e2e_modes] {name} {kind} done in {time.time() - t0:.0f}s", flush=True)
        results[name] = res
        v, p = res["vanilla"], res["pumpkin"]
        for k in HELLO_CHECKS:
            a, b = v.get(k), p.get(k)
            cases += 1
            if a == b:
                verdict = "same"
            elif (name, k) in DOCUMENTED:
                verdict = "documented: " + DOCUMENTED[(name, k)]
                doc += 1
            else:
                verdict = "DIFF"
                mism += 1
            print(f"  {name:18} {k:22} vanilla={str(a)[:30]:30} pumpkin={str(b)[:30]:30} {verdict[:300]}")
    for sk, why in em.SKIPPED:
        print(f"  skipped {sk}: {why}")
    (out / "last.json").write_text(json.dumps(results, indent=1, default=str))
    print(f"[l2_e2e_modes] {cases} checks, {mism} mismatches, {doc} documented differences")
    return {"cases": cases, "mismatches": mism}
