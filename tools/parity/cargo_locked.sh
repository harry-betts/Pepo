#!/usr/bin/env bash
# Machine-wide serialised cargo: only ONE rustc-heavy build at a time (pumpkin_core needs up to ~8 GB), limited jobs.
# Usage: tools/parity/cargo_locked.sh build --release -p pumpkin-parity   (any cargo args)
# Waits until MemAvailable >= 6 GB after taking the lock.
# Every build runs inside the shared pumpkin.slice (~/.config/systemd/user/pumpkin.slice: MemoryMax=20G for ALL builds
# and live runs together), so no mix of agents can OOM the desktop; an over-budget build is killed alone.
# Not Linux (a Mac test machine): no slice, no lock file, no memory wait; just a low-priority build.
if [ "$(uname -s)" != Linux ]; then
  export CARGO_INCREMENTAL=${CARGO_INCREMENTAL:-1}
  exec nice -n 19 cargo "$1" -j "${CARGO_JOBS:-5}" "${@:2}"
fi
if ! grep -q 'pumpkin.slice' /proc/self/cgroup && command -v systemd-run >/dev/null \
   && systemctl --user cat pumpkin.slice >/dev/null 2>&1; then
  exec systemd-run --user --scope -q --collect --slice=pumpkin.slice --unit="cargo-locked-$$-$RANDOM" "$0" "$@"
fi
exec 9>/tmp/parity-build.lock
flock 9
while [ "$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)" -lt 6 ]; do sleep 5; done
export CARGO_INCREMENTAL=${CARGO_INCREMENTAL:-1}
exec nice -n 19 ionice -c3 cargo "$1" -j "${CARGO_JOBS:-8}" "${@:2}"
