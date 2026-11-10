import io.netty.buffer.Unpooled;
import java.io.*;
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

/** Loads the vanilla datapack registries and prints what the server sends in registry_data packets (no known packs):
 *  "<registry>|<entry id>|<hex of nameless network NBT>" in send order. */
public class RegistrySyncOracle {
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
        for (var pt : pending) pt.apply();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        RegistrySynchronization.packRegistries(layers.compositeAccess().createSerializationContext(NbtOps.INSTANCE), layers.compositeAccess(), Set.of(), (key, entries) -> {
            for (var e : entries) {
                String hex = "-";
                if (e.data().isPresent()) {
                    FriendlyByteBuf b = new FriendlyByteBuf(Unpooled.buffer());
                    b.writeNbt(e.data().get());
                    StringBuilder sb = new StringBuilder();
                    for (int i = 0; i < b.writerIndex(); i++) sb.append(String.format("%02x", b.getUnsignedByte(i)));
                    hex = sb.toString();
                }
                out.println(key.identifier() + "|" + e.id() + "|" + hex);
            }
        });
        out.flush();
    }
}
