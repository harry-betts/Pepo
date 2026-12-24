"""Generate real vanilla world data (region files) by driving the unmodified vanilla dedicated server.

The server is started headless with a seed, chunks are force-loaded with /forceload in the requested
dimension(s), the world is saved and the server stopped. The resulting `dimensions/*/region/*.mca` files
are the oracle for world generation (blocks, biomes, structures, heightmaps ...). Results are cached by
(jar, seed, dimension, rectangle).
"""
import ctypes
import json
import os
import queue
import shutil
import subprocess
import threading
import time
from pathlib import Path

import anvil
import lab

DIMS = {"overworld": "minecraft:overworld", "the_nether": "minecraft:the_nether", "the_end": "minecraft:the_end"}


def _die_with_parent():
    """PR_SET_PDEATHSIG(SIGKILL): the JVM is killed when the Python harness process dies (OOM kill, Ctrl-C, crash)."""
    try:
        ctypes.CDLL("libc.so.6", use_errno=True).prctl(1, 9)
    except Exception:
        pass


class Server:
    def __init__(self, workdir, seed, extra_props=None, only_features="", seeded_random=None, jvm_args=None, extra_jvm=()):
        self.dir = Path(workdir)
        self.dir.mkdir(parents=True, exist_ok=True)
        if only_features:
            self._write_only_features_pack(only_features)
            extra_props = dict(extra_props or {}, **{"initial-enabled-packs": "vanilla,file/parity_only_features"})
        (self.dir / "eula.txt").write_text("eula=true\n")
        props = {"level-seed": str(seed), "online-mode": "false", "server-ip": "127.0.0.1", "server-port": str(lab.free_port()),
                 "view-distance": "2", "simulation-distance": "2", "spawn-protection": "0", "max-tick-time": "-1",
                 "enable-jmx-monitoring": "false", "spawn-monsters": "false", "spawn-animals": "false",
                 "spawn-npcs": "false", "generate-structures": "true", "level-type": "minecraft:normal",
                 "enable-query": "false", "enable-rcon": "false", "sync-chunk-writes": "false"}
        if os.environ.get("LIVE_ALLOW_FLIGHT"):
            props["allow-flight"] = "true"
        props.update(extra_props or {})
        (self.dir / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items()))
        self.q = queue.Queue()
        self.log = []
        # ENB-01: seeded_random=<int> runs the server under oracle/ParityAgent (unseeded RandomSource seeds replaced by
        # a stream derived from this value). Default (None) leaves vanilla untouched.
        jvm = list(jvm_args) if jvm_args is not None else [f"-Xmx{os.environ.get('PARITY_XMX', '1536m')}", "-XX:+UseG1GC"]
        if seeded_random is not None:
            jvm += [f"-javaagent:{lab.build_agent()}", f"-Dparity.seed={int(seeded_random)}", "-Dparity.seed.trace=1"]
            if os.environ.get("PARITY_RTRACE"):
                jvm.append("-Dparity.rtrace=1")
                if os.environ.get("PARITY_RTRACE_AT"):
                    jvm.append("-Dparity.rtrace.at=" + os.environ["PARITY_RTRACE_AT"])
            if os.environ.get("PARITY_EXPL"):
                jvm.append("-Dparity.expl=" + os.environ["PARITY_EXPL"])
                if os.environ.get("PARITY_EXPL_DETAIL"):
                    jvm.append("-Dparity.expl.detail=1")
            if os.environ.get("PARITY_DRAW_LOG"):
                jvm.append(f"-Dparity.draw.log={int(os.environ['PARITY_DRAW_LOG'])}")
        jvm += list(extra_jvm)
        self.p = subprocess.Popen(["java", *jvm, "-cp", lab.classpath(), "net.minecraft.server.Main", "--nogui"],
                                  cwd=self.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1, preexec_fn=_die_with_parent)
        threading.Thread(target=self._pump, daemon=True).start()

    def _write_only_features_pack(self, only):
        """Datapack turning every placed feature except `only` (comma list) into a no-op; the placed features
        stay in the biome lists so feature order / indices / decoration seeds are unchanged."""
        keep = {n.strip().removeprefix("minecraft:") for n in only.split(",") if n.strip()}
        src = lab.ROOT / "assets" / "datapack" / "data" / "minecraft" / "worldgen" / "placed_feature"
        pack = self.dir / "world" / "datapacks" / "parity_only_features"
        out = pack / "data" / "minecraft" / "worldgen" / "placed_feature"
        out.mkdir(parents=True, exist_ok=True)
        (pack / "pack.mcmeta").write_text(json.dumps({"pack": {"description": "parity only-features", "min_format": 121, "max_format": 121}}))
        known = set()
        for f in src.glob("*.json"):
            known.add(f.stem)
            if f.stem not in keep:
                (out / f.name).write_text(json.dumps({"feature": {"type": "minecraft:no_op"}, "placement": []}))
        missing = keep - known
        if missing:
            raise SystemExit(f"unknown placed features: {sorted(missing)}")

    def _pump(self):
        for line in self.p.stdout:
            self.log.append(line)
            if "STAT" in line and os.environ.get("PERF_SHOW_STAT"):
                print(line.rstrip()[:300], flush=True)
            self.q.put(line)

    def wait_for(self, needle, timeout=300):
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.q.get(timeout=1)
            except queue.Empty:
                if self.p.poll() is not None:
                    raise RuntimeError("vanilla server exited:\n" + "".join(self.log[-30:]))
                continue
            if needle in line:
                return line
        raise TimeoutError(f"timeout waiting for {needle!r}:\n" + "".join(self.log[-30:]))

    def drain(self):
        try:
            while True:
                self.q.get_nowait()
        except queue.Empty:
            pass

    def cmd(self, text):
        self.p.stdin.write(text + "\n")
        self.p.stdin.flush()

    def stop(self):
        try:
            self.cmd("stop")
            self.p.wait(timeout=120)
        except Exception:
            self.p.kill()


