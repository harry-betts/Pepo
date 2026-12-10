"""SAVE-03 / WORLD-15 L3: forced chunks, entities and blocks in forced chunks of all three dimensions across a restart, and the files
under `world/data` (maps, idcounts, scoreboard, tickets ...), vanilla 26.3 dedicated server vs the real `pumpkin` binary (headless,
offline mode, same seed, one protocol bot to create maps).

Phase 1 (server running): `forceload add` in the overworld, the Nether and the End; blocks (`setblock`) and tagged NoAI entities in each
forced area; a bot joins, uses two empty maps (map ids 0 and 1, centred where the bot stands; maps get a name via /data), leaves;
per-dimension scoreboard / command storage entries; `save-all flush`; `stop`.
Dump: every file under `world/data` (recursively, gzip NBT parsed; map `colors` reduced to length: terrain differs, D3), names + normalised
content, compared per file.
Phase 2 (restart): `forceload query` per dimension, the blocks, the tagged entities (count, position, name) per dimension without a player
online, the scoreboard and storage values, `data get` of the map items is not needed (the map files are compared); then a second
`save-all flush`/stop and the same file dump (the maps and idcounts must be stable across the load/save round trip).

Run: python3 tools/parity/parity.py l3_world_data   (vanilla cached by jar + harness source, --fresh reruns).
Env: PUMPKIN_BIN, L3WD_SHOW_ALL=1 prints every check.
"""
import gzip
import json
import os
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
from client import Bot  # noqa: E402

NAME = "l3_world_data"
AREA = "SAVE-03 / WORLD-15 L3: forced chunks + entities + blocks across restart in three dimensions, maps / idcounts / data files"

DIMS = [("overworld", "minecraft:overworld", 100, 100, 100), ("nether", "minecraft:the_nether", 40, 40, 64), ("end", "minecraft:the_end", 60, 60, 70)]
D3_COLORS = "D3"


def _boot(perf, kind, workdir):
    if kind == "vanilla":
        s = perf.Server("vanilla", workdir, seed=so.SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2,
                        props={"spawn-protection": "0", "online-mode": "false", "enforce-secure-profile": "false"})
    else:
        s = perf.Server("pumpkin", workdir, seed=so.SEED, vd=2, sd=2)
    s.ready(300)
    return s


def q(s, cmd, settle=0.5):
    return " | ".join(so.console(s, cmd, settle))


def norm_nbt(v, key=""):
    if isinstance(v, dict):
        return {k: norm_nbt(x, k) for k, x in v.items()}
    if isinstance(v, (list, tuple)):
        if key == "colors":
            return f"<{len(v)} bytes>"
        return [norm_nbt(x, key) for x in v]
    if isinstance(v, (bytes, bytearray)):
        return f"<{len(v)} bytes>" if key == "colors" else list(v)
    return v


VOLATILE = ("rain_time", "thunder_time", "clear_weather_time")   # weather countdowns: start random, tick between the two stops


def dump_data(srv):
    anvil = so._anvil()
    root = srv.dir / "world" / "data"
    out = {}
    if not root.exists():
        return {"<no data dir>": True}
    for p in sorted(root.rglob("*")):
        if p.is_file():
            rel = str(p.relative_to(root))
            if p.suffix == ".dat":
                try:
                    d = anvil.parse_nbt(gzip.decompress(p.read_bytes()))
                    out[rel] = norm_nbt(d.get("data", d) if isinstance(d, dict) else d)
                    if rel.endswith("random_sequences.dat") and isinstance(out[rel], dict):
                        out[rel] = {"salt": out[rel].get("salt")}
                    if rel.endswith("scoreboard.dat") and isinstance(out[rel], dict):   # list order = hash order of each server (D130)
                        for lk in ("Objectives", "PlayerScores", "Teams"):
                            if isinstance(out[rel].get(lk), list):
                                out[rel][lk] = sorted(out[rel][lk], key=lambda e: json.dumps(e, sort_keys=True, default=str))
                    if rel.endswith("weather.dat") and isinstance(out[rel], dict):
                        out[rel] = {k: ("<timer>" if k in VOLATILE else x) for k, x in out[rel].items()}
                except Exception as e:  # noqa: BLE001
                    out[rel] = f"<unreadable {type(e).__name__}>"
            else:
                out[rel] = f"<{p.stat().st_size} bytes>" if p.suffix in (".mca",) else "<file>"
    return out


