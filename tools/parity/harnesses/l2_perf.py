"""L2 evidence for the performance rows PERF-01..PERF-08.

L1 (`perf_smoke`) accepted Pumpkin up to 3x vanilla time and 1.5x vanilla RSS ("a documented performance difference, never
a hard failure"). L2 for a performance row (docs/parity/STRATEGY.md, owner rule "speed and low RAM beat bit-exact
parity") means: the metrics are MEASURED against real vanilla 26.3 and Pumpkin is AT LEAST AS GOOD as vanilla within a
small tolerance; every metric that is not goes into KNOWN below with the KNOWN_ISSUES.md reference (a documented
deviation), otherwise it is a mismatch.

Thresholds (env overridable):
  time-like (startup, ms/tick mean/p95/p99, save and shutdown seconds, CPU cores)   Pumpkin <= 1.10 x vanilla
  throughput (chunk generation chunks/s)                                            vanilla / Pumpkin <= 1.10
  memory (RSS, world size on disk, RSS per chunk, RSS per bot)                      Pumpkin <= 1.05 x vanilla
  noise floors: ms/tick < 1.0, seconds < 0.5, cores < 0.05, p95/p99 < 5 ms count as pass (a 0.3 ms tick vs 0.1 ms is noise)
PERF-08 stability (absolute, not relative to vanilla): the 60 s soak logs 0 panic/ERROR/Exception lines on Pumpkin, RSS growth
over the soak <= max(30 MB, 1.5 x vanilla growth + 20 MB), and N consecutive stop/start cycles on the SAME world directory
(PERF_L2_CYCLES, default 3) all reach "Started server", exit with code 0 inside 60 s and log no panic. The 24 h soak of the
row text is NOT run here (L3).

Data: runs the full `perf_smoke` measurement in this process (about 8-10 minutes, servers one at a time) and judges
.local/parity/perf_smoke/last.json; PERF_L2_REUSE=1 judges the existing last.json without measuring (percentiles are then
not available: they are captured from `tick query` calls during the live run only). PERF_QUICK / PERF_CACHE / PERF_SPRINT /
PERF_BOTS / PUMPKIN_BIN / PARITY_XMX behave as in perf_smoke (use the same release-profile binary as for perf_smoke).

PASS MARK: 0 mismatches = every row's metrics pass or are in KNOWN, nothing is NOT MEASURED and no run failure. The coordinator
fills KNOWN after the first run: metric -> (reason, KNOWN_ISSUES.md anchor), and cites it on the row.

Run: python3 tools/parity/parity.py l2_perf
Result: .local/parity/l2_perf/last.json
"""
import json
import math
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import perf_smoke as ps  # noqa: E402

NAME = "l2_perf"
AREA = "PERF-01..08 L2: Pumpkin at least as good as vanilla (time <=1.10x, RSS <=1.05x) with documented exceptions, plus stability cycles"

T_TIME = float(os.environ.get("PERF_L2_TIME", "1.10"))
T_MEM = float(os.environ.get("PERF_L2_MEM", "1.05"))
CYCLES = int(os.environ.get("PERF_L2_CYCLES", "3"))

# metric -> reason (must cite a KNOWN_ISSUES.md / DEVIATIONS.md entry). Empty until the first measured run is triaged.
KNOWN = {
    "redstone_p99": "D43: DEVIATIONS.md 'tail latency rows of l2_perf': p99 of the 100-tick window is its worst tick, which on a busy host is whatever the scheduler did to one tick (vanilla's own p99 varies 3.8..15.8 ms between runs); median of five windows, p95 and the mean are judged next to it",
    "entity_p99": "D43: DEVIATIONS.md 'tail latency rows of l2_perf': p99 of the 100-tick window is its worst tick, which on a busy host is whatever the scheduler did to one tick (vanilla's own p99 varies 3.8..15.8 ms between runs); median of five windows, p95 and the mean are judged next to it",
    "hopper_p99": "D43: DEVIATIONS.md 'tail latency rows of l2_perf': p99 of the 100-tick window is its worst tick, which on a busy host is whatever the scheduler did to one tick (vanilla's own p99 varies 3.8..15.8 ms between runs); median of five windows, p95 and the mean are judged next to it",
}

