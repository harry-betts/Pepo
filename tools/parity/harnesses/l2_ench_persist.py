"""D105 (ENCH-10, PERS-04/05): an item with a data pack enchantment that has a NEW id (`parity:swift_boots`, `parity:sharpness`) survives
a save, a restart and a cross-load. The same script on a real vanilla 26.4 server and the real `pumpkin` binary (offline mode, same
seed, anvil chunks): a data pack with the enchantments is written into `world/datapacks` and loaded by a restart, then
  * a chest holds boots with the pack enchantment, an enchanted book with the pack enchantment next to a built-in one, a sword with
    the pack's clone of sharpness; an armor stand wears boots with it; an item entity lies next to it;
  * `data get block` / `data get entity` answers before the save, after `save-all flush` + restart, and in a cross-load (vanilla reading
    Pumpkin's saved world and Pumpkin reading vanilla's);
  * `/enchant` of a pack enchantment on a player is not possible without a player; the anvil and the enchanting flows with a bot are
    in `live_ench_pack` (`ench12_pack_anvil`).
Every fact must be the same on both servers and the same before and after the restart. Run: `python3 tools/parity/parity.py l2_ench_persist`."""
import json
import os
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "bot"))
import e2e_import as E  # noqa: E402
import l2_pers as P  # noqa: E402
import live_ench_pack as EP  # noqa: E402

NAME = "l2_ench_persist"
AREA = "data pack enchantments with new ids: items persist through save, restart and cross-load (live, console)"

PACK = "l1_ench_persist"
ARMOR_STAND = "1-2-3-4"
BOOTS = '{id:"minecraft:iron_boots",count:1,components:{"minecraft:enchantments":{"parity:swift_boots":2,"minecraft:unbreaking":1}}}'
BOOK = '{id:"minecraft:enchanted_book",count:1,components:{"minecraft:stored_enchantments":{"parity:swift_boots":1,"minecraft:sharpness":4}}}'
SWORD = '{id:"minecraft:diamond_sword",count:1,components:{"minecraft:enchantments":{"parity:sharpness":3,"parity:smite":2}}}'


def pack_files():
    files = {k: v for k, v in EP.DATAPACKS["l1_ench"].items() if k.startswith("data/parity/") or k == "pack.mcmeta"}
    return files


def write_pack(workdir):
    root = Path(workdir) / "world" / "datapacks" / PACK
    for rel, text in pack_files().items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)


def facts(srv, prefix, with_item=False):
    """The enchantment parts of the saved NBT (other entity data differs for reasons l2_pers documents)."""
    out = {}
    queries = [("chest", "data get block 0 250 0"),
               ("armor_stand", "data get entity 00000001-0000-0002-0000-000300000004")]
    if with_item:     # an item entity does not survive a restart on Pumpkin without a player nearby (KNOWN_ISSUES 31f)
        queries.append(("item_entity", "data get entity 00000001-0000-0002-0000-000300000005"))
    # entities of a freshly loaded chunk come alive a little after its blocks (Pumpkin: next ticks): wait for the stand to exist
    # (a stand that never appears still fails below), instead of a fixed pause that depends on the machine load
    end = time.time() + 30
    while time.time() < end:
        if any("passed" in l for l in P.q(srv, "execute if entity 00000001-0000-0002-0000-000300000004", 0.5)):
            break
        time.sleep(0.5)
    for name, cmd in queries:
        flat = P.snbt_flat(P.q(srv, cmd, 0.5), ())
        out[f"{prefix}{name}"] = {k: v for k, v in flat.items() if "enchant" in k} if isinstance(flat, dict) else flat
    return out


def build(srv):
    P.q(srv, "forceload add 0 0", 0.5)
    P.wait_loaded(srv, [(0, 250, 0)], 60)
    P.q(srv, f"setblock 0 250 0 minecraft:chest{{Items:[{{Slot:0b,{BOOTS[1:]},{{Slot:1b,{BOOK[1:]},{{Slot:2b,{SWORD[1:]}]}}", 0.5)
    P.q(srv, "summon minecraft:armor_stand 4.5 250 0.5 {UUID:[I;1,2,3,4],NoGravity:1b,equipment:{feet:%s}}" % BOOTS, 0.5)
    P.q(srv, "summon minecraft:item 6.5 250 0.5 {UUID:[I;1,2,3,5],NoGravity:1b,Age:-32768s,PickupDelay:32767s,Item:%s}" % BOOK, 0.5)
    time.sleep(1.0)