def run_side(lab, perf, kind, base):
    r = {}
    s = _boot(perf, kind, base / "w")
    bot = None
    try:
        for c in ("gamerule spawn_mobs false", "gamerule send_command_feedback false", "gamerule advance_time false", "time set 6000"):
            s.cmd(c)
        for name, dim, x, z, y in DIMS:
            pre = f"execute in {dim} run "
            s.cmd(pre + f"forceload add {x} {z} {x + 15} {z + 15}")
        time.sleep(4)
        for name, dim, x, z, y in DIMS:
            pre = f"execute in {dim} run "
            for _ in range(20):
                if "Test passed" in q(s, pre + f"execute if loaded {x + 3} {y} {z + 3}", 0.3):
                    break
                time.sleep(1)
            s.cmd(pre + f"fill {x} {y - 1} {z} {x + 15} {y - 1} {z + 15} minecraft:stone")
            s.cmd(pre + f"fill {x} {y} {z} {x + 15} {y + 4} {z + 15} minecraft:air")   # generated terrain differs between the servers (D3)
            s.cmd(pre + f"setblock {x + 3} {y} {z + 3} minecraft:gold_block")
            s.cmd(pre + f"setblock {x + 4} {y} {z + 3} minecraft:chest[facing=north]{{Items:[{{Slot:1b,id:\"minecraft:diamond\",count:5}}],CustomName:'\"chest_{name}\"'}}")
            s.cmd(pre + f"summon pig {x + 5}.5 {y} {z + 5}.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b,Tags:[\"fp\"],CustomName:'\"fp_{name}\"',Health:7f}}")
            s.cmd(pre + f"summon armor_stand {x + 7}.5 {y} {z + 5}.5 {{Tags:[\"fp\"],NoGravity:1b,CustomName:'\"as_{name}\"'}}")
            s.cmd(pre + f"scoreboard objectives add obj_{name} dummy")
            s.cmd(f"scoreboard players set #{name} obj_{name} {x}")
        s.cmd("data modify storage parity:wd v set value {a:1b,b:[1,2,3],c:\"text\"}")
        time.sleep(1.5)
        for name, dim, x, z, y in DIMS:
            box = f"x={x},y={y - 5},z={z},dx=15,dy=10,dz=15"
            r[f"sum_pig_persist_{name}"] = q(s, f"execute in {dim} run data get entity @e[type=pig,tag=fp,{box},limit=1] PersistenceRequired")
            r[f"sum_entity_count_{name}"] = q(s, f"execute in {dim} run execute if entity @e[tag=fp,{box}]")
        # maps: a bot stands at a fixed point in the overworld and uses two empty maps
        s.cmd("gamerule doMobSpawning false")
        bot = Bot("Mapper").connect("127.0.0.1", s.port, timeout=60)
        time.sleep(1.0)
        s.cmd("tp Mapper 300 100 300")
        time.sleep(2.5)
        for i in range(2):
            s.cmd("give Mapper minecraft:map 1")
            time.sleep(0.8)
            bot.hotbar(0)
            time.sleep(0.3)
            bot.use_item(0)
            time.sleep(1.5)
            s.cmd("clear Mapper minecraft:filled_map")
            s.cmd("tp Mapper %d 100 %d" % (300 + 200 * (i + 1), 300))
            time.sleep(2.0)
        for name, dim, x, z, y in DIMS:
            r[f"pre_entity_count_{name}"] = q(s, f"execute in {dim} run execute if entity @e[tag=fp,x={x},y={y - 5},z={z},dx=15,dy=10,dz=15]")
            r[f"pre_pig_{name}"] = q(s, f"execute in {dim} run data get entity @e[type=pig,tag=fp,x={x},y={y - 5},z={z},dx=15,dy=10,dz=15,limit=1] Pos")
        bot.close()
        bot = None
        time.sleep(1.5)
        s.drain()
        s.cmd("save-all flush")
        time.sleep(6)
        s.drain()
        s.cmd("stop")
        s.p.wait(timeout=120)
        r["files_after_first_stop"] = dump_data(s)
        s = so._restart(perf, kind, s)
        s.ready(300)
        time.sleep(2)
        for name, dim, x, z, y in DIMS:
            pre = f"execute in {dim} run "
            r[f"re_forceload_query_{name}"] = q(s, pre + "forceload query")
            r[f"re_forceload_chunk_{name}"] = q(s, pre + f"forceload query {x + 3} {z + 3}")
            for _ in range(15):
                if "Test passed" in q(s, pre + f"execute if loaded {x + 3} {y} {z + 3}", 0.3):
                    break
                time.sleep(1)
            r[f"re_block_gold_{name}"] = q(s, pre + f"execute if block {x + 3} {y} {z + 3} minecraft:gold_block")
            r[f"re_block_chest_{name}"] = q(s, pre + f"data get block {x + 4} {y} {z + 3} Items")
            r[f"re_entity_count_{name}"] = q(s, pre + f"execute if entity @e[tag=fp,x={x},y={y - 5},z={z},dx=15,dy=10,dz=15]")
            r[f"re_pig_pos_{name}"] = q(s, pre + f"data get entity @e[type=pig,tag=fp,x={x},y={y - 5},z={z},dx=15,dy=10,dz=15,limit=1] Pos")
            r[f"re_pig_health_{name}"] = q(s, pre + f"data get entity @e[type=pig,tag=fp,x={x},y={y - 5},z={z},dx=15,dy=10,dz=15,limit=1] Health")
            r[f"re_stand_name_{name}"] = q(s, pre + f"data get entity @e[type=armor_stand,tag=fp,x={x},y={y - 5},z={z},dx=15,dy=10,dz=15,limit=1] CustomName")
            r[f"re_score_{name}"] = q(s, f"scoreboard players get #{name} obj_{name}")
        r["re_storage"] = q(s, "data get storage parity:wd v")
        # the list order is the hash order of each server (D130): the bracketed names are sorted before the comparison
        ol = q(s, "scoreboard objectives list")
        r["re_objectives"] = re.sub(r"(: )(.*)$", lambda m: m.group(1) + ", ".join(sorted(m.group(2).split(", "))), ol)
        s.drain()
        s.cmd("save-all flush")
        time.sleep(6)
        s.cmd("stop")
        s.p.wait(timeout=120)
        r["files_after_second_stop"] = dump_data(s)
    finally:
        if bot:
            try:
                bot.close()
            except Exception:  # noqa: BLE001
                pass
        try:
            s.stop()
        except Exception:  # noqa: BLE001
            pass
    return r


