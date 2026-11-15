"""Entity trace harness library (ENB-03, method M3).

A scenario is a function `build(S)` that summons entities (fixed UUIDs) with explicit Pos/Motion and may schedule
commands at later ticks (`S.at(tick, command)`). All scenarios of a shard run concurrently on ONE real vanilla server (frozen,
`tick step 1`) and ONE in-process Pumpkin server (`pumpkin-parity etrace`); each scenario lives in its own chunk column so
instances do not interact. After setup (tick 0) and after every tick the full entity NBT is captured:
  vanilla : `data get entity <uuid>`  (SNBT, parsed here)
  Pumpkin : `EntityBase::write_nbt` for every entity in the world (flattened by the probe in the same format)
By default only fields present on both sides are compared (missing save-data keys are listed with ETRACE_SCHEMA=1;
ETRACE_STRICT=1 makes them mismatches). Both are flattened to `path -> canonical value` (floats/doubles as raw IEEE bits, ints decimal) and compared; the report
names the FIRST diverging tick and the diverging fields per entity.
"""
import collections
import json
import os
import re
import shutil
import struct
import subprocess
import time
from pathlib import Path

import vanilla_world

Y0 = 200          # floor top: stone at Y0-1, entities stand at y=Y0
SEED = 12345


# ---------------------------------------------------------------- scenario context
class Ctx:
    def __init__(self, idx, name):
        self.idx, self.name = idx, name
        self.ox = idx * 16 + 2          # block x of the instance origin (chunk idx)
        self.oz = 4
        self.cmds = []                  # tick-0 commands
        self.events = collections.defaultdict(list)
        self.uuids = []                 # (label, uuid32hex)

    def uuid(self, label=None):
        n = len(self.uuids)
        ints = [0x7000 + self.idx, n, 0x1234, 0x5678]
        hexs = "".join(f"{i & 0xffffffff:08x}" for i in ints)
        self.uuids.append((label or f"e{n}", hexs))
        return ints, hexs

    def spawn(self, etype, x, y, z, nbt="", tick=0, label=None):
        """Summon `etype` at (ox+x, Y0+y, oz+z); `nbt` is extra SNBT fields without braces (Motion:[..d,..], Item:{..})."""
        ints, _ = self.uuid(label or etype)
        u = ",".join(str(i if i < 2**31 else i - 2**32) for i in ints)
        tag = "{UUID:[I;" + u + "]" + ("," + nbt if nbt else "") + "}"
        c = f"summon {etype} {self.ox + x} {Y0 + y} {self.oz + z} {tag}"
        self.at(tick, c)
        return c

    def at(self, tick, cmd):
        (self.cmds if tick == 0 else self.events[tick]).append(cmd)

    def block(self, x, y, z, state):
        self.at(0, f"setblock {self.ox + x} {Y0 + y} {self.oz + z} {state}")

    def fill(self, x0, y0, z0, x1, y1, z1, state):
        self.at(0, f"fill {self.ox + x0} {Y0 + y0} {self.oz + z0} {self.ox + x1} {Y0 + y1} {self.oz + z1} {state}")


def motion(x, y, z):
    return f"Motion:[{x}d,{y}d,{z}d]"


# ---------------------------------------------------------------- SNBT parsing (vanilla `data get` output)
_NUM = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