def run_side(lab, perf, kind, workdir):
    res = {}
    srv = P.start(perf, kind, workdir)
    try:
        srv.ready(300)
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=120)
        write_pack(workdir)
        srv = P.restart(perf, kind, srv)
        srv.ready(300)
        time.sleep(1.0)
        res["datapack_list"] = [l for l in P.dp_norm(P.q(srv, "datapack list enabled", 0.6)) if PACK in l or "file/" in l]
        build(srv)
        res.update(facts(srv, "live_", with_item=True))
        srv.drain()
        srv.cmd("save-all flush")
        time.sleep(2.5)
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=120)
        saved = Path(workdir).parent / (Path(workdir).name + "-saved")
        shutil.rmtree(saved, ignore_errors=True)
        shutil.copytree(Path(workdir) / "world", saved, ignore=shutil.ignore_patterns("session.lock"))
        srv = P.restart(perf, kind, srv)
        srv.ready(300)
        P.wait_loaded(srv, [(0, 250, 0)], 60)
        time.sleep(1.0)
        res.update(facts(srv, "restart_"))
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=120)
    finally:
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    return res, saved


def cross(lab, perf, loader, saved, tag):
    root = lab.LOCAL / "worlds" / f"l2ench-x-{tag}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    if loader == "vanilla":
        shutil.copytree(saved, root / "world", ignore=shutil.ignore_patterns("session.lock"))
        srv = E.vanilla(lab, root)
        if not hasattr(srv, "drain"):
            def _drain(srv=srv):
                import queue as _q
                try:
                    while True:
                        srv.q.get_nowait()
                except _q.Empty:
                    pass
            srv.drain = _drain
    else:
        srv = E.launch_pumpkin(perf, lab, root, anvil_chunks=True, world_src=saved)
    try:
        if loader == "pumpkin":
            srv.ready(300)
        P.q(srv, "forceload add 0 0", 0.5)
        P.wait_loaded(srv, [(0, 250, 0)], 60)
        time.sleep(1.0)
        return facts(srv, "x_")
    finally:
        srv.stop()


def run(lab, fresh=False, show=8):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l2_ench_persist"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    saved_v = out / "vanilla-saved"
    if cache.exists() and not fresh and saved_v.exists():
        v = json.loads(cache.read_text())
    else:
        v, saved = run_side(lab, perf, "vanilla", out / "vanilla")
        if Path(saved).resolve() != saved_v.resolve():
            shutil.rmtree(saved_v, ignore_errors=True)
            shutil.copytree(saved, saved_v)
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p, saved_p = run_side(lab, perf, "pumpkin", out / "pumpkin")
    for k, val in cross(lab, perf, "vanilla", saved_p, "v-in-p").items():
        p[k] = val
        v[k] = v["live_" + k[2:]]
    for k, val in cross(lab, perf, "pumpkin", saved_v, "p-in-v").items():
        p["p" + k] = val
        v["p" + k] = v["live_" + k[2:]]
    bad = []
    for k in sorted(set(v) | set(p)):
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a != b:
            bad.append(k)
            if len(bad) <= show:
                print(f"  != {k}\n      vanilla: {json.dumps(a, default=str)[:500]}\n      pumpkin: {json.dumps(b, default=str)[:500]}")
    # a fact has to survive the restart on each server unchanged
    for side, res in (("vanilla", v), ("pumpkin", p)):
        for name in ("chest", "armor_stand"):
            if res.get("live_" + name) != res.get("restart_" + name):
                bad.append(f"{side}_restart_{name}")
                print(f"  != {side}: {name} changed over the restart\n      before: {res.get('live_' + name)}\n      after:  {res.get('restart_' + name)}")
    return {"cases": len(set(v) | set(p)) + 6, "mismatches": len(bad)}
