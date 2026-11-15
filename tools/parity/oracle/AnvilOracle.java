import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.world.entity.player.Abilities;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AnvilMenu;
import net.minecraft.world.inventory.ContainerLevelAccess;

import java.io.BufferedOutputStream;
import java.io.PrintStream;

/**
 * Vanilla AnvilMenu.createResult. Line = {"in":stack,"add":stack|null,"name":str|null,"creative":bool}.
 * Prints {"r":view|null,"cost":n,"rep":repairItemCountCost,"ren":onlyRenaming}.
 */
public class AnvilOracle {
    /** Item/enchantment universe for corpus building. */
    static JsonObject listing() {
        JsonObject o = new JsonObject();
        var items = new com.google.gson.JsonArray();
        var enchantable = new com.google.gson.JsonArray();
        JsonObject maxDamage = new JsonObject();
        JsonObject repair = new JsonObject();
        java.util.List<net.minecraft.world.item.ItemStack> all = new java.util.ArrayList<>();
        for (var item : net.minecraft.core.registries.BuiltInRegistries.ITEM) {
            var st = new net.minecraft.world.item.ItemStack(item);
            if (st.isEmpty()) continue;
            all.add(st);
        }
        for (var st : all) {
            String id = net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(st.getItem()).toString();
            items.add(id);
            if (net.minecraft.world.item.enchantment.EnchantmentHelper.canStoreEnchantments(st)) enchantable.add(id);
            if (st.isDamageableItem()) maxDamage.addProperty(id, st.getMaxDamage());
            var mats = new com.google.gson.JsonArray();
            for (var m : all) if (st.isValidRepairItem(m)) mats.add(net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(m.getItem()).toString());
            if (mats.size() > 0) repair.add(id, mats);
        }
        o.add("items", items);
        o.add("storable", enchantable);
        o.add("max_damage", maxDamage);
        o.add("repair", repair);
        JsonObject stack = new JsonObject();
        for (var st : all) stack.addProperty(net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(st.getItem()).toString(), st.getMaxStackSize());
        o.add("stack", stack);
        var ench = new com.google.gson.JsonArray();
        var reg = StationFixtures.provider.lookupOrThrow(net.minecraft.core.registries.Registries.ENCHANTMENT);
        reg.listElements().forEach(h -> ench.add(h.key().identifier().toString()));
        o.add("ench", ench);
        // per enchantment: max level, anvil cost, items it can enchant (canEnchant), exclusive partners
        JsonObject info = new JsonObject();
        reg.listElements().forEach(h -> {
            var e = h.value();
            JsonObject i = new JsonObject();
            i.addProperty("max", e.getMaxLevel());
            i.addProperty("cost", e.getAnvilCost());
            var can = new com.google.gson.JsonArray();
            for (var st : all) if (e.canEnchant(st)) can.add(net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(st.getItem()).toString());
            i.add("can", can);
            var ex = new com.google.gson.JsonArray();
            reg.listElements().forEach(h2 -> { if (h2 != h && !net.minecraft.world.item.enchantment.Enchantment.areCompatible(h, h2)) ex.add(h2.key().identifier().toString()); });
            i.add("excl", ex);
            info.add(h.key().identifier().toString(), i);
        });
        o.add("info", info);
        return o;
    }

    static final ThreadLocal<ClickPlayer[]> PLAYERS = ThreadLocal.withInitial(() -> new ClickPlayer[1]);

    static com.google.gson.JsonElement snap(AnvilMenu menu, ClickPlayer p) {
        JsonObject r = new JsonObject();
        JsonObject m = new JsonObject();
        for (var s : menu.slots) if (!s.getItem().isEmpty()) m.add(String.valueOf(s.index), StationFixtures.view(s.getItem()));
        JsonObject iv = new JsonObject();
        for (int i = 0; i <= 40; i++) if (!p.getInventory().getItem(i).isEmpty()) iv.add(String.valueOf(i), StationFixtures.view(p.getInventory().getItem(i)));
        com.google.gson.JsonArray d = new com.google.gson.JsonArray();
        for (var s : p.dropped) d.add(StationFixtures.view(s));
        r.add("m", m);
        r.add("i", iv);
        r.add("c", StationFixtures.view(menu.getCarried()));
        r.add("d", d);
        r.addProperty("lvl", p.experienceLevel);
        r.addProperty("cost", menu.getCost());
        // repairItemCountCost is only meaningful while a result exists (vanilla leaves it stale when the inputs
        // are emptied, after intermediate createResult runs triggered by each setItem of onTake)
        if (!menu.slots.get(2).getItem().isEmpty()) r.addProperty("rep", (Integer) GameFixtures.get(menu, AnvilMenu.class, "repairItemCountCost"));
        r.addProperty("ren", (Boolean) GameFixtures.get(menu, AnvilMenu.class, "onlyRenaming"));
        return r;
    }

