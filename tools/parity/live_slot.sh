#!/usr/bin/env bash
# tools/parity/live_slot.sh <command...>: run a command in one of N parallel live-harness slots (default 4).
# Replaces `flock /tmp/pumpkin_live.lock <command>`. Harness runs use distinct hashed world dirs and free ports
# (see run_queue_par.sh), so several can run at once; builds stay serialised by tools/parity/cargo_locked.sh.
# Each run is capped at LIVE_MEM_MAX (default 6G, harness + servers) in its own systemd scope so one runaway
# harness cannot exhaust the machine; LIVE_MEM_MAX=0 disables the cap.
N=${LIVE_SLOTS:-4}
MEM=${LIVE_MEM_MAX:-6G}
while true; do
  for i in $(seq 0 $((N-1))); do
    exec {fd}>"/tmp/pumpkin_live_slot$i.lock"
    if flock -n $fd; then
      export LIVE_SLOT=$i
      if [ "$MEM" != 0 ] && command -v systemd-run >/dev/null; then
        systemd-run --user --scope --quiet --collect -p MemoryMax=$MEM -p MemorySwapMax=1G -- "$@"; rc=$?
      else
        "$@"; rc=$?
      fi
      exec {fd}>&-
      exit $rc
    fi
    exec {fd}>&-
  done
  sleep 3
done
