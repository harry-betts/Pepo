"""L3 evidence for configuration keys with non-default values (SRVC-01, SRVC-02 `region-file-compression`): `max-world-size` and `hardcore` on vanilla 26.3 and the real `pumpkin`
binary (offline mode, same seed, no player), same console script.

  max-world-size=1000 (vanilla only; vanilla's `/worldborder` limits are the fixed 5.9999968E7 / 2.9999984E7, so both servers accept
      `worldborder set 2001` and `worldborder center 1001 0`, which is what is compared)
  hardcore=true / `hardcore = true`: `difficulty` (hard), `difficulty easy` (refused or kept), `difficulty` again, `defaultgamemode`,
      the `Hardcore` flag the world saves (`level.dat`, after `save-all flush`)

Run: python3 tools/parity/parity.py l3_srvc_props   (vanilla cached by jar + harness source, --fresh reruns)"""
import gzip
import json
import os
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import server_ops as so  # noqa: E402

NAME = "l3_srvc_props"
AREA = "SRVC-01 L3: max-world-size and hardcore set to non-default values (console feedback, saved level data)"
SEED = so.SEED
SCRIPT = [("wb_set_big", "worldborder set 2001"), ("wb_get", "worldborder get"),
          ("wb_center_far", "worldborder center 1001 0"), ("wb_get2", "worldborder get"), ("diff_get", "difficulty"), ("diff_easy", "difficulty easy"), ("diff_get2", "difficulty"),
          ("diff_peaceful", "difficulty peaceful"), ("dgm", "defaultgamemode")]


def _patch_pumpkin(perf):
    orig = perf.Server._patch_config

    def patch(self, seed, vd, sd, gamemode):
        orig(self, seed, vd, sd, gamemode)
        path = self.dir / "pumpkin.toml"
        text = path.read_text()
        text = re.sub(r"(?m)^hardcore = .*$", "hardcore = true", text)
        path.write_text(text)
    perf.Server._patch_config = patch
    return orig


def run_side(lab, perf, kind, base):
    r = {}
    if kind == "vanilla":
        s = perf.Server("vanilla", base / "w", seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2,
                        props={"max-world-size": "1000", "hardcore": "true"})
    else:
        orig = _patch_pumpkin(perf)
        try:
            s = perf.Server("pumpkin", base / "w", seed=SEED, vd=2, sd=2)
        finally:
            perf.Server._patch_config = orig
    try:
        s.ready(300)
        for name, cmd in SCRIPT:
            r[name] = [so.clean(l) for l in so.console(s, cmd)]
        s.cmd("save-all flush")
        time.sleep(3)
        lv = s.dir / "world" / "level.dat"
        try:
            import e2e_import as E  # noqa: F401
            from etrace_lib import anvil_mod  # noqa: F401
        except Exception:  # noqa: BLE001
            pass
        from l2_pers import anvil_mod as am
        anvil = am()
        root = anvil.parse_nbt(gzip.decompress(lv.read_bytes()))
        root = root.get("Data", root)
        r["saved_hardcore"] = anvil.canon(root["hardcore"]) if "hardcore" in root else anvil.canon(root.get("difficulty_settings", {}).get("hardcore", "<absent>")) if isinstance(root.get("difficulty_settings"), dict) else "<absent>"
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        try:
            s.stop()
        except Exception:  # noqa: BLE001
            pass
    return r


def region_compression(lab, perf, kind, base):
    """`region-file-compression=lz4` (vanilla) / anvil chunk storage with `algorithm = "LZ4"` (Pumpkin): the compression byte of chunk (0, 0)
    in the overworld's `dimensions/minecraft/overworld/region/r.0.0.mca` after `forceload add 0 0` (both servers load and generate it, with no player online and whatever
    spawn chunks the server keeps or not) and `save-all flush`, plus the same for deflate (vanilla default / Pumpkin ZLib) and none."""
    out = {}
    for name, vname, palgo in (("lz4", "lz4", '"LZ4"'), ("deflate", "deflate", '"ZLib"'), ("none", "none", '"None"')):
        if kind == "vanilla":
            s = perf.Server("vanilla", base / f"w_{name}", seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2,
                            props={"region-file-compression": vname})
        else:
            orig = perf.Server._patch_config

            def patch(self, seed, vd, sd, gamemode, orig=orig, palgo=palgo):
                orig(self, seed, vd, sd, gamemode)
                path = self.dir / "pumpkin.toml"
                text = path.read_text()
                text = re.sub(r'(?m)^type = .*$', 'type = "anvil"', text)
                text = re.sub(r'(?m)^algorithm = .*$', f'algorithm = {palgo}', text) if "algorithm" in text else text.replace("[world.chunk.compression]", f"[world.chunk.compression]\nalgorithm = {palgo}", 1)
                if "[world.chunk.compression]" not in text:
                    text += f"\n[world.chunk.compression]\nalgorithm = {palgo}\nlevel = 4\n"
                path.write_text(text)
            perf.Server._patch_config = patch
            try:
                s = perf.Server("pumpkin", base / f"w_{name}", seed=SEED, vd=2, sd=2)
            finally:
                perf.Server._patch_config = orig
        try:
            s.ready(300)
            time.sleep(2)
            s.cmd("forceload add 0 0")
            time.sleep(4)
            s.cmd("save-all flush")
            time.sleep(4)
            mca = s.dir / "world" / "dimensions" / "minecraft" / "overworld" / "region" / "r.0.0.mca"
            byte = "<no region file>"
            if mca.exists():
                data = mca.read_bytes()
                entry = int.from_bytes(data[0:4], "big") if len(data) >= 4 else 0
                byte = data[(entry >> 8) * 4096 + 4] if entry and len(data) > (entry >> 8) * 4096 + 4 else "<chunk 0,0 not stored>"
            out[f"region_compression_{name}"] = byte
        except BaseException as e:  # noqa: BLE001
            out[f"region_compression_{name}"] = f"<{type(e).__name__}: {e}>"
        finally:
            try:
                s.stop()
            except Exception:  # noqa: BLE001
                pass
    return out


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l3_srvc_props"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = run_side(lab, perf, "vanilla", out / "vanilla")
        v.update(region_compression(lab, perf, "vanilla", out / "vanilla_rc"))
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p = run_side(lab, perf, "pumpkin", out / "pumpkin")
    p.update(region_compression(lab, perf, "pumpkin", out / "pumpkin_rc"))
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    keys = sorted(k for k in set(v) | set(p) if not k.startswith("_"))
    bad = []
    for k in keys:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a != b:
            bad.append(k)
            print(f"  != {k}\n      vanilla: {json.dumps(a, default=str)[:300]}\n      pumpkin: {json.dumps(b, default=str)[:300]}")
        elif os.environ.get("L3SP_SHOW_ALL"):
            print(f"  == {k}: {json.dumps(a, default=str)[:200]}")
    if "_failure" in v or "_failure" in p:
        bad.append("_failure")
        print(f"  failure: vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
    print(f"[l3_srvc_props] {len(keys)} checks, {len(bad)} mismatches" + (f": {', '.join(bad)}" if bad else ""))
    return {"cases": len(keys), "mismatches": len(bad)}
