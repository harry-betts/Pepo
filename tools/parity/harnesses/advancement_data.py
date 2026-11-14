"""Compare Pumpkin's shipped vanilla advancement resources to the 26.3 jar byte-for-byte."""
from pathlib import Path
import zipfile

NAME = "advancement_data"
AREA = "assets/datapack/data/minecraft/advancement vs vanilla 26.3 advancement resources"

PREFIX = "data/minecraft/advancement/"


def run(lab, fresh=False, show=8):
    root = lab.ROOT / "assets" / "datapack"
    vanilla = {}
    with zipfile.ZipFile(lab.jar()) as jar:
        for name in jar.namelist():
            if name.startswith(PREFIX) and name.endswith(".json"):
                vanilla[name] = jar.read(name)

    directory = root / "data/minecraft/advancement"
    pumpkin = {
        PREFIX + path.relative_to(directory).as_posix(): path.read_bytes()
        for path in directory.rglob("*.json")
    }
    mismatches = 0
    shown = 0
    for name in sorted(vanilla.keys() | pumpkin.keys()):
        if vanilla.get(name) != pumpkin.get(name):
            mismatches += 1
            if shown < show:
                if name not in vanilla:
                    reason = "extra in Pumpkin"
                elif name not in pumpkin:
                    reason = "missing in Pumpkin"
                else:
                    reason = "bytes differ"
                print(f"  {name}: {reason}")
                shown += 1
    return {"cases": len(vanilla.keys() | pumpkin.keys()), "mismatches": mismatches}
