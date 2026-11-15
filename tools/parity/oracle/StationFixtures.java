import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.mojang.serialization.JsonOps;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.enchantment.EnchantmentHelper;
import net.minecraft.world.item.enchantment.ItemEnchantments;

import java.util.ArrayList;
import java.util.List;
import java.util.TreeMap;

/** Shared setup and stack (de)serialisation for the crafting-station oracles (anvil, grindstone, stonecutter, smithing). */
public final class StationFixtures {
    public static HolderLookup.Provider provider;
    public static com.mojang.serialization.DynamicOps<JsonElement> ops;

    public static void init() {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        provider = GameFixtures.bindComponents();
        GameFixtures.bindTags();
        GameFixtures.bindReferenceTags(provider.lookupOrThrow(Registries.ENCHANTMENT), "enchantment");
        ops = provider.createSerializationContext(JsonOps.INSTANCE);
    }

    public static ItemStack stack(JsonElement json) {
        if (json == null || json.isJsonNull()) return ItemStack.EMPTY;
        return ItemStack.CODEC.parse(ops, json).getOrThrow();
    }

    private static JsonArray levels(ItemEnchantments e) {
        TreeMap<String, Integer> m = new TreeMap<>();
        for (var entry : e.entrySet()) m.put(entry.getKey().unwrapKey().get().identifier().toString(), entry.getIntValue());
        JsonArray a = new JsonArray();
        m.forEach((k, v) -> { JsonArray p = new JsonArray(); p.add(k); p.add(v); a.add(p); });
        return a;
    }

    /** Semantic view of a stack: item, count, damage, repair cost, enchantments, stored enchantments, custom name, max damage. */
    public static JsonElement view(ItemStack s) {
        if (s.isEmpty()) return com.google.gson.JsonNull.INSTANCE;
        JsonObject o = new JsonObject();
        o.addProperty("id", net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(s.getItem()).toString());
        o.addProperty("n", s.getCount());
        o.addProperty("dmg", s.getDamageValue());
        o.addProperty("rc", s.getOrDefault(DataComponents.REPAIR_COST, 0));
        o.add("ench", levels(s.getOrDefault(DataComponents.ENCHANTMENTS, ItemEnchantments.EMPTY)));
        o.add("stored", levels(s.getOrDefault(DataComponents.STORED_ENCHANTMENTS, ItemEnchantments.EMPTY)));
        var cn = s.get(DataComponents.CUSTOM_NAME);
        if (cn != null) o.addProperty("name", cn.getString());
        var trim = s.get(DataComponents.TRIM);
        if (trim != null) o.add("trim", net.minecraft.world.item.equipment.trim.ArmorTrim.CODEC.encodeStart(ops, trim).getOrThrow());
        return o;
    }

    /** Recursively sorts object keys so the output equals serde_json's default (BTreeMap) rendering. */
    public static JsonElement canon(JsonElement v) {
        if (v.isJsonArray()) { JsonArray o = new JsonArray(); for (JsonElement e : v.getAsJsonArray()) o.add(canon(e)); return o; }
        if (v.isJsonObject()) {
            JsonObject o = new JsonObject();
            TreeMap<String, JsonElement> m = new TreeMap<>();
            v.getAsJsonObject().entrySet().forEach(e -> m.put(e.getKey(), e.getValue()));
            m.forEach((k, e) -> o.add(k, canon(e)));
            return o;
        }
        return v;
    }

    /** All recipes of one serializer type from the jar data pack, ordered by identifier (the registry load order). */
    @SuppressWarnings("unchecked")
    public static <R extends net.minecraft.world.item.crafting.Recipe<?>> List<R> recipes(String type) throws Exception {
        var loc = SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
        TreeMap<String, R> out = new TreeMap<>();
        try (var zip = new java.util.zip.ZipFile(new java.io.File(loc.toURI()))) {
            for (var e : java.util.Collections.list(zip.entries())) {
                String n = e.getName();
                if (!n.startsWith("data/minecraft/recipe/") || !n.endsWith(".json")) continue;
                JsonElement json;
                try (var r = new java.io.InputStreamReader(zip.getInputStream(e))) { json = com.google.gson.JsonParser.parseReader(r); }
                if (!json.getAsJsonObject().get("type").getAsString().equals(type)) continue;
                out.put(n, (R) net.minecraft.world.item.crafting.Recipe.DIRECT_CODEC.parse(ops, json).getOrThrow());
            }
        }
        return new ArrayList<>(out.values());
    }

    public static String itemId(ItemStack s) {
        return net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(s.getItem()).toString();
    }

    public static List<String> lines(String path) throws Exception {
        List<String> out = new ArrayList<>();
        for (String l : java.nio.file.Files.readAllLines(java.nio.file.Path.of(path))) if (!l.isBlank()) out.add(l);
        return out;
    }
}
