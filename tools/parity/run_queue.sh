#!/bin/bash
# tools/parity/run_queue.sh TAG : run every harness sequentially, results .local/parity/queue/TAG_<harness>.out, progress TAG.log (ends ALLDONE)
cd "$(dirname "$0")/../.."
TAG=$1; Q=.local/parity/queue; mkdir -p $Q; : > $Q/$TAG.log
for h in live_items live_combat live_blocks2 live_l3_blocks live_misc2 live_move live_player live_conn live_mobs_a live_mobs_b live_misc live_mobs_more live_blocks live_blocks_rules live_mobs live_misc3 e2e_smoke l2_move_entity l2_e2e l2_player_game_net l2_dimn l2_conn l2_prog_stru_biom l2_effx_blks_itms l2_save l2_world l2_pers l2_e2e_modes l2_perf l2_stru l2_save_region l2_mv e2e_export; do
  LIVE_LENIENT=1 LIVE_ALLOW_FLIGHT=1 timeout 3600 systemd-run --user --scope -p MemoryMax=6G python3 tools/parity/parity.py --show 60 $h > $Q/${TAG}_$h.out 2>&1
  echo "exit $?" >> $Q/${TAG}_$h.out
  echo "$h done $(date +%T)" >> $Q/$TAG.log
done
echo ALLDONE >> $Q/$TAG.log
