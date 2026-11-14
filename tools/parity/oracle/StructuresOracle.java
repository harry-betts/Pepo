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
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.chunk.status.ChunkStatus;

/**
 * Structure starts per chunk: boots the real vanilla server and asks for each "dimension cx cz" chunk at status
 * STRUCTURE_STARTS. Output per chunk: "chunk cx cz" then one "<structure id> minX minY minZ maxX maxY maxZ pieces" line
 * per start in the chunk (sorted), then "end".
 */
public class StructuresOracle {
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

    public static void main(String[] a) throws Exception {
        List<String> corpus = Files.readAllLines(Path.of(a[0]));
        Thread launcher = new Thread(() -> {
            try { net.minecraft.server.Main.main(new String[] {"--nogui"}); } catch (Throwable t) { t.printStackTrace(); }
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
        PrintStream pieceTrace = a.length > 2
            ? new PrintStream(new BufferedOutputStream(new FileOutputStream(a[2]), 1 << 20), false, "UTF-8")
            : null;
        try (PrintStream out = new PrintStream(new BufferedOutputStream(new FileOutputStream(a[1]), 1 << 20), false, "UTF-8")) {
            for (String line : corpus) {
                if (line.isBlank()) continue;
                String[] p = line.trim().split(" ");
                ServerLevel level = srv.getLevel(switch (p[0]) {
                    case "overworld" -> Level.OVERWORLD;
                    case "the_nether" -> Level.NETHER;
                    default -> Level.END;
                });
                int cx = Integer.parseInt(p[1]), cz = Integer.parseInt(p[2]);
                StringBuilder sb = new StringBuilder();
                srv.submit(() -> {
                    ChunkAccess c = level.getChunkSource().getChunk(cx, cz, ChunkStatus.STRUCTURE_STARTS, true);
                    List<String> lines = new ArrayList<>();
                    for (Map.Entry<net.minecraft.world.level.levelgen.structure.Structure, StructureStart> e : c.getAllStarts().entrySet()) {
                        StructureStart s = e.getValue();
                        if (!s.isValid()) continue;
                        var bb = s.getBoundingBox();
                        String id = level.registryAccess().lookupOrThrow(net.minecraft.core.registries.Registries.STRUCTURE).getKey(e.getKey()).getPath();
                        lines.add(id + " " + bb.minX() + " " + bb.minY() + " " + bb.minZ() + " " + bb.maxX() + " " + bb.maxY() + " " + bb.maxZ() + " " + s.getPieces().size());
                        if (pieceTrace != null) {
                            int index = 0;
                            for (var piece : s.getPieces()) {
                                var pieceBox = piece.getBoundingBox();
                                String detail = piece instanceof net.minecraft.world.level.levelgen.structure.PoolElementStructurePiece jigsaw
                                    ? jigsaw.getGroundLevelDelta() + " " + jigsaw.getElement().getProjection() + " " + jigsaw.getPosition().getX() + " " + jigsaw.getPosition().getY() + " " + jigsaw.getPosition().getZ() + " " + jigsaw.getRotation() + " " + jigsaw.getElement()
                                    : "other";
                                pieceTrace.println("piece " + cx + " " + cz + " " + id + " " + index++ + " "
                                    + pieceBox.minX() + " " + pieceBox.minY() + " " + pieceBox.minZ() + " "
                                    + pieceBox.maxX() + " " + pieceBox.maxY() + " " + pieceBox.maxZ() + " " + detail);
                            }
                        }
                    }
                    Collections.sort(lines);
                    sb.append("chunk ").append(cx).append(' ').append(cz).append('\n');
                    for (String l : lines) sb.append(l).append('\n');
                    sb.append("end\n");
                    return null;
                }).join();
                out.print(sb);
            }
        }
        if (pieceTrace != null) pieceTrace.close();
        srv.halt(true);
        System.exit(0);
    }
}
