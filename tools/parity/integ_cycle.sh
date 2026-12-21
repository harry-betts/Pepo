#!/usr/bin/env bash
# tools/parity/integ_cycle.sh [STREAMS] [LIST]: one clean-tree evidence cycle.
#
# Why (2026-12-10): evidence runs used a binary built from the SHARED checkout, where several agents have uncommitted
# edits.  That broke the build three times in one evening, and a passing result proved nothing about any commit.
# This cycle builds and runs from a separate checkout of the COMMITTED head (../wt-integ, own target dir), so
#   * an agent's half-written edit can never break or taint an evidence run,
#   * every result names the commit it was measured on (outputs are integ_<sha>_<harness>.out),
#   * harnesses that insist on target/parity/pumpkin get a fresh binary too (no STALE banner).
# Steps: check out HEAD in ../wt-integ, build, ask l3_pipeline.py which harnesses rows still need (unrun + failing),
# run them in STREAMS parallel streams through live_slot.sh, print the pipeline table for exactly this commit.
# Promotion stays a separate, reviewed step: `l3_pipeline.py --glob 'integ_<sha>_*.out' --apply`.
set -u
MAIN=$(cd "$(dirname "$0")/../.." && pwd)
WT=$(cd "$MAIN/.." && pwd)/wt-integ
N=${1:-8}
Q=$MAIN/.local/parity/queue
sha=$(git -C "$MAIN" rev-parse --short HEAD)
TAG=integ_$sha
[ -d "$WT" ] || { git -C "$MAIN" worktree add --detach "$WT" HEAD && ln -s "$MAIN/.local" "$WT/.local"; } || exit 1
git -C "$WT" checkout -q --detach "$sha" || exit 1
cd "$WT" || exit 1
# committed Python must parse: a broken shared module (live_lib.py) fails every harness in seconds and wastes the cycle
bad=$(for f in tools/parity/*.py tools/parity/harnesses/*.py; do python3 -c "import ast,sys; ast.parse(open(sys.argv[1]).read())" "$f" 2>/dev/null || echo "$f"; done)
[ -z "$bad" ] || { echo "PYTHON SYNTAX ERROR on committed $sha: $bad"; exit 1; }
echo "$(date +%H:%M) $TAG build"
CARGO_TARGET_DIR=$WT/target CARGO_JOBS=${CARGO_JOBS:-8} tools/parity/cargo_locked.sh build --profile parity -p pumpkin -p pumpkin-parity \
  > "$Q/${TAG}_build.log" 2>&1 || { echo "BUILD FAILED on committed $sha"; grep -E "^error" -A6 "$Q/${TAG}_build.log" | head -30; exit 1; }
LIST=${2:-}
if [ -z "$LIST" ]; then
  python3 "$MAIN/tools/parity/l3_pipeline.py" --glob "${TAG}_*.out" > /dev/null   # nothing run on this commit yet: lists everything needed
  LIST=$Q/cycle_harnesses.txt
fi
cp "$LIST" "$Q/${TAG}.list"
mapfile -t SPECS < "$Q/${TAG}.list"
S=$Q/${TAG}_summary.txt; : > "$S"; echo 0 > "$Q/${TAG}.next"
take() { ( flock 9; i=$(cat "$Q/${TAG}.next"); echo $((i+1)) > "$Q/${TAG}.next"; echo "$i" ) 9>"$Q/${TAG}.lock"; }
stream() {
  while true; do
    i=$(take); [ "$i" -ge "${#SPECS[@]}" ] && break
    spec=${SPECS[$i]}; [ -z "$spec" ] && continue
    h=${spec%%=*}; envs=""; [[ $spec == *=* ]] && envs=${spec#*=}
    [ -e "tools/parity/harnesses/$h.py" ] || { echo "$(date +%H:%M) $h MISSING" >> "$S"; continue; }
    env $envs PARITY_NO_BUILD=1 CARGO_TARGET_DIR="$WT/target" LIVE_PRIO=1 nice -n 10 tools/parity/live_slot.sh timeout "${CYCLE_TIMEOUT:-7200}" \
      python3 tools/parity/parity.py --show 40 "$h" > "$Q/${TAG}_$h.out" 2>&1
    echo "$(date +%H:%M) $h rc=$? $(grep -E "^\[$h\] [0-9]+ cases" "$Q/${TAG}_$h.out" | tail -1)" >> "$S"
  done
}
for _ in $(seq 1 "$N"); do stream & sleep 3; done
wait
echo "$(date +%H:%M) CYCLE DONE $TAG" >> "$S"
python3 "$MAIN/tools/parity/l3_pipeline.py" --glob "${TAG}_*.out" | tail -4
