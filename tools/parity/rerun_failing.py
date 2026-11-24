"""python3 tools/parity/rerun_failing.py PREFIX OUTPREFIX [extra harness ...]
Targeted round: read the previous queue's result files /tmp/PREFIX_<harness>.out, rerun each live harness with LIVE_ONLY set to
just its failing scenarios (plus the harnesses that are not scenario based, which are fast with the vanilla cache), and write
/tmp/OUTPREFIX_<harness>.out. Cuts a round from hours to minutes once the vanilla results are cached."""
import re, subprocess, sys, os, glob
prev, out = sys.argv[1], sys.argv[2]
extra = sys.argv[3:]
WHOLE = {"l2_stru", "l2_world", "l2_pers", "l2_perf", "l2_save", "l2_save_region", "l2_e2e", "l2_e2e_modes", "l2_conn", "e2e_smoke"}
for f in sorted(glob.glob(f".local/parity/queue/{prev}_*.out")):
    h = os.path.basename(f)[len(prev) + 1:-4]
    txt = open(f).read()
    fails = re.findall(r'^  (\w+): \d+ mismatch', txt, re.M)
    env = dict(os.environ, LIVE_LENIENT="1", LIVE_ALLOW_FLIGHT="1")
    if h in WHOLE:
        if not re.search(r'cases, [1-9]\d* mismatches', txt):
            continue
    elif not fails:
        continue
    else:
        env["LIVE_ONLY"] = ",".join(fails)
    r = subprocess.run(["systemd-run", "--user", "--scope", "-p", "MemoryMax=12G", "python3", "tools/parity/parity.py", "--show", "60", h],
                       env=env, capture_output=True, text=True, timeout=7200)
    open(f".local/parity/queue/{out}_{h}.out", "w").write(r.stdout + r.stderr)
    m = re.findall(r'\[%s\] \d+ cases, \d+ mismatches' % h, r.stdout)
    print(h, m[-1] if m else "no result", flush=True)