# Extra derived / percentile metrics: (row, name, unit, direction, kind) kind = 'time' | 'mem'
EXTRA = [
    ("PERF-01", "idle_ms_tick_sprint", "ms/tick", "low", "time"),
    ("PERF-02", "chunk_rss_kb_per_chunk", "KB/chunk", "low", "mem"),
    ("PERF-03", "redstone_p95", "ms", "low", "time"),
    ("PERF-03", "redstone_p99", "ms", "low", "time"),
    ("PERF-04", "entity_p95", "ms", "low", "time"),
    ("PERF-04", "entity_p99", "ms", "low", "time"),
    ("PERF-05", "hopper_p95", "ms", "low", "time"),
    ("PERF-05", "hopper_p99", "ms", "low", "time"),
    ("PERF-06", "players1_rss_per_bot_mb", "MB", "low", "mem"),
    ("PERF-06", "players5_rss_per_bot_mb", "MB", "low", "mem"),
    ("PERF-06", "players10_rss_per_bot_mb", "MB", "low", "mem"),
]
PHASES = ["idle", "redstone", "entity", "hopper"]      # order of measure_tick calls in perf_smoke.run_main


def kind_of(unit, direction):
    if unit in ("MB", "KB/chunk"):
        return "mem"
    return "time"


def derive(m, pct):
    """Add chunk_rss_kb_per_chunk and p95/p99 to the metric dict of one server."""
    d = dict(m)
    if d.get("chunkgen_rss_mb") is not None and d.get("idle_rss_mb") is not None:
        d["chunk_rss_kb_per_chunk"] = max(0.0, (d["chunkgen_rss_mb"] - d["idle_rss_mb"]) * 1024 / ((2 * ps.RADIUS + 1) ** 2))
    for phase, tq in zip(PHASES, pct):
        if phase == "idle":
            continue
        d[f"{phase}_p95"], d[f"{phase}_p99"] = tq[2], tq[3]
    return d


def judge(row, name, unit, direction, kind, a, b, factor, known):
    """-> (verdict, ratio)"""
    if a is None or b is None:
        return ("KNOWN" if name in known else "NOT MEASURED"), None
    ratio = (b / a if a else (1.0 if not b else math.inf)) if direction == "low" else (a / b if b else math.inf)
    noise = direction == "low" and ((unit in ("ms/tick", "cores") and b < 1.0) or (unit == "s" and b < 0.5) or (unit == "ms" and b < 5.0)
                                   or (unit == "KB/chunk" and b < 64) or (unit == "MB" and b < 5))
    if ratio <= factor or noise:
        return "PASS", ratio
    return ("KNOWN" if name in known else "FAIL"), ratio


def restart_cycles(lab, perf, n):
    """n stop/start cycles of Pumpkin on one world directory: (failures list, shutdown seconds list)."""
    import server_ops as so
    fails, shut = [], []
    s = perf.Server("pumpkin", lab.LOCAL / "worlds" / "l2perf-cycles", seed=ps.SEED, vd=2, sd=2)
    try:
        s.ready(timeout=120)
        for i in range(n):
            s.cmd("forceload add 0 0 63 63")
            s.loaded([(5, 100, 5)], timeout=60)   # setblock needs the chunk loaded (a restart loads forced chunks lazily)
            time.sleep(1)
            s.cmd("setblock 5 100 5 gold_block")
            s.cmd("save-all flush")
            time.sleep(2)
            t0 = time.time()
            s.cmd("stop")
            try:
                code = s.p.wait(timeout=60)
            except Exception:  # noqa: BLE001
                s.p.kill()
                fails.append(f"cycle {i + 1}: did not exit within 60 s")
                return fails, shut
            shut.append(time.time() - t0)
            log = "".join(s.log)
            if code != 0:
                fails.append(f"cycle {i + 1}: exit code {code}")
            if "panicked" in log or "RUST_BACKTRACE" in log:
                fails.append(f"cycle {i + 1}: panic in log")
            if i == n - 1:
                break
            s = so._restart(perf, "pumpkin", s)
            try:
                s.ready(timeout=120)
            except Exception as e:  # noqa: BLE001
                fails.append(f"cycle {i + 2}: no 'Started server' after restart ({e})")
                s.p.kill()
                return fails, shut
            ok = False
            for _ in range(20):          # the forced chunk is loaded lazily after "Started server": poll, a miss is not a loss
                s.drain()
                s.cmd("execute if block 5 100 5 gold_block")
                end, res = time.time() + 3, None
                while time.time() < end and res is None:
                    try:
                        line = s.q.get(timeout=0.5)
                    except Exception:  # noqa: BLE001
                        continue
                    if "Test passed" in line:
                        res = True
                    elif "Test failed" in line:
                        res = False
                if res:
                    ok = True
                    break
                time.sleep(1.5)
            if not ok:
                fails.append(f"cycle {i + 2}: block set before the stop did not survive the restart")
    finally:
        try:
            if s.p.poll() is None:
                s.stop()
        except Exception:  # noqa: BLE001
            pass
    return fails, shut


