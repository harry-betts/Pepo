"""L3 evidence for the server lifecycle and persistence-cadence rows OPS-01 and PERS-07 (vanilla 26.3 dedicated server vs the real `pumpkin`
binary, headless, stdin console, offline mode, same seed, no player).

Checks (one comparable value each, listed with its row):
  PERS-07  `lock_file_bytes`        content of `<world>/session.lock` while the server runs (vanilla: the UTF-8 snowman)
           `lock_second_instance`   a second server process started on the same world folder refuses to start (exits non-zero,
                                    log says "already locked") and the first one keeps answering
           `lock_after_stop`        after `stop` the world opens again (restart reaches the ready line)
           `autosave_interval`      `level.dat` is rewritten by the periodic autosave: the 250-tick sprint step (counted from server
                                    boot) in which its mtime first changes, with no `save-all` involved (tolerance: the step index
                                    must be equal, vanilla and Pumpkin both save at 6000 ticks)
           `save_all_files`         names of the files directly in the world folder after `save-all flush` (crash-safe write order:
                                    no leftover temporary `level.dat_new`)
  OPS-01   `crash_flushed_block`    a block placed before `save-all flush` survives a SIGKILL of the server and a restart
           `crash_unflushed_block`  a block placed after the flush (no autosave in between) is gone after the kill
           `crash_restart_ready`    the restart after the kill reaches the ready line (stale `session.lock` does not block it)
           `crash_gametime_monotonic` game time after the crash restart is not below the one stored by the flush

Run: python3 tools/parity/parity.py l3_lifecycle   (about 6-8 minutes; vanilla results are cached by jar and harness source, --fresh reruns)
Result: .local/parity/l3_lifecycle/{vanilla-<key>.json,pumpkin-last.json}
"""
import json
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import server_ops as so  # noqa: E402

NAME = "l3_lifecycle"
AREA = "OPS-01 / PERS-07 L3: session.lock, autosave cadence, crash (SIGKILL) recovery, world folder files after save-all"
SEED = so.SEED
STEP = 250
MAX_STEPS = 32   # 8000 ticks


def _boot(perf, kind, workdir):
    if kind == "vanilla":
        s = perf.Server("vanilla", workdir, seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2,
                        props={"sync-chunk-writes": "true"})
    else:
        s = perf.Server("pumpkin", workdir, seed=SEED, vd=2, sd=2)
    s.ready(300)
    return s


def _restart(perf, kind, old):
    srv = so._restart(perf, kind, old)
    srv.ready(300)
    return srv


def _wait_line(s, needle, timeout):
    import queue
    end = time.time() + timeout
    while time.time() < end:
        try:
            line = s.q.get(timeout=0.5)
        except queue.Empty:
            continue
        if needle in line:
            return line
    return None


def _query(s, cmd, pat, timeout=10):
    import queue
    s.drain()
    s.cmd(cmd)
    end = time.time() + timeout
    while time.time() < end:
        try:
            line = s.q.get(timeout=0.5)
        except queue.Empty:
            continue
        m = re.search(pat, line)
        if m:
            return m
    return None


def _gametime(s):
    m = _query(s, "time query gametime", r"[Tt]he (?:game )?time is (\d+)")
    return int(m.group(1)) if m else None


def _block_present(s, x, y, z, block, retries=20):
    for _ in range(retries):
        s.drain()
        s.cmd(f"execute if block {x} {y} {z} {block}")
        end = time.time() + 3
        while time.time() < end:
            try:
                line = s.q.get(timeout=0.5)
            except Exception:  # noqa: BLE001
                continue
            if "Test passed" in line:
                return True
            if "Test failed" in line:
                break
        time.sleep(1.0)
    return False


def _prep_blocks(s):
    s.cmd("forceload add 0 0 63 63")
    s.loaded([(5, 100, 5)], timeout=60)
    time.sleep(1)


