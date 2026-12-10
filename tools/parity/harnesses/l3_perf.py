"""L3-scope performance measurements for PERF-01, 02, 06, 07, 08 (the parts `perf_smoke` / `l2_perf` do not cover).

NEVER RUN YET (written code-only while the machine was reserved; see docs/parity/VERIFY_BACKLOG.md). Only `python3 -m py_compile`.

What the catalog rows ask for beyond l2_perf and where it is measured here:
  PERF-01  "jar/binary size, RSS after 10 minutes idle"   -> binary_size_mb (info: vanilla jar size vs Pumpkin binary), idle_rss_1min_mb,
           idle_rss_10min_mb, idle_rss_growth_mb (minute 1 -> end; the idle window is PERF_L3_IDLE seconds, default 600)
  PERF-02  "overworld/nether/end, 1 and N threads"       -> chunkgen_{overworld,nether,end}_cps and *_kb_per_chunk (radius 7 = 225 chunks,
           one forceload command per dimension via `execute in`), and the overworld throughput pinned to 1 CPU, 4 CPUs (PERF_L3_CPUS)
           with os.sched_setaffinity on this process BEFORE the server starts (children inherit it; the same limit for the JVM and Pumpkin)
  PERF-06  "1/20/100 bot clients"                        -> players20_*, players100_* (cpu cores, mspt, rss) with perf_smoke.bots_run
  PERF-07  "load time of large worlds, shutdown time"    -> a radius-12 world is generated and saved, the server stops (reload_shutdown_s) and is
           started again on the SAME directory: reload_ready_s (boot to ready) and reload_chunks_s (every forced chunk loaded from disk again),
           reload_rss_mb
  PERF-08  "long-run stability"                          -> a soak of PERF_L3_SOAK_MIN minutes (default 20; 1440 = the 24 h of the row) with 5 bots
           teleporting in circles: soak_log_errors == 0, soak_rss_growth_mb bounded, soak_mspt vs vanilla, final tick-query P99 sanity
Judging is the same as l2_perf (time <= 1.10x, memory <= 1.05x vanilla with the same noise floors; stability rows absolute) so the
two harnesses read alike. A metric Pumpkin could not measure is a mismatch.

Env: PUMPKIN_BIN, PERF_BOTS (bench_bots), PARITY_XMX (vanilla heap, default 1536m), PERF_L3_ONLY=vanilla|pumpkin, PERF_L3_PHASES=comma list of
idle,dims,threads,reload,players,soak (default all), PERF_L3_IDLE, PERF_L3_SOAK_MIN, PERF_L3_CPUS (default "1,4"), PERF_L3_CACHE=1 reuses the
last vanilla numbers for the same jar and harness source.
Run: python3 tools/parity/parity.py l3_perf        Result: .local/parity/l3_perf/last.json
"""
import json
import math
import os
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import l2_perf  # noqa: E402
import perf_smoke as ps  # noqa: E402

NAME = "l3_perf"
AREA = "PERF-01/02/06/07/08 L3 scope: 10 min idle RSS, nether/end chunkgen, 1/4 CPU chunkgen, 20/100 bots, large world reload, long soak"

T_TIME = l2_perf.T_TIME
T_MEM = l2_perf.T_MEM
DIM_R = 7                      # chunks; 15x15 = 225 chunks fits one `forceload` command (limit 256)
RELOAD_R = 12
IDLE_S = int(os.environ.get("PERF_L3_IDLE", "600"))
SOAK_MIN = float(os.environ.get("PERF_L3_SOAK_MIN", "20"))
CPUS = [int(x) for x in os.environ.get("PERF_L3_CPUS", "1,4").split(",") if x]
ALL_PHASES = ["idle", "dims", "threads", "reload", "players", "soak"]

# metric -> reason (DEVIATIONS.md / KNOWN_ISSUES.md anchor); filled by the coordinator after the first measured run
KNOWN = {}

# (row, name, unit, direction, kind)
METRICS = [
    ("PERF-01", "idle_rss_1min_mb", "MB", "low", "mem"),
    ("PERF-01", "idle_rss_10min_mb", "MB", "low", "mem"),
    ("PERF-02", "chunkgen_overworld_cps", "chunks/s", "high", "time"),
    ("PERF-02", "chunkgen_nether_cps", "chunks/s", "high", "time"),
    ("PERF-02", "chunkgen_end_cps", "chunks/s", "high", "time"),
    ("PERF-02", "chunkgen_overworld_kb_per_chunk", "KB/chunk", "low", "mem"),
    ("PERF-02", "chunkgen_nether_kb_per_chunk", "KB/chunk", "low", "mem"),
    ("PERF-02", "chunkgen_end_kb_per_chunk", "KB/chunk", "low", "mem"),
    ("PERF-07", "reload_ready_s", "s", "low", "time"),
    ("PERF-07", "reload_chunks_s", "s", "low", "time"),
    ("PERF-07", "reload_shutdown_s", "s", "low", "time"),
    ("PERF-07", "reload_rss_mb", "MB", "low", "mem"),
    ("PERF-08", "soak_mspt", "ms/tick", "low", "time"),
    ("PERF-08", "soak_rss_mb", "MB", "low", "mem"),
]
for _c in CPUS:
    METRICS.append(("PERF-02", f"chunkgen_{_c}cpu_cps", "chunks/s", "high", "time"))
