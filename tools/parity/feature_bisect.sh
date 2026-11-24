#!/bin/bash
# tools/parity/feature_bisect.sh [placed_feature ...]: isolated-feature bisection of the worldgen_features diff.
# For every placed feature runs `parity.py worldgen_features` with only that feature enabled on BOTH sides
# (vanilla: PARITY_ONLY_FEATURES datapack no-op for all other placed features; Pumpkin: PUMPKIN_PARITY_ONLY_FEATURES; feature
# indices / decoration seeds stay unchanged), and writes .local/parity/queue/fb_<feature>.out. The last line of
# .local/parity/queue/fb_summary.txt per feature is "<feature> <diff centres line>".
# A feature whose isolated run differs is a real placement difference; one that is 0 alone but differs in the full run
# interacts with others (order / overlap). Extra env passes through (WORLDGEN_FEATURES_CASES, WORLDGEN_FEATURES_DETAIL=n).
cd "$(dirname "$0")/../.."
Q=.local/parity/queue; mkdir -p $Q
DEFAULT="sculk_vein sculk_patch_deep_dark sculk_patch_ancient_city red_mushroom_normal brown_mushroom_normal mushroom_island_vegetation \
red_mushroom_old_growth brown_mushroom_old_growth red_mushroom_taiga brown_mushroom_taiga red_mushroom_swamp brown_mushroom_swamp cave_vines \
kelp_cold kelp_warm seagrass_cold seagrass_deep_cold seagrass_deep seagrass_deep_warm seagrass_normal seagrass_river seagrass_swamp seagrass_warm \
warm_ocean_vegetation"
FEATURES=${@:-$DEFAULT}
: > $Q/fb_summary.txt
for f in $FEATURES; do
  PARITY_ONLY_FEATURES=$f PUMPKIN_PARITY_ONLY_FEATURES=$f WORLDGEN_FEATURES_DETAIL=${WORLDGEN_FEATURES_DETAIL:-3} \
    timeout 3600 systemd-run --user --scope -q -p MemoryMax=12G python3 tools/parity/parity.py --show 20 worldgen_features > $Q/fb_$f.out 2>&1
  echo "exit $?" >> $Q/fb_$f.out
  echo "$f $(grep -E 'centres differ|block diffs|mismatch|differ' $Q/fb_$f.out | tail -1)" >> $Q/fb_summary.txt
done
cat $Q/fb_summary.txt
