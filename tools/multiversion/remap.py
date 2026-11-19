#!/usr/bin/env python3
"""Remap an obfuscated (1.21.x) official server jar to Mojang names, for the wire oracle.

  python3 tools/multiversion/remap.py <version>

Needs ~/.cache/pumpkin-mv/<version>/server.jar and server_mappings.txt (downloads.server_mappings from the version's
metadata, ProGuard format) and ASM (asm + asm-commons jars, found automatically or set ASM_DIR). Writes
~/.cache/pumpkin-mv/<version>/server-mojang.jar, which wire.py puts on the classpath in place of the inner server jar.
Nothing is committed: jars, mappings and the remapped output stay in the cache.
"""
import os
import subprocess
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = Path(os.environ.get("PUMPKIN_MV_BASE", Path.home() / ".cache" / "pumpkin-mv"))


def asm_jars():
    d = os.environ.get("ASM_DIR")
    roots = [Path(d)] if d else [Path.home() / ".local/share/ghidra", Path.home() / ".m2", Path("/usr/share/java")]
    found = {}
    for r in roots:
        for name in ("asm", "asm-commons", "asm-tree"):
            for p in sorted(r.rglob(f"{name}-[0-9]*.jar")):
                found[name] = p
    if len(found) < 3:
        sys.exit("need asm, asm-commons and asm-tree jars (set ASM_DIR)")
    return list(found.values())


def main(version):
    d = BASE / version
    out = d / "server-mojang.jar"
    if out.exists():
        print(out)
        return
    inner = d / "server-obf.jar"
    with zipfile.ZipFile(d / "server.jar") as z:
        name = next(n for n in z.namelist() if n.startswith("META-INF/versions/") and n.endswith(".jar"))
        inner.write_bytes(z.read(name))
    cls = d / "remap-classes"
    cls.mkdir(exist_ok=True)
    cp = ":".join(str(p) for p in asm_jars())
    subprocess.run(["javac", "-nowarn", "-d", str(cls), "-cp", cp, str(HERE / "oracle" / "Remap.java")], check=True)
    subprocess.run(["java", "-Xmx1g", "-XX:+UseSerialGC", "-cp", f"{cls}:{cp}", "Remap", str(d / "server_mappings.txt"),
                    str(inner), str(out)], check=True)
    print(out)


if __name__ == "__main__":
    main(sys.argv[1])
