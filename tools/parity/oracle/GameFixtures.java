import java.lang.reflect.*;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;

/**
 * Helpers to call vanilla instance methods without a running server: objects are allocated with
 * {@code Unsafe.allocateInstance} (no constructor, all fields zero/null) and only the fields a tested method
 * touches are filled in. Only usable for methods whose code path is known to stay inside that state.
 */
public final class GameFixtures {
    public static final sun.misc.Unsafe U;
    static {
        try {
            var f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            U = (sun.misc.Unsafe) f.get(null);
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    @SuppressWarnings("unchecked")
    public static <T> T alloc(Class<T> c) {
        try { return (T) U.allocateInstance(c); } catch (Exception e) { throw new RuntimeException(e); }
    }

    public static void set(Object o, Class<?> declaring, String field, Object value) {
        try {
            Field f = declaring.getDeclaredField(field);
            f.setAccessible(true);
            f.set(o, value);
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    public static Object get(Object o, Class<?> declaring, String field) {
        try {
            Field f = declaring.getDeclaredField(field);
            f.setAccessible(true);
            return f.get(o);
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static void def(SynchedEntityData.Builder b, String accessor, Object value) throws Exception {
        Field f = Entity.class.getDeclaredField(accessor);
        f.setAccessible(true);
        b.define((net.minecraft.network.syncher.EntityDataAccessor) f.get(null), value);
    }

    /** A ServerPlayer with working synched entity data and a seeded RNG; no level, no attributes, no inventory. */
    public static ServerPlayer player() {
        try {
            ServerPlayer p = alloc(ServerPlayer.class);
            var b = new SynchedEntityData.Builder(p);
            def(b, "DATA_SHARED_FLAGS_ID", (byte) 0);
            def(b, "DATA_AIR_SUPPLY_ID", 300);
            def(b, "DATA_CUSTOM_NAME_VISIBLE", false);
            def(b, "DATA_CUSTOM_NAME", java.util.Optional.empty());
            def(b, "DATA_SILENT", false);
            def(b, "DATA_NO_GRAVITY", false);
            def(b, "DATA_POSE", net.minecraft.world.entity.Pose.STANDING);
            def(b, "DATA_TICKS_FROZEN", 0);
            Method m = Player.class.getDeclaredMethod("defineSynchedData", SynchedEntityData.Builder.class);
            m.setAccessible(true);
            m.invoke(p, b);
            set(p, Entity.class, "entityData", b.build());
            set(p, Entity.class, "random", net.minecraft.util.RandomSource.create(0));
            return p;
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    /** Binds the default data components of items/blocks/entities (vanilla does this after loading the datapack registries). */
    public static net.minecraft.core.HolderLookup.Provider bindComponents() {
        var provider = net.minecraft.data.registries.VanillaRegistries.createWorldLookup();
        // 26.4: component initializers resolve entity and item tags, so the built-in registries (with bound tags) answer for them
        bindTags(net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE, "entity_type");
        bindTags();
        java.util.List<net.minecraft.core.HolderLookup.RegistryLookup<?>> lookups = new java.util.ArrayList<>();
        provider.listRegistryKeys().forEach(k -> {
            var builtin = net.minecraft.core.registries.BuiltInRegistries.REGISTRY.get(((net.minecraft.resources.ResourceKey) k).identifier());
            lookups.add(builtin.isPresent() ? (net.minecraft.core.HolderLookup.RegistryLookup<?>) builtin.get().value() : provider.lookupOrThrow((net.minecraft.resources.ResourceKey) k));
        });
        for (var p : net.minecraft.core.registries.BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(net.minecraft.core.HolderLookup.Provider.create(lookups.stream()))) p.apply();
        return provider;
    }

    /**
     * Binds the block (and item) tags from the vanilla jar's data pack so tool rules / tag predicates work
     * (vanilla does this when it loads the data pack). Nested "#tag" references are resolved recursively.
     */
    public static void bindTags() {
        bindTags(net.minecraft.core.registries.BuiltInRegistries.BLOCK, "block");
        bindTags(net.minecraft.core.registries.BuiltInRegistries.ITEM, "item");
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void bindTags(net.minecraft.core.Registry reg, String dir) {
        try {
            var loc = net.minecraft.SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
            java.util.Map<String, com.google.gson.JsonObject> raw = new java.util.HashMap<>();
            try (var zip = new java.util.zip.ZipFile(new java.io.File(loc.toURI()))) {
                String prefix = "data/minecraft/tags/" + dir + "/";
                for (var e : java.util.Collections.list(zip.entries())) {
                    String n = e.getName();
                    if (n.startsWith(prefix) && n.endsWith(".json")) {
                        String tag = n.substring(prefix.length(), n.length() - 5);
                        try (var r = new java.io.InputStreamReader(zip.getInputStream(e))) {
                            raw.put(tag, com.google.gson.JsonParser.parseReader(r).getAsJsonObject());
                        }
                    }
                }
            }
            java.util.Map<net.minecraft.tags.TagKey, java.util.List<net.minecraft.core.Holder>> out = new java.util.HashMap<>();
            for (String tag : raw.keySet()) {
                java.util.LinkedHashSet<net.minecraft.core.Holder> acc = new java.util.LinkedHashSet<>();
                resolve(reg, raw, tag, acc, new java.util.HashSet<>());
                out.put(net.minecraft.tags.TagKey.create(reg.key(), net.minecraft.resources.Identifier.withDefaultNamespace(tag)), new java.util.ArrayList<>(acc));
            }
            ((net.minecraft.core.MappedRegistry) reg).prepareTagReload(new net.minecraft.tags.TagLoader.LoadResult(reg.key(), out)).apply();
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    /**
     * Binds jar tags directly onto the holder references of a (datapack) registry lookup that is not a MappedRegistry
     * (e.g. the enchantment registry of VanillaRegistries.createWorldLookup()).
     */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void bindReferenceTags(net.minecraft.core.HolderLookup.RegistryLookup lookup, String dir) {
        try {
            var loc = net.minecraft.SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
            java.util.Map<String, com.google.gson.JsonObject> raw = new java.util.HashMap<>();
            try (var zip = new java.util.zip.ZipFile(new java.io.File(loc.toURI()))) {
                String prefix = "data/minecraft/tags/" + dir + "/";
                for (var e : java.util.Collections.list(zip.entries())) {
                    String n = e.getName();
                    if (n.startsWith(prefix) && n.endsWith(".json")) {
                        try (var r = new java.io.InputStreamReader(zip.getInputStream(e))) {
                            raw.put(n.substring(prefix.length(), n.length() - 5), com.google.gson.JsonParser.parseReader(r).getAsJsonObject());
                        }
                    }
                }
            }
            java.util.Map<Object, java.util.List<net.minecraft.tags.TagKey>> perHolder = new java.util.IdentityHashMap<>();
            java.util.List<net.minecraft.core.Holder.Reference> all = new java.util.ArrayList<>();
            lookup.listElements().forEach(h -> { all.add((net.minecraft.core.Holder.Reference) h); perHolder.put(h, new java.util.ArrayList<>()); });
            for (String tag : raw.keySet()) {
                java.util.LinkedHashSet<net.minecraft.core.Holder> acc = new java.util.LinkedHashSet<>();
                resolveLookup(lookup, raw, tag, acc, new java.util.HashSet<>());
                var key = net.minecraft.tags.TagKey.create(lookup.key(), net.minecraft.resources.Identifier.withDefaultNamespace(tag));
                for (var h : acc) perHolder.get(h).add(key);
            }
            var m = net.minecraft.core.Holder.Reference.class.getDeclaredMethod("bindTags", java.util.Collection.class);
            m.setAccessible(true);
            for (var h : all) m.invoke(h, perHolder.get(h));
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    /** Holders of one data pack tag (nested tags flattened), in listed order. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static java.util.List<net.minecraft.core.Holder> tagContents(net.minecraft.core.HolderLookup.RegistryLookup lookup, String dir, String tag) {
        try {
            var loc = net.minecraft.SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
            java.util.Map<String, com.google.gson.JsonObject> raw = new java.util.HashMap<>();
            try (var zip = new java.util.zip.ZipFile(new java.io.File(loc.toURI()))) {
                String prefix = "data/minecraft/tags/" + dir + "/";
                for (var e : java.util.Collections.list(zip.entries())) {
                    String n = e.getName();
                    if (n.startsWith(prefix) && n.endsWith(".json")) {
                        try (var r = new java.io.InputStreamReader(zip.getInputStream(e))) {
                            raw.put(n.substring(prefix.length(), n.length() - 5), com.google.gson.JsonParser.parseReader(r).getAsJsonObject());
                        }
                    }
                }
            }
            java.util.LinkedHashSet<net.minecraft.core.Holder> acc = new java.util.LinkedHashSet<>();
            resolveLookup(lookup, raw, tag, acc, new java.util.HashSet<>());
            return new java.util.ArrayList<>(acc);
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static void resolveLookup(net.minecraft.core.HolderLookup.RegistryLookup reg, java.util.Map<String, com.google.gson.JsonObject> raw, String tag,
                                      java.util.Set<net.minecraft.core.Holder> acc, java.util.Set<String> seen) {
        if (!seen.add(tag)) return;
        var obj = raw.get(tag);
        if (obj == null) return;
        for (var el : obj.getAsJsonArray("values")) {
            String v = el.isJsonObject() ? el.getAsJsonObject().get("id").getAsString() : el.getAsString();
            if (v.startsWith("#")) resolveLookup(reg, raw, v.substring(1).replace("minecraft:", ""), acc, seen);
            else {
                var h = reg.get(net.minecraft.resources.ResourceKey.create(reg.key(), net.minecraft.resources.Identifier.parse(v)));
                if (h.isPresent()) acc.add((net.minecraft.core.Holder) h.get());
            }
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static void resolve(net.minecraft.core.Registry reg, java.util.Map<String, com.google.gson.JsonObject> raw, String tag,
                                java.util.Set<net.minecraft.core.Holder> acc, java.util.Set<String> seen) {
        if (!seen.add(tag)) return;
        var obj = raw.get(tag);
        if (obj == null) return;
        for (var el : obj.getAsJsonArray("values")) {
            String v = el.isJsonObject() ? el.getAsJsonObject().get("id").getAsString() : el.getAsString();
            if (v.startsWith("#")) resolve(reg, raw, v.substring(1).replace("minecraft:", ""), acc, seen);
            else {
                var h = reg.get(net.minecraft.resources.Identifier.parse(v));
                if (h.isPresent()) acc.add((net.minecraft.core.Holder) h.get());
            }
        }
    }

    /** A player with attributes, an effect map and an inventory (still no level). */
    public static ServerPlayer playerWithInventory() {
        ServerPlayer p = player();
        try {
            set(p, net.minecraft.world.entity.LivingEntity.class, "attributes",
                new net.minecraft.world.entity.ai.attributes.AttributeMap(Player.createAttributes().build()));
            set(p, net.minecraft.world.entity.LivingEntity.class, "activeEffects", new java.util.HashMap<>());
            set(p, Player.class, "inventory", new net.minecraft.world.entity.player.Inventory(p, new net.minecraft.world.entity.EntityEquipment()));
            set(p, Entity.class, "fluidInteraction", new net.minecraft.world.entity.EntityFluidInteraction());
        } catch (Exception e) { throw new RuntimeException(e); }
        return p;
    }

    public static String f(float v) { return String.format("0x%08x", v != v ? 0x7fc00000 : Float.floatToIntBits(v)); }
    public static String d(double v) { return String.format("0x%016x", v != v ? 0x7ff8000000000000L : Double.doubleToLongBits(v)); }
    public static float F(String s) { return Float.intBitsToFloat((int) Long.parseLong(s.substring(2), 16)); }
    public static double D(String s) { return Double.longBitsToDouble(Long.parseUnsignedLong(s.substring(2), 16)); }
}
