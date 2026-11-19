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
 * Wire-format oracle for multi-version support. Compiled and run against ONE vanilla server jar (any 1.21.x / 26.x),
 * it decodes packets with that version's own StreamCodecs. Packets are addressed by name, so a dump taken from a
 * Pumpkin connection (or samples generated with another version's jar) can be checked against this version.
 *
 *   gen <out>      write "<dir> <state> <name> <hex payload>" samples: small random byte strings that decode, in
 *                  canonical (re-encoded) form, PER_PACKET per packet type.
 *   check <in>     read lines "<dir> <state> <name> <hex payload>" and print one result per line:
 *                  "ok", "same" (decodes fully; canonical re-encoding differs only by collection order),
 *                  "different <canonical hex>", "TRAILING<n>", "ERR <exception>", "MISSING" (no such packet here).
 *                  Chunk packets are also checked section by section with this version's block/biome palettes.
 */
public class MvWireOracle {
    static final int PER_PACKET = 6;
    static final int ATTEMPTS = 4000;
    static RegistryAccess access;
    static final Map<String, ProtocolInfo<?>> infos = new LinkedHashMap<>();
    static final Map<String, Map<String, Integer>> ids = new LinkedHashMap<>();
    static final Map<String, Map<Integer, String>> names = new LinkedHashMap<>();

    static void reg(String dir, String state, ProtocolInfo<?> info, ProtocolInfo.DetailsProvider p) {
        String key = dir + " " + state;
        infos.put(key, info);
        Map<String, Integer> byName = new LinkedHashMap<>();
        Map<Integer, String> byId = new LinkedHashMap<>();
        p.details().listPackets((t, id) -> { byName.put(t.id().getPath(), id); byId.put(id, t.id().getPath()); });
        ids.put(key, byName);
        names.put(key, byId);
    }

    static String hex(ByteBuf b, int from, int to) {
        StringBuilder sb = new StringBuilder();
        for (int i = from; i < to; i++) sb.append(String.format("%02x", b.getUnsignedByte(i)));
        return sb.toString();
    }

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

    static Object staticField(Class<?> c, String... candidates) throws Exception {
        for (String n : candidates) {
            try { return c.getField(n).get(null); } catch (NoSuchFieldException ignored) { }
        }
        throw new NoSuchFieldException(c.getName() + "." + String.join("|", candidates));
    }

    /** Static + datapack registries with tags and default components bound, like a running vanilla server. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static RegistryAccess loadAccess() throws Exception {
        Object vanilla = net.minecraft.server.packs.repository.ServerPacksSource.createVanillaPackSource();
        try { vanilla = vanilla.getClass().getMethod("fullResources").invoke(vanilla); } catch (NoSuchMethodException ignored) { }
        var rm = new net.minecraft.server.packs.resources.MultiPackResourceManager(net.minecraft.server.packs.PackType.SERVER_DATA,
            List.<net.minecraft.server.packs.PackResources>of((net.minecraft.server.packs.PackResources) vanilla));
        Class<?> layer = net.minecraft.server.RegistryLayer.class;
        var worldLayer = (net.minecraft.server.RegistryLayer) staticField(layer, "WORLD", "WORLDGEN");
        var worldRegs = (List) staticField(net.minecraft.resources.RegistryDataLoader.class, "WORLD_REGISTRIES", "WORLDGEN_REGISTRIES");
        var layers = net.minecraft.server.RegistryLayer.createRegistryAccess();
        java.util.concurrent.Executor ex = Runnable::run;
        var pending = net.minecraft.tags.TagLoader.loadTagsForExistingRegistries(rm, layers.getLayer(net.minecraft.server.RegistryLayer.STATIC));
        var lookups = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(worldLayer), pending);
        var world = load(rm, lookups, worldRegs, ex);
        layers = layers.replaceFrom(worldLayer, world);
        var l2 = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(net.minecraft.server.RegistryLayer.DIMENSIONS), pending);
        var dims = load(rm, l2, net.minecraft.resources.RegistryDataLoader.DIMENSION_REGISTRIES, ex);
        layers = layers.replaceFrom(net.minecraft.server.RegistryLayer.DIMENSIONS, dims);
        for (var pt : pending) pt.apply();
        var acc = layers.compositeAccess();
        try {
            Object init = BuiltInRegistries.class.getField("DATA_COMPONENT_INITIALIZERS").get(null);
            for (Object pc : (Iterable<?>) init.getClass().getMethod("build", net.minecraft.core.HolderLookup.Provider.class).invoke(init, acc)) {
                var ap = pc.getClass().getMethod("apply");
                ap.setAccessible(true);
                ap.invoke(pc);
            }
        } catch (NoSuchFieldException ignored) { } // 1.21.x binds default components in the static initialisers
        return acc;
    }

    /** RegistryDataLoader.load: 26.x takes an executor and returns a future, 1.21.x loads synchronously. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static net.minecraft.core.RegistryAccess.Frozen load(Object rm, List lookups, List regs, java.util.concurrent.Executor ex) throws Exception {
        Class<?> c = net.minecraft.resources.RegistryDataLoader.class;
        for (var m : c.getMethods()) {
            if (!m.getName().equals("load") || !java.lang.reflect.Modifier.isStatic(m.getModifiers())) continue;
            Class<?>[] t = m.getParameterTypes();
            if (t.length == 4 && t[3] == java.util.concurrent.Executor.class) {
                return (net.minecraft.core.RegistryAccess.Frozen) ((java.util.concurrent.CompletableFuture<?>) m.invoke(null, rm, lookups, regs, ex)).join();
            }
            if (t.length == 3 && t[0].isInstance(rm) && t[1] == List.class) {
                return (net.minecraft.core.RegistryAccess.Frozen) m.invoke(null, rm, lookups, regs);
            }
        }
        throw new NoSuchMethodException("RegistryDataLoader.load");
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
        switch (a[0]) {
            case "gen" -> gen(out);
            case "check" -> check(a[1], out);
            case "tables" -> tables(a[1], out);
            default -> throw new IllegalArgumentException(a[0]);
        }
        out.flush();
    }

    /**
     * Ids that live in code rather than in a report: entity data serializers ("serializer <id> <field>") and the
     * synched data accessors of every entity class ("accessor <class> <field> <id>"). Arg: the server jar.
     */
    static void tables(String jar, PrintStream out) throws Exception {
        Class<?> ser = Class.forName("net.minecraft.network.syncher.EntityDataSerializers");
        Class<?> serType = Class.forName("net.minecraft.network.syncher.EntityDataSerializer");
        for (var f : ser.getFields()) {
            if (!java.lang.reflect.Modifier.isStatic(f.getModifiers()) || !serType.isAssignableFrom(f.getType())) continue;
            Object s = f.get(null);
            int id = (int) ser.getMethod("getSerializedId", serType).invoke(null, s);
            out.println("serializer " + id + " " + f.getName());
        }
        Class<?> acc = Class.forName("net.minecraft.network.syncher.EntityDataAccessor");
        try (var z = new java.util.zip.ZipFile(jar)) {
            var names = z.stream().map(java.util.zip.ZipEntry::getName)
                .filter(n -> n.startsWith("net/minecraft/world/entity/") && n.endsWith(".class") && !n.contains("$$"))
                .sorted().toList();
            for (String n : names) {
                Class<?> c;
                try { c = Class.forName(n.substring(0, n.length() - 6).replace('/', '.'), true, MvWireOracle.class.getClassLoader()); }
                catch (Throwable t) { continue; }
                for (var f : c.getDeclaredFields()) {
                    if (!java.lang.reflect.Modifier.isStatic(f.getModifiers()) || !acc.isAssignableFrom(f.getType())) continue;
                    f.setAccessible(true);
                    Object v = f.get(null);
                    int id = (int) acc.getMethod("id").invoke(v);
                    Object st = acc.getMethod("serializer").invoke(v);
                    int sid = (int) ser.getMethod("getSerializedId", serType).invoke(null, st);
                    out.println("accessor " + c.getName() + " " + f.getName() + " " + id + " " + sid);
                }
            }
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static void gen(PrintStream out) {
        for (var e : infos.entrySet()) {
            var codec = (net.minecraft.network.codec.StreamCodec) e.getValue().codec();
            for (var pk : ids.get(e.getKey()).entrySet()) {
                int id = pk.getValue();
                Random r = new Random(0x9E3779B97F4A7C15L ^ ((long) id << 8) ^ e.getKey().hashCode());
                Set<String> seen = new LinkedHashSet<>();
                for (int att = 0; att < ATTEMPTS && seen.size() < PER_PACKET; att++) {
                    int len = r.nextInt(80);
                    ByteBuf b = Unpooled.buffer();
                    new FriendlyByteBuf(b).writeVarInt(id);
                    int mode = att % 5;
                    for (int i = 0; i < len; i++) {
                        int v = switch (mode) {
                            case 0 -> r.nextInt(3);
                            case 1 -> r.nextInt(8);
                            case 2 -> r.nextInt(100) < 85 ? r.nextInt(128) : r.nextInt(256);
                            case 3 -> r.nextInt(256);
                            default -> r.nextInt(100) < 70 ? "abcdefgh:_/.".charAt(r.nextInt(12)) : r.nextInt(4);
                        };
                        b.writeByte(v);
                    }
                    try {
                        Object p = codec.decode(b);
                        ByteBuf re = Unpooled.buffer();
                        codec.encode(re, p);
                        // Only keep samples whose canonical form decodes back to itself.
                        ByteBuf b2 = re.copy();
                        Object p2 = codec.decode(b2);
                        ByteBuf re2 = Unpooled.buffer();
                        codec.encode(re2, p2);
                        if (b2.readableBytes() != 0 || !hex(re2, 0, re2.writerIndex()).equals(hex(re, 0, re.writerIndex()))) continue;
                        int idLen = new FriendlyByteBuf(Unpooled.buffer()).writeVarInt(id).writerIndex();
                        seen.add(hex(re, idLen, re.writerIndex()));
                    } catch (Throwable t) {
                    }
                }
                for (String s : seen) out.println(e.getKey() + " " + pk.getKey() + " " + s);
            }
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static void check(String file, PrintStream out) throws Exception {
        var paletteFactory = net.minecraft.world.level.chunk.PalettedContainerFactory.create(access);
        for (String l : java.nio.file.Files.readAllLines(java.nio.file.Path.of(file))) {
            if (l.isBlank()) continue;
            String[] p = l.trim().split(" ");
            String key = p[0] + " " + p[1];
            ProtocolInfo info = infos.get(key);
            Integer id = info == null ? null : ids.get(key).get(p[2]);
            if (id == null) { out.println("MISSING"); continue; }
            byte[] payload = p.length > 3 ? HexFormat.of().parseHex(p[3]) : new byte[0];
            ByteBuf b = Unpooled.buffer();
            new FriendlyByteBuf(b).writeVarInt(id);
            int idLen = b.writerIndex();
            b.writeBytes(payload);
            try {
                Object pk = info.codec().decode(b);
                int left = b.readableBytes();
                if (left > 0) { out.println("TRAILING" + left); continue; }
                String deep = deepCheck(pk, paletteFactory);
                if (deep != null) { out.println("ERR " + deep); continue; }
                ByteBuf re = Unpooled.buffer();
                ((net.minecraft.network.codec.StreamCodec) info.codec()).encode(re, pk);
                String canonical = hex(re, idLen, re.writerIndex());
                if (canonical.equals(HexFormat.of().formatHex(payload))) { out.println("ok"); continue; }
                ByteBuf again = re.copy();
                Object pk2 = info.codec().decode(again);
                if (again.readableBytes() == 0 && Objects.equals(String.valueOf(pk), String.valueOf(pk2))) { out.println("same"); continue; }
                out.println("different " + canonical);
            } catch (Throwable t) {
                StringBuilder sb = new StringBuilder("ERR");
                for (Throwable c = t; c != null; c = c.getCause()) {
                    sb.append(" | ").append(c.getClass().getSimpleName()).append(": ").append(String.valueOf(c.getMessage()).replace('\n', ' '));
                }
                out.println(sb);
            }
        }
    }

    /** Section-by-section read of a chunk packet, the part the client decodes lazily. Null when fine. */
    static String deepCheck(Object pk, net.minecraft.world.level.chunk.PalettedContainerFactory factory) {
        if (!(pk instanceof net.minecraft.network.protocol.game.ClientboundLevelChunkWithLightPacket chunk)) return null;
        int sections = 0;
        try {
            Object data;
            try { data = chunk.getClass().getMethod("chunkData").invoke(chunk); }
            catch (NoSuchMethodException e) { data = chunk.getClass().getMethod("getChunkData").invoke(chunk); }
            FriendlyByteBuf buf = ((net.minecraft.network.protocol.game.ClientboundLevelChunkPacketData) data).getReadBuffer();
            while (buf.isReadable()) {
                var section = new net.minecraft.world.level.chunk.LevelChunkSection(factory);
                section.read(buf);
                sections++;
            }
        } catch (Throwable t) {
            return "chunk section " + sections + ": " + t.getClass().getSimpleName() + ": " + t.getMessage();
        }
        return sections == 24 || sections == 16 ? null : "chunk has " + sections + " sections";
    }
}