class _P:
    def __init__(self, s):
        self.s, self.i = s, 0

    def ws(self):
        while self.i < len(self.s) and self.s[self.i] in " \t\n":
            self.i += 1

    def value(self):
        self.ws()
        c = self.s[self.i]
        if c == "{":
            return self.compound()
        if c == "[":
            return self.list()
        if c in "\"'":
            return ("S", self.string())
        m = re.compile(r"[^,\]}\s]+").match(self.s, self.i)
        tok = m.group(0)
        self.i = m.end()
        return self.scalar(tok)

    def string(self):
        q = self.s[self.i]
        self.i += 1
        out = []
        while self.s[self.i] != q:
            if self.s[self.i] == "\\":
                self.i += 1
            out.append(self.s[self.i])
            self.i += 1
        self.i += 1
        return "".join(out)

    def key(self):
        self.ws()
        if self.s[self.i] in "\"'":
            return self.string()
        m = re.compile(r"[A-Za-z0-9_.+\-]+").match(self.s, self.i)
        self.i = m.end()
        return m.group(0)

    def compound(self):
        self.i += 1
        d = {}
        self.ws()
        if self.s[self.i] == "}":
            self.i += 1
            return ("C", d)
        while True:
            k = self.key()
            self.ws()
            assert self.s[self.i] == ":", self.s[self.i - 20:self.i + 20]
            self.i += 1
            d[k] = self.value()
            self.ws()
            c = self.s[self.i]
            self.i += 1
            if c == "}":
                return ("C", d)

    def list(self):
        self.i += 1
        self.ws()
        kind = "T"
        m = re.compile(r"([BIL]);").match(self.s, self.i)
        if m:
            kind = m.group(1)
            self.i = m.end()
        items = []
        self.ws()
        if self.s[self.i] == "]":
            self.i += 1
            return (kind, items)
        while True:
            items.append(self.value())
            self.ws()
            c = self.s[self.i]
            self.i += 1
            if c == "]":
                return (kind, items)

    def scalar(self, tok):
        if tok in ("true", "false"):
            return ("b", 1 if tok == "true" else 0)
        low = tok.lower()
        for special, v in (("nan", float("nan")), ("infinity", float("inf")), ("-infinity", float("-inf"))):
            if low in (special, special + "d", special + "f"):
                return ("f" if low.endswith("f") and special != "infinity" else "d", v)
        suf = tok[-1]
        body = tok[:-1]
        if suf in "bB" and re.fullmatch(r"[-+]?\d+", body):
            return ("b", int(body))
        if suf in "sS" and re.fullmatch(r"[-+]?\d+", body):
            return ("s", int(body))
        if suf in "lL" and re.fullmatch(r"[-+]?\d+", body):
            return ("l", int(body))
        if suf in "fF" and _NUM.fullmatch(body):
            return ("f", float(body))
        if suf in "dD" and _NUM.fullmatch(body):
            return ("d", float(body))
        if re.fullmatch(r"[-+]?\d+", tok):
            return ("i", int(tok))
        if _NUM.fullmatch(tok):
            return ("d", float(tok))
        return ("S", tok)


def parse_snbt(s):
    return _P(s).value()


def flatten(tag, path="", out=None):
    out = {} if out is None else out
    kind, v = tag
    if kind == "C":
        for k, t in v.items():
            flatten(t, f"{path}.{k}" if path else k, out)
    elif kind in ("T", "B", "I", "L"):
        out[f"{path}#len"] = f"i:{len(v)}"
        for i, t in enumerate(v):
            flatten(t, f"{path}[{i}]", out)
    elif kind == "f":
        out[path] = "f:%08x" % struct.unpack(">I", struct.pack(">f", v))[0]
    elif kind == "d":
        out[path] = "d:%016x" % struct.unpack(">Q", struct.pack(">d", v))[0]
    elif kind == "S":
        out[path] = "S:" + v
    else:
        out[path] = f"{kind}:{v}"
    return out


def hyphen(h):
    return f"{h[:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:]}"


def vanilla_uuid_hex(flat):
    ints = [int(flat[f"UUID[{i}]"][2:]) & 0xffffffff for i in range(4)]
    return "".join(f"{i:08x}" for i in ints)


# ---------------------------------------------------------------- script generation
def full_script(scenarios, ticks, warmup=20):
    """-> (pumpkin script lines, vanilla plan). Plan = list of ops (op, arg)."""
    ops = []
    ops.append(("tick", warmup))
    ops.append(("ids", os.environ.get("ETRACE_FIRST_ID", "1")))
    ops.append(("cmd", "time set 6000"))
    ops.append(("cmd", "weather clear 1000000"))
    for c in scenarios:
        ops.append(("chunk", f"{c.idx} 0"))
        ops.append(("cmd", f"forceload add {c.idx * 16} 0 {c.idx * 16 + 15} 15"))
    ops.append(("tick", 2))
    for c in scenarios:
        ops.append(("cmd", f"fill {c.ox - 2} {Y0 - 1} 0 {c.ox + 13} {Y0 + 12} 12 air"))
        ops.append(("cmd", f"fill {c.ox - 2} {Y0 - 1} 0 {c.ox + 13} {Y0 - 1} 12 stone"))
    for c in scenarios:
        for cmd in c.cmds:
            ops.append(("cmd", cmd))
    ops.append(("dump", 0))
    for t in range(1, ticks + 1):
        for c in scenarios:
            for cmd in c.events.get(t, []):
                ops.append(("cmd", cmd))
        ops.append(("tick", 1))
        ops.append(("dump", t))
    return ops


