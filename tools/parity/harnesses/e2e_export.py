"""World export harness (E2EX-06, export direction): the mirror of `e2e_import`. The real `pumpkin` binary generates a world
(seed 12345, force-loaded 9x9 chunks around the origin, `[world.chunk] type = "anvil"`), saves and stops; the unmodified vanilla
26.3 dedicated server then boots on a copy of that world directory.

Checks (counted as cases; a mismatch is a failed expectation):
  (a) load       vanilla boots on the Pumpkin world and force-loads the area: no ERROR / WARN lines about reading, corrupt or
                 unreadable chunks, region files or level.dat in the vanilla log (1 case).
  (b) probes     ~45 block positions sampled from the Pumpkin region files (surface, deep, control probes that must fail) are asked
                 of vanilla with `execute if block`: True for the sampled state, False for the controls (one case each; a command
                 error counts as a mismatch).
  (c) no rewrite after `save-all flush` + `stop`, the block states of the loaded full chunks in vanilla's region files equal the
                 Pumpkin region files they came from (vanilla must not regenerate or alter them; one case per chunk).
Not covered (open in E2EX-06): N hours of simulation compared on both servers, entities/block entities after the move.

Run: python3 tools/parity/parity.py e2e_export      Env: PUMPKIN_BIN, PARITY_XMX, E2E_EXPORT_KEEP=1 (keep scratch dirs).
Scratch: .local/parity/worlds/export-pump, export-van; result .local/parity/e2e_export/last.json
"""
import json
import os
import re
import shutil
import sys
import time
from pathlib import Path

PARITY = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PARITY))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import e2e_import as ei  # noqa: E402

NAME = "e2e_export"
AREA = "world export: a world generated and saved by Pumpkin (anvil) loaded by the vanilla 26.3 server, block probes, no rewrite"

R = 4                                         # chunks around the origin (9x9)
RECT = [(-R * 16, -R * 16, R * 16 + 15, R * 16 + 15)]
BAD_VANILLA = re.compile(r"corrupt|Failed to (?:read|load|save)|Couldn't (?:read|load)|Exception|\bERROR\b|Unable to read|Could not (?:read|load)", re.I)


def run(lab, fresh=False, show=8):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    anvil = ei._anvil()
    try:
        anvil.set_defaults(lab.run_oracle("BlockDefaults", lab.LOCAL / "empty.txt").splitlines())
    except SystemExit:
        pass
    out = lab.LOCAL / "e2e_export"
    out.mkdir(parents=True, exist_ok=True)
    wroot = lab.LOCAL / "worlds"
    cases = mism = 0
    t0 = time.time()
    report = {}

    # ---- Pumpkin generates and saves
    pump_dir = wroot / "export-pump"
    ps = ei.launch_pumpkin(perf, lab, pump_dir, anvil_chunks=True)
    try:
        ps.ready(timeout=240)
        report["pumpkin_forceload"] = ei.forceload(ps, RECT, 300)
        time.sleep(3)
        ei.drain(ps)
        ps.cmd("save-all")
        ei.wait_line(ps, r"[Ss]av", 120)
        time.sleep(3)
    finally:
        ps.stop()
    world = pump_dir / "world"
    ref_region = ei.region_dir(world)
    chunks = anvil.read_dimension_chunks(ref_region)
    cand = [c for c in sorted(chunks) if ei.is_full(chunks[c]) and abs(c[0]) <= ei.SAMPLE_CHUNKS and abs(c[1]) <= ei.SAMPLE_CHUNKS]
    report["pumpkin_chunks"], report["full_candidates"] = len(chunks), len(cand)
    print(f"[e2e_export] Pumpkin world ready in {time.time() - t0:.0f}s: {len(chunks)} chunks saved, {len(cand)} full candidates")
    if len(cand) < 20:
        print(f"[e2e_export] FAILURE: only {len(cand)} full Pumpkin chunks in the sampled area")
        return {"cases": 1, "mismatches": 1}
    samples = ei.pick_samples(anvil, chunks, cand)

    # ---- vanilla boots on a copy
    van_dir = wroot / "export-van"
    shutil.rmtree(van_dir, ignore_errors=True)
    van_dir.mkdir(parents=True)
    shutil.copytree(world, van_dir / "world", ignore=shutil.ignore_patterns("session.lock"))
    vs = ei.vanilla(lab, van_dir)
    answers = []
    try:
        report["vanilla_forceload"] = ei.forceload(vs, RECT, 300)
        answers = [ei.probe(vs, x, y, z, st) for _, x, y, z, st in samples]
        ei.drain(vs)
        vs.cmd("save-all flush")
        ei.wait_line(vs, r"Saved the game|Saved the world", 180)
        time.sleep(2)
    finally:
        vs.stop()
    bad_lines = [ei.ANSI.sub("", l).strip() for l in vs.log if BAD_VANILLA.search(ei.ANSI.sub("", l))]
    report["vanilla_bad_log_lines"] = bad_lines[:40]

    cases += 1
    a_ok = report["vanilla_forceload"] and not bad_lines
    print(f"[e2e_export] (a) load: vanilla force-loaded the area: {report['vanilla_forceload']}; {len(bad_lines)} read/corrupt/ERROR log lines: "
          f"{'ok' if a_ok else 'MISMATCH'}")
    for l in bad_lines[:show]:
        print(f"    vanilla log: {l[:240]}")
    mism += 0 if a_ok else 1

    same = diff = 0
    rows = []
    for (kind, x, y, z, st), a in zip(samples, answers):
        cases += 1
        if a == (kind != "control"):
            same += 1
        else:
            diff += 1
            mism += 1
            rows.append(f"DIFF {kind} {x} {y} {z} {st}: vanilla answered {a}")
    print(f"[e2e_export] (b) block probes on vanilla: {len(samples)}: {same} as expected, {diff} DIFF")
    for r in rows[:show]:
        print(f"    {r[:260]}")
    report["probe_rows"] = rows

    n, bad, detail = ei.compare_regions(anvil, ref_region, ei.region_dir(van_dir / "world"), cand, dynamic_ok=True)  # vanilla random-ticks kelp, vines and cave vines (and flows fluids) while it holds the world
    cases += n
    mism += bad
    print(f"[e2e_export] (c) vanilla region files after save vs the Pumpkin originals: {n} chunks, {bad} changed/missing")
    for d in detail[:show]:
        print(f"    {d[:700]}".replace("Pumpkin region", "vanilla region"))
    report["region_diffs"] = detail
    report["time_s"] = int(time.time() - t0)
    (out / "last.json").write_text(json.dumps(report, indent=1, default=str))
    if not os.environ.get("E2E_EXPORT_KEEP"):
        shutil.rmtree(van_dir, ignore_errors=True)
    return {"cases": cases, "mismatches": mism}
