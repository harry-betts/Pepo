import java.io.*;
import java.lang.reflect.Field;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.atomic.AtomicReference;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.status.ChunkStatus;

/**
 * FeaturesOracle plus the centre chunk's generated contents (`BE ...` block entity and `E ...` entity lines: id, position,
 * spawner mob, loot table and seed). A separate file so that FeaturesOracle's cached dumps stay valid.
 * Isolated feature oracle. Boots the real vanilla dedicated server in-process (cwd = a prepared server
 * directory holding server.properties with the seed) and, for every corpus line "dimension cx cz",
 * asks the chunk system for that chunk at status FEATURES only. Neighbours then sit at TERRAIN
 * (decoration of the centre chunk is the only thing that ran), so the result does not depend on the
 * scheduling order of neighbouring chunks. Corpus centres must be at least 3 chunks apart.
 * Output (file arg 2): per centre, the 3x3 chunk area as run-length encoded canonical block states.
 */
public class StructureContentsOracle {
    static String key(BlockState s) {
        String n = BuiltInRegistries.BLOCK.getKey(s.getBlock()).toString();
        List<String> ps = new ArrayList<>();
        s.getValues().forEach(v -> ps.add(v.property().getName() + "=" + v.valueName()));
        if (ps.isEmpty()) return n;
        Collections.sort(ps);
        return n + "[" + String.join(",", ps) + "]";
    }

    static MinecraftServer findServer() throws Exception {
        for (Thread t : Thread.getAllStackTraces().keySet()) {
            if (!t.getName().equals("Server thread")) continue;
            Field h = Thread.class.getDeclaredField("holder");
            h.setAccessible(true);
            Object holder = h.get(t);
            Field task = holder.getClass().getDeclaredField("task");
            task.setAccessible(true);
            Object lambda = task.get(holder);
            for (Field f : lambda.getClass().getDeclaredFields()) {
                f.setAccessible(true);
                Object v = f.get(lambda);
                if (v instanceof AtomicReference<?> ref && ref.get() instanceof MinecraftServer srv) return srv;
            }
        }
        return null;
    }

