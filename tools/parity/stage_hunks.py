#!/usr/bin/env python3
"""stage_hunks.py FILE PATTERN...: stage only the diff hunks of FILE whose text contains one of PATTERNs (other agents' hunks stay unstaged)."""
import subprocess, sys, re
f, pats = sys.argv[1], sys.argv[2:]
d = subprocess.run(["git", "diff", "-U0", f], capture_output=True, text=True).stdout
parts = re.split(r'(?m)^(?=@@ )', d)
head, hunks = parts[0], parts[1:]
sel = [h for h in hunks if any(p in h for p in pats)]
if not sel:
    sys.exit("no hunk matches")
subprocess.run(["git", "apply", "--cached", "--unidiff-zero", "-"], input=head + "".join(sel), text=True, check=True)
print(f"staged {len(sel)}/{len(hunks)} hunks of {f}")