def pumpkin_script(ops):
    out = []
    for op, a in ops:
        out.append(f"{op} {a}")
    return out


# ---------------------------------------------------------------- vanilla run
ENT_LINE = "has the following entity data: "


IDPROBE_UUID = (0x7fff, 0x1)
IDPROBE_HEX = "".join(f"{i:08x}" for i in (0x7fff, 0x1, 0, 0))
IDPROBE_TICKS = 10


def idprobe_ops(first):
    """Pumpkin side of the entity-id probe: four resting items whose ids are first..first+3 (mod 4 phases)."""
    ops = [("chunk", "-1 0"), ("cmd", "forceload add -16 0 -1 15"), ("tick", 2), ("cmd", f"fill -15 {Y0 - 1} 7 -3 {Y0 + 6} 9 air"), ("cmd", f"fill -15 {Y0 - 1} 7 -3 {Y0 - 1} 9 stone")]
    for k in range(4):
        ops.append(("ids", str(first + k)))
        ops.append(("cmd", f"summon item {-14 + 3 * k} {Y0} 8 {{UUID:[I;{0x7ffe},{k},0,0],Item:{{id:\"minecraft:stick\",count:1}},PickupDelay:32767s}}"))
    ops.append(("dump", 0))
    for t in range(1, IDPROBE_TICKS + 1):
        ops.append(("tick", 1))
        ops.append(("dump", t))
    return ops


def calibrate_first_id(lab, vroot, probe, tag):
    """Vanilla's entity counter is not 1 at the first summon (chunk generation spawns mobs). Detect the phase
    `(summoned id) mod 4` from how a resting item's Motion y evolves, by comparing with Pumpkin probes of known ids.
    -> the id Pumpkin must give its first scenario entity (same residue as vanilla's)."""
    vsig = json.loads((vroot / "idprobe.json").read_text())
    pt, _ = pumpkin_trace(lab, vroot, idprobe_ops(100), tag + "-idp", probe)
    for k in range(4):
        u = "".join(f"{i & 0xffffffff:08x}" for i in (0x7ffe, k, 0, 0))
        sig = [pt[t][u]["Motion[1]"] for t in range(1, IDPROBE_TICKS + 1)]
        if sig == vsig:
            return 100 + ((k + 1) % 4)   # vanilla's probe had id = 100 + k (mod 4); the next entity follows it
    return None


