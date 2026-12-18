"""Performance SMOKE harness (PERF-01..PERF-08, OPS-05): the same short workloads against real vanilla 26.3 and the real
`pumpkin` binary (headless, stdin console, offline mode, same seed), reported side by side.

Metrics (value on vanilla, value on Pumpkin, ratio where >1 always means "Pumpkin worse"):
  PERF-01  startup_s          wall seconds from process start to the 'Done'/'Started server' line (cold, empty world)
           idle_rss_mb        RSS 15 s after startup, empty world
  PERF-02  chunkgen_cps       chunks/s generating a force-loaded square (radius 12 = 625 chunks) around the origin
           chunkgen_rss_mb    RSS after the chunk load
  PERF-03  redstone_ms_tick   ms/tick over `tick sprint 200` with 150 observer clocks feeding repeater+comparator lines
  PERF-04  entity_ms_tick     ms/tick over `tick sprint 200` with 500 NoAI zombies + 500 item entities
           entity_rss_mb      RSS with that workload
  PERF-05  hopper_ms_tick     ms/tick with 300 hopper/chest chains and 100 loaded furnaces
  PERF-06  playersN_*         N = 1, 5, 10 idle protocol bots (bench_bots): steady CPU cores, MSPT (tick query), RSS
  PERF-07  save_all_s         `save-all flush` wall seconds with the loaded world above
           world_size_mb      size of the world directory after that save
           shutdown_s         `stop` to process exit
  PERF-08  soak_rss_mb        RSS after a 60 s soak with 5 bots teleporting in circles; soak_mspt = tick query at the end;
           info rows soak_rss_growth_mb (RSS at 5 s -> end) and soak_log_errors (panic/ERROR/Exception lines)
Rule per row: Pumpkin PASS if time <= 3x vanilla (throughput: vanilla/Pumpkin <= 3) and RSS/size <= 1.5x vanilla (or
better); otherwise the row is printed as KNOWN (a documented performance difference, never a hard failure). A harness
FAILURE (counted as a mismatch) means a measurement could not run or a server crashed/exited unexpectedly.

Run: python3 tools/parity/parity.py perf_smoke   (about 8-10 minutes; servers run one at a time, vanilla heap capped at
PARITY_XMX=1536m by default)
Env: PUMPKIN_BIN (default target-perf/release/pumpkin, else target/parity/pumpkin), PERF_BOTS (bench_bots binary, default
target/release/bench_bots; build: cargo build --release -p pumpkin-tester --bin bench_bots), PERF_ONLY=vanilla|pumpkin,
PERF_CACHE=1 (reuse the last vanilla numbers for the same jar; machine-load dependent), PERF_QUICK=1 (smaller workloads,
bots 1/3, 30 s soak), PERF_SPRINT (ticks per sprint, default 200).
Results are also written to .local/parity/perf_smoke/last.json.
"""
import json
import math
import os
import re
import subprocess
import time
from pathlib import Path

NAME = "perf_smoke"
AREA = "performance smoke: startup/RSS, chunk generation, redstone, entities, hoppers/furnaces, player scaling, save cost, soak (vanilla vs Pumpkin)"

SEED = 12345
Y = 100
HALF = 60
RADIUS = 12
TIME_FACTOR = 3.0
RSS_FACTOR = 1.5
PHASE_TIMEOUT = 90


class Failure(Exception):
    """A measurement could not run, or the server died."""


# ------------------------------------------------------------------------------------------------ helpers
def alive(s):
    if s.p.poll() is not None:
        raise Failure(f"{s.kind} exited unexpectedly (code {s.p.returncode}); last log:\n" + "".join(s.log[-15:]))


def settle(s, secs):
    end = time.time() + secs
    while time.time() < end:
        alive(s)
        time.sleep(0.5)