for _n in (20, 100):
    METRICS += [("PERF-06", f"players{_n}_cpu_cores", "cores", "low", "time"), ("PERF-06", f"players{_n}_mspt", "ms/tick", "low", "time"),
                ("PERF-06", f"players{_n}_rss_mb", "MB", "low", "mem")]
INFO = ["binary_size_mb", "idle_rss_growth_mb", "soak_rss_growth_mb", "soak_log_errors", "players20_rss_per_bot_mb", "players100_rss_per_bot_mb"]


# ------------------------------------------------------------------------------------------------ helpers
def dim_cmd(dim, cmd):
    return f"execute in minecraft:{dim} run {cmd}"


def dim_load(s, dim, r, timeout=ps.PHASE_TIMEOUT * 4):
    """Force-load the (2r+1)^2 chunk square of one dimension and wait until the corner/centre chunks report loaded. Returns seconds."""
    s.drain()
    t0 = time.time()
    lo, hi = -r * 16, r * 16 + 15
    s.cmd(dim_cmd(dim, f"forceload add {lo} {lo} {hi} {hi}"))
    pts = [(lo + 1, 64, lo + 1), (hi - 1, 64, hi - 1), (lo + 1, 64, hi - 1), (hi - 1, 64, lo + 1), (8, 64, 8)]
    time.sleep(0.5)
    while time.time() - t0 < timeout:
        ps.alive(s)
        s.drain()
        for x, y, z in pts:
            s.cmd(dim_cmd(dim, f"execute if loaded {x} {y} {z}"))
        ok = n = 0
        end = time.time() + 15
        while n < len(pts) and time.time() < end:
            try:
                line = s.q.get(timeout=1)
            except Exception:  # noqa: BLE001
                continue
            if "Test passed" in line:
                ok += 1
                n += 1
            elif "Test failed" in line:
                n += 1
        if n == len(pts) and ok == n:
            return time.time() - t0
        time.sleep(0.25)
    raise ps.Failure(f"{s.kind}: {dim} radius {r} not loaded after {timeout}s")


def boot(perf, lab, kind, tag, vd=2, sd=2):
    return ps.start(perf, lab, kind, tag, vd=vd, sd=sd)


def phase_idle(perf, lab, kind, m):
    s, _ = boot(perf, lab, kind, "idle")
    try:
        if kind == "pumpkin":
            m["binary_size_mb"] = Path(perf.PUMPKIN_BIN).stat().st_size / 1048576
        else:
            m["binary_size_mb"] = Path(lab.jar()).stat().st_size / 1048576
        ps.settle(s, 60)
        m["idle_rss_1min_mb"] = s.rss()
        end = time.time() + max(0, IDLE_S - 60)
        while time.time() < end:
            ps.alive(s)
            time.sleep(5)
        m["idle_rss_10min_mb"] = s.rss()
        m["idle_rss_growth_mb"] = m["idle_rss_10min_mb"] - m["idle_rss_1min_mb"]
    finally:
        ps.stop_timed(s)


def phase_dims(perf, lab, kind, m):
    s, _ = boot(perf, lab, kind, "dims")
    try:
        ps.settle(s, 10)
        for dim, key in (("overworld", "overworld"), ("the_nether", "nether"), ("the_end", "end")):
            base = s.rss()
            t = dim_load(s, dim, DIM_R)
            n = (2 * DIM_R + 1) ** 2
            m[f"chunkgen_{key}_cps"] = n / t
            m[f"chunkgen_{key}_kb_per_chunk"] = max(0.0, (s.rss() - base) * 1024 / n)
    finally:
        ps.stop_timed(s)


