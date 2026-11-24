#!/bin/bash
# tools/parity/run_extra.sh TAG: the live harnesses that run_queue.sh does not cover (needed by raise_l3.py)
cd "$(dirname "$0")/../.."
TAG=$1; Q=.local/parity/queue; mkdir -p $Q; : > $Q/$TAG.log
L3H=$(ls tools/parity/harnesses | sed -n "s/^\(live_l3_[a-z0-9_]*\)\.py$/\1/p" | grep -v live_l3_zoo | tr "\n" " ")
for h in live_l2_combat live_l2_items live_l2_mobs_a live_l2_mobs_b live_l2_move live_mobs_c live_trace live_l1_extra live_l1_extra2 live_l1_extra3 live_l1_extra4 $L3H; do
  LIVE_LENIENT=1 LIVE_ALLOW_FLIGHT=1 timeout 3600 systemd-run --user --scope -p MemoryMax=12G python3 tools/parity/parity.py --show 60 $h > $Q/${TAG}_$h.out 2>&1
  echo "exit $?" >> $Q/${TAG}_$h.out
  echo "$h done $(date +%T)" >> $Q/$TAG.log
done
echo ALLDONE >> $Q/$TAG.log
