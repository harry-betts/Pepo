#!/usr/bin/env python3
"""Shared plumbing for the vanilla-vs-Pumpkin parity harnesses.

Vanilla is the oracle: the (unobfuscated) Minecraft server/client jar is put on
a classpath and small Java programs under tools/parity/oracle/ call real
vanilla classes. Nothing from Mojang is ever committed; the jar is taken from
~/.cache/pumpkin-mc (launcher layout: versions/<v>/<v>.jar + <v>.json, libraries/) when
it holds the version, else from the user's own ~/.minecraft (override with
PUMPKIN_MC_DIR, or PUMPKIN_MC_JAR / PUMPKIN_MC_LIBS).
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]          # repo root
PARITY = ROOT / "tools" / "parity"
LOCAL = ROOT / ".local" / "parity"                   # git-ignored scratch/cache
VERSION = "26.4.1"
# Saved-data files that hold vanilla's state at the END of a run; Pumpkin starts without them like vanilla did.
VANILLA_END_STATE_FILES = ("random_sequences.dat", "scoreboard.dat", "custom_boss_events.dat", "command_storage.dat")


def mc_dir():
    if os.environ.get("PUMPKIN_MC_DIR"):
        return Path(os.environ["PUMPKIN_MC_DIR"])
    cache = Path.home() / ".cache" / "pumpkin-mc"
    return cache if (cache / "versions" / VERSION).is_dir() else Path.home() / ".minecraft"


def jar():
    p = Path(os.environ.get("PUMPKIN_MC_JAR", mc_dir() / "versions" / VERSION / f"{VERSION}.jar"))
    if not p.exists():
        sys.exit(f"vanilla {VERSION} jar not found at {p}; set PUMPKIN_MC_JAR")
    return p


def libraries():
    """Library jars of the version, from the launcher's libraries/ folder."""
    explicit = os.environ.get("PUMPKIN_MC_LIBS")
    if explicit:
        return [Path(x) for x in explicit.split(os.pathsep) if x]
    manifest = json.loads((mc_dir() / "versions" / VERSION / f"{VERSION}.json").read_text())
    out = []
    for lib in manifest.get("libraries", []):
        rules = lib.get("rules")
        if rules:
            allowed = False
            for r in rules:
                osn = r.get("os", {}).get("name")
                if osn is None or osn == "linux":
                    allowed = r["action"] == "allow"
            if not allowed:
                continue
        art = lib.get("downloads", {}).get("artifact")
        if not art:
            continue
        p = mc_dir() / "libraries" / art["path"]
        if p.exists():
            out.append(p)
    return out


def classpath(extra=()):
    return os.pathsep.join(str(p) for p in [*extra, jar(), *libraries()])


def sha(*parts):
    h = hashlib.sha256()
    for p in parts:
        h.update(p if isinstance(p, bytes) else str(p).encode())
        h.update(b"\0")
    return h.hexdigest()


def file_sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def jar_id():
    j = jar()
    st = j.stat()
    return f"{j.name}:{st.st_size}:{int(st.st_mtime)}"


def helpers_sha():
    """Hash of the shared oracle helper sources (oracle/*Fixtures.java), part of every oracle's cache key."""
    return sha(*[file_sha(p) for p in sorted(list((PARITY / "oracle").glob("*Fixtures.java")) + list((PARITY / "oracle").glob("*Player.java")) + [PARITY / "oracle" / "FakeServer.java"])])


def build_oracle(name):
    """Compile tools/parity/oracle/<name>.java (cached by source+jar). Returns classes dir."""
    src = PARITY / "oracle" / f"{name}.java"
    key = sha(file_sha(src), helpers_sha(), jar_id())[:16]
    out = LOCAL / "classes" / f"{name}-{key}"
    if not (out / "done").exists():
        shutil.rmtree(out, ignore_errors=True)
        out.mkdir(parents=True)
        r = subprocess.run(["javac", "-nowarn", "-proc:none", "-XDsuppressNotes", "-d", str(out), "-cp", classpath(), "-sourcepath", str(PARITY / "oracle"), str(src)],
                           capture_output=True, text=True)
        if r.returncode:
            sys.exit(f"javac failed for {name}:\n{r.stderr}")
        (out / "done").write_text("")
    return out