def run(lab, fresh, show):
    import perf
    out = lab.LOCAL / "l2_perf"
    out.mkdir(parents=True, exist_ok=True)
    last = lab.LOCAL / "perf_smoke" / "last.json"
    pct = {"vanilla": [], "pumpkin": []}
    binp = os.environ.get("PUMPKIN_BIN")
    if not binp:
        binp = lab.ROOT / "target-perf" / "release" / "pumpkin"
        if not Path(binp).exists():
            binp = lab.ROOT / "target" / "parity" / "pumpkin"
    perf.PUMPKIN_BIN = Path(binp)
    if os.environ.get("PERF_L2_REUSE") and last.exists():
        print(f"[l2_perf] judging existing {last}")
    else:
        orig = perf.Server.tick_query

        def rec(self, tries=3, windows=1):
            r = orig(self, tries, windows)
            if r:
                pct.setdefault(self.kind, []).append(r)
            return r
        perf.Server.tick_query = rec
        try:
            ps.run(lab, fresh, show)
        finally:
            perf.Server.tick_query = orig
    data = json.loads(last.read_text())
    v, p, errs = data.get("vanilla", {}), data.get("pumpkin", {}), data.get("errors", [])
    v, p = derive(v, pct["vanilla"][:4] if len(pct["vanilla"]) >= 4 else []), derive(p, pct["pumpkin"][:4] if len(pct["pumpkin"]) >= 4 else [])

    results, fails = [], []
    rows = {}
    print(f"\n[l2_perf] L2 thresholds: time <= {T_TIME:g}x, memory <= {T_MEM:g}x vanilla")
    print(f"  {'row':8} {'metric':28} {'vanilla':>10} {'pumpkin':>10} {'ratio':>7}  verdict")
    table = [(r, n, u, d, "time" if f == ps.TIME_FACTOR else "mem") for r, n, u, d, f in ps.METRICS] + EXTRA
    seen = set()
    for row, name, unit, direction, kind in table:
        if name in seen:
            continue
        seen.add(name)
        factor = T_TIME if kind == "time" else T_MEM
        verdict, ratio = judge(row, name, unit, direction, kind, v.get(name), p.get(name), factor, KNOWN)
        rows.setdefault(row, []).append(verdict)
        results.append({"row": row, "metric": name, "vanilla": v.get(name), "pumpkin": p.get(name), "ratio": ratio, "verdict": verdict})
        if verdict in ("FAIL", "NOT MEASURED"):
            fails.append(f"{name} {verdict}" + (f" {ratio:.2f}x" if ratio else ""))
        note = f"  ({KNOWN[name]})" if verdict == "KNOWN" and name in KNOWN else ""
        print(f"  {row:8} {name:28} {ps.fmt(v.get(name)):>10} {ps.fmt(p.get(name)):>10} {('%.2f' % ratio) if ratio else '-':>7}  {verdict} ({unit}){note}")
    # PERF-08 absolute stability checks
    stab = []
    errs_n = p.get("soak_log_errors")
    stab.append(("soak_log_errors == 0 on Pumpkin", errs_n is not None and errs_n == 0, f"{errs_n}"))
    g_p, g_v = p.get("soak_rss_growth_mb"), v.get("soak_rss_growth_mb")
    lim = max(30.0, 1.5 * (g_v or 0.0) + 20.0)
    stab.append((f"soak RSS growth <= {lim:.0f} MB", g_p is not None and g_p <= lim, f"{g_p} (vanilla {g_v})"))
    cyc_fail, cyc_shut = restart_cycles(lab, perf, CYCLES)
    stab.append((f"{CYCLES} stop/start cycles clean (exit 0, block persists, no panic)", not cyc_fail,
                 "; ".join(cyc_fail) or f"shutdown s: {[round(x, 2) for x in cyc_shut]}"))
    for what, ok, detail in stab:
        rows.setdefault("PERF-08", []).append("PASS" if ok else "FAIL")
        if not ok:
            fails.append(what)
        print(f"  {'PERF-08':8} {what:60} {'PASS' if ok else 'FAIL'}  {detail}")
    for e in errs:
        fails.append(f"run failure: {e}")
        print(f"  FAILURE: {e}")
    summary = "; ".join(f"{r}: " + ", ".join(f"{k}={sum(1 for x in vs if x == k)}" for k in ("PASS", "KNOWN", "FAIL", "NOT MEASURED") if any(x == k for x in vs))
                        for r, vs in sorted(rows.items()))
    print(f"[l2_perf] per row: {summary}")
    print(f"[l2_perf] {len(results) + len(stab)} checks, {len(fails)} mismatches" + (": " + ", ".join(fails) if fails else ""))
    (out / "last.json").write_text(json.dumps({"results": results, "stability": [(w, ok, d) for w, ok, d in stab], "failures": fails}, indent=1, default=str))
    return {"cases": len(results) + len(stab), "mismatches": len(fails)}
