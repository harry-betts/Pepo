#!/usr/bin/env python3
"""Run the wire-format oracle (oracle/MvWireOracle.java) against one vanilla version's server jar.

  python3 tools/multiversion/wire.py <version> gen > <out>
  python3 tools/multiversion/wire.py <version> check <in>      (prints one result line per input line)

The jar comes from the extractor cache (tools/multiversion/extract.py downloads it). Compiled classes are cached next
to it. Nothing here is committed except this script and the oracle source.
"""
import hashlib
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import extract  # noqa: E402


def classpath(version):
    jar = extract.fetch_jar(version)
    d = jar.parent
    if not (d / "META-INF" / "versions").is_dir():
        subprocess.run(["unzip", "-o", "-q", str(jar), "META-INF/versions/*", "META-INF/libraries/*"], cwd=d, check=True)
    jars = sorted((d / "META-INF").rglob("*.jar"))
    # 1.21.x jars are obfuscated: remap.py writes a Mojang-named copy of the inner server jar next to the jar cache.
    mojang = Path(os.environ.get("PUMPKIN_MV_BASE", Path.home() / ".cache" / "pumpkin-mv")) / version / "server-mojang.jar"
    if mojang.exists():
        jars = [mojang] + [j for j in jars if "META-INF/versions/" not in str(j)]
    return ":".join(str(p) for p in jars)


def server_jar(version):
    """The inner server jar the oracle runs against (the Mojang-named remap for obfuscated versions)."""
    cp = classpath(version).split(":")
    return next(c for c in cp if "/server-" in c.rsplit("/", 1)[-1] or c.endswith("server-mojang.jar"))


def build(version):
    src = HERE / "oracle" / "MvWireOracle.java"
    key = hashlib.sha256(src.read_bytes()).hexdigest()[:12]
    out = extract.CACHE / version / f"oracle-{key}"
    if not (out / "done").exists():
        out.mkdir(parents=True, exist_ok=True)
        subprocess.run(["javac", "-nowarn", "-proc:none", "-XDsuppressNotes", "-d", str(out), "-cp", classpath(version), str(src)], check=True)
        (out / "done").write_text("")
    return out


def stub_path():
    """Every failed NBT read in vanilla builds a crash report, whose system report runs lspci and friends
    through oshi. Stubs that exit at once keep a fuzz run from spending its time in those."""
    d = extract.CACHE / "stub-bin"
    d.mkdir(parents=True, exist_ok=True)
    for tool in ("lspci", "lshw", "dmidecode", "xrandr", "lsusb", "udevadm"):
        p = d / tool
        if not p.exists():
            p.write_text("#!/bin/sh\nexit 0\n")
            p.chmod(0o755)
    return f"{d}:{os.environ.get('PATH', '')}"


def run(version, *args, capture=False):
    cls = build(version)
    cmd = ["java", "-Xmx1G", "-XX:+UseSerialGC", "-cp", f"{cls}:{classpath(version)}", "MvWireOracle", *args]
    env = dict(os.environ, PATH=stub_path())
    if capture:
        return subprocess.run(cmd, check=True, capture_output=True, text=True, env=env).stdout
    return subprocess.run(cmd, check=True, env=env)


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    run(sys.argv[1], *sys.argv[2:])
