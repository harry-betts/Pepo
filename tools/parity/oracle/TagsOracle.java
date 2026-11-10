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

/** Tags as sent in update_tags: "<registry>|<tag id>|<comma separated protocol ids>". */
public class TagsOracle {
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
        var m = net.minecraft.tags.TagNetworkSerialization.serializeTagsToNetwork(layers);
        List<String> lines = new ArrayList<>();
        for (var e : m.entrySet()) {
            for (var t : e.getValue().tags().entrySet()) {
                StringBuilder sb = new StringBuilder();
                for (int i : t.getValue()) sb.append(i).append(',');
                lines.add(e.getKey().identifier().getPath() + "|" + t.getKey() + "|" + sb);
            }
            if (e.getValue().tags().isEmpty()) lines.add(e.getKey().identifier().getPath() + "|-|");
        }
        Collections.sort(lines);
        lines.forEach(out::println);
        out.flush();
    }
}
