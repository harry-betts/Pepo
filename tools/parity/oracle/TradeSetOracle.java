import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

import java.io.BufferedOutputStream;
import java.io.PrintStream;

/**
 * Villager / wandering trader trade LISTINGS as vanilla defines them (data side of VillagerTrades / TradeSets): for each trade set id
 * (corpus line, e.g. "armorer/level_1") the number of trades picked (the ContextIntProvider JSON), allowDuplicates, the random sequence
 * and every candidate trade encoded by the real VillagerTrade.CODEC (so defaults are resolved by vanilla). Which trades are drawn from a
 * set is random and is not compared; the candidate list is (HolderSet order = tag order, compared as an ordered list).
 */
public class TradeSetOracle {
    static JsonElement enc(com.mojang.serialization.Codec c, Object v) {
        return (JsonElement) c.encodeStart(StationFixtures.ops, v).getOrThrow();
    }

    static int cnt(JsonObject o) { return o.has("count") ? o.get("count").getAsInt() : 1; }

    /** One trade reduced to what Pumpkin models: [wants id, count, wants components, extra id, extra count, gives id, count, max uses,
     *  xp, reputation discount (float bits), modifier signature, allowed villager types (sorted)]. */
    static JsonArray norm(JsonObject t) {
        JsonArray n = new JsonArray();
        JsonObject w = t.getAsJsonObject("wants"), g = t.getAsJsonObject("gives");
        n.add(w.get("id").getAsString()); n.add(cnt(w)); n.add(w.has("components") ? w.get("components").toString() : "");
        if (t.has("additional_wants")) { var b = t.getAsJsonObject("additional_wants"); n.add(b.get("id").getAsString()); n.add(cnt(b)); } else { n.add(""); n.add(0); }
        n.add(g.get("id").getAsString()); n.add(cnt(g));
        n.add(t.has("max_uses") ? t.get("max_uses").getAsInt() : 4); // codec defaults: max_uses 4, xp 1, reputation_discount 0
        n.add(t.has("xp") ? t.get("xp").getAsInt() : 1);
        n.add("0x" + Integer.toHexString(Float.floatToIntBits(t.has("reputation_discount") ? t.get("reputation_discount").getAsFloat() : 0f)));
        StringBuilder sig = new StringBuilder();
        if (t.has("given_item_modifier")) {
            var gm = t.get("given_item_modifier");
            JsonArray gl = new JsonArray(); if (gm.isJsonArray()) gl = gm.getAsJsonArray(); else gl.add(gm);
            for (JsonElement me : gl) {
                JsonObject m = me.getAsJsonObject();
                String ty = m.get("type").getAsString();
                if (ty.equals("minecraft:filtered")) continue; // post-condition that discards a failed result
                if (sig.length() > 0) sig.append('+');
                switch (ty) {
                    case "minecraft:enchant_randomly" -> sig.append("enchant_randomly");
                    case "minecraft:enchant_with_levels" -> { var l = m.getAsJsonObject("levels"); sig.append("levels:").append(l.get("min").getAsInt()).append(':').append(l.get("max").getAsInt()); }
                    case "minecraft:exploration_map" -> sig.append("map:").append(m.get("destination").getAsString());
                    case "minecraft:set_random_dyes" -> sig.append("random_dyes");
                    case "minecraft:set_random_potion" -> sig.append("random_potion");
                    case "minecraft:set_potion" -> sig.append("potion:").append(m.get("id").getAsString());
                    case "minecraft:set_stew_effect" -> {
                        sig.append("stew");
                        for (JsonElement e : m.getAsJsonArray("effects")) sig.append(':').append(e.getAsJsonObject().get("type").getAsString()).append('=').append(e.getAsJsonObject().get("duration").getAsInt());
                    }
                    default -> sig.append("?").append(ty);
                }
            }
        }
        n.add(sig.toString());
        java.util.TreeSet<String> types = new java.util.TreeSet<>();
        if (t.has("merchant_predicate")) {
            var p = t.getAsJsonObject("merchant_predicate").getAsJsonObject("predicate").getAsJsonObject("minecraft:predicates").get("minecraft:villager/variant");
            if (p.isJsonArray()) for (JsonElement e : p.getAsJsonArray()) types.add(e.getAsString().replace("minecraft:", ""));
            else types.add(p.getAsString().replace("minecraft:", ""));
        }
        n.add(String.join(",", types));
        return n;
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static String run(String id) {
        JsonObject r = new JsonObject();
        var reg = StationFixtures.provider.lookupOrThrow(Registries.TRADE_SET);
        var key = ResourceKey.create(Registries.TRADE_SET, Identifier.parse("minecraft:" + id));
        var h = reg.get(key);
        if (h.isEmpty()) { r.addProperty("missing", true); return StationFixtures.canon(r).toString(); }
        var ts = h.get().value();
        r.add("amount", enc(net.minecraft.world.level.storage.loot.providers.number.ints.ContextIntProviders.DIRECT_CODEC, ts.amount().value()));
        r.addProperty("dups", ts.allowDuplicates());
        JsonArray a = new JsonArray();
        var named = (net.minecraft.core.HolderSet.Named) ts.trades();
        var vt = StationFixtures.provider.lookupOrThrow(Registries.VILLAGER_TRADE);
        for (var t : GameFixtures.tagContents(vt, "villager_trade", named.key().location().getPath())) {
            try { a.add(norm(enc(net.minecraft.world.item.trading.VillagerTrade.CODEC, ((net.minecraft.core.Holder) t).value()).getAsJsonObject())); }
            catch (Throwable e) { a.add("ERR " + e + " " + java.util.Arrays.toString(java.util.Arrays.copyOf(e.getStackTrace(), 2))); }
        }
        r.add("trades", a);
        return StationFixtures.canon(r).toString();
    }

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        for (String l : StationFixtures.lines(args[0])) out.println(run(l.trim()));
        out.flush();
    }
}