def build_agent(name="ParityAgent"):
    """Compile oracle/<name>.java and package it as a java agent jar (Premain-Class: name). Returns the jar path."""
    src = PARITY / "oracle" / f"{name}.java"
    out = LOCAL / "agents" / f"{name}-{sha(file_sha(src), jar_id())[:16]}"
    jar_path = out / f"{name}.jar"
    if not jar_path.exists():
        shutil.rmtree(out, ignore_errors=True)
        (out / "classes").mkdir(parents=True)
        r = subprocess.run(["javac", "-nowarn", "-proc:none", "-d", str(out / "classes"), "-cp", classpath(), str(src)], capture_output=True, text=True)
        if r.returncode:
            sys.exit(f"javac failed for {name}:\n{r.stderr}")
        (out / "MANIFEST.MF").write_text(f"Premain-Class: {name}\nCan-Retransform-Classes: false\n")
        r = subprocess.run(["jar", "cfm", str(jar_path), str(out / "MANIFEST.MF"), "-C", str(out / "classes"), "."], capture_output=True, text=True)
        if r.returncode:
            sys.exit(f"jar failed for {name}:\n{r.stderr}")
    return jar_path


def run_oracle(name, corpus_path, *args, cache=True):
    """Run the vanilla oracle on a corpus file; results are cached by (oracle, corpus, jar)."""
    classes = build_oracle(name)
    key = sha(file_sha(PARITY / "oracle" / f"{name}.java"), helpers_sha(), file_sha(corpus_path), jar_id(), *args)[:24]
    cached = LOCAL / "vanilla" / f"{name}-{key}.out"
    if cache and cached.exists():
        return cached.read_text()
    r = subprocess.run(["java", "-Xshare:auto", "-XX:+UseSerialGC", "-cp", classpath([classes]), name, str(corpus_path), *args],
                       capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"vanilla oracle {name} failed:\n{r.stderr[-3000:]}")
    cached.parent.mkdir(parents=True, exist_ok=True)
    cached.write_text(r.stdout)
    return r.stdout


_probe_built = False


def probe_binary(release=True):
    global _probe_built
    if os.environ.get("PARITY_PROBE_BIN"):   # A/B runs: a prebuilt probe binary, never rebuilt (results do not cover the tree)
        return Path(os.environ["PARITY_PROBE_BIN"])
    prof ="parity" if release else "debug"
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    exe = target / prof / "pumpkin-parity"
    if not _probe_built:
        # Build through the machine-wide serialising wrapper, inside the shared pumpkin.slice (one 20G budget for everything).
        cmd = [str(ROOT / "tools/parity/cargo_locked.sh"), "build", "-q", "-p", "pumpkin-parity"] + (["--profile", "parity"] if release else [])
        if shutil.which("systemd-run"):
            cmd = ["systemd-run", "--user", "--scope", "-q", "--collect", "--slice=pumpkin.slice",
                   f"--unit=parity-build-{os.getpid()}-{os.urandom(3).hex()}"] + cmd  # unique: parity.py re-execs, so the pid-based default name collides
        r = subprocess.run(cmd, cwd=ROOT)
        if r.returncode:
            sys.exit("cargo build of pumpkin-parity failed")
        _probe_built = True
    return exe


def run_probe(name, corpus_path, *args):
    r = subprocess.run([str(probe_binary()), name, str(corpus_path), *args], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"pumpkin probe {name} failed:\n{r.stderr[-3000:]}")
    return r.stdout


def diff(vanilla, pumpkin, corpus_lines, limit=10):
    """Compare line-by-line. Returns (n_cases, [(idx, case, vanilla, pumpkin)])."""
    # split on \n only: str.splitlines() also splits on U+0085/U+2028/0x1c.. which can appear raw in outputs
    v = vanilla[:-1].split("\n") if vanilla.endswith("\n") else vanilla.split("\n") if vanilla else []
    p = pumpkin[:-1].split("\n") if pumpkin.endswith("\n") else pumpkin.split("\n") if pumpkin else []
    bad = []
    n = max(len(v), len(p))
    for i in range(n):
        a = v[i] if i < len(v) else "<missing>"
        b = p[i] if i < len(p) else "<missing>"
        if a != b:
            bad.append((i, corpus_lines[i] if i < len(corpus_lines) else "?", a, b))
    return n, bad


def free_port():
    import socket
    with socket.socket() as sk:
        sk.bind(("127.0.0.1", 0))
        return sk.getsockname()[1]