def vanilla_trace(root, ops, uuids, fresh, log=None):
    """-> {tick: {uuid32hex: flat dict}}. Cached as JSON next to the world."""
    cache = root / "trace.json"
    if cache.exists() and not fresh:
        d = json.loads(cache.read_text())
        return {int(t): v for t, v in d.items()}
    shutil.rmtree(root, ignore_errors=True)
    srv = vanilla_world.Server(root, SEED, extra_props={"pause-when-empty-seconds": "-1"})
    trace = {}
    try:
        srv.wait_for("Done (", 300)
        chunks = sorted({int(a.split()[0]) for op, a in ops if op == "chunk"} | {0})   # 0 also covers the id probe at x<0
        for idx in chunks:
            srv.cmd(f"forceload add {idx * 16 - 16} -16 {idx * 16 + 31} 31")
            srv.wait_for("force loaded", 120)
        srv.cmd("tick freeze")
        time.sleep(1)

        def gametime():
            srv.cmd("time query gametime")
            return int(srv.wait_for("game time is", 30).split("game time is")[1].split()[0])

        for _ in range(int(os.environ.get("ETRACE_SETTLE", "12"))):
            srv.cmd("tick step 1")
            gametime()
            time.sleep(0.1)
        probe_sig = []
        for _ in range(3):
            srv.cmd("tick step 1")
            gametime()
        srv.cmd(f"fill -9 {Y0 - 1} 7 -7 {Y0 + 6} 9 air")
        srv.cmd(f"setblock -8 {Y0 - 1} 8 stone")
        gametime()
        srv.cmd(f"summon item -8 {Y0} 8 {{UUID:[I;{IDPROBE_UUID[0]},{IDPROBE_UUID[1]},0,0],Item:{{id:\"minecraft:stick\",count:1}},PickupDelay:32767s}}")
        gametime()
        for _ in range(IDPROBE_TICKS):
            start = gametime()
            srv.cmd("tick step 1")
            while gametime() < start + 1:
                time.sleep(0.01)
            srv.cmd(f"data get entity {hyphen(IDPROBE_HEX)}")
            while True:
                line = srv.q.get(timeout=60)
                if ENT_LINE in line:
                    flat = flatten(parse_snbt(line.split(ENT_LINE, 1)[1].strip()))
                    probe_sig.append(flat["Motion[1]"])
                    break
        srv.cmd(f"kill {hyphen(IDPROBE_HEX)}")
        gametime()
        (root / "idprobe.json").write_text(json.dumps(probe_sig))
        for op, a in ops:
            if op == "cmd":
                srv.cmd(a)
                gametime()          # execute strictly before the next step
            elif op == "tick":
                start = gametime()
                srv.cmd(f"tick step {a}")
                end = time.time() + 120
                while time.time() < end and gametime() < start + a:
                    time.sleep(0.01)
            elif op == "dump":
                for h in uuids:
                    srv.cmd(f"data get entity {hyphen(h)}")
                got = {}
                for h in uuids:
                    # one reply per command, in order
                    while True:
                        line = srv.q.get(timeout=60)
                        if ENT_LINE in line:
                            snbt = line.split(ENT_LINE, 1)[1].strip()
                            flat = flatten(parse_snbt(snbt))
                            got[vanilla_uuid_hex(flat)] = flat
                            break
                        if "No entity was found" in line:
                            break
                trace[int(a)] = got
            elif op in ("chunk", "ids"):
                pass
    finally:
        srv.stop()
    cache.write_text(json.dumps(trace))
    return trace


