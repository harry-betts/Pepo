#!/usr/bin/env python3
"""Synched entity data (the "metadata" of SetEntityData) of every entity type of one version.

Usage: entity_data.py <classpath> <out.json> [<version>.json.gz]

Reads the bytecode of the version's server jar with `javap` (no code is run, nothing is copied): the entity
types are registered with a constructor reference in `EntityTypes` (26.2+) or `EntityType`, and every entity class
declares its data accessors in its static initialiser with `SynchedEntityData.defineId(Class, serializer)`. A
class's ids continue where its superclass chain stopped, so the id of a field is its position along the chain.

Result: {entity type: [["DeclaringClass.FIELD", id, serializer name], ...]} in id order, serializer names being
lower case `EntityDataSerializers` field names (the entries of the `entity_data_serializer` registry).
`extract.py` stores it in `assets/multiversion/<version>.json.gz` as `entity_data`; `pumpkin-codegen` turns the
difference between two versions into the per-type index tables of the older one. Checked against the reflection
based tables of 26.1.2, 26.2 and 26.3 (identical for every type).
"""
import gzip
import json
import re
import subprocess
import sys
import zipfile

ENTITY = "net.minecraft.world.entity."
BOAT = ENTITY + "vehicle.boat."


def javap(classpath, classes, verbose=False):
    cmd = ["javap", "-cp", classpath, "-p", "-c"] + (["-v"] if verbose else []) + classes
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def has_class(classpath, name):
    path = name.replace(".", "/") + ".class"
    for jar in classpath.split(":"):
        try:
            with zipfile.ZipFile(jar) as z:
                if path in z.namelist():
                    return True
        except (OSError, zipfile.BadZipFile):
            pass
    return False


def entity_classes(classpath):
    """Entity type name -> class, from the constructor references of the registration code."""
    holder = ENTITY + ("EntityTypes" if has_class(classpath, ENTITY + "EntityTypes") else "EntityType")
    text = javap(classpath, [holder], verbose=True)
    bootstrap, current = {}, None
    for line in text.split("BootstrapMethods:\n", 1)[1].split("\n"):
        m = re.match(r"\s+(\d+): #\d+ ", line)
        if m:
            current = int(m.group(1))
            bootstrap[current] = []
        elif current is not None and "REF_" in line and "metafactory" not in line:
            bootstrap[current].append(line.strip())
    factory = {}
    name = None
    for line in text.split("\n"):
        m = re.search(r"ldc\w*\s+#\d+\s+// String (\w+)$", line)
        if m:
            name = m.group(1)
            continue
        m = re.search(r"getstatic\s+#\d+\s+// Field net/minecraft/world/entity/EntityTypeIds\.(\w+):", line)
        if m:
            name = m.group(1).lower()
            continue
        m = re.search(r"invokedynamic #\d+,\s+0\s+// InvokeDynamic #(\d+):create:.*EntityFactory", line)
        if m and name:
            factory[name] = int(m.group(1))
            name = None
    classes = {}
    for name, k in factory.items():
        handle = bootstrap[k][0]
        m = re.search(r"REF_newInvokeSpecial (\S+?)\.\"?<init>", handle)
        if m:
            classes[name] = m.group(1).replace("/", ".")
            continue
        m = re.search(r"REF_invokeStatic " + holder.replace(".", "/") + r"\.(lambda\$\S+?):", handle)
        if m:
            i = text.index(" " + m.group(1) + "(")
            made = re.findall(r"new\s+#\d+\s+// class (\S+)", text[i:i + 3000].split("\n\n")[0])
            if made:
                classes[name] = made[0].replace("/", ".")
    # Types without a plain constructor reference.
    classes["player"] = ENTITY + "player.Player"
    classes["mannequin"] = ENTITY + "decoration.Mannequin"
    for wood in "acacia birch cherry dark_oak jungle mangrove oak pale_oak poplar spruce".split():
        classes[wood + "_boat"] = BOAT + "Boat"
        classes[wood + "_chest_boat"] = BOAT + "ChestBoat"
    classes["bamboo_raft"] = BOAT + "Raft"
    classes["bamboo_chest_raft"] = BOAT + "ChestRaft"
    return classes


def class_info(classpath, wanted):
    """Class -> (superclass, [(field, serializer field name)]) for the classes and all their superclasses."""
    info = {}
    todo = sorted(wanted)
    while todo:
        todo = [c for c in todo if c not in info]
        batch, todo = todo[:150], todo[150:]
        if not batch:
            continue
        for part in re.split(r"^Compiled from[^\n]*\n", javap(classpath, batch), flags=re.M):
            head = re.search(
                r"^(?:public |protected |private |abstract |final |static )*(?:class|interface) ([\w.$]+)(?:<.*?>)?(?: extends ([\w.$]+))?",
                part,
                re.M,
            )
            if not head:
                continue
            name, sup = head.group(1), head.group(2)
            fields = []
            if "static {};" in part:
                serializer = pending = None
                for line in part.split("static {};")[1].split("\n"):
                    m = re.search(r"getstatic\s+#\d+\s+// Field net/minecraft/network/syncher/EntityDataSerializers\.(\w+):", line)
                    if m:
                        serializer = m.group(1)
                    elif "SynchedEntityData.defineId" in line and "Method" in line:
                        pending = serializer
                    else:
                        m = re.search(r"putstatic\s+#\d+\s+// Field (\w+):Lnet/minecraft/network/syncher/EntityDataAccessor;", line)
                        if m and pending:
                            fields.append((m.group(1), pending))
                            pending = None
            info[name] = (sup, fields)
        todo += [s for (s, _) in info.values() if s and s not in info and s.startswith("net.minecraft")]
    return info


def entity_data(classpath, serializers, types):
    """`types`: the version's `entity_type` registry (the fixed overrides must not invent types it lacks)."""
    classes = {t: c for t, c in entity_classes(classpath).items() if t in types}
    info = class_info(classpath, set(classes.values()))
    result = {}
    for ty, cls in sorted(classes.items()):
        chain = []
        while cls in info:
            chain.append(cls)
            cls = info[cls][0]
        rows = []
        for klass in reversed(chain):
            for field, serializer in info[klass][1]:
                name = serializer.lower()
                assert name in serializers, f"{ty}: unknown serializer {serializer}"
                rows.append([klass.split(".")[-1].split("$")[-1] + "." + field, len(rows), name])
        result[ty] = rows
    return result


if __name__ == "__main__":
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    registries = json.load(gzip.open(sys.argv[3]))["registries"]
    with open(sys.argv[2], "w") as out:
        rows = entity_data(sys.argv[1], registries["entity_data_serializer"], set(registries["entity_type"]))
        json.dump(rows, out, separators=(",", ":"), sort_keys=True)