    static void dump(PrintStream out, ChunkAccess c, int cx, int cz) {
        out.println("chunk " + cx + " " + cz + " " + c.getMinY() + " " + c.getHeight() + " " + c.getPersistedStatus());
        String prev = null;
        int run = 0;
        StringBuilder sb = new StringBuilder();
        int minY = c.getMinY();
        for (int y = minY; y < minY + c.getHeight(); y++) {
            LevelChunkSection sec = c.getSection(c.getSectionIndex(y));
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    String k = key(sec.getBlockState(x, y & 15, z));
                    if (k.equals(prev)) {
                        run++;
                    } else {
                        if (prev != null) sb.append(run).append(' ').append(prev).append('\n');
                        prev = k;
                        run = 1;
                    }
                }
            }
        }
        sb.append(run).append(' ').append(prev).append('\n');
        out.print(sb);
        out.println("end");
        String bf = System.getenv("PARITY_BIOME_FILE");
        if (bf != null) {
            StringBuilder bb = new StringBuilder();
            for (int qy = 18; qy <= 24; qy++)
                for (int qz = 0; qz < 4; qz++)
                    for (int qx = 0; qx < 4; qx++) {
                        var h = c.getNoiseBiome(cx * 4 + qx, qy, cz * 4 + qz);
                        bb.append("B ").append(cx).append(' ').append(cz).append(' ').append(qx).append(' ').append(qy).append(' ').append(qz)
                          .append(' ').append(h.unwrapKey().get().identifier().getPath()).append('\n');
                    }
            try { Files.writeString(Path.of(bf), bb.toString(), StandardOpenOption.CREATE, StandardOpenOption.APPEND); } catch (IOException e) { throw new RuntimeException(e); }
        }
    }

    static String loot(net.minecraft.nbt.CompoundTag t) {
        return "table=" + t.getStringOr("LootTable", "-") + " seed=" + t.getLongOr("LootTableSeed", 0L);
    }

    static void contents(PrintStream out, ServerLevel level, ChunkAccess c, int cx, int cz) {
        for (var pos : c.getBlockEntitiesPos()) {
            var t = c.getBlockEntityNbtForSaving(pos, level.registryAccess());
            if (t == null) continue;
            String mob = t.getCompoundOrEmpty("SpawnData").getCompoundOrEmpty("entity").getStringOr("id", "-");
            StringBuilder bees = new StringBuilder();
            t.getList("bees").ifPresent(list -> {
                bees.append(" bees=");
                for (int i = 0; i < list.size(); i++) {
                    var b = list.getCompoundOrEmpty(i);
                    bees.append(i > 0 ? "," : "").append(b.getCompoundOrEmpty("entity_data").getStringOr("id", "-")).append(':')
                        .append(b.getIntOr("ticks_in_hive", -1)).append(':').append(b.getIntOr("min_ticks_in_hive", -1));
                }
            });
            out.println("BE " + cx + " " + cz + " " + pos.getX() + " " + pos.getY() + " " + pos.getZ() + " "
                    + t.getStringOr("id", "-") + " mob=" + mob + " " + loot(t) + bees);
        }
        if (c instanceof net.minecraft.world.level.chunk.ProtoChunk p) {
            for (var t : p.getEntities()) {
                var at = t.getListOrEmpty("Pos");
                out.println("E " + cx + " " + cz + " " + at.getDoubleOr(0, 0) + " " + at.getDoubleOr(1, 0) + " " + at.getDoubleOr(2, 0)
                        + " " + t.getStringOr("id", "-") + " " + loot(t));
            }
        }
    }

    public static void main(String[] a) throws Exception {
        List<String> corpus = Files.readAllLines(Path.of(a[0]));
        final boolean terrainOnly = a.length > 2 && a[2].equals("terrain");
        Thread launcher = new Thread(() -> {
            try {
                net.minecraft.server.Main.main(new String[] {"--nogui"});
            } catch (Throwable t) {
                t.printStackTrace();
            }
        }, "oracle-launcher");
        launcher.setDaemon(true);
        launcher.start();
        MinecraftServer server = null;
        for (int i = 0; i < 600 && (server == null || !server.isReady()); i++) {
            Thread.sleep(500);
            if (server == null) server = findServer();
        }
        if (server == null || !server.isReady()) throw new IllegalStateException("server not ready");
        final MinecraftServer srv = server;
        try (PrintStream out = new PrintStream(new BufferedOutputStream(new FileOutputStream(a[1]), 1 << 20), false, "UTF-8")) {
            for (String line : corpus) {
                if (line.isBlank()) continue;
                String[] p = line.trim().split(" ");
                String dim = p[0];
                int cx = Integer.parseInt(p[1]);
                int cz = Integer.parseInt(p[2]);
                ServerLevel level = srv.getLevel(switch (dim) {
                    case "overworld" -> Level.OVERWORLD;
                    case "the_nether" -> Level.NETHER;
                    case "the_end" -> Level.END;
                    default -> throw new IllegalArgumentException(dim);
                });
                StringBuilder err = new StringBuilder();
                ByteArrayOutputStream buf = new ByteArrayOutputStream();
                PrintStream ps = new PrintStream(buf, false, "UTF-8");
                srv.submit(() -> {
                    ChunkAccess center = level.getChunkSource().getChunk(cx, cz, terrainOnly ? ChunkStatus.TERRAIN : ChunkStatus.FEATURES, true);
                    ps.println("center " + dim + " " + cx + " " + cz + " " + center.getPersistedStatus());
                    for (int dx = -1; dx <= 1; dx++) {
                        for (int dz = -1; dz <= 1; dz++) {
                            ChunkAccess c = (dx == 0 && dz == 0) ? center
                                : level.getChunkSource().getChunk(cx + dx, cz + dz, ChunkStatus.TERRAIN, true);
                            dump(ps, c, cx + dx, cz + dz);
                        }
                    }
                    contents(ps, level, center, cx, cz);
                    return null;
                }).join();
                ps.flush();
                out.write(buf.toByteArray());
            }
        }
        srv.halt(true);
        System.exit(0);
    }
}