    /** Take lifecycle: {"creative","level","inv":{slot:stack},"in","add","ops":[["name",s]|["click",slot,button,type]|["close"]|["put",slot,stack]]}. */
    static String take(JsonObject c) {
        ClickPlayer[] cache = PLAYERS.get();
        if (cache[0] == null) cache[0] = ClickPlayer.create(false);
        ClickPlayer p = cache[0];
        p.reset(c.get("creative").getAsBoolean());
        GameFixtures.set(p, Player.class, "experienceLevel", c.get("level").getAsInt());
        AnvilMenu menu = new AnvilMenu(1, p.getInventory(), ContainerLevelAccess.NULL);
        for (var e : c.getAsJsonObject("inv").entrySet()) p.getInventory().setItem(Integer.parseInt(e.getKey()), StationFixtures.stack(e.getValue()));
        menu.slots.get(0).set(StationFixtures.stack(c.get("in")));
        menu.slots.get(1).set(StationFixtures.stack(c.get("add")));
        com.google.gson.JsonArray out = new com.google.gson.JsonArray();
        out.add(snap(menu, p));
        for (var e : c.getAsJsonArray("ops")) {
            var k = e.getAsJsonArray();
            JsonObject step = new JsonObject();
            try {
                switch (k.get(0).getAsString()) {
                    case "name" -> step.addProperty("set", menu.setItemName(k.get(1).getAsString()));
                    case "put" -> menu.slots.get(k.get(1).getAsInt()).set(StationFixtures.stack(k.get(2)));
                    case "carry" -> menu.setCarried(StationFixtures.stack(k.get(1)));
                    case "close" -> {
                        GameFixtures.set(menu, net.minecraft.world.inventory.ItemCombinerMenu.class, "access", new ContainerLevelAccess() {
                            @Override public <T> java.util.Optional<T> evaluate(java.util.function.BiFunction<net.minecraft.world.level.Level, net.minecraft.core.BlockPos, T> f) { return java.util.Optional.ofNullable(f.apply(null, net.minecraft.core.BlockPos.ZERO)); }
                        });
                        menu.removed(p);
                    }
                    default -> menu.clicked(k.get(1).getAsInt(), k.get(2).getAsInt(), net.minecraft.world.inventory.ContainerInput.valueOf(k.get(3).getAsString()), p);
                }
            } catch (Throwable t) {
                Throwable u = t; while (u.getCause() != null) u = u.getCause();
                step.addProperty("err", u.getClass().getSimpleName());
                if (System.getenv("CLICK_TRACE") != null) u.printStackTrace();
            }
            var sn = snap(menu, p).getAsJsonObject();
            if (k.get(0).getAsString().equals("close")) { sn.remove("m"); sn.remove("cost"); sn.remove("rep"); sn.remove("ren"); }
            step.add("s", sn);
            out.add(step);
        }
        return StationFixtures.canon(out).toString();
    }

    /** Object2IntOpenHashMap whose iteration order is forced (vanilla's is identity-hash dependent). */
    static class OrderedMap extends it.unimi.dsi.fastutil.objects.Object2IntOpenHashMap<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>> {
        final java.util.List<it.unimi.dsi.fastutil.objects.Object2IntMap.Entry<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>>> order = new java.util.ArrayList<>();
        @Override public it.unimi.dsi.fastutil.objects.Object2IntMap.FastEntrySet<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>> object2IntEntrySet() {
            var list = order;
            class FES extends it.unimi.dsi.fastutil.objects.AbstractObjectSet<it.unimi.dsi.fastutil.objects.Object2IntMap.Entry<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>>> implements it.unimi.dsi.fastutil.objects.Object2IntMap.FastEntrySet<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>> {
                @Override public it.unimi.dsi.fastutil.objects.ObjectIterator<it.unimi.dsi.fastutil.objects.Object2IntMap.Entry<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>>> iterator() {
                    return it.unimi.dsi.fastutil.objects.ObjectIterators.asObjectIterator(list.iterator());
                }
                @Override public it.unimi.dsi.fastutil.objects.ObjectIterator<it.unimi.dsi.fastutil.objects.Object2IntMap.Entry<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>>> fastIterator() { return iterator(); }
                @Override public int size() { return list.size(); }
            }
            return new FES();
        }
    }

