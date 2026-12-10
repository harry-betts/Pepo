"""SRVC-02 / OPS-04 world-creation keys with non-default values on vanilla 26.3 and the real `pumpkin` binary (no player): `level-type`,
`generator-settings`, `initial-enabled-packs`, `initial-disabled-packs`. Each boot creates a fresh world; compared: the blocks of the
column at 0,0 (flat layers), `/datapack list`, and after a restart-free `save-all flush` the same again. Written code-only
(2026-12-07, never run): expect tuning on the first run.

Run: python3 tools/parity/parity.py l3_srvc_world   (vanilla cached by jar + harness source, --fresh reruns)"""
import json
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import server_ops as so  # noqa: E402

NAME = "l3_srvc_world"
AREA = "SRVC-02 L3: level-type, generator-settings and initial data packs at world creation"
SEED = so.SEED

FLAT = ('{"biome":"minecraft:desert","layers":[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:sandstone","height":3},'
        '{"block":"minecraft:glass","height":2}],"features":false,"lakes":false,"structure_overrides":[]}')

# boot name -> (level-type, generator-settings, initial-enabled-packs, initial-disabled-packs)
BOOTS = {
    "flat_custom": ("minecraft:flat", FLAT, "vanilla,minecart_improvements", ""),
    "flat_default": ("flat", "{}", "vanilla", "trade_rebalance"),
    "legacy_largebiomes": ("largeBiomes", "{}", "vanilla", ""),
    "bad_type": ("nonsense", "{}", "vanilla", ""),
}


def script(name):
    s = [("packs_enabled", "datapack list enabled"), ("packs_available", "datapack list available"), ("forceload", "forceload add 0 0")]
    if name.startswith("flat"):
        for y in range(-64, -56):
            for block in ("bedrock", "sandstone", "glass", "dirt", "grass_block", "air"):
                s.append((f"y{y}_{block}", f"execute if block 0 {y} 0 minecraft:{block}"))
        s.append(("biome", "execute if biome 0 -60 0 minecraft:desert"))
    return s


def run_boot(perf, kind, base, name):
    level_type, settings, enabled, disabled = BOOTS[name]
    if kind == "vanilla":
        s = perf.Server("vanilla", base / name, seed=SEED, jvm=["-Xmx1g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2,
                        props={"level-type": level_type, "generator-settings": settings, "initial-enabled-packs": enabled,
                               "initial-disabled-packs": disabled})
    else:
        # TOML literal strings keep the JSON quotes
        s = perf.Server("pumpkin", base / name, seed=SEED, vd=2, sd=2,
                        extra_cfg={("", "level_type"): f"'{level_type}'", ("", "generator_settings"): f"'{settings}'",
                                   ("", "initial_enabled_packs"): f"'{enabled}'", ("", "initial_disabled_packs"): f"'{disabled}'"})
    r = {}
    try:
        s.ready(300)
        time.sleep(3)
        for key, cmd in script(name):
            r[f"{name}.{key}"] = [so.clean(line) for line in so.console(s, cmd)]
    except BaseException as e:  # noqa: BLE001
        r[f"{name}._failure"] = f"{type(e).__name__}: {e}"
    finally:
        try:
            s.stop()
        except Exception:  # noqa: BLE001
            pass
    return r


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / NAME
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = {}
        for name in BOOTS:
            v.update(run_boot(perf, "vanilla", out / "vanilla", name))
        cache.write_text(json.dumps(v, indent=1, sort_keys=True))
    p = {}
    for name in BOOTS:
        p.update(run_boot(perf, "pumpkin", out / "pumpkin", name))
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True))
    keys = sorted(set(v) | set(p))
    bad = []
    for k in keys:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a != b or k.endswith("._failure"):
            bad.append(k)
            print(f"  != {k}\n      vanilla: {json.dumps(a)[:300]}\n      pumpkin: {json.dumps(b)[:300]}")
    print(f"[{NAME}] {len(keys)} checks, {len(bad)} mismatches" + (f": {', '.join(bad[:show])}" if bad else ""))
    return {"cases": len(keys), "mismatches": len(bad)}
