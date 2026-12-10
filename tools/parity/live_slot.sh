#!/usr/bin/env bash
# tools/parity/live_slot.sh <command...>: run a command in one of N parallel live-harness slots (default 14).
# Replaces `flock /tmp/pumpkin_live.lock <command>`. Harness runs use distinct hashed world dirs and free ports
# (see run_queue_par.sh), so several can run at once; builds stay serialised by tools/parity/cargo_locked.sh.
# Each run is capped at LIVE_MEM_MAX (default 6G, harness + servers) in its own systemd scope so one runaway
# harness cannot exhaust the machine; LIVE_MEM_MAX=0 disables the cap.
#
# Waiting is a FAIR QUEUE (2026-12-10): every waiter takes a ticket; only the head of the queue may take a free slot.
# Narrowed runs (LIVE_ONLY set: one or a few scenarios, minutes) go ahead of full-suite runs, so an agent verifying
# one fix never waits behind a queue of hour-long suites.  LIVE_PRIO=0|1 overrides (0 = first).
# Before this, waiters polled at random and some starved for over an hour while 14 runs competed for 6 slots.
# A slot is only taken while MemAvailable >= LIVE_MIN_AVAIL_MB (default 6000): a measured live run uses 1-1.5 GB.
N=${LIVE_SLOTS:-14}
MEM=${LIVE_MEM_MAX:-6G}
MIN_AVAIL=${LIVE_MIN_AVAIL_MB:-6000}
QD=/tmp/pumpkin_live_queue
mkdir -p "$QD"
prio=${LIVE_PRIO:-$([ -n "$LIVE_ONLY" ] && echo 0 || echo 1)}
ticket=$( (flock 9; n=$(cat "$QD/.counter" 2>/dev/null || echo 0); n=$((n+1)); echo $n > "$QD/.counter"; printf '%09d' $n) 9>"$QD/.lock")
me="$QD/$prio.$ticket.$$"
: > "$me"
trap 'rm -f "$me"' EXIT
head_of_queue() {
  for f in $(ls "$QD" 2>/dev/null | sort); do
    pid=${f##*.}
    if [ "$QD/$f" = "$me" ]; then return 0; fi
    if kill -0 "$pid" 2>/dev/null; then return 1; fi
    rm -f "$QD/$f"                                   # waiter died: drop its ticket
  done
  return 0
}
while true; do
  if head_of_queue && [ "$(awk '/MemAvailable/ {print int($2/1024)}' /proc/meminfo)" -ge "$MIN_AVAIL" ]; then
    for i in $(seq 0 $((N-1))); do
      exec {fd}>"/tmp/pumpkin_live_slot$i.lock"
      if flock -n $fd; then
        rm -f "$me"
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
  fi
  sleep 2
done