def sprint(s, n, timeout=PHASE_TIMEOUT):
    """Wall ms per tick of `tick sprint n` (None when the server never reports completion)."""
    alive(s)
    s.drain()
    t0 = time.time()
    s.cmd(f"tick sprint {n}")
    end = t0 + timeout
    while time.time() < end:
        try:
            line = s.q.get(timeout=1)
        except Exception:  # noqa: BLE001
            alive(s)
            continue
        if "completed" in line.lower():
            return (time.time() - t0) * 1000.0 / n
    s.cmd("tick sprint stop")
    return None


def mspt_query(s):
    """Mean ms per tick from `tick query` after the 100-tick window has refilled with steady-state ticks."""
    settle(s, 6)
    q = s.tick_query(windows=5)
    return q[0] if q else None


def measure_tick(s, n):
    """(sprint ms/tick, tick-query mean). Sprint is the primary number; the query value is kept as info. The sprint is the median
    of three runs of `n` ticks (one run on a shared machine is whatever the scheduler did to it: the same workload measured
    1.9 .. 6.0 ms/tick on vanilla in consecutive harness runs)."""
    runs = [sprint(s, n) for _ in range(3)]
    runs = sorted(r for r in runs if r is not None)
    sp = runs[len(runs) // 2] if runs else None
    settle(s, 1)
    return sp, mspt_query(s)


def dir_mb(path):
    tot = 0
    for r, _, fs in os.walk(path):
        for f in fs:
            try:
                tot += os.path.getsize(os.path.join(r, f))
            except OSError:
                pass
    return tot / 1048576


def grid(n, sx, sz, x0=None, z0=None):
    x0 = -HALF + 12 if x0 is None else x0
    z0 = -HALF + 4 if z0 is None else z0
    per = max(1, (2 * HALF - 16) // sx)
    return [(x0 + (i % per) * sx, z0 + (i // per) * sz) for i in range(n)]


def platform(s):
    for z in range(-HALF, HALF + 1, 8):
        s.cmd(f"fill {-HALF} {Y} {z} {HALF} {Y + 6} {z + 7} air")
        s.cmd(f"fill {-HALF} {Y - 1} {z} {HALF} {Y - 1} {z + 7} stone")


def clear(s):
    s.cmd("kill @e[type=!player]")
    for z in range(-HALF, HALF + 1, 8):
        s.cmd(f"fill {-HALF} {Y} {z} {HALF} {Y + 6} {z + 7} air")
    settle(s, 3)


def redstone_cell(x, z):
    c = [f"setblock {x + 1} {Y} {z} observer[facing=east]", f"setblock {x + 2} {Y} {z} observer[facing=west]",
         f"setblock {x} {Y} {z} redstone_wire"]
    c += [f"setblock {x - i} {Y} {z} repeater[facing=west,delay=1]" for i in range(1, 5)]
    c += [f"setblock {x - i} {Y} {z} comparator[facing=west]" for i in range(5, 9)]
    return c


def hopper_chain(x, z):
    return [f"setblock {x} {Y} {z} chest", f"setblock {x} {Y + 1} {z} hopper[facing=down]",
            f"item replace block {x} {Y + 1} {z} container.0 with stone 8", f"item replace block {x} {Y + 1} {z} container.2 with oak_planks 3",
            f"setblock {x + 4} {Y} {z} chest", f"setblock {x + 3} {Y} {z} hopper[facing=east]", f"setblock {x + 2} {Y} {z} hopper[facing=east]",
            f"item replace block {x + 2} {Y} {z} container.0 with iron_ingot 5"]


def furnace(x, z):
    return [f"setblock {x} {Y} {z} furnace", f"item replace block {x} {Y} {z} container.0 with iron_ore 16",
            f"item replace block {x} {Y} {z} container.1 with coal 8"]


def send_all(s, cmds):
    for c in cmds:
        s.cmd(c)
    settle(s, 3 + len(cmds) / 800)


def find_bots(lab):
    cands = [os.environ.get("PERF_BOTS"), lab.ROOT / "target" / "release" / "bench_bots", lab.ROOT / "target-perf" / "release" / "bench_bots",
             lab.ROOT / "target" / "parity" / "bench_bots"]
    for c in cands:
        if c and Path(c).exists():
            return str(c)
    raise Failure("bench_bots binary missing (cargo build --release -p pumpkin-tester --bin bench_bots, or set PERF_BOTS)")


def start(perf, lab, kind, tag, vd=2, sd=2, gamemode="survival"):
    """Boot a server; returns (server, startup seconds). Vanilla heap is capped by PARITY_XMX like every other harness."""
    jvm = [f"-Xmx{os.environ.get('PARITY_XMX', '1536m')}", "-XX:+UseG1GC"]
    t0 = time.time()
    s = perf.Server(kind, lab.LOCAL / "worlds" / f"perfsmoke-{kind}-{tag}", seed=SEED, jvm=jvm, vd=vd, sd=sd, gamemode=gamemode)
    if kind == "pumpkin":
        t0 = time.time()   # the constructor boots Pumpkin once to write its config; the measured boot starts at its final Popen
    try:
        s.ready(timeout=120)
    except Exception as e:  # noqa: BLE001
        s.p.kill()
        raise Failure(f"{kind} did not reach ready: {e}") from e
    return s, time.time() - t0


def stop_timed(s):
    t0 = time.time()
    try:
        s.cmd("stop")
        s.p.wait(timeout=120)
    except Exception:  # noqa: BLE001
        s.p.kill()
        return None
    return time.time() - t0


# ------------------------------------------------------------------------------------------------ phases
def run_main(perf, lab, kind, quick, m, errs):
    """PERF-01..05 and 07 in one world."""
    k = 0.3 if quick else 1.0
    n_sprint = int(os.environ.get("PERF_SPRINT", "200"))
    s, boot = start(perf, lab, kind, "main")
    try:
        m["startup_s"] = boot
        # Vanilla's 'Done' line comes after it generated the spawn area; Pumpkin loads lazily, so also time a
        # force-loaded 5x5 chunk area at the origin (vanilla: already loaded, so ~0 extra) for a fair cold-start figure.
        t0 = time.time()
        pts = s.forceload_square(2)
        while not s.loaded(pts, timeout=10) and time.time() - t0 < 60:
            time.sleep(0.1)
        m["startup_spawn_s"] = boot + (time.time() - t0)
        s.cmd("forceload remove all")
        settle(s, 15)
        m["idle_rss_mb"] = s.rss()

        def phase(name, fn):
            try:
                fn()
            except Exception as e:  # noqa: BLE001
                alive(s)           # a dead server is a hard failure (raises Failure out of the phase)
                errs.append(f"{kind} {name}: {type(e).__name__}: {e}")

        def p02():
            t = s.load_radius(RADIUS, timeout=PHASE_TIMEOUT)
            m["chunkgen_cps"] = (2 * RADIUS + 1) ** 2 / t
            m["chunkgen_s"] = t
            m["chunkgen_rss_mb"] = s.rss()
        phase("PERF-02", p02)
        for cmd in ("gamerule max_entity_cramming 0", "time set 18000"):
            s.cmd(cmd)
        settle(s, 4)
        platform(s)
        settle(s, 4)
        m["idle_ms_tick_sprint"], m["idle_ms_tick_query"] = measure_tick(s, n_sprint)

        def p03():
            send_all(s, [c for x, z in grid(int(150 * k), 12, 4) for c in redstone_cell(x, z)])
            m["redstone_ms_tick"], m["redstone_ms_tick_query"] = measure_tick(s, n_sprint)
        phase("PERF-03", p03)

        def p04():
            clear(s)
            cmds = [f"summon zombie {x + .5} {Y} {z + .5} {{NoAI:1b,Silent:1b,Invulnerable:1b,PersistenceRequired:1b}}" for x, z in grid(int(500 * k), 3, 3)]
            cmds += [f'summon item {x + .5} {Y} {z + .5} {{Item:{{id:"minecraft:stone",count:1}},Age:-32768}}' for x, z in grid(int(500 * k), 4, 4, z0=-HALF + 6)]
            send_all(s, cmds)
            m["entity_ms_tick"], m["entity_ms_tick_query"] = measure_tick(s, n_sprint)
            m["entity_rss_mb"] = s.rss()
        phase("PERF-04", p04)

        def p05():
            clear(s)
            cmds = [c for x, z in grid(int(300 * k), 6, 3) for c in hopper_chain(x, z)]
            cmds += [c for x, z in grid(int(100 * k), 4, 3, z0=10) for c in furnace(x, z)]
            send_all(s, cmds)
            m["hopper_ms_tick"], m["hopper_ms_tick_query"] = measure_tick(s, n_sprint)
        phase("PERF-05", p05)

        def world_sig():
            tot, newest = 0, 0.0
            for r, _, fs in os.walk(s.dir / "world"):
                for f in fs:
                    try:
                        st = os.stat(os.path.join(r, f))
                        tot += st.st_size
                        newest = max(newest, st.st_mtime)
                    except OSError:
                        pass
            return tot, newest

        def p07():
            s.drain()
            t0 = time.time()
            s.cmd("save-all flush")
            end = t0 + PHASE_TIMEOUT
            while time.time() < end:
                try:
                    line = s.q.get(timeout=1).lower()
                except Exception:  # noqa: BLE001
                    alive(s)
                    continue
                if "saved" in line or "save complete" in line or "saving complete" in line:
                    # Pumpkin's /save-all returns once the save is queued on its IO thread, vanilla's flush is synchronous: wait
                    # until the world directory stops changing (150 ms quiet) for both, and subtract the quiet window.
                    quiet, sig, last = 0.15, world_sig(), time.time()
                    while time.time() - last < quiet and time.time() < end:
                        time.sleep(0.03)
                        cur = world_sig()
                        if cur != sig:
                            sig, last = cur, time.time()
                    m["save_all_s"] = max(0.0, time.time() - t0 - quiet)
                    break
            else:
                raise Failure("save-all flush: no completion line")
            m["world_size_mb"] = dir_mb(s.dir / "world")
        phase("PERF-07", p07)
    finally:
        t = stop_timed(s)
        if t is not None:
            m["shutdown_s"] = t


def bots_run(perf, lab, kind, n, window, tag, move, m, prefix):
    """n idle bots for `window` seconds; fills m[prefix + ...]. move=True teleports the bots in circles (soak)."""
    vd, sd = 6, 4
    s, _ = start(perf, lab, kind, tag, vd=vd, sd=sd, gamemode="spectator")
    bots = None
    try:
        settle(s, 5)
        base = s.rss()
        join = 0.2 * n + 4
        bots = subprocess.Popen([find_bots(lab), f"127.0.0.1:{s.port}", str(n), str(vd), str(int(join + window + 3))],
                                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        settle(s, join)
        c0, t0 = s.cpu(), time.time()
        samples = [s.rss()]
        nxt = time.time() + 5
        while time.time() - t0 < window:
            alive(s)
            if move:
                t = time.time() - t0
                for i in range(n):
                    a = math.tau * i / n + t * 0.05
                    s.cmd(f"tp Bot{i} {math.cos(a) * 100:.1f} 150 {math.sin(a) * 100:.1f}")
            if time.time() >= nxt:
                samples.append(s.rss())
                nxt += 5
            time.sleep(2 if move else 1)
        cpu = (s.cpu() - c0) / (time.time() - t0)
        end = s.rss()
        samples.append(end)
        q = s.tick_query()
        out = bots.communicate(timeout=window + 60)[0]
        kv = dict(p.split("=") for p in out.split()[1:]) if out.startswith("BOTS") else {}
        joined = int(kv.get("joined", 0))
        if joined < n:
            raise Failure(f"{kind}: only {joined}/{n} bots joined (kicked={kv.get('kicked')})")
        m[prefix + "cpu_cores"] = cpu
        m[prefix + "rss_mb"] = end
        m[prefix + "rss_per_bot_mb"] = (end - base) / n
        m[prefix + "mspt"] = q[0] if q else None
        if move:
            m[prefix + "rss_growth_mb"] = samples[-1] - samples[1] if len(samples) > 2 else 0.0
            m[prefix + "log_errors"] = len(re.findall(r"panic|ERROR|Exception", "".join(s.log)))
    finally:
        if bots and bots.poll() is None:
            bots.kill()
        stop_timed(s)


# ------------------------------------------------------------------------------------------------ report
# (row, name, unit, direction, factor); direction 'low' = lower is better, 'high' = higher is better
METRICS = [
    ("PERF-01", "startup_s", "s", "low", TIME_FACTOR),
    ("PERF-01", "startup_spawn_s", "s", "low", TIME_FACTOR),
    ("PERF-01", "idle_rss_mb", "MB", "low", RSS_FACTOR),
    ("PERF-02", "chunkgen_cps", "chunks/s", "high", TIME_FACTOR),
    ("PERF-02", "chunkgen_rss_mb", "MB", "low", RSS_FACTOR),
    ("PERF-03", "redstone_ms_tick", "ms/tick", "low", TIME_FACTOR),
    ("PERF-04", "entity_ms_tick", "ms/tick", "low", TIME_FACTOR),
    ("PERF-04", "entity_rss_mb", "MB", "low", RSS_FACTOR),
    ("PERF-05", "hopper_ms_tick", "ms/tick", "low", TIME_FACTOR),
    ("PERF-07", "save_all_s", "s", "low", TIME_FACTOR),
    ("PERF-07", "world_size_mb", "MB", "low", RSS_FACTOR),
    ("PERF-07", "shutdown_s", "s", "low", TIME_FACTOR),
]
for _n in (1, 5, 10):
    METRICS += [("PERF-06", f"players{_n}_cpu_cores", "cores", "low", TIME_FACTOR), ("PERF-06", f"players{_n}_mspt", "ms/tick", "low", TIME_FACTOR),
                ("PERF-06", f"players{_n}_rss_mb", "MB", "low", RSS_FACTOR)]
METRICS += [("PERF-08", "soak_mspt", "ms/tick", "low", TIME_FACTOR), ("PERF-08", "soak_rss_mb", "MB", "low", RSS_FACTOR)]
INFO = ["idle_ms_tick_sprint", "idle_ms_tick_query", "chunkgen_s", "redstone_ms_tick_query", "entity_ms_tick_query", "hopper_ms_tick_query",
        "soak_rss_growth_mb", "soak_log_errors", "players1_rss_per_bot_mb", "players5_rss_per_bot_mb", "players10_rss_per_bot_mb"]


def fmt(v):
    return "-" if v is None else f"{v:.2f}"


def report(v, p, errs, quick):
    known, ok, missing = [], 0, []
    print(f"  {'row':8} {'metric':26} {'vanilla':>10} {'pumpkin':>10} {'ratio':>7}  verdict")
    for row, name, unit, direction, factor in METRICS:
        a, b = v.get(name), p.get(name)
        if a is None or b is None:
            if not (quick and name.startswith("players") and not name.startswith(("players1_", "players3_"))):
                missing.append((name, a, b))
            print(f"  {row:8} {name:26} {fmt(a):>10} {fmt(b):>10} {'-':>7}  NOT MEASURED ({unit})")
            continue
        ratio = (b / a if a else (1.0 if not b else math.inf)) if direction == "low" else (a / b if b else math.inf)
        # tiny absolute values (a 0.4 ms tick vs 0.1 ms, 0.3 s vs 0.05 s) are noise, not a regression
        noise = direction == "low" and ((unit in ("ms/tick", "cores") and b < 1.0) or (unit == "s" and b < 0.5))
        if ratio <= factor or noise:
            ok += 1
            verdict = "PASS"
        else:
            known.append(f"{name} {ratio:.2f}x")
            verdict = f"KNOWN (> {factor:g}x)"
        print(f"  {row:8} {name:26} {fmt(a):>10} {fmt(b):>10} {ratio:>7.2f}  {verdict} ({unit})")
    for name in INFO:
        if name in v or name in p:
            print(f"  {'info':8} {name:26} {fmt(v.get(name)):>10} {fmt(p.get(name)):>10}")
    print(f"[perf_smoke] {ok} rows PASS, {len(known)} KNOWN performance differences ({', '.join(known) or 'none'}), {len(missing)} not measured")
    for e in errs:
        print(f"  FAILURE: {e}")
    return missing


def run(lab, fresh, show):
    import perf
    binp = os.environ.get("PUMPKIN_BIN")
    if not binp:
        binp = lab.ROOT / "target-perf" / "release" / "pumpkin"
        if not Path(binp).exists():
            binp = lab.ROOT / "target" / "parity" / "pumpkin"
    perf.PUMPKIN_BIN = Path(binp)
    quick = bool(os.environ.get("PERF_QUICK"))
    only = os.environ.get("PERF_ONLY")
    out = lab.LOCAL / "perf_smoke"
    out.mkdir(parents=True, exist_ok=True)
    cache = out / f"vanilla-{lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(__file__).read_text())[:16]}.json"
    print(f"[perf_smoke] {perf.machine_info()}")
    results, errs = {}, []
    for kind in ("vanilla", "pumpkin"):
        if only and kind != only:
            continue
        if kind == "vanilla" and os.environ.get("PERF_CACHE") and cache.exists() and not fresh:
            results[kind] = json.loads(cache.read_text())
            print("[perf_smoke] vanilla numbers from cache")
            continue
        m = {}
        results[kind] = m
        t0 = time.time()
        n_before = len(errs)
        try:
            run_main(perf, lab, kind, quick, m, errs)
            print(f"[perf_smoke] {kind} main workloads done in {time.time() - t0:.0f}s", flush=True)
            for n in ((1, 3) if quick else (1, 5, 10)):
                bots_run(perf, lab, kind, n, 15, f"p{n}", False, m, f"players{n}_")
            bots_run(perf, lab, kind, 5, 30 if quick else 60, "soak", True, m, "soak_")
            print(f"[perf_smoke] {kind} done in {time.time() - t0:.0f}s", flush=True)
        except Failure as e:
            errs.append(f"{kind}: {e}")
        except Exception as e:  # noqa: BLE001
            errs.append(f"{kind}: {type(e).__name__}: {e}")
        if kind == "vanilla" and len(errs) == n_before and not only:
            cache.write_text(json.dumps({k: x for k, x in m.items() if not k.startswith("_")}, indent=1))
    v, p = results.get("vanilla", {}), results.get("pumpkin", {})
    (out / "last.json").write_text(json.dumps({"vanilla": v, "pumpkin": p, "errors": errs}, indent=1, default=str))
    if only:
        print(f"[perf_smoke] PERF_ONLY={only}: raw values only: {json.dumps({k: x for k, x in (v or p).items()}, default=str)}")
        return {"cases": len(METRICS), "mismatches": len(errs)}
    missing = report(v, p, errs, quick)
    # a metric vanilla produced that Pumpkin did not means the Pumpkin measurement could not run
    pumpkin_gaps = [n for n, a, b in missing if a is not None and b is None]
    if pumpkin_gaps and not errs:
        errs.append("Pumpkin measurement missing: " + ", ".join(pumpkin_gaps))
        print(f"  FAILURE: {errs[-1]}")
    return {"cases": len(METRICS), "mismatches": len(errs)}