# ---------------------------------------------------------------- pumpkin run
def pumpkin_trace(lab, vroot, ops, tag, probe):
    root = lab.LOCAL / "worlds" / f"pumpkin-etrace{tag}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vroot / "world" / "level.dat", root / "level.dat")
    shutil.copytree(vroot / "world" / "data", root / "data")
    sp = lab.LOCAL / "corpus" / f"etrace_script{tag}.txt"
    sp.parent.mkdir(parents=True, exist_ok=True)
    sp.write_text("\n".join(pumpkin_script(ops)) + "\n")
    r = subprocess.run([str(probe), "etrace", str(root), str(sp)], capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(f"pumpkin etrace failed ({tag}):\n{r.stderr[-3000:]}")
    trace = collections.defaultdict(lambda: collections.defaultdict(dict))
    for line in r.stdout.splitlines():
        if not line.startswith("F\t"):
            continue
        _, t, u, p, v = line.split("\t", 4)
        trace[int(t)][u][p] = v
    return trace, r.stderr


# ---------------------------------------------------------------- comparison
_SCHEMA = collections.Counter()


def compare(scenarios, vt, pt, ignore=()):
    """-> list of (scenario, label, uuid, first_tick, [(field, vanilla, pumpkin)...]) for diverging entities; plus count."""
    bad, total = [], 0
    schema = _SCHEMA
    for c in scenarios:
        for label, u in c.uuids:
            total += 1
            a0, b0 = vt.get(0, {}).get(u), pt.get(0, {}).get(u)
            if a0 is not None and b0 is not None:
                for k in set(a0) ^ set(b0):
                    schema[(label, "vanilla-only" if k in a0 else "pumpkin-only", re.sub(r"\[\d+\]", "[]", k))] += 1
            for t in sorted(vt):
                a = vt[t].get(u)
                b = pt.get(t, {}).get(u)
                if a is None and b is None:
                    continue
                if a is None or b is None:
                    bad.append((c.name, label, u, t, [("<presence>", "present" if a else "absent", "present" if b else "absent")]))
                    break
                strict = os.environ.get("ETRACE_STRICT") == "1"
                diffs = [(k, a.get(k), b.get(k)) for k in sorted(set(a) | set(b))
                         if a.get(k) != b.get(k) and (strict or (k in a and k in b)) and not any(k == i or k.startswith(i + ".") for i in ignore)]
                if diffs:
                    bad.append((c.name, label, u, t, diffs))
                    break
    return bad, total


def fmt(v):
    if v is None:
        return "<missing>"
    if v.startswith("d:"):
        return f"{v} ({struct.unpack('>d', bytes.fromhex(v[2:]))[0]!r})"
    if v.startswith("f:"):
        return f"{v} ({struct.unpack('>f', bytes.fromhex(v[2:]))[0]!r})"
    return v


# ---------------------------------------------------------------- corpus runner
_STATE = {}


def _job(si):
    import importlib
    lab = importlib.import_module("lab")
    scen, ticks, fresh, probe, ignore = _STATE["args"]
    mine = scen[si]
    time.sleep(si * 4)
    key = lab.sha(lab.jar_id(), json.dumps([(c.name, c.cmds, sorted(c.events.items())) for c in mine]), ticks, 'idprobe2')[:16]
    vroot = lab.LOCAL / "worlds" / f"vanilla-etrace-{key}"
    ops = full_script(mine, ticks)
    uuids = [u for c in mine for _, u in c.uuids]
    vt = vanilla_trace(vroot, ops, uuids, fresh)
    (vroot / "world").mkdir(exist_ok=True)
    if "ETRACE_FIRST_ID" not in os.environ:
        fid = calibrate_first_id(lab, vroot, probe, f"-s{si}")
        if fid is None:
            raise RuntimeError("entity id probe: vanilla signature matches no Pumpkin phase")
        ops = [("ids", str(fid)) if o == "ids" else (o, a) for o, a in ops]
        vt = vt
    pt, perr = pumpkin_trace(lab, vroot, ops, f"-s{si}", probe)
    _SCHEMA.clear()
    r = compare(mine, vt, pt, ignore)
    return r, perr, dict(_SCHEMA)


def run_corpus(lab, scenarios_fn, ticks, fresh=False, show=8, ignore=(), label="entity_trace"):
    import concurrent.futures as cf
    import multiprocessing as mp
    only = os.environ.get("ETRACE_ONLY")
    scen = []
    for name, build in scenarios_fn():
        if only and only not in name:
            continue
        c = Ctx(len(scen), name)
        build(c)
        scen.append(c)
    count = max(1, min(int(os.environ.get("ETRACE_SHARDS", "2")), len(scen)))
    shards = [scen[i::count] for i in range(count)]
    _STATE["args"] = (shards, ticks, fresh, lab.probe_binary(), ignore)
    t0 = time.time()
    with cf.ProcessPoolExecutor(max_workers=count, mp_context=mp.get_context("fork")) as pool:
        results = list(pool.map(_job, range(count)))
    bad, total, errs = [], 0, []
    schema = collections.Counter()
    for (b, n), perr, sc in results:
        schema.update(sc)
        bad += b
        total += n
        if perr.strip():
            errs.append(perr.strip())
    shown = collections.Counter()
    for name, lbl, u, t, diffs in bad:
        shown[name] += 1
        if shown[name] <= int(os.environ.get("ETRACE_PER", "2")):
            print(f"  {name}/{lbl}: first divergence at tick {t}, {len(diffs)} field(s)")
            for k, a, b in diffs[:show]:
                print(f"      {k}: vanilla={fmt(a)} pumpkin={fmt(b)}")
    if os.environ.get("ETRACE_SCHEMA"):
        print("  schema differences at tick 0 (entity, side, field):")
        for (lbl, side, k), n in sorted(schema.items()):
            if k.split(".")[0] not in ignore:
                print(f"    {lbl}: {side} {k}")
    if errs:
        print("  pumpkin stderr (first lines):\n" + "\n".join("    " + l for l in errs[0].splitlines()[:6]))
    print(f"  diverging by scenario: {dict(shown)}")
    print(f"  ({len(scen)} scenarios, {total} entities, {ticks} ticks, {count} shards, {time.time() - t0:.0f}s)")
    return {"cases": total, "mismatches": len(bad)}
