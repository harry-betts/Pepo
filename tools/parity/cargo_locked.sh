#!/usr/bin/env bash
# Machine-wide serialised cargo: only ONE rustc-heavy build at a time (pumpkin_core needs up to ~8 GB), limited jobs.
# Usage: tools/parity/cargo_locked.sh build --release -p pumpkin-parity   (any cargo args)
# Waits until MemAvailable >= 6 GB after taking the lock.
exec 9>/tmp/parity-build.lock
flock 9
while [ "$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)" -lt 6 ]; do sleep 5; done
export CARGO_INCREMENTAL=${CARGO_INCREMENTAL:-1}
exec nice -n 19 ionice -c3 cargo "$1" -j "${CARGO_JOBS:-12}" "${@:2}"