def rects(cx0, cz0, cx1, cz1, size=16):
    for x in range(cx0, cx1 + 1, size):
        for z in range(cz0, cz1 + 1, size):
            yield x, z, min(x + size - 1, cx1), min(z + size - 1, cz1)


def generate(seed, dimension, rect, timeout=900, fresh=False, variant=""):
    """Return the vanilla world root containing region files for the chunk rectangle (cx0,cz0,cx1,cz1)."""
    # `variant` keeps several independent vanilla runs of the same case (cross-chunk feature order is scheduling
    # dependent, see KNOWN_ISSUES). PARITY_SEQ / PARITY_ONLY_FEATURES change how vanilla is driven.
    seq = bool(os.environ.get("PARITY_SEQ"))
    only = os.environ.get("PARITY_ONLY_FEATURES", "")
    extra = ("seq" if seq else "") + ("|only=" + only if only else "") + ("|v=" + variant if variant else "")
    key = lab.sha(lab.jar_id(), seed, dimension, rect, extra)[:16] if extra else lab.sha(lab.jar_id(), seed, dimension, rect)[:16]
    root = lab.LOCAL / "worlds" / f"vanilla-{seed}-{dimension}-{key}"
    marker = root / "world" / ".done"
    if marker.exists() and not fresh:
        return root / "world"
    shutil.rmtree(root, ignore_errors=True)
    srv = Server(root, seed, only_features=only)
    try:
        srv.wait_for("Done (", 300)
        dim = DIMS[dimension]
        if seq:
            # Deterministic order: vanilla generates chunks on a thread pool, so features that overlap chunk
            # borders come out in a racy order (two vanilla runs differ by ~40% of the diffs). Request one chunk
            # at a time (x outer, z inner) and wait until it is loaded (FULL) before asking for the next.
            for cx in range(rect[0], rect[2] + 1):
                for cz in range(rect[1], rect[3] + 1):
                    srv.cmd(f"execute in {dim} run forceload add {cx * 16} {cz * 16} {cx * 16 + 15} {cz * 16 + 15}")
                    srv.wait_for("force loaded", 120)
                    end2 = time.time() + 300
                    while time.time() < end2:
                        srv.cmd(f"execute in {dim} if loaded {cx * 16} 64 {cz * 16}")
                        line = srv.wait_for("Test ", 60)
                        if "Test passed" in line:
                            break
                        time.sleep(0.02)
        else:
          for x0, z0, x1, z1 in rects(*rect):
            srv.cmd(f"execute in {dim} run forceload add {x0 * 16} {z0 * 16} {x1 * 16 + 15} {z1 * 16 + 15}")
            srv.wait_for("force loaded", 120)
        want = {(x, z) for x in range(rect[0], rect[2] + 1) for z in range(rect[1], rect[3] + 1)}
        region_dir = root / "world" / "dimensions" / dim.replace(":", "/") / "region"
        end = time.time() + timeout
        while time.time() < end:
            time.sleep(3)
            srv.cmd("save-all flush")
            srv.wait_for("Saved the game", 300)
            have = set()
            try:
                for cx, cz, nbt in (c for f in sorted(region_dir.glob("r.*.*.mca")) for c in anvil.read_region(f)):
                    if (cx, cz) in want and nbt.get("status") == "minecraft:full":
                        have.add((cx, cz))
            except Exception:
                pass
            if have == want:
                break
        else:
            raise TimeoutError(f"vanilla generated {len(have)}/{len(want)} chunks")
    finally:
        srv.stop()
    marker.write_text(json.dumps({"seed": seed, "dimension": dimension, "rect": rect}))
    return root / "world"
