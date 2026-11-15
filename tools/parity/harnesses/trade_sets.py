"""Villager / wandering trader trade LISTINGS (trade generation data): for every vanilla trade set (`data/minecraft/trade_set/*`, read
from the jar's file list, so a new set shows up as a mismatch) the number of trades picked and every candidate trade, as the real
vanilla registries (VillagerTrades / TradeSets bootstrap, VillagerTrade.CODEC defaults) define them versus Pumpkin's generated tables
(`pumpkin_data::villager`). A trade is reduced to [wants id/count/components, extra wants id/count, gives id/count, max uses, xp,
reputation discount (f32 bits), modifier signature (enchant_randomly, levels, map destination, dyes, potion, stew effects), allowed
villager types]. The candidate list is compared in vanilla's tag order.
Not compared (documented exclusions): WHICH trades a villager draws from a set and in what order (random: Util.shuffle / the random
sequence), the exploration map decoration / search radius, `filtered` post-conditions, `double_trade_price_enchantments`, allow_duplicates
(Pumpkin never repeats a trade, vanilla sets all use false), the data-pack `trade_rebalance` variant (an optional datapack)."""
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "trade_sets"
AREA = "pumpkin-data villager trade sets (VillagerTrades / TradeSets listings)"
ORACLE = "TradeSetOracle"
PROBE = "trade_sets"


def corpus():
    z = zipfile.ZipFile(lab.jar())
    p = "data/minecraft/trade_set/"
    return sorted(n[len(p):-5] for n in z.namelist() if n.startswith(p) and n.endswith(".json"))
