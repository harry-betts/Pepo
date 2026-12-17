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
    static net.minecraft.core.Registry<net.minecraft.world.timeline.Timeline> timelines;

    /** The banner pattern registry as a real (tag-bound) MappedRegistry, so the loom menu and provides_banner_patterns resolve tags. */
    public static net.minecraft.core.MappedRegistry<net.minecraft.world.level.block.entity.BannerPattern> bannerPatterns;
    /** Registry access answering only the banner pattern registry (what LoomMenu asks the player's level for). */
    public static net.minecraft.core.RegistryAccess access;
    public static net.minecraft.world.item.crafting.RecipeManager recipeManager;

    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void init() {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var base = net.minecraft.data.registries.VanillaRegistries.createWorldLookup();
        bannerPatterns = new net.minecraft.core.MappedRegistry<>(Registries.BANNER_PATTERN, com.mojang.serialization.Lifecycle.stable());
        base.lookupOrThrow(Registries.BANNER_PATTERN).listElements().forEach(h ->
            net.minecraft.core.Registry.register(bannerPatterns, h.key(), h.value()));
        bannerPatterns.freeze();
        java.util.List<net.minecraft.core.HolderLookup.RegistryLookup<?>> lookups = new ArrayList<>();
        base.listRegistryKeys().filter(k -> !k.equals(Registries.BANNER_PATTERN)).forEach(k -> {
            // built-in registries are used directly (their tags get bound below); the world lookup only has empty tag sets
            var builtin = net.minecraft.core.registries.BuiltInRegistries.REGISTRY.get(((net.minecraft.resources.ResourceKey) k).identifier());
            lookups.add(builtin.isPresent() ? (net.minecraft.core.HolderLookup.RegistryLookup<?>) builtin.get().value() : base.lookupOrThrow((net.minecraft.resources.ResourceKey) k));
        });
        lookups.add(bannerPatterns);
        provider = net.minecraft.core.HolderLookup.Provider.create(lookups.stream());
        GameFixtures.bindTags(bannerPatterns, "banner_pattern");
        GameFixtures.bindTags(net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE, "entity_type"); // 26.4: saddle components resolve an entity tag
        GameFixtures.bindTags();
        for (var p : net.minecraft.core.registries.BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(provider)) p.apply();
        GameFixtures.bindReferenceTags(provider.lookupOrThrow(Registries.ENCHANTMENT), "enchantment");
        ops = provider.createSerializationContext(JsonOps.INSTANCE);
        access = new net.minecraft.core.RegistryAccess() {
            @Override public <E> java.util.Optional<net.minecraft.core.Registry<E>> lookup(net.minecraft.resources.ResourceKey<? extends net.minecraft.core.Registry<? extends E>> key) {
                if (key.equals(Registries.TIMELINE)) {
                    if (timelines == null) {
                        var reg = new net.minecraft.core.MappedRegistry<net.minecraft.world.timeline.Timeline>(Registries.TIMELINE, com.mojang.serialization.Lifecycle.stable());
                        base.lookupOrThrow(Registries.TIMELINE).listElements().forEach(h -> net.minecraft.core.Registry.register(reg, h.key(), h.value()));
                        reg.freeze();
                        timelines = reg;
                    }
                    return java.util.Optional.of((net.minecraft.core.Registry<E>) (net.minecraft.core.Registry) timelines);
                }
                if (key.equals(Registries.ENCHANTMENT)) return java.util.Optional.of((net.minecraft.core.Registry<E>) (net.minecraft.core.Registry) enchantmentRegistry());
                return key.equals(Registries.BANNER_PATTERN) ? java.util.Optional.of((net.minecraft.core.Registry<E>) (net.minecraft.core.Registry) bannerPatterns) : java.util.Optional.empty();
            }
            @Override public java.util.stream.Stream<net.minecraft.core.RegistryAccess.RegistryEntry<?>> registries() {
                return java.util.stream.Stream.of(new net.minecraft.core.RegistryAccess.RegistryEntry<>(Registries.BANNER_PATTERN, bannerPatterns));
            }
        };
    }

    private static String st(String ing, String res, int n) { return "{\"type\":\"minecraft:stonecutting\",\"ingredient\":" + ing + ",\"result\":{\"id\":\"minecraft:" + res + "\",\"count\":" + n + "}}"; }
    private static String tf(String t, String b, String a, String res, int n) { return "{\"type\":\"minecraft:smithing_transform\",\"template\":" + t + ",\"base\":" + b + ",\"addition\":" + a + ",\"result\":{\"id\":\"minecraft:" + res + "\",\"count\":" + n + "}}"; }
    private static String tr(String t, String b, String a, String pat) { return "{\"type\":\"minecraft:smithing_trim\",\"template\":" + t + ",\"base\":" + b + ",\"addition\":" + a + ",\"pattern\":\"minecraft:" + pat + "\"}"; }
    private static String q(String id) { return "\"minecraft:" + id + "\""; }

    /** Registry id order of the enchantment holders (the order of the fixture lookup); used for enchantClue and the oracle output. */
    public static java.util.List<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>> enchantOrder;
    private static net.minecraft.core.Registry<?> enchProxy;

    /** A net.minecraft.core.Registry view of the enchantment lookup (the lookup itself is not a Registry): lookups forward to
     *  the tag-bound HolderLookup, asHolderIdMap numbers the holders in listing order. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static synchronized net.minecraft.core.Registry<?> enchantmentRegistry() {
        if (enchProxy != null) return enchProxy;
        var base = provider.lookupOrThrow(Registries.ENCHANTMENT);
        enchantOrder = new ArrayList<>();
        base.listElements().forEach(h -> enchantOrder.add((net.minecraft.core.Holder) h));
        var idMap = new net.minecraft.core.IdMap<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>>() {
            @Override public int getId(net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment> h) {
                for (int i = 0; i < enchantOrder.size(); i++) if (enchantOrder.get(i).equals(h)) return i;
                return -1;
            }
            @Override public net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment> byId(int i) { return enchantOrder.get(i); }
            @Override public int size() { return enchantOrder.size(); }
            @Override public java.util.Iterator<net.minecraft.core.Holder<net.minecraft.world.item.enchantment.Enchantment>> iterator() { return enchantOrder.iterator(); }
        };
        enchProxy = (net.minecraft.core.Registry<?>) java.lang.reflect.Proxy.newProxyInstance(StationFixtures.class.getClassLoader(), new Class<?>[] {net.minecraft.core.Registry.class}, (proxy, m, args) -> {
            if (m.getName().equals("asHolderIdMap")) return idMap;
            if (m.getName().equals("key")) return Registries.ENCHANTMENT;
            try {
                Object res = base.getClass().getMethod(m.getName(), m.getParameterTypes()).invoke(base, args);
                if (m.getName().equals("get") && args != null && args.length == 1 && args[0] instanceof net.minecraft.tags.TagKey tk && res instanceof java.util.Optional<?> o && o.isPresent()) {
                    // a real Named set bound to the data pack tag order (the lookup hands out unbound placeholders)
                    var ctor = net.minecraft.core.HolderSet.Named.class.getDeclaredConstructor(net.minecraft.core.HolderOwner.class, net.minecraft.tags.TagKey.class);
                    ctor.setAccessible(true);
                    var named = ctor.newInstance(base, tk);
                    var bind = net.minecraft.core.HolderSet.Named.class.getDeclaredMethod("bind", java.util.List.class);
                    bind.setAccessible(true);
                    bind.invoke(named, GameFixtures.tagContents(base, "enchantment", tk.location().getPath()));
                    return java.util.Optional.of(named);
                }
                return res;
            }
            catch (java.lang.reflect.InvocationTargetException ite) { throw ite.getCause(); }
        });
        return enchProxy;
    }


    /**
     * Data pack style recipes {namespace, path, json} added on top of the jar recipes for `custom` cases. Level 1 uses ids acme:zz_*
     * (sorted after every jar recipe path); level 2 interleaves with the jar recipes (same path other namespace, paths that sort
     * between/before built-ins, `minecraft:` ids replacing built-ins of the same or another recipe type).
     */
    public static String[][] customRecipes(int level) {
        if (level == 2) return new String[][] {
            {"acme", "andesite_slab_from_andesite_stonecutting", st(q("andesite"), "emerald", 5)},
            {"zzz", "andesite_slab_from_andesite_stonecutting", st(q("andesite"), "diamond", 1)},
            {"minecraft", "stone_slab_from_stone_stonecutting", st(q("stone"), "gold_ingot", 7)},
            {"minecraft", "a_first", st(q("cobblestone"), "stick", 1)},
            {"acme", "m_middle", st("\"#minecraft:planks\"", "bone", 2)},
            {"minecraft", "polished_andesite_from_andesite_stonecutting", "{\"type\":\"minecraft:crafting_shapeless\",\"ingredients\":[\"minecraft:dirt\"],\"result\":{\"id\":\"minecraft:stick\",\"count\":1}}"},
            {"acme", "netherite_sword_smithing", tf(q("netherite_upgrade_smithing_template"), q("diamond_sword"), "\"#minecraft:netherite_tool_materials\"", "golden_sword", 1)},
            {"zzz", "netherite_pickaxe_smithing", tf(q("netherite_upgrade_smithing_template"), q("diamond_pickaxe"), q("netherite_ingot"), "stick", 2)},
            {"minecraft", "netherite_axe_smithing", tf(q("netherite_upgrade_smithing_template"), q("diamond_axe"), q("netherite_ingot"), "stick", 2)},
            {"acme", "coast_armor_trim_smithing_template_smithing_trim", tf(q("coast_armor_trim_smithing_template"), q("diamond_helmet"), "\"#minecraft:trim_materials\"", "iron_helmet", 1)},
            {"minecraft", "a_trim_first", tr(q("netherite_upgrade_smithing_template"), q("diamond_chestplate"), q("netherite_ingot"), "wild")},
            {"acme", "r_notemplate", "{\"type\":\"minecraft:smithing_transform\",\"base\":\"minecraft:iron_pickaxe\",\"addition\":\"minecraft:gold_ingot\",\"result\":{\"id\":\"minecraft:golden_pickaxe\"}}"},
            {"acme", "r_noadd", "{\"type\":\"minecraft:smithing_transform\",\"template\":\"minecraft:paper\",\"base\":\"minecraft:iron_axe\",\"result\":{\"id\":\"minecraft:golden_axe\"}}"},
            {"acme", "r_onlybase", "{\"type\":\"minecraft:smithing_transform\",\"base\":\"minecraft:iron_shovel\",\"result\":{\"id\":\"minecraft:golden_shovel\"}}"},
            {"acme", "q_comp", "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:granite\",\"result\":{\"id\":\"minecraft:diamond_sword\",\"count\":1,\"components\":{\"minecraft:custom_name\":\"Cut\",\"minecraft:damage\":7,\"minecraft:enchantments\":{\"minecraft:sharpness\":2}}}}"},
            {"acme", "q_tf", "{\"type\":\"minecraft:smithing_transform\",\"template\":\"minecraft:paper\",\"base\":\"minecraft:diamond_boots\",\"addition\":\"minecraft:gold_ingot\",\"result\":{\"id\":\"minecraft:golden_boots\",\"components\":{\"minecraft:custom_name\":\"Smithed\",\"minecraft:repair_cost\":4}}}"},
            {"acme", "zz_late_trim", tr(q("netherite_upgrade_smithing_template"), q("diamond_leggings"), q("netherite_ingot"), "wild")},
        };
        return new String[][] {
            {"acme", "zz_s1", st(q("dirt"), "diamond", 3)},
            {"acme", "zz_s2", st("\"#minecraft:logs\"", "stick", 4)},
            {"acme", "zz_s3", st(q("stone"), "emerald", 2)},
            {"acme", "zz_m1", tf(q("paper"), q("dirt"), q("gold_nugget"), "grass_block", 2)},
            {"acme", "zz_m2", tr(q("book"), "\"#minecraft:trimmable_armor\"", "\"#minecraft:trim_materials\"", "sentry")},
        };
    }

    public static net.minecraft.world.item.crafting.RecipeManager recipeManager() throws Exception { return recipeManager(0); }
    private static final java.util.Map<Integer, net.minecraft.world.item.crafting.RecipeManager> customManagers = new java.util.HashMap<>();

    /** A real RecipeManager holding the station recipes (stonecutting, smithing) of the jar in registry (path, namespace) order. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static synchronized net.minecraft.world.item.crafting.RecipeManager recipeManager(int custom) throws Exception {
        return build(custom, null);
    }

    private static final java.util.Map<String, net.minecraft.world.item.crafting.RecipeManager> packManagers = new java.util.HashMap<>();

    /** Every jar recipe plus the data pack recipes of `pack` (JSON array of [id, file text]); a pack id replaces a jar recipe of the same id. */
    public static synchronized net.minecraft.world.item.crafting.RecipeManager packManager(String pack) throws Exception {
        var cached = packManagers.get(pack);
        if (cached != null) return cached;
        var rm = build(100, com.google.gson.JsonParser.parseString(pack).getAsJsonArray());
        packManagers.put(pack, rm);
        return rm;
    }

    private static synchronized net.minecraft.world.item.crafting.RecipeManager build(int custom, JsonArray pack) throws Exception {
        if (pack == null && custom == 0 && recipeManager != null) return recipeManager;
        if (pack == null && custom != 0 && customManagers.containsKey(custom)) return customManagers.get(custom);
        var loc = SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
        TreeMap<String, net.minecraft.world.item.crafting.RecipeHolder<?>> out = new TreeMap<>();
        java.util.List<String[]> sources = new ArrayList<>();
        try (var zip = new java.util.zip.ZipFile(new java.io.File(loc.toURI()))) {
            for (var e : java.util.Collections.list(zip.entries())) {
                String n = e.getName();
                if (!n.startsWith("data/minecraft/recipe/") || !n.endsWith(".json")) continue;
                try (var r = new java.io.InputStreamReader(zip.getInputStream(e))) {
                    sources.add(new String[] {"minecraft", n.substring("data/minecraft/recipe/".length(), n.length() - 5), com.google.gson.JsonParser.parseReader(r).toString()});
                }
            }
        }
        if (pack != null) for (JsonElement pe : pack) {
            String id = pe.getAsJsonArray().get(0).getAsString();
            int colon = id.indexOf(':');
            sources.add(new String[] {id.substring(0, colon), id.substring(colon + 1), pe.getAsJsonArray().get(1).getAsString()});
        }
        if (custom != 0 && custom != 100 && custom != 200) for (String[] c : customRecipes(custom)) sources.add(new String[] {c[0], c[1], c[2]});
        for (String[] src : sources) {
            JsonElement json = com.google.gson.JsonParser.parseString(src[2]);
            String type = json.getAsJsonObject().get("type").getAsString();
            // only the station recipe types (crafting recipes are not needed by these menus)
            boolean station = custom == 100 || (custom == 200 && type.equals("minecraft:brewing")) || type.equals("minecraft:stonecutting") || type.equals("minecraft:smithing_transform") || type.equals("minecraft:smithing_trim");
            // a data pack file replaces a jar recipe with the same identifier whatever its type
            if (!station) { out.remove(src[1] + "\u0000" + src[0]); continue; }
            var recipe = net.minecraft.world.item.crafting.Recipe.DIRECT_CODEC.parse(ops, json).getOrThrow();
            var key = net.minecraft.resources.ResourceKey.create(Registries.RECIPE, net.minecraft.resources.Identifier.fromNamespaceAndPath(src[0], src[1]));
            // Identifier.compareTo: path first, then namespace
            out.put(src[1] + "\u0000" + src[0], new net.minecraft.world.item.crafting.RecipeHolder(key, recipe));
        }
        var reg = new net.minecraft.core.MappedRegistry<net.minecraft.world.item.crafting.Recipe<?>>(Registries.RECIPE, com.mojang.serialization.Lifecycle.stable());
        for (var h : out.values()) net.minecraft.core.Registry.register(reg, (net.minecraft.resources.ResourceKey) h.id(), (net.minecraft.world.item.crafting.Recipe) h.value());
        reg.freeze();
        java.util.List<net.minecraft.core.HolderLookup.RegistryLookup<?>> lookups = new ArrayList<>();
        provider.listRegistryKeys().forEach(k -> lookups.add(provider.lookupOrThrow((net.minecraft.resources.ResourceKey) k)));
        lookups.add(reg);
        var rm = new net.minecraft.world.item.crafting.RecipeManager(net.minecraft.core.HolderLookup.Provider.create(lookups.stream()));
        rm.finalizeRecipeLoading(net.minecraft.world.flag.FeatureFlags.VANILLA_SET);
        if (pack != null) return rm;
        if (custom != 0) { customManagers.put(custom, rm); return rm; }
        return recipeManager = rm;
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
        var bp = s.get(DataComponents.BANNER_PATTERNS);
        if (bp != null && !bp.layers().isEmpty()) {
            JsonArray a = new JsonArray();
            for (var l : bp.layers()) { JsonArray e = new JsonArray(); e.add(l.pattern().getRegisteredName()); e.add(l.color().getName()); a.add(e); }
            o.add("banner", a);
        }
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