    static JsonObject single(JsonObject c, int[] perm) {
        var p = GameFixtures.playerWithInventory();
        Abilities ab = new Abilities();
        ab.instabuild = c.get("creative").getAsBoolean();
        GameFixtures.set(p, Player.class, "abilities", ab);
        AnvilMenu menu = new AnvilMenu(1, p.getInventory(), ContainerLevelAccess.NULL);
        var inputs = (net.minecraft.world.Container) GameFixtures.get(menu, net.minecraft.world.inventory.ItemCombinerMenu.class, "inputSlots");
        var results = (net.minecraft.world.Container) GameFixtures.get(menu, net.minecraft.world.inventory.ItemCombinerMenu.class, "resultSlots");
        inputs.setItem(0, StationFixtures.stack(c.get("in")));
        var addStack = StationFixtures.stack(c.get("add"));
        inputs.setItem(1, addStack);
        if (perm != null) {
            var ie = net.minecraft.world.item.enchantment.EnchantmentHelper.getEnchantmentsForCrafting(addStack);
            var entries = new java.util.ArrayList<>(ie.entrySet());
            var om = new OrderedMap();
            for (var e : entries) om.put(e.getKey(), e.getIntValue());
            for (int idx : perm) { var e = entries.get(idx); om.order.add(new it.unimi.dsi.fastutil.objects.AbstractObject2IntMap.BasicEntry<>(e.getKey(), e.getIntValue())); }
            GameFixtures.set(ie, net.minecraft.world.item.enchantment.ItemEnchantments.class, "enchantments", om);
        }
        if (!c.get("name").isJsonNull()) GameFixtures.set(menu, AnvilMenu.class, "itemName", c.get("name").getAsString());
        menu.createResult();
        JsonObject r = new JsonObject();
        r.add("r", StationFixtures.view(results.getItem(0)));
        r.addProperty("cost", menu.getCost());
        r.addProperty("rep", (Integer) GameFixtures.get(menu, AnvilMenu.class, "repairItemCountCost"));
        r.addProperty("ren", (Boolean) GameFixtures.get(menu, AnvilMenu.class, "onlyRenaming"));
        return r;
    }

    static void permute(int[] a, int k, java.util.List<int[]> out) {
        if (k == a.length) { out.add(a.clone()); return; }
        for (int i = k; i < a.length; i++) {
            int t = a[k]; a[k] = a[i]; a[i] = t;
            permute(a, k + 1, out);
            t = a[k]; a[k] = a[i]; a[i] = t;
        }
    }

    /** "perm" line: every iteration order of the addition's enchantment map; prints the sorted set of distinct outcomes. */
    static String permOutcomes(JsonObject c) {
        var addStack = StationFixtures.stack(c.get("add"));
        int n = net.minecraft.world.item.enchantment.EnchantmentHelper.getEnchantmentsForCrafting(addStack).size();
        java.util.List<int[]> perms = new java.util.ArrayList<>();
        int[] id = new int[n];
        for (int i = 0; i < n; i++) id[i] = i;
        permute(id, 0, perms);
        java.util.TreeSet<String> set = new java.util.TreeSet<>();
        for (int[] pm : perms) set.add(StationFixtures.canon(single(c, pm)).toString());
        com.google.gson.JsonArray arr = new com.google.gson.JsonArray();
        for (String s : set) arr.add(JsonParser.parseString(s));
        return StationFixtures.canon(arr).toString();
    }

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        for (String line : StationFixtures.lines(args[0])) {
            JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            if (c.has("ops")) { out.println(take(c)); continue; }
            if (c.has("list")) { out.println(StationFixtures.canon(listing())); continue; }
            if (c.has("perm")) { out.println(permOutcomes(c)); continue; }
            out.println(StationFixtures.canon(single(c, null)));
        }
        out.flush();
    }
}
