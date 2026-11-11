import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.io.*;
import java.util.*;
import java.util.function.Function;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.handshake.HandshakeProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.network.protocol.status.StatusProtocols;
import net.minecraft.server.Bootstrap;

/**
 * Generates valid packet encodings by decoding pseudo-random "small" byte strings with the vanilla codecs.
 * Output per success: "<dir> <state> <id> <name> <hex of canonical re-encoding (id + payload)>".
 * Args: <corpus> gen [direction] | <file> check. Check mode reads lines "<dir> <state> <hex>" (Pumpkin-written packets incl. id),
 * decodes them with vanilla and prints "ok <canonical hex>" or "ERR <exception>" (+ "TRAILING n" when bytes are left).
 */
public class PacketSamplesOracle {
    static final int PER_PACKET = 8;
    static final int ATTEMPTS = 6000;
    static RegistryAccess access;
    static Map<String, ProtocolInfo<?>> infos = new LinkedHashMap<>();
    static Map<String, ProtocolInfo.Details> details = new LinkedHashMap<>();

    static void reg(String dir, String state, ProtocolInfo<?> info, ProtocolInfo.DetailsProvider p) {
        infos.put(dir + " " + state, info);
        details.put(dir + " " + state, p.details());
    }

    static String hex(ByteBuf b, int from, int to) {
        StringBuilder sb = new StringBuilder();
        for (int i = from; i < to; i++) sb.append(String.format("%02x", b.getUnsignedByte(i)));
        return sb.toString();
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static ProtocolInfo<?> bindGame(boolean server) {
        Function<ByteBuf, RegistryFriendlyByteBuf> dec = RegistryFriendlyByteBuf.decorator(access);
        if (server) {
            return GameProtocols.SERVERBOUND_TEMPLATE.bind(dec, new GameProtocols.Context() {
                public boolean hasInfiniteMaterials() { return true; }
                public boolean canUseCommandBlocks() { return true; }
            });
        }
        return GameProtocols.CLIENTBOUND_TEMPLATE.bind(dec);
    }

    /** Static + datapack (world/dimension) registries with tags and default components bound, like a running server. */
    static RegistryAccess loadAccess() throws Exception {
        var rm = new net.minecraft.server.packs.resources.MultiPackResourceManager(net.minecraft.server.packs.PackType.SERVER_DATA,
            List.<net.minecraft.server.packs.PackResources>of(net.minecraft.server.packs.repository.ServerPacksSource.createVanillaPackSource().fullResources()));
        var layers = net.minecraft.server.RegistryLayer.createRegistryAccess();
        java.util.concurrent.Executor ex = Runnable::run;
        var pending = net.minecraft.tags.TagLoader.loadTagsForExistingRegistries(rm, layers.getLayer(net.minecraft.server.RegistryLayer.STATIC));
        var lookups = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(net.minecraft.server.RegistryLayer.WORLD), pending);
        var world = net.minecraft.resources.RegistryDataLoader.load(rm, lookups, net.minecraft.resources.RegistryDataLoader.WORLD_REGISTRIES, ex).join();
        layers = layers.replaceFrom(net.minecraft.server.RegistryLayer.WORLD, world);
        var l2 = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(net.minecraft.server.RegistryLayer.DIMENSIONS), pending);
        var dims = net.minecraft.resources.RegistryDataLoader.load(rm, l2, net.minecraft.resources.RegistryDataLoader.DIMENSION_REGISTRIES, ex).join();
        layers = layers.replaceFrom(net.minecraft.server.RegistryLayer.DIMENSIONS, dims);
        for (var pt : pending) pt.apply();
        var acc = layers.compositeAccess();
        for (var pc : BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(acc)) pc.apply();
        return acc;
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        access = loadAccess();
        reg("serverbound", "handshake", HandshakeProtocols.SERVERBOUND_TEMPLATE.bind(FriendlyByteBuf::new), HandshakeProtocols.SERVERBOUND_TEMPLATE);
        reg("serverbound", "status", StatusProtocols.SERVERBOUND_TEMPLATE.bind(FriendlyByteBuf::new), StatusProtocols.SERVERBOUND_TEMPLATE);
        reg("clientbound", "status", StatusProtocols.CLIENTBOUND_TEMPLATE.bind(FriendlyByteBuf::new), StatusProtocols.CLIENTBOUND_TEMPLATE);
        reg("serverbound", "login", LoginProtocols.SERVERBOUND_TEMPLATE.bind(FriendlyByteBuf::new), LoginProtocols.SERVERBOUND_TEMPLATE);
        reg("clientbound", "login", LoginProtocols.CLIENTBOUND_TEMPLATE.bind(FriendlyByteBuf::new), LoginProtocols.CLIENTBOUND_TEMPLATE);
        reg("serverbound", "configuration", ConfigurationProtocols.SERVERBOUND_TEMPLATE.bind(FriendlyByteBuf::new), ConfigurationProtocols.SERVERBOUND_TEMPLATE);
        reg("clientbound", "configuration", ConfigurationProtocols.CLIENTBOUND_TEMPLATE.bind(FriendlyByteBuf::new), ConfigurationProtocols.CLIENTBOUND_TEMPLATE);
        reg("serverbound", "play", bindGame(true), GameProtocols.SERVERBOUND_TEMPLATE);
        reg("clientbound", "play", bindGame(false), GameProtocols.CLIENTBOUND_TEMPLATE);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        if (a.length >= 2 && a[1].equals("check")) { check(a[0], out); out.flush(); return; }
        String only = a.length >= 3 ? a[2] : null; // optional direction filter
        for (var e : infos.entrySet()) {
            String[] ds = e.getKey().split(" ");
            if (only != null && !ds[0].equals(only)) continue;
            List<int[]> ids = new ArrayList<>();
            List<String> names = new ArrayList<>();
            details.get(e.getKey()).listPackets((t, id) -> { ids.add(new int[]{id}); names.add(t.id().toString()); });
            for (int k = 0; k < ids.size(); k++) {
                int id = ids.get(k)[0];
                Random r = new Random(0x9E3779B97F4A7C15L ^ ((long) id << 8) ^ e.getKey().hashCode());
                Set<String> seen = new LinkedHashSet<>();
                for (int att = 0; att < ATTEMPTS && seen.size() < PER_PACKET; att++) {
                    int len = r.nextInt(80);
                    ByteBuf b = Unpooled.buffer();
                    new FriendlyByteBuf(b).writeVarInt(id);
                    int mode = att % 5;
                    for (int i = 0; i < len; i++) {
                        int v;
                        switch (mode) {
                            case 0: v = r.nextInt(3); break;
                            case 1: v = r.nextInt(8); break;
                            case 2: v = r.nextInt(100) < 85 ? r.nextInt(128) : r.nextInt(256); break;
                            case 3: v = r.nextInt(256); break;
                            default: v = r.nextInt(100) < 70 ? "abcdefgh:_/.".charAt(r.nextInt(12)) : r.nextInt(4); break;
                        }
                        b.writeByte(v);
                    }
                    int start = b.readerIndex();
                    try {
                        @SuppressWarnings({"unchecked", "rawtypes"})
                        Packet<?> p = (Packet<?>) ((ProtocolInfo) e.getValue()).codec().decode(b);
                        int used = b.readerIndex();
                        ByteBuf re = Unpooled.buffer();
                        @SuppressWarnings({"unchecked", "rawtypes"})
                        var c = (net.minecraft.network.codec.StreamCodec) ((ProtocolInfo) e.getValue()).codec();
                        c.encode(re, p);
                        String canon = hex(re, 0, re.writerIndex());
                        String orig = hex(b, start, used);
                        // keep only samples whose canonical form equals the consumed bytes (non canonical ones are
                        // varint padding / bool != 0,1 and uninteresting)
                        if (!canon.equals(orig)) {
                            ByteBuf b2 = Unpooled.wrappedBuffer(HexFormat.of().parseHex(canon));
                            Packet<?> p2 = (Packet<?>) ((ProtocolInfo) e.getValue()).codec().decode(b2);
                            ByteBuf re2 = Unpooled.buffer();
                            c.encode(re2, p2);
                            if (b2.readableBytes() != 0 || !hex(re2, 0, re2.writerIndex()).equals(canon)) continue;
                        }
                        seen.add(canon);
                    } catch (Throwable t) {
                    }
                }
                for (String s : seen) out.println(e.getKey() + " " + id + " " + names.get(k) + " " + s);
                if (seen.isEmpty()) out.println(e.getKey() + " " + id + " " + names.get(k) + " NONE");
            }
        }
        out.flush();
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static void check(String file, PrintStream out) throws Exception {
        for (String l : java.nio.file.Files.readAllLines(java.nio.file.Path.of(file))) {
            if (l.isBlank()) continue;
            String[] p = l.trim().split(" ");
            ProtocolInfo info = infos.get(p[0] + " " + p[1]);
            byte[] bytes = HexFormat.of().parseHex(p[2]);
            ByteBuf b = Unpooled.wrappedBuffer(bytes);
            try {
                Object pk = info.codec().decode(b);
                int left = b.readableBytes();
                ByteBuf re = Unpooled.buffer();
                ((net.minecraft.network.codec.StreamCodec) info.codec()).encode(re, pk);
                String canonical = hex(re, 0, re.writerIndex());
                if (left == 0 && canonical.equals(HexFormat.of().formatHex(bytes))) {
                    out.println("ok " + canonical);
                    continue;
                }
                if (left == 0) {
                    ByteBuf canonicalInput = Unpooled.wrappedBuffer(HexFormat.of().parseHex(canonical));
                    Object canonicalPacket = info.codec().decode(canonicalInput);
                    if (canonicalInput.readableBytes() == 0 && semanticallyEqual(pk, canonicalPacket)) {
                        out.println("same " + canonical);
                        continue;
                    }
                }
                out.println((left > 0 ? "TRAILING" + left + " " : "different ") + canonical);
            } catch (Throwable t) {
                out.println("ERR " + t.getClass().getSimpleName() + ": " + String.valueOf(t.getMessage()).replace('\n', ' '));
            }
        }
    }

