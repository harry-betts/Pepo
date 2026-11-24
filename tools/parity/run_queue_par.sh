#!/bin/bash
# tools/parity/run_queue_par.sh TAG [N=3]: like run_queue.sh but N parallel streams (harnesses use distinct hashed world dirs and free ports).
# Build once first so the streams do not race the cargo rebuild.
cd "$(dirname "$0")/../.."
TAG=$1; N=${2:-3}; Q=.local/parity/queue; mkdir -p $Q; : > $Q/$TAG.log
CARGO_JOBS=3 nice -n 19 tools/parity/cargo_locked.sh build --profile parity -p pumpkin -p pumpkin-parity >/dev/null 2>&1
ALL=(live_items live_combat live_blocks2 live_misc2 live_move live_player live_conn live_mobs_a live_mobs_b live_misc live_mobs_more live_blocks live_blocks_rules live_mobs live_misc3 e2e_smoke l2_move_entity l2_e2e l2_player_game_net l2_dimn l2_conn l2_prog_stru_biom l2_effx_blks_itms l2_save l2_world l2_pers l2_e2e_modes l2_perf l2_stru l2_save_region l2_mv e2e_export)
# l2_perf measures timing: run it alone at the end
PAR=(); for h in "${ALL[@]}"; do [ "$h" = l2_perf ] || PAR+=("$h"); done
run_one() { h=$1; LIVE_LENIENT=1 LIVE_ALLOW_FLIGHT=1 PARITY_NO_BUILD=1 timeout 3600 systemd-run --user --scope -p MemoryMax=10G python3 tools/parity/parity.py --show 60 $h > $Q/${TAG}_$h.out 2>&1; echo "exit $?" >> $Q/${TAG}_$h.out; echo "$h done $(date +%T)" >> $Q/$TAG.log; }
for s in $(seq 0 $((N-1))); do
  ( i=0; for h in "${PAR[@]}"; do [ $((i % N)) -eq $s ] && run_one $h; i=$((i+1)); done ) &
done
wait
run_one l2_perf
echo ALLDONE >> $Q/$TAG.log
