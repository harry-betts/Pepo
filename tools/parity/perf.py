#!/usr/bin/env python3
"""Shared plumbing of the PERF rig (ENB-07): start vanilla 26.3 and a real `pumpkin` binary the same way (headless, stdin
console, offline mode, fixed seed), measure RSS / JVM live heap / CPU seconds / tick percentiles, wait reliably for chunks.

Pumpkin binary: PUMPKIN_BIN (default target-perf/release/pumpkin = the project's real `[profile.release]`, fat LTO).
"""
import os
import platform
import queue
import re
import shutil
import statistics
import subprocess
import threading
import time
from pathlib import Path

import lab
import vanilla_world

SEED = 12345
PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target-perf" / "release" / "pumpkin"))
JVM_DEFAULT = []                       # JVM ergonomics: max heap = 1/4 of RAM, G1
JVM_2G = ["-Xmx2g", "-XX:+UseG1GC"]    # the floor
TICK_RE = re.compile(r"Average time per tick: ([\d.,]+) ?ms")
PCT_RE = re.compile(r"P50: ([\d.,]+) ?ms,? P95: ([\d.,]+) ?ms,? P99: ([\d.,]+) ?ms\.?,? sample: (\d+)", re.I)


_FRESH_CHECKED = False


def ensure_fresh_binary():
    """Guard against a stale `target/parity/pumpkin` (a harness result from an old binary proves nothing about the sources): the binary must
    be newer than the newest `crates/**/*.rs`, `Cargo.toml` and `Cargo.lock`, else the default parity binary is rebuilt once through
    `tools/parity/cargo_locked.sh build --profile parity -p pumpkin` (in its own systemd scope, like `lab.probe_binary`). `PARITY_NO_BUILD=1`
    skips the build (run_queue_par.sh builds before it starts its streams); a custom PUMPKIN_BIN is only warned about. Always prints the
    binary's mtime."""
    global _FRESH_CHECKED
    if _FRESH_CHECKED:
        return
    _FRESH_CHECKED = True
    binp = Path(PUMPKIN_BIN)
    default = lab.ROOT / "target" / "parity" / "pumpkin"

    def newest_source():
        best = 0.0
        for pat in ("crates/**/*.rs", "crates/**/Cargo.toml"):
            for f in lab.ROOT.glob(pat):
                best = max(best, f.stat().st_mtime)
        for f in ("Cargo.lock", "Cargo.toml"):
            if (lab.ROOT / f).exists():
                best = max(best, (lab.ROOT / f).stat().st_mtime)
        return best

    def stale():
        return (not binp.exists()) or binp.stat().st_mtime < newest_source()

    if stale() and os.environ.get("PARITY_NO_BUILD") != "1" and binp == default:
        print("[parity] Pumpkin binary missing or older than the sources: building it (tools/parity/cargo_locked.sh build --profile parity -p pumpkin)", flush=True)
        cmd = [str(lab.ROOT / "tools/parity/cargo_locked.sh"), "build", "--profile", "parity", "-p", "pumpkin"]
        if shutil.which("systemd-run"):
            cmd = ["systemd-run", "--user", "--scope", "-q", "--collect"] + cmd
        r = subprocess.run(cmd, cwd=lab.ROOT)
        if r.returncode:
            raise SystemExit("cargo build of the parity pumpkin binary failed")
    if not binp.exists():
        raise SystemExit(f"{binp} missing: tools/parity/cargo_locked.sh build --profile parity -p pumpkin")
    age = time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(binp.stat().st_mtime))
    note = "STALE (older than the sources, PARITY_NO_BUILD or a custom PUMPKIN_BIN: results do NOT cover the current code)" if stale() else "up to date"
    print(f"[parity] ##### PUMPKIN BINARY {binp} built {age}: {note} #####", flush=True)


def num(x):
    return float(x.replace(",", "."))