    /** Packet records compare ordinary fields; ItemStack needs vanilla's component-aware comparison. */
    static boolean semanticallyEqual(Object a, Object b) {
        if (a instanceof net.minecraft.network.protocol.game.ClientboundContainerSetSlotPacket x
                && b instanceof net.minecraft.network.protocol.game.ClientboundContainerSetSlotPacket y) {
            return x.getContainerId() == y.getContainerId()
                && x.getStateId() == y.getStateId()
                && x.getSlot() == y.getSlot()
                && net.minecraft.world.item.ItemStack.matches(x.getItem(), y.getItem());
        }
        if (a instanceof net.minecraft.network.protocol.game.ClientboundSetCursorItemPacket x
                && b instanceof net.minecraft.network.protocol.game.ClientboundSetCursorItemPacket y) {
            return net.minecraft.world.item.ItemStack.matches(x.contents(), y.contents());
        }
        if (a instanceof net.minecraft.network.protocol.game.ClientboundContainerSetContentPacket x
                && b instanceof net.minecraft.network.protocol.game.ClientboundContainerSetContentPacket y) {
            if (x.containerId() != y.containerId() || x.stateId() != y.stateId()
                    || x.items().size() != y.items().size()
                    || !net.minecraft.world.item.ItemStack.matches(x.carriedItem(), y.carriedItem())) {
                return false;
            }
            for (int i = 0; i < x.items().size(); i++) {
                if (!net.minecraft.world.item.ItemStack.matches(x.items().get(i), y.items().get(i))) return false;
            }
            return true;
        }
        return a.equals(b);
    }
}
