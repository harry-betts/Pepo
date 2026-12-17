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
 *
 * The starts are computed on a fresh in-memory ProtoChunk (`ChunkGenerator.createStructures`, the STRUCTURE_STARTS step
 * itself), not read from the level's chunk: a chunk the server generated during spawn preparation is saved and unloaded
 * before the oracle asks for it, and a reloaded `PoolElementStructurePiece(ctx, tag)` rebuilds its box from the template,
 * dropping the jigsaw expansion-hack height (seed -4172144997902289642 village_savanna at chunk (-32,-23), 4 chunks from
 * the world spawn: max y 90 reloaded vs 98 in memory). The generation itself is what Pumpkin is compared against.
 * `STRUCTURES_ORACLE_LOADED=1` reads the level chunk instead (old behaviour).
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
                    ChunkAccess c;
                    if (System.getenv("STRUCTURES_ORACLE_LOADED") != null) {
                        c = level.getChunkSource().getChunk(cx, cz, ChunkStatus.STRUCTURE_STARTS, true);
                    } else {
                        c = new net.minecraft.world.level.chunk.ProtoChunk(new net.minecraft.world.level.ChunkPos(cx, cz),
                            net.minecraft.world.level.chunk.UpgradeData.EMPTY, level, level.palettedContainerFactory(), null);
                        level.getChunkSource().getGenerator().createStructures(level.registryAccess(), level.getChunkSource().getGeneratorState(),
                            level.structureManager(), c, srv.getStructureTemplateManager(), level.dimension()).join();   // 26.4: asynchronous
                    }
                    List<String> lines = new ArrayList<>();
                    for (Map.Entry<net.minecraft.world.level.levelgen.structure.Structure, StructureStart> e : c.getAllStarts().entrySet()) {
                        StructureStart s = e.getValue();
                        if (s.getPieces().isEmpty()) continue;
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