# Differences understood and recorded (D ids of DEVIATIONS.md): the file layout of three small data files (D172).
D172 = ("D172: wandering_trader.dat is Pumpkin's own file, world_clocks.dat lacks the End clock, random_sequences.dat holds the "
        "sequences each server's loot / feature draws used (only `salt` is compared)")
DOCUMENTED = {f"files_after_{w}_stop:minecraft/{f}": D172 for w in ("first", "second")
              for f in ("wandering_trader.dat", "world_clocks.dat", "random_sequences.dat")}


def flat(r):
    out = {}
    for k, v in r.items():
        if k.startswith("files_after") and isinstance(v, dict):
            for f, c in v.items():
                out[f"{k}:{f}"] = c
        else:
            out[k] = v
    return out


def run(lab, fresh, show):
    import perf
    out = lab.LOCAL / "l3_world_data"
    out.mkdir(parents=True, exist_ok=True)
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(__file__).read_text(), Path(so.__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    import shutil
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        shutil.rmtree(out / "vanilla", ignore_errors=True)
        v = run_side(lab, perf, "vanilla", out / "vanilla")
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    shutil.rmtree(out / "pumpkin", ignore_errors=True)
    try:
        p = run_side(lab, perf, "pumpkin", out / "pumpkin")
    except BaseException as e:  # noqa: BLE001
        p = {"failure": f"{type(e).__name__}: {e}"}
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    v, p = flat(v), flat(p)
    keys = sorted(set(v) | set(p))
    bad, documented = [], []
    for k in keys:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a != b:
            (documented if k in DOCUMENTED else bad).append(k)
        if os.environ.get("L3WD_SHOW_ALL") or a != b:
            mark = "==" if a == b else ("~=" if k in DOCUMENTED else "!=")
            print(f"  {mark} {k}\n      vanilla: {json.dumps(a, default=str)[:700]}\n      pumpkin: {json.dumps(b, default=str)[:700]}")
    same = len(keys) - len(bad) - len(documented)
    print(f"[l3_world_data] {same}/{len(keys)} checks identical, {len(documented)} documented ({', '.join(documented)}), "
          f"{len(bad)} undocumented: {', '.join(bad)}")
    return {"cases": len(keys), "mismatches": len(bad)}
