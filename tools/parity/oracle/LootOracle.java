import io.netty.buffer.Unpooled;
import java.io.*;
import java.util.*;
import java.util.*;
import java.util.concurrent.Executor;
import java.util.stream.Collectors;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.Tag;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;

/** Generates loot with vanilla. Corpus lines: "<table path> <seed> <ctx>" where ctx = chest | block:<block>[:<tool item>] |
 *  entity:<type>[:killed_by_player]. Output: "<line>|<json array of generated stacks (ItemStack codec)>" or "ERR ...". */
public class LootOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var rm = new MultiPackResourceManager(PackType.SERVER_DATA, List.<net.minecraft.server.packs.PackResources>of(ServerPacksSource.createVanillaPackSource().fullResources()));
        LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
        Executor ex = Runnable::run;
        var pending = net.minecraft.tags.TagLoader.loadTagsForExistingRegistries(rm, layers.getLayer(RegistryLayer.STATIC));
        List<HolderLookup.RegistryLookup<?>> lookups = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLD), pending);
        RegistryAccess.Frozen world = RegistryDataLoader.load(rm, lookups, RegistryDataLoader.WORLD_REGISTRIES, ex).join();
        layers = layers.replaceFrom(RegistryLayer.WORLD, world);
        List<HolderLookup.RegistryLookup<?>> l2 = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.DIMENSIONS), pending);
        RegistryAccess.Frozen dims = RegistryDataLoader.load(rm, l2, RegistryDataLoader.DIMENSION_REGISTRIES, ex).join();
        layers = layers.replaceFrom(RegistryLayer.DIMENSIONS, dims);
        var rel = net.minecraft.server.ReloadableServerRegistries.reload(layers, pending, rm, ex).join();
        layers = rel.layers();
        for (var pt : pending) pt.apply();
        for (var pt : pending) pt.apply();
        var access = layers.compositeAccess();
        for (var pc : net.minecraft.core.registries.BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(access)) pc.apply();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        var ops = access.createSerializationContext(com.mojang.serialization.JsonOps.INSTANCE);
        var level = GameFixtures.alloc(net.minecraft.server.level.ServerLevel.class);
        GameFixtures.set(level, net.minecraft.world.level.Level.class, "registryAccess", access);
        GameFixtures.set(level, net.minecraft.world.level.Level.class, "dimensionTypeRegistration",
            access.lookupOrThrow(net.minecraft.core.registries.Registries.DIMENSION_TYPE).getOrThrow(net.minecraft.world.level.dimension.BuiltinDimensionTypes.OVERWORLD));
        var holder = new net.minecraft.server.ReloadableServerRegistries.Holder(rel.lookupWithUpdatedTags());
        var srvRes = GameFixtures.alloc(net.minecraft.server.ReloadableServerResources.class);
        GameFixtures.set(srvRes, net.minecraft.server.ReloadableServerResources.class, "fullRegistryHolder", holder);
        var rc = Class.forName("net.minecraft.server.MinecraftServer$ReloadableResources").getDeclaredConstructors()[0];
        rc.setAccessible(true);
        var resources = rc.newInstance(rm, srvRes);
        var server = GameFixtures.alloc(net.minecraft.server.dedicated.DedicatedServer.class);
        GameFixtures.set(server, net.minecraft.server.MinecraftServer.class, "resources", resources);
        Object wd = java.lang.reflect.Proxy.newProxyInstance(LootOracle.class.getClassLoader(), new Class[]{net.minecraft.world.level.storage.WorldData.class}, (pr, m, ar) -> {
            if (m.getName().equals("enabledFeatures")) return net.minecraft.world.flag.FeatureFlags.VANILLA_SET;
            throw new UnsupportedOperationException(m.getName());
        });
        GameFixtures.set(server, net.minecraft.server.MinecraftServer.class, "worldData", wd);
        GameFixtures.set(level, net.minecraft.server.level.ServerLevel.class, "server", server);
        var tables = rel.lookupWithUpdatedTags().lookupOrThrow(net.minecraft.core.registries.Registries.LOOT_TABLE);
        for (String l : java.nio.file.Files.readAllLines(java.nio.file.Path.of(a[0]))) {
            if (l.isBlank()) continue;
            String[] p = l.trim().split(" ");
            try {
                var key = net.minecraft.resources.ResourceKey.create(net.minecraft.core.registries.Registries.LOOT_TABLE, net.minecraft.resources.Identifier.withDefaultNamespace(p[0]));
                var table = tables.getOrThrow(key).value();
                // Inline variants exercise optional include/exclude semantics against
                // the actual function codec, rather than a duplicate Java algorithm.
                if (p.length > 3) {
                    String fields = switch (p[3]) {
                        case "all" -> "";
                        case "empty" -> ",\"include\":[]";
                        case "name" -> ",\"include\":[\"minecraft:custom_name\"]";
                        case "exclude_name" -> ",\"exclude\":[\"minecraft:custom_name\"]";
                        case "both" -> ",\"include\":[\"minecraft:custom_name\",\"minecraft:damage\"],\"exclude\":[\"minecraft:custom_name\"]";
                        default -> throw new IllegalArgumentException(p[3]);
                    };
                    String json = "{\"type\":\"minecraft:block\",\"pools\":[{\"rolls\":1,\"entries\":[{\"type\":\"minecraft:item\",\"name\":\"minecraft:chest\",\"modifier\":{\"type\":\"minecraft:copy_components\",\"source\":\"block_entity\"" + fields + "}}]}]}";
                    table = net.minecraft.world.level.storage.loot.LootTable.DIRECT_CODEC.parse(ops, com.google.gson.JsonParser.parseString(json)).getOrThrow();
                }
                var b = new net.minecraft.world.level.storage.loot.LootParams.Builder(level);
                String[] c = p[2].split(":");
                var origin = new net.minecraft.world.phys.Vec3(10.5, 64, -3.5);
                net.minecraft.world.level.storage.loot.LootParams params;
                if (c[0].equals("fill")) {
                    // LootTable.fill(container, params, seed): getRandomItems + slot shuffle/split on the same random stream
                    int size = Integer.parseInt(c[1]);
                    var cont = new net.minecraft.world.SimpleContainer(size);
                    for (int i = 2; i + 1 < c.length; i += 2) cont.setItem(Integer.parseInt(c[i]), new net.minecraft.world.item.ItemStack(net.minecraft.core.registries.BuiltInRegistries.ITEM.getValue(net.minecraft.resources.Identifier.withDefaultNamespace(c[i + 1]))));
                    var fp = b.withParameter(net.minecraft.world.level.storage.loot.parameters.LootContextParams.ORIGIN, origin)
                        .create(net.minecraft.world.level.storage.loot.parameters.LootContextParamSets.CHEST);
                    table.fill(cont, fp, Long.parseLong(p[1]));
                    StringBuilder fsb = new StringBuilder("[");
                    for (int i = 0; i < size; i++) {
                        var it = cont.getItem(i);
                        if (it.isEmpty()) continue;
                        fsb.append("[").append(i).append(",").append(net.minecraft.world.item.ItemStack.CODEC.encodeStart(ops, it).result().map(Object::toString).orElse("\"ERR\"")).append("],");
                    }
                    out.println(l.trim() + "|" + fsb + "]");
                    continue;
                }
                if (c[0].equals("chest")) {
                    params = b.withParameter(net.minecraft.world.level.storage.loot.parameters.LootContextParams.ORIGIN, origin)
                        .create(net.minecraft.world.level.storage.loot.parameters.LootContextParamSets.CHEST);
                } else if (c[0].equals("block")) {
                    var blk = net.minecraft.core.registries.BuiltInRegistries.BLOCK.getValue(net.minecraft.resources.Identifier.withDefaultNamespace(c[1]));
                    var tool = c.length > 2 ? new net.minecraft.world.item.ItemStack(net.minecraft.core.registries.BuiltInRegistries.ITEM.getValue(net.minecraft.resources.Identifier.withDefaultNamespace(c[2]))) : net.minecraft.world.item.ItemStack.EMPTY;
                    if (p.length > 3) {
                        var be = new net.minecraft.world.level.block.entity.ChestBlockEntity(net.minecraft.core.BlockPos.ZERO, blk.defaultBlockState());
                        be.setComponents(net.minecraft.core.component.DataComponentMap.builder()
                            .set(net.minecraft.core.component.DataComponents.CUSTOM_NAME, net.minecraft.network.chat.Component.literal("Loot source"))
                            .set(net.minecraft.core.component.DataComponents.DAMAGE, 7)
                            .build());
                        GameFixtures.set(be, net.minecraft.world.level.block.entity.BaseContainerBlockEntity.class, "name", net.minecraft.network.chat.Component.literal("Loot source"));
                        b.withParameter(net.minecraft.world.level.storage.loot.parameters.LootContextParams.BLOCK_ENTITY, be);
                    }
                    params = b.withParameter(net.minecraft.world.level.storage.loot.parameters.LootContextParams.ORIGIN, origin)
                        .withParameter(net.minecraft.world.level.storage.loot.parameters.LootContextParams.BLOCK_STATE, blk.defaultBlockState())
                        .withParameter(net.minecraft.world.level.storage.loot.parameters.LootContextParams.TOOL, tool)
                        .create(net.minecraft.world.level.storage.loot.parameters.LootContextParamSets.BLOCK);
                } else throw new IllegalArgumentException("ctx " + p[2]);
                var items = table.getRandomItems(params, Long.parseLong(p[1]));
                StringBuilder sb = new StringBuilder("[");
                for (var it : items) {
                    if (it.isEmpty()) continue;
                    var r = net.minecraft.world.item.ItemStack.CODEC.encodeStart(ops, it);
                    sb.append(r.result().map(Object::toString).orElse("\"ERR\"")).append(',');
                }
                out.println(l.trim() + "|" + sb + "]");
            } catch (Throwable t) {
                if (System.getenv("PARITY_TRACE") != null) t.printStackTrace(); out.println(l.trim() + "|ERR " + t.getClass().getSimpleName() + " " + String.valueOf(t.getMessage()).replace('\n', ' '));
            }
        }
        out.flush();
    }
}