def phase_threads(perf, lab, kind, m):
    """Overworld chunk generation with the harness process (and so the server it spawns) pinned to the first N CPUs."""
    all_cpus = os.sched_getaffinity(0)
    avail = sorted(all_cpus)
    try:
        for c in CPUS:
            if c >= len(avail):
                continue          # pinning to every CPU is the unpinned chunkgen_overworld_cps
            os.sched_setaffinity(0, set(avail[:c]))
            s, _ = boot(perf, lab, kind, f"cpu{c}")
            try:
                ps.settle(s, 5)
                t = dim_load(s, "overworld", DIM_R)
                m[f"chunkgen_{c}cpu_cps"] = (2 * DIM_R + 1) ** 2 / t
            finally:
                ps.stop_timed(s)
    finally:
        os.sched_setaffinity(0, all_cpus)


def phase_reload(perf, lab, kind, m):
    import server_ops as so
    s, _ = boot(perf, lab, kind, "reload")
    try:
        s.load_radius(ps.RADIUS if RELOAD_R == ps.RADIUS else RELOAD_R, timeout=ps.PHASE_TIMEOUT * 6)
        s.cmd("save-all flush")
        time.sleep(5)
        t0 = time.time()
        s.cmd("stop")
        try:
            s.p.wait(timeout=120)
        except Exception:  # noqa: BLE001
            s.p.kill()
            raise ps.Failure(f"{kind}: no exit within 120 s of stop (reload phase)")
        m["reload_shutdown_s"] = time.time() - t0
        t0 = time.time()
        s = so._restart(perf, kind, s)
        s.ready(timeout=300)
        m["reload_ready_s"] = time.time() - t0
        t1 = time.time()
        pts = s.forceload_square(RELOAD_R)      # chunks stay forced from the first run; the command is idempotent and gives the sample points
        end = t1 + ps.PHASE_TIMEOUT * 4
        while time.time() < end and not s.loaded(pts, timeout=15):
            ps.alive(s)
            time.sleep(0.25)
        else:
            if time.time() >= end:
                raise ps.Failure(f"{kind}: forced chunks not loaded again after the restart")
        m["reload_chunks_s"] = time.time() - t1
        m["reload_rss_mb"] = s.rss()
    finally:
        ps.stop_timed(s)


def phase_players(perf, lab, kind, m):
    for n in (20, 100):
        # 100 bots on view distance 6 do not fit the default 1536m vanilla heap (an OOM would read as a vanilla failure): 3g for that run
        # (RSS is measured, not the cap); PARITY_XMX of the caller wins when it is larger
        old = os.environ.get("PARITY_XMX")
        if n >= 100 and (old is None or old.lower().rstrip("mg").isdigit() and _heap_mb(old) < 3072):
            os.environ["PARITY_XMX"] = "3072m"
        try:
            ps.bots_run(perf, lab, kind, n, 20, f"p{n}", False, m, f"players{n}_")
        finally:
            if old is None:
                os.environ.pop("PARITY_XMX", None)
            else:
                os.environ["PARITY_XMX"] = old


def _heap_mb(spec):
    """`1536m` / `2g` -> megabytes."""
    spec = spec.lower()
    return int(spec[:-1]) * (1024 if spec.endswith("g") else 1)


def phase_soak(perf, lab, kind, m):
    window = int(SOAK_MIN * 60)
    ps.bots_run(perf, lab, kind, 5, window, "soak3", True, m, "soak_")


PHASES = {"idle": phase_idle, "dims": phase_dims, "threads": phase_threads, "reload": phase_reload, "players": phase_players, "soak": phase_soak}


# ------------------------------------------------------------------------------------------------ run
def measure(perf, lab, kind, phases, errs):
    m = {}
    for name in phases:
        t0 = time.time()
        try:
            PHASES[name](perf, lab, kind, m)
            print(f"[l3_perf] {kind} {name} done in {time.time() - t0:.0f}s", flush=True)
        except ps.Failure as e:
            errs.append(f"{kind} {name}: {e}")
        except Exception as e:  # noqa: BLE001
            errs.append(f"{kind} {name}: {type(e).__name__}: {e}")
    return m


