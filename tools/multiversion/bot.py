#!/usr/bin/env python3
"""Multi-version proof: log a headless client of an older protocol into a server and check every packet with that
version's own vanilla decoder.

  python3 tools/multiversion/bot.py <version> [--vanilla]

Starts Pumpkin (PUMPKIN_BIN, default target/parity/pumpkin) in .local/multiversion/<version>/, or with --vanilla the
official server of that version (to check the bot itself against the real thing), ops the bot over the console and
runs `mv_bot` (target/parity/mv_bot): log in offline, chunks, walk, place a block, chat, break it. Then every packet
the bot sent and received is decoded by `wire.py <version> check`. Exit 0 only when the bot passed, the server log has
no error and every recorded packet decodes cleanly.

Build first: tools/parity/cargo_locked.sh build --profile parity -p pumpkin -p pumpkin-parity (mv_bot is a pumpkin-parity binary)
"""
import gzip
import json
import os
import queue
import re
import shutil
import subprocess
import sys
import threading
import time
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(ROOT / "tools" / "parity"))
import extract  # noqa: E402
import wire  # noqa: E402
import lab  # noqa: E402

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "parity"
PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", TARGET / "pumpkin"))
BOT_BIN = Path(os.environ.get("MV_BOT_BIN", TARGET / "mv_bot"))
BOT_NAME = "mvbot"


class Proc:
    def __init__(self, cmd, cwd):
        self.p = subprocess.Popen(cmd, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  text=True, bufsize=1)
        self.q = queue.Queue()
        self.log = []
        threading.Thread(target=self._pump, daemon=True).start()

    def _pump(self):
        for line in self.p.stdout:
            self.log.append(line)
            self.q.put(line)

    def wait_for(self, text, timeout):
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.q.get(timeout=1)
            except queue.Empty:
                if self.p.poll() is not None:
                    break
                continue
            if text in line:
                return line
        raise SystemExit(f"server: '{text}' not seen within {timeout}s\n" + "".join(self.log[-30:]))

    def cmd(self, c):
        self.p.stdin.write(c + "\n")
        self.p.stdin.flush()

    def stop(self):
        try:
            self.cmd("stop")
            self.p.wait(timeout=60)
        except Exception:
            self.p.kill()


def pumpkin_server(workdir, port):
    if not PUMPKIN_BIN.exists():
        raise SystemExit(f"{PUMPKIN_BIN} missing; see the build line in this script's docstring")
    shutil.rmtree(workdir, ignore_errors=True)
    workdir.mkdir(parents=True)
    subprocess.run([str(PUMPKIN_BIN)], cwd=workdir, input="stop\n", capture_output=True, text=True, timeout=180)
    want = {("networking.java", "address"): f'"127.0.0.1:{port}"', ("networking.java", "online_mode"): "false",
            ("networking.java", "encryption"): "false", ("networking.java", "view_distance"): "4",
            ("networking.bedrock", "enabled"): "false", ("", "spawn_protection"): "0", ("", "seed"): '"12345"'}
    path = workdir / "pumpkin.toml"
    out, sec = [], ""
    for line in path.read_text().splitlines():
        m = re.match(r"\[(.+)\]", line)
        if m:
            sec = m.group(1)
        k = re.match(r"(\w+)\s*=", line)
        if k and (sec, k.group(1)) in want:
            line = f"{k.group(1)} = {want[(sec, k.group(1))]}"
        out.append(line)
    path.write_text("\n".join(out) + "\n")
    s = Proc([str(PUMPKIN_BIN)], workdir)
    s.wait_for("Started server", 300)
    return s


def vanilla_server(version, workdir, port):
    jar = extract.fetch_jar(version)
    shutil.rmtree(workdir, ignore_errors=True)
    workdir.mkdir(parents=True)
    (workdir / "eula.txt").write_text("eula=true\n")
    props = {"online-mode": "false", "server-port": str(port), "view-distance": "4", "spawn-protection": "0",
             "level-seed": "12345", "enforce-secure-profile": "false", "allow-flight": "true", "pause-when-empty-seconds": "-1", "white-list": "false"}
    (workdir / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items()))
    s = Proc(["java", "-Xmx2G", "-jar", str(jar), "--nogui"], workdir)
    s.wait_for("Done (", 600)
    return s


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if not args:
        sys.exit(__doc__)
    version = args[0]
    use_vanilla = "--vanilla" in sys.argv
    data = json.loads(gzip.open(ROOT / "assets" / "multiversion" / f"{version}.json.gz").read())
    base = ROOT / ".local" / "multiversion" / version / ("vanilla" if use_vanilla else "pumpkin")
    base.mkdir(parents=True, exist_ok=True)
    ids = base / "packets.json"
    ids.write_text(json.dumps(data["packets"]))
    dump = base / "dump.txt"
    port = lab.free_port()
    server = vanilla_server(version, base / "server", port) if use_vanilla else pumpkin_server(base / "server", port)
    try:
        bot = subprocess.Popen([str(BOT_BIN), f"127.0.0.1:{port}", str(data["protocol"]), str(ids), str(dump), BOT_NAME],
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        server.wait_for("joined", 60)
        server.cmd(f"op {BOT_NAME}")
        out, _ = bot.communicate(timeout=180)
    finally:
        server.stop()
    print(out.strip())
    bot_ok = bot.returncode == 0
    # `Failed to flush ... Broken pipe`: the bot closes its socket when it has passed while the server still writes (the end of every run)
    errors = [l for l in server.log if re.search(r"\b(ERROR|error|panicked|WARN)\b", l)
              and not re.search(r"telemetry|OFFLINE|offline|authenticate|online-mode|internet access|heavy development|not a TTY|A new version of Pumpkin is available|moved wrongly|moved too quickly|Closing connection for [0-9]+: Server closed|Failed to flush packets for client [0-9]+: Writing packet failed: Broken pipe", l)]
    for l in errors[:20]:
        print("  server:", l.rstrip())
    results = wire.run(version, "check", str(dump), capture=True).splitlines()
    lines = [l for l in dump.read_text().splitlines() if l.strip()]
    tally = Counter()
    bad = []
    for line, res in zip(lines, results):
        d, phase, name = line.split(" ")[:3]
        verdict = res.split(" ")[0]
        tally[verdict] += 1
        # "different": decoded completely, only the canonical re-encoding orders a hash map differently.
        if verdict not in ("ok", "same", "different"):
            bad.append((d, phase, name, res[:200]))
    print(f"wire check ({version} vanilla decoder): {len(lines)} packets, {dict(tally)}")
    seen = Counter()
    for d, phase, name, res in bad:
        seen[(d, phase, name)] += 1
        if seen[(d, phase, name)] <= 2:
            print(f"  {d} {phase} {name}: {res}")
    if len(results) != len(lines):
        print(f"  result count {len(results)} != {len(lines)}")
    ok = bot_ok and not bad and not errors and len(results) == len(lines)
    print(f"MV {version} {'PASS' if ok else 'FAIL'} (bot {'ok' if bot_ok else 'failed'}, server log lines flagged: {len(errors)})")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