def machine_info():
    cpu = next((l.split(":", 1)[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")), "?")
    mem = next((int(l.split()[1]) // 1024 for l in open("/proc/meminfo") if l.startswith("MemTotal")), 0)
    la = os.getloadavg()
    return f"{cpu}, {os.cpu_count()} threads, {mem // 1024} GiB RAM, kernel {platform.release()}, load average at start {la[0]:.1f}/{la[1]:.1f}/{la[2]:.1f}"


def rss_mb(pid):
    for l in open(f"/proc/{pid}/status"):
        if l.startswith("VmRSS:"):
            return int(l.split()[1]) / 1024


def cpu_seconds(pid):
    f = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
    return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")


def jvm_live_heap_mb(pid):
    """Force a full GC and return used heap (MB) from GC.heap_info: the live-data floor of the JVM."""
    subprocess.run(["jcmd", str(pid), "GC.run"], capture_output=True, timeout=120)
    out = subprocess.run(["jcmd", str(pid), "GC.heap_info"], capture_output=True, text=True, timeout=60).stdout
    m = re.search(r"total (?:reserved )?\d+K, committed \d+K, used (\d+)K", out) or re.search(r"used (\d+)K", out)
    return int(m.group(1)) / 1024 if m else None


class Server(vanilla_world.Server):
    """Common interface (cmd / wait_for / stop / q / p) for both servers. kind = 'vanilla' | 'pumpkin'."""

    def __init__(self, kind, workdir, seed=SEED, jvm=None, vd=2, sd=2, props=None, port=None, gamemode="survival", extra_cfg=None):
        self.kind = kind
        self.extra_cfg = dict(extra_cfg or {})
        self.q = queue.Queue()
        self.log = []
        self.dir = Path(workdir)
        shutil.rmtree(self.dir, ignore_errors=True)
        self.dir.mkdir(parents=True)
        self.port = port or lab.free_port()
        if kind == "vanilla":
            vanilla_world.Server.__init__(self, workdir, seed, jvm_args=JVM_DEFAULT if jvm is None else jvm,
                                          extra_props=dict({"pause-when-empty-seconds": "-1", "view-distance": str(vd), "simulation-distance": str(sd),
                                                            "server-port": str(self.port), "max-players": "100", "white-list": "false", "gamemode": gamemode, "enforce-whitelist": "false", "network-compression-threshold": "256", "allow-flight": "true"}, **(props or {})))
            return
        # Pumpkin: the first boot writes config/*.toml, then patch them and boot again.
        ensure_fresh_binary()
        if not PUMPKIN_BIN.exists():
            raise SystemExit(f"{PUMPKIN_BIN} missing: CARGO_TARGET_DIR=target-perf cargo build --release -p pumpkin")
        subprocess.run([str(PUMPKIN_BIN)], cwd=self.dir, input="stop\n", capture_output=True, text=True, timeout=120)
        # The first boot already created a world with a random seed; drop it so the patched seed is used.
        shutil.rmtree(self.dir / "world", ignore_errors=True)
        self._patch_config(seed, vd, sd, gamemode, *((self.extra_cfg,) if self.extra_cfg else ()))  # old 4-arg monkeypatch wrappers stay valid when unused
        self.p = subprocess.Popen([str(PUMPKIN_BIN)], cwd=self.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, text=True, bufsize=1)
        threading.Thread(target=self._pump, daemon=True).start()

    def _patch_config(self, seed, vd, sd, gamemode, extra=None):
        """Edit pumpkin.toml (written by the first boot): (section, key) -> raw TOML value."""
        want = {("", "seed"): f'"{seed}"', ("", "spawn_protection"): "0", ("", "pause_when_empty_seconds"): "-1", ("", "allow_flight"): "true", ("", "default_gamemode"): f'"{gamemode.capitalize()}"',
                ("networking.java", "address"): f'"127.0.0.1:{self.port}"', ("networking.java", "online_mode"): "false", ("networking.java", "encryption"): "false",
                ("networking.java", "view_distance"): str(vd), ("networking.java", "simulation_distance"): str(sd),
                ("networking.java", "max_players"): "200", ("networking.bedrock", "enabled"): "false", ("telemetry", "enabled"): "false", ("update_checker", "enabled"): "false"}
        want.update(extra or {})
        path = self.dir / "pumpkin.toml"
        out, sec, seen = [], "", set()
        for line in path.read_text().splitlines():
            m = re.match(r"\[(.+)\]", line)
            if m:
                sec = m.group(1)
            k = re.match(r"(\w+)\s*=", line)
            if k and (sec, k.group(1)) in want:
                line = f"{k.group(1)} = {want[(sec, k.group(1))]}"
                seen.add((sec, k.group(1)))
            out.append(line)
        if seen != set(want):
            raise SystemExit(f"pumpkin.toml keys not found: {set(want) - seen}")
        path.write_text("\n".join(out) + "\n")

    def ready(self, timeout=300):
        self.wait_for("Done (" if self.kind == "vanilla" else "Started server", timeout)

    def drain(self):
        try:
            while True:
                self.q.get_nowait()
        except queue.Empty:
            pass

    def rss(self):
        return rss_mb(self.p.pid)

    def cpu(self):
        return cpu_seconds(self.p.pid)

    def tick_query(self, tries=3, windows=1):
        """Return (avg_ms, p50, p95, p99, sample) from `tick query`. With `windows` > 1 the query is repeated on consecutive, disjoint
        100-tick windows (5.2 s apart) and every value is the median of them: the p99 of one window is its single worst tick, which on a
        shared machine is whatever the scheduler did to one tick (measured on both servers the same way)."""
        if windows > 1:
            runs = []
            for i in range(windows):
                if i:
                    time.sleep(5.2)
                q = self._tick_query_once(tries)
                if q:
                    runs.append(q)
            if not runs:
                return None
            return tuple(sorted(r[k] for r in runs)[len(runs) // 2] for k in range(4)) + (runs[0][4],)
        return self._tick_query_once(tries)

    def _tick_query_once(self, tries=3):
        for _ in range(tries):
            self.drain()
            self.cmd("tick query")
            avg = pct = None
            end = time.time() + 10
            while time.time() < end and not (avg and pct):
                try:
                    l = self.q.get(timeout=1)
                except queue.Empty:
                    continue
                avg = avg or TICK_RE.search(l)
                pct = pct or PCT_RE.search(l)
            if avg and pct:
                return (num(avg.group(1)), num(pct.group(1)), num(pct.group(2)), num(pct.group(3)), int(pct.group(4)))
        return None

    def loaded(self, points, timeout=30):
        """True when every (x,y,z) block position reports `execute if loaded` passed. Replies are matched by counting."""
        self.drain()
        for x, y, z in points:
            self.cmd(f"execute if loaded {x} {y} {z}")
        ok = n = 0
        end = time.time() + timeout
        while n < len(points) and time.time() < end:
            try:
                l = self.q.get(timeout=1)
            except queue.Empty:
                continue
            if "Test passed" in l:
                ok += 1
                n += 1
            elif "Test failed" in l:
                n += 1
        return n == len(points) and ok == n

    def forceload_square(self, r, prev=0):
        """Force-load the ring between radius prev and r (chunks); returns sample points (block coords) to test."""
        pts = []
        for cx in range(-r, r + 1, 16):
            for cz in range(-r, r + 1, 16):
                x2, z2 = min(cx + 15, r), min(cz + 15, r)
                if prev and -prev <= cx and x2 <= prev and -prev <= cz and z2 <= prev:
                    continue
                self.cmd(f"forceload add {cx * 16} {cz * 16} {x2 * 16 + 15} {z2 * 16 + 15}")
                pts += [(x2 * 16 + 8, 64, z2 * 16 + 8), (cx * 16 + 8, 64, cz * 16 + 8)]
        return pts

    def load_radius(self, r, prev=0, timeout=900):
        """Force-load the square of radius r and wait until every sampled chunk is loaded. Returns wall seconds."""
        self.drain()
        t0 = time.time()
        pts = self.forceload_square(r, prev)
        time.sleep(0.5)
        while time.time() - t0 < timeout:
            if self.loaded(pts):
                return time.time() - t0
            time.sleep(0.25)
        raise TimeoutError(f"{self.kind}: radius {r} not loaded after {timeout}s")

    def stop(self):
        try:
            self.cmd("stop")
            self.p.wait(timeout=120)
        except Exception:
            self.p.kill()


def median(xs):
    xs = [x for x in xs if x is not None]
    return statistics.median(xs) if xs else None