def run(lab, fresh, show):
    import perf
    binp = os.environ.get("PUMPKIN_BIN")
    if not binp:
        binp = lab.ROOT / "target-perf" / "release" / "pumpkin"
        if not Path(binp).exists():
            binp = lab.ROOT / "target" / "parity" / "pumpkin"
    perf.PUMPKIN_BIN = Path(binp)
    out = lab.LOCAL / "l3_perf"
    out.mkdir(parents=True, exist_ok=True)
    only = os.environ.get("PERF_L3_ONLY")
    phases = [p for p in os.environ.get("PERF_L3_PHASES", ",".join(ALL_PHASES)).split(",") if p in PHASES]
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(__file__).read_text(), ",".join(phases), str(IDLE_S), str(SOAK_MIN))[:16]
    cache = out / f"vanilla-{key}.json"
    print(f"[l3_perf] {perf.machine_info()}  phases={phases} idle={IDLE_S}s soak={SOAK_MIN:g}min")
    errs, res = [], {}
    for kind in ("vanilla", "pumpkin"):
        if only and kind != only:
            continue
        if kind == "vanilla" and os.environ.get("PERF_L3_CACHE") and cache.exists() and not fresh:
            res[kind] = json.loads(cache.read_text())
            print("[l3_perf] vanilla numbers from cache")
            continue
        n0 = len(errs)
        res[kind] = measure(perf, lab, kind, phases, errs)
        if kind == "vanilla" and len(errs) == n0:
            cache.write_text(json.dumps(res[kind], indent=1, default=str))
    v, p = res.get("vanilla", {}), res.get("pumpkin", {})
    fails, rows = [], {}
    print(f"\n[l3_perf] thresholds: time <= {T_TIME:g}x, memory <= {T_MEM:g}x vanilla")
    print(f"  {'row':8} {'metric':32} {'vanilla':>10} {'pumpkin':>10} {'ratio':>7}  verdict")
    results = []
    for row, name, unit, direction, kind in METRICS:
        if not any(name in d for d in (v, p)) and not _wanted(name, phases):
            continue
        verdict, ratio = l2_perf.judge(row, name, unit, direction, kind, v.get(name), p.get(name), T_TIME if kind == "time" else T_MEM, KNOWN)
        rows.setdefault(row, []).append(verdict)
        results.append({"row": row, "metric": name, "vanilla": v.get(name), "pumpkin": p.get(name), "ratio": ratio, "verdict": verdict})
        if verdict in ("FAIL", "NOT MEASURED"):
            fails.append(f"{name} {verdict}" + (f" {ratio:.2f}x" if ratio else ""))
        note = f"  ({KNOWN[name]})" if verdict == "KNOWN" and name in KNOWN else ""
        print(f"  {row:8} {name:32} {ps.fmt(v.get(name)):>10} {ps.fmt(p.get(name)):>10} {('%.2f' % ratio) if ratio else '-':>7}  {verdict} ({unit}){note}")
    for name in INFO:
        if name in v or name in p:
            print(f"  {'info':8} {name:32} {ps.fmt(v.get(name)):>10} {ps.fmt(p.get(name)):>10}")
    stab = []
    if "idle" in phases:
        g_p, g_v = p.get("idle_rss_growth_mb"), v.get("idle_rss_growth_mb")
        lim = max(10.0, 1.5 * (g_v or 0.0) + 5.0)
        stab.append(("PERF-01", f"idle RSS growth minute 1 -> {IDLE_S // 60} <= {lim:.0f} MB", g_p is not None and g_p <= lim, f"{g_p} (vanilla {g_v})"))
    if "soak" in phases:
        e_p = p.get("soak_log_errors")
        stab.append(("PERF-08", "soak_log_errors == 0 on Pumpkin", e_p is not None and e_p == 0, f"{e_p}"))
        g_p, g_v = p.get("soak_rss_growth_mb"), v.get("soak_rss_growth_mb")
        lim = max(30.0, 1.5 * (g_v or 0.0) + 20.0) * max(1.0, SOAK_MIN / 20.0 * 0.25)   # allow a quarter more per extra 20 min
        stab.append(("PERF-08", f"soak RSS growth <= {lim:.0f} MB over {SOAK_MIN:g} min", g_p is not None and g_p <= lim, f"{g_p} (vanilla {g_v})"))
    for row, what, ok, detail in stab:
        rows.setdefault(row, []).append("PASS" if ok else "FAIL")
        if not ok:
            fails.append(what)
        print(f"  {row:8} {what:60} {'PASS' if ok else 'FAIL'}  {detail}")
    for e in errs:
        fails.append(f"run failure: {e}")
        print(f"  FAILURE: {e}")
    print(f"[l3_perf] {len(results) + len(stab)} checks, {len(fails)} mismatches" + (": " + ", ".join(fails) if fails else ""))
    (out / "last.json").write_text(json.dumps({"vanilla": v, "pumpkin": p, "results": results, "stability": stab, "failures": fails}, indent=1, default=str))
    return {"cases": len(results) + len(stab), "mismatches": len(fails)}


def _wanted(name, phases):
    """A metric of a requested phase that neither server produced is NOT MEASURED (a mismatch); metrics of unrequested phases are skipped."""
    tag = {"idle": ("idle_",), "dims": ("chunkgen_overworld", "chunkgen_nether", "chunkgen_end"), "threads": tuple(f"chunkgen_{c}cpu" for c in CPUS),
           "reload": ("reload_",), "players": ("players",), "soak": ("soak_",)}
    return any(name.startswith(t) for ph in phases for t in tag[ph])
