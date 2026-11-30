#!/usr/bin/env bash
# tools/parity/live_slot.sh <command...>: run a command in one of N parallel live-harness slots (default 4).
# Replaces `flock /tmp/pumpkin_live.lock <command>`. Harness runs use distinct hashed world dirs and free ports
# (see run_queue_par.sh), so several can run at once; builds stay serialised by tools/parity/cargo_locked.sh.
N=${LIVE_SLOTS:-4}
while true; do
  for i in $(seq 0 $((N-1))); do
    exec {fd}>"/tmp/pumpkin_live_slot$i.lock"
    if flock -n $fd; then
      export LIVE_SLOT=$i
      "$@"; rc=$?
      exec {fd}>&-
      exit $rc
    fi
    exec {fd}>&-
  done
  sleep 3
done
