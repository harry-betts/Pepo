import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.world.entity.npc.villager.Villager;
import net.minecraft.world.item.trading.MerchantOffer;

import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.util.UUID;

/**
 * Pure villager trade state (Villager.shouldRestock / restock / catchUpDemand / updateDemand / updateSpecialPrices,
 * MerchantOffer demand and price arithmetic, GossipContainer add/remove/decay/getReputation, VillagerData xp thresholds) on a
 * Villager allocated without a constructor (fake level that reports the game time and the day clock).
 * Line = {"offers":[...ClickOracle offer shape...],"restock":{"last":long,"day":long,"n":int},"ops":[...]}; ops:
 * ["should",gameTime,dayTicks] ["restock",gameTime] ["prices",[[type,value],..],heroAmp|-1] ["gadd",who,type,value] ["grem",who,type,value]
 * ["gdecay"] ["demand"] ["xp",level]. Output: one record per op + final offers / restock state / gossip.
 */
public class VillagerTradeOracle {
    static final UUID[] WHO = { new UUID(1, 1), new UUID(2, 2) };
    static final net.minecraft.world.entity.ai.gossip.GossipType[] TYPES = net.minecraft.world.entity.ai.gossip.GossipType.values();

    static String run(String line) throws Exception {
        JsonObject c = JsonParser.parseString(line).getAsJsonObject();
        ClickPlayer p = ClickPlayer.create(false);
        ClickPlayer.FakeLevel lvl = (ClickPlayer.FakeLevel) p.level();
        Villager v = GameFixtures.alloc(Villager.class);
        GameFixtures.set(v, net.minecraft.world.entity.Entity.class, "level", lvl);
        var offers = new net.minecraft.world.item.trading.MerchantOffers();
        for (JsonElement oe : c.getAsJsonArray("offers")) offers.add(ClickOracle.offer(oe.getAsJsonObject()));
        GameFixtures.set(v, net.minecraft.world.entity.npc.villager.AbstractVillager.class, "offers", offers);
        var g = new net.minecraft.world.entity.ai.gossip.GossipContainer();
        GameFixtures.set(v, Villager.class, "gossips", g);
        JsonObject rs = c.getAsJsonObject("restock");
        GameFixtures.set(v, Villager.class, "lastRestockGameTime", rs.get("last").getAsLong());
        GameFixtures.set(v, Villager.class, "lastRestockCheckDay", rs.get("day").getAsLong());
        GameFixtures.set(v, Villager.class, "numberOfRestocksToday", rs.get("n").getAsInt());
        GameFixtures.set(p, net.minecraft.world.entity.Entity.class, "uuid", WHO[0]);
        var effects = new java.util.HashMap<net.minecraft.core.Holder<net.minecraft.world.effect.MobEffect>, net.minecraft.world.effect.MobEffectInstance>();
        GameFixtures.set(p, net.minecraft.world.entity.LivingEntity.class, "activeEffects", effects);
        JsonArray res = new JsonArray();
        var upd = Villager.class.getDeclaredMethod("updateSpecialPrices", net.minecraft.world.entity.player.Player.class);
        upd.setAccessible(true);
        var dem = Villager.class.getDeclaredMethod("updateDemand");
        dem.setAccessible(true);
        for (JsonElement oe : c.getAsJsonArray("ops")) {
            JsonArray o = oe.getAsJsonArray();
            JsonObject r = new JsonObject();
            switch (o.get(0).getAsString()) {
                case "should" -> { lvl.time = o.get(1).getAsLong(); lvl.clockTicks = o.get(2).getAsLong(); r.addProperty("r", v.shouldRestock(lvl)); }
                case "restock" -> { lvl.time = o.get(1).getAsLong(); v.restock(); }
                case "demand" -> dem.invoke(v);
                case "gadd" -> g.add(WHO[o.get(1).getAsInt()], TYPES[o.get(2).getAsInt()], o.get(3).getAsInt());
                case "grem" -> g.remove(WHO[o.get(1).getAsInt()], TYPES[o.get(2).getAsInt()], o.get(3).getAsInt());
                case "gdecay" -> g.decay();
                case "prices" -> {
                    effects.clear();
                    int hero = o.get(1).getAsInt();
                    if (hero >= 0) effects.put(net.minecraft.world.effect.MobEffects.HERO_OF_THE_VILLAGE, new net.minecraft.world.effect.MobEffectInstance(net.minecraft.world.effect.MobEffects.HERO_OF_THE_VILLAGE, 100, hero));
                    upd.invoke(v, p);
                }
                case "xp" -> {
                    int l = o.get(1).getAsInt();
                    r.addProperty("min", net.minecraft.world.entity.npc.villager.VillagerData.getMinXpPerLevel(l));
                    r.addProperty("max", net.minecraft.world.entity.npc.villager.VillagerData.getMaxXpPerLevel(l));
                    r.addProperty("up", net.minecraft.world.entity.npc.villager.VillagerData.canLevelUp(l));
                }
                default -> throw new IllegalStateException();
            }
            r.addProperty("rep", v.getPlayerReputation(p));
            res.add(r);
        }
        JsonObject out = new JsonObject();
        out.add("ops", res);
        JsonArray of = new JsonArray();
        for (MerchantOffer m : offers) {
            JsonArray a = new JsonArray();
            a.add(m.getUses()); a.add(m.getDemand()); a.add(m.getSpecialPriceDiff()); a.add(m.getCostA().getCount()); a.add(m.isOutOfStock()); a.add(m.needsRestock());
            of.add(a);
        }
        out.add("offers", of);
        out.addProperty("last", (long) GameFixtures.get(v, Villager.class, "lastRestockGameTime"));
        out.addProperty("day", (long) GameFixtures.get(v, Villager.class, "lastRestockCheckDay"));
        out.addProperty("n", (int) GameFixtures.get(v, Villager.class, "numberOfRestocksToday"));
        JsonArray ge = new JsonArray();
        for (int w = 0; w < 2; w++) for (var t : TYPES) {
            var m = g.getGossipEntries().get(WHO[w]);
            if (m != null && m.containsKey(t)) { JsonArray e = new JsonArray(); e.add(w); e.add(t.ordinal()); e.add(m.getInt(t)); ge.add(e); }
        }
        out.add("gossip", ge);
        return StationFixtures.canon(out).toString();
    }

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        for (String l : StationFixtures.lines(args[0])) {
            try { out.println(run(l)); } catch (Throwable t) { Throwable u = t; while (u.getCause() != null) u = u.getCause(); out.println("{\"err\":\"" + u.getClass().getSimpleName() + "\"}"); if (System.getenv("VT_TRACE") != null) u.printStackTrace(); }
        }
        out.flush();
    }
}
