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

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        for (String line : StationFixtures.lines(args[0])) {
            JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            if (c.has("list")) { out.println(StationFixtures.canon(listing())); continue; }
            var p = GameFixtures.playerWithInventory();
            Abilities ab = new Abilities();
            ab.instabuild = c.get("creative").getAsBoolean();
            GameFixtures.set(p, Player.class, "abilities", ab);
            AnvilMenu menu = new AnvilMenu(1, p.getInventory(), ContainerLevelAccess.NULL);
            var inputs = (net.minecraft.world.Container) GameFixtures.get(menu, net.minecraft.world.inventory.ItemCombinerMenu.class, "inputSlots");
            var results = (net.minecraft.world.Container) GameFixtures.get(menu, net.minecraft.world.inventory.ItemCombinerMenu.class, "resultSlots");
            inputs.setItem(0, StationFixtures.stack(c.get("in")));
            inputs.setItem(1, StationFixtures.stack(c.get("add")));
            if (!c.get("name").isJsonNull()) GameFixtures.set(menu, AnvilMenu.class, "itemName", c.get("name").getAsString());
            menu.createResult();
            JsonObject r = new JsonObject();
            r.add("r", StationFixtures.view(results.getItem(0)));
            r.addProperty("cost", menu.getCost());
            r.addProperty("rep", (Integer) GameFixtures.get(menu, AnvilMenu.class, "repairItemCountCost"));
            r.addProperty("ren", (Boolean) GameFixtures.get(menu, AnvilMenu.class, "onlyRenaming"));
            out.println(StationFixtures.canon(r));
        }
        out.flush();
    }
}