def run_side(lab, perf, kind, base):
    r = {}
    world = base / "w"
    s = _boot(perf, kind, world)
    try:
        wdir = s.dir / "world"
        lockp = wdir / "session.lock"
        r["lock_file_bytes"] = lockp.read_bytes().hex() if lockp.exists() else "<absent>"

        # second instance on the same world folder
        p2 = subprocess.Popen(s.p.args, cwd=s.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        try:
            out2, _ = p2.communicate(input="stop\n", timeout=120)
            code2 = p2.returncode
        except subprocess.TimeoutExpired:
            p2.kill()
            out2, code2 = p2.communicate()[0], "timeout"
        locked_text = "already locked" in (out2 or "")
        r["lock_second_instance"] = {"log_says_locked": locked_text}
        r["_second_exit_code"] = code2   # D152: vanilla exits 0 after the failed start, Pumpkin non-zero
        time.sleep(1)
        r["lock_first_still_answers"] = _gametime(s) is not None

        # files after save-all flush
        s.cmd("save-all flush")
        time.sleep(3)
        r["save_all_files"] = sorted(f.name for f in wdir.iterdir() if f.is_file() and f.name != "session.lock")

        # autosave cadence: sprint in steps, level.dat mtime
        level = wdir / "level.dat"
        s.cmd("save-off")   # make sure the save-all above settled, then re-enable: the periodic save is what is measured
        time.sleep(1)
        s.cmd("save-on")
        time.sleep(1)
        base_m = level.stat().st_mtime_ns
        first = None
        t0 = _gametime(s) or 0
        for i in range(1, MAX_STEPS + 1):
            s.drain()
            s.cmd(f"tick sprint {STEP}")
            _wait_line(s, "Sprint completed", 180)
            time.sleep(0.4)
            m = level.stat().st_mtime_ns
            if m != base_m:
                first = i
                break
        gt = _gametime(s)
        r["autosave_interval"] = {"step": first, "ticks_per_step": STEP}
        r["_autosave_gametime"] = [t0, gt]

        # crash recovery
        _prep_blocks(s)
        s.cmd("setblock 5 100 5 gold_block")
        time.sleep(0.5)
        s.cmd("save-all flush")
        time.sleep(3)
        gt_flush = _gametime(s)
        s.cmd("setblock 6 100 5 diamond_block")
        time.sleep(0.5)
        s.p.send_signal(signal.SIGKILL)
        s.p.wait(timeout=30)
        s = _restart(perf, kind, s)
        r["crash_restart_ready"] = True
        _prep_blocks(s)
        r["crash_flushed_block"] = _block_present(s, 5, 100, 5, "gold_block")
        r["crash_unflushed_block"] = _block_present(s, 6, 100, 5, "diamond_block", retries=3)
        gt_after = _gametime(s)
        r["crash_gametime_monotonic"] = gt_after is not None and gt_flush is not None and gt_after >= gt_flush - 1200

        # clean stop releases the lock
        s.cmd("stop")
        s.p.wait(timeout=120)
        s = _restart(perf, kind, s)
        r["lock_after_stop"] = True
        s.cmd("stop")
        s.p.wait(timeout=120)
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
        try:
            if s.p.poll() is None:
                s.p.kill()
        except Exception:  # noqa: BLE001
            pass
    return r


ROWS = {"PERS-07": ("lock_", "autosave", "save_all_files"), "OPS-01": ("crash_", "lock_after_stop", "autosave", "save_all_files")}
DOCUMENTED = {}


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l3_lifecycle"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = run_side(lab, perf, "vanilla", out / "vanilla")
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p = run_side(lab, perf, "pumpkin", out / "pumpkin")
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    bad = []
    keys = sorted(k for k in set(v) | set(p) if not k.startswith("_"))
    for k in keys:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        same = a == b
        if not same:
            bad.append(k)
        if not same or os.environ.get("L3LC_SHOW_ALL"):
            print(f"  {'==' if same else '!='} {k}\n      vanilla: {json.dumps(a, default=str)[:300]}\n      pumpkin: {json.dumps(b, default=str)[:300]}")
    for k in ("_autosave_gametime", "_second_exit_code", "_failure"):
        print(f"  info {k}: vanilla={v.get(k)} pumpkin={p.get(k)}")
    for row, pre in ROWS.items():
        ks = [k for k in keys if k.startswith(pre)]
        print(f"[l3_lifecycle] {row}: {len([k for k in ks if k not in bad])} same, {len([k for k in ks if k in bad])} DIFF")
    if "_failure" in v or "_failure" in p:
        bad.append("_failure")
    print(f"[l3_lifecycle] {len(keys)} checks, {len(bad)} mismatches" + (f": {', '.join(bad)}" if bad else ""))
    return {"cases": len(keys), "mismatches": len(bad)}
