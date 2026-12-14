import java.io.*;
import java.lang.reflect.Field;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.atomic.AtomicReference;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ThreadedLevelLightEngine;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.SpawnPlacements;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.levelgen.PositionalRandomFactory;

/**
 * Spawn-rule oracle (ENTITY-06 deterministic gates). Boots the real vanilla dedicated server in-process (flat world,
 * frozen) and executes a script of ops (see tools/parity/harnesses/spawn_rules.py), calling the real
 * SpawnPlacements / NaturalSpawner code with a scripted RandomSource that logs every draw.
 * Script ops (one per line): cmd <command> | tick <n> | light | types <file> | env x y z name | qa x y z reason mode |
 * tinfo | echo <text>
 */
public class SpawnRulesOracle {
    /** Random whose every result is dictated by the mode: z = lowest value (every chance gate passes), m = highest. */
    static class ScriptedRandom implements RandomSource {
        final boolean max;
        final StringBuilder log = new StringBuilder();

        ScriptedRandom(boolean max) {
            this.max = max;
        }

        void note(String s) {
            if (log.length() > 0) log.append(',');
            log.append(s);
        }

        public RandomSource fork() { throw new UnsupportedOperationException(); }
        public PositionalRandomFactory forkPositional() { throw new UnsupportedOperationException(); }
        public void setSeed(long l) { throw new UnsupportedOperationException(); }
        public int nextInt() { note("I"); return max ? -1 : 0; }
        public int nextInt(int bound) {
            int v = max ? bound - 1 : 0;
            note("i" + bound);
            return v;
        }
        public long nextLong() { note("L"); return max ? -1L : 0L; }
        public boolean nextBoolean() { note("B"); return max; }
        public float nextFloat() { note("f"); return max ? 0.99999994f : 0f; }
        public double nextDouble() { note("d"); return max ? 0.9999999999999999 : 0.0; }
        public double nextGaussian() { note("g"); return 0.0; }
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

    static MinecraftServer srv;
    static ServerLevel level;
    static String envName = "";
    static PrintStream out;

    static List<String> typeList = new ArrayList<>();

    static void waitLight() throws Exception {
        ThreadedLevelLightEngine le = (ThreadedLevelLightEngine) level.getLightEngine();
        for (int i = 0; i < 2; i++) {
            srv.submit(() -> { le.tryScheduleUpdate(); return null; }).get(60, java.util.concurrent.TimeUnit.SECONDS);
            // the frozen server never ticks, so nothing schedules the light executor for the queued marker tasks:
            // keep scheduling it until the marker futures complete (a plain join() hung forever here). The nine chunks
            // are awaited together with a short poll: one chunk after the other with a 20 ms poll made the full
            // script (46k environments) take over five hours and the watchdog killed it.
            java.util.concurrent.CompletableFuture<?>[] fs = new java.util.concurrent.CompletableFuture<?>[9];
            int n = 0;
            for (int cx = -1; cx <= 1; cx++) for (int cz = -1; cz <= 1; cz++) fs[n++] = le.waitForPendingTasks(cx, cz);
            java.util.concurrent.CompletableFuture<Void> all = java.util.concurrent.CompletableFuture.allOf(fs);
            long end = System.currentTimeMillis() + 60000;
            while (!all.isDone()) {
                if (System.currentTimeMillis() > end) throw new IllegalStateException("light engine wait timed out");
                srv.submit(() -> { le.tryScheduleUpdate(); return null; }).get(60, java.util.concurrent.TimeUnit.SECONDS);
                try { all.get(1, java.util.concurrent.TimeUnit.MILLISECONDS); } catch (java.util.concurrent.TimeoutException e) { }
            }
        }
    }

    static void command(String c) {
        srv.getCommands().performPrefixedCommand(srv.createCommandSourceStack(), c);
    }

    static void tick(int n) throws Exception {
        long start = srv.getTickCount();
        srv.submit(() -> { command("tick step " + n); return null; }).join();
        long end = System.currentTimeMillis() + 120000;
        while (srv.getTickCount() < start + n && System.currentTimeMillis() < end) Thread.sleep(5);
        Thread.sleep(20);
    }

    static String query(EntityType<?> type, BlockPos pos, EntitySpawnReason reason, boolean max) {
        ScriptedRandom rnd = new ScriptedRandom(max);
        boolean ok = SpawnPlacements.isSpawnPositionOk(type, level, pos);
        try {
            boolean rules = SpawnPlacements.checkSpawnRules((EntityType) type, level, reason, pos, rnd);
            return ok + "\t" + rules + "\t" + rnd.log;
        } catch (Throwable t) {
            return ok + "\tERR\t" + t.getClass().getSimpleName();
        }
    }

    static String placementName(net.minecraft.world.entity.SpawnPlacementType t) {
        if (t == net.minecraft.world.entity.SpawnPlacementTypes.IN_WATER) return "in_water";
        if (t == net.minecraft.world.entity.SpawnPlacementTypes.IN_LAVA) return "in_lava";
        if (t == net.minecraft.world.entity.SpawnPlacementTypes.ON_GROUND) return "on_ground";
        if (t == net.minecraft.world.entity.SpawnPlacementTypes.NO_RESTRICTIONS) return "no_restrictions";
        return "other:" + t;
    }

    static java.lang.reflect.Method mobsAtM, validM, randomM;
    static Field levelRandomField;

    static void reflect() throws Exception {
        Class<?> ns = net.minecraft.world.level.NaturalSpawner.class;
        for (java.lang.reflect.Method m : ns.getDeclaredMethods()) {
            switch (m.getName()) {
                case "mobsAt" -> mobsAtM = m;
                case "isValidSpawnPostitionForType" -> validM = m;
                case "getRandomSpawnMobAt" -> randomM = m;
                default -> { }
            }
        }
        for (java.lang.reflect.Method m : new java.lang.reflect.Method[] {mobsAtM, validM, randomM}) m.setAccessible(true);
        levelRandomField = net.minecraft.world.level.Level.class.getDeclaredField("random");
        levelRandomField.setAccessible(true);
    }

    static net.minecraft.util.random.WeightedList<net.minecraft.world.level.biome.MobSpawnSettings.SpawnerData> mobsAt(
            net.minecraft.world.entity.MobCategory cat, BlockPos pos) throws Exception {
        return (net.minecraft.util.random.WeightedList<net.minecraft.world.level.biome.MobSpawnSettings.SpawnerData>)
            mobsAtM.invoke(null, level, level.structureManager(), level.getChunkSource().getGenerator(), cat, pos);
    }

    static String declarer(Object o, String name, Class<?>... args) {
        try {
            return o.getClass().getMethod(name, args).getDeclaringClass().getSimpleName();
        } catch (Exception e) {
            return "?";
        }
    }

    static void op(String line) throws Exception {
        String[] p = line.split(" ");
        switch (p[0]) {
            case "chunk" -> { }
            case "echo" -> out.println("# " + line.substring(5));
            case "cmd" -> srv.submit(() -> { command(line.substring(4)); return null; }).join();
            case "tick" -> tick(Integer.parseInt(p[1]));
            case "light" -> waitLight();
            case "types" -> typeList = Files.readAllLines(Path.of(p[1]));
            case "env" -> {
                // env x y z name
                envName = p[4];
                waitLight();
                BlockPos pos = new BlockPos(Integer.parseInt(p[1]), Integer.parseInt(p[2]), Integer.parseInt(p[3]));
                String[] r = new String[1];
                srv.submit(() -> {
                    r[0] = level.getBrightness(LightLayer.SKY, pos) + " " + level.getBrightness(LightLayer.BLOCK, pos)
                        + " " + level.getMaxLocalRawBrightness(pos) + " " + level.getSkyDarken()
                        + " " + level.isThundering() + " " + level.getDifficulty().getId();
                    return null;
                }).join();
                out.println("E\t" + envName + "\t" + r[0]);
            }
            case "qa" -> {
                // qa x y z reason mode : every type of the list
                BlockPos pos = new BlockPos(Integer.parseInt(p[1]), Integer.parseInt(p[2]), Integer.parseInt(p[3]));
                EntitySpawnReason reason = EntitySpawnReason.valueOf(p[4].toUpperCase());
                boolean max = p[5].equals("m");
                StringBuilder sb = new StringBuilder();
                srv.submit(() -> {
                    for (String id : typeList) {
                        EntityType<?> type = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.parse(id));
                        sb.append("Q\t").append(envName).append('\t').append(id).append('\t').append(p[4]).append('\t').append(p[5]).append('\t')
                          .append(query(type, pos, reason, max)).append('\n');
                    }
                    return null;
                }).join();
                out.print(sb);
            }
            case "dumpstates" -> {
                StringBuilder sb = new StringBuilder();
                for (net.minecraft.world.level.block.Block b : BuiltInRegistries.BLOCK) {
                    String n = BuiltInRegistries.BLOCK.getKey(b).toString();
                    for (net.minecraft.world.level.block.state.BlockState st : b.getStateDefinition().getPossibleStates()) {
                        List<String> ps = new ArrayList<>();
                        st.getValues().forEach(v -> ps.add(v.property().getName() + "=" + v.valueName()));
                        Collections.sort(ps);
                        sb.append(ps.isEmpty() ? n : n + "[" + String.join(",", ps) + "]").append('\n');
                    }
                }
                Files.writeString(Path.of(p[1]), sb.toString());
            }
            case "signalsources" -> {
                StringBuilder sb = new StringBuilder();
                for (net.minecraft.world.level.block.Block b : BuiltInRegistries.BLOCK) {
                    int yes = 0, total = 0;
                    for (net.minecraft.world.level.block.state.BlockState st : b.getStateDefinition().getPossibleStates()) {
                        total++;
                        if (st.isSignalSource()) yes++;
                    }
                    if (yes > 0) sb.append(BuiltInRegistries.BLOCK.getKey(b)).append(' ').append(yes).append('/').append(total).append('\n');
                }
                Files.writeString(Path.of(p[1]), sb.toString());
            }
            case "cats" -> {
                for (net.minecraft.world.entity.MobCategory c : net.minecraft.world.entity.MobCategory.values()) {
                    out.println("C\t" + c.getName() + "\t" + c.getMaxInstancesPerChunk() + "\t" + c.isFriendly() + "\t"
                        + c.isPersistent() + "\t" + c.getNoDespawnDistance() + "\t" + c.getDespawnDistance());
                }
            }
            case "qn" -> {
                // qn x y z category dist mode : every spawner entry the biome offers for the category, validity gate
                BlockPos pos = new BlockPos(Integer.parseInt(p[1]), Integer.parseInt(p[2]), Integer.parseInt(p[3]));
                net.minecraft.world.entity.MobCategory cat = net.minecraft.world.entity.MobCategory.valueOf(p[4].toUpperCase());
                double dist = Double.parseDouble(p[5]);
                boolean max = p[6].equals("m");
                StringBuilder sb = new StringBuilder();
                srv.submit(() -> {
                    try {
                        if (mobsAtM == null) reflect();
                        for (var w : mobsAt(cat, pos).unwrap()) {
                            var d = w.value();
                            ScriptedRandom r = new ScriptedRandom(max);
                            RandomSource saved = (RandomSource) levelRandomField.get(level);
                            levelRandomField.set(level, r);
                            boolean ok;
                            try {
                                ok = (boolean) validM.invoke(null, level, cat, level.structureManager(),
                                    level.getChunkSource().getGenerator(), d, new BlockPos.MutableBlockPos(pos.getX(), pos.getY(), pos.getZ()), dist);
                            } finally {
                                levelRandomField.set(level, saved);
                            }
                            sb.append("N\t").append(envName).append('\t').append(p[4]).append('\t').append(p[5]).append('\t').append(p[6]).append('\t')
                              .append(BuiltInRegistries.ENTITY_TYPE.getKey(d.type())).append('\t').append(w.weight()).append('\t')
                              .append(d.count().minInclusive()).append('\t').append(d.count().maxInclusive()).append('\t').append(ok).append('\t').append(r.log).append('\n');
                        }
                    } catch (Exception e) {
                        throw new RuntimeException(e);
                    }
                    return null;
                }).join();
                out.print(sb);
            }
            case "qr" -> {
                // qr x y z category mode : getRandomSpawnMobAt with the scripted random
                BlockPos pos = new BlockPos(Integer.parseInt(p[1]), Integer.parseInt(p[2]), Integer.parseInt(p[3]));
                net.minecraft.world.entity.MobCategory cat = net.minecraft.world.entity.MobCategory.valueOf(p[4].toUpperCase());
                boolean max = p[5].equals("m");
                StringBuilder sb = new StringBuilder();
                srv.submit(() -> {
                    try {
                        if (mobsAtM == null) reflect();
                        ScriptedRandom r = new ScriptedRandom(max);
                        var res = (java.util.Optional<net.minecraft.world.level.biome.MobSpawnSettings.SpawnerData>) randomM.invoke(null, level,
                            level.structureManager(), level.getChunkSource().getGenerator(), cat, r, pos);
                        sb.append("R\t").append(envName).append('\t').append(p[4]).append('\t').append(p[5]).append('\t')
                          .append(res.map(d -> BuiltInRegistries.ENTITY_TYPE.getKey(d.type()).toString()).orElse("-")).append('\t').append(r.log).append('\n');
                    } catch (Exception e) {
                        throw new RuntimeException(e);
                    }
                    return null;
                }).join();
                out.print(sb);
            }
            case "minfo" -> {
                // per-mob spawn-related instance behaviour: removeWhenFarAway, custom persistence, cluster size, group size,
                // plus which class declares checkSpawnRules / checkSpawnObstruction / removeWhenFarAway
                StringBuilder sb = new StringBuilder();
                srv.submit(() -> {
                    for (String id : typeList) {
                        EntityType<?> t = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.parse(id));
                        net.minecraft.world.entity.Entity e;
                        try {
                            e = t.create(level, EntitySpawnReason.COMMAND);
                        } catch (Throwable ex) {
                            sb.append("M\t").append(id).append("\tERR\n");
                            continue;
                        }
                        if (!(e instanceof net.minecraft.world.entity.Mob m)) {
                            sb.append("M\t").append(id).append("\t-\n");
                            if (e != null) e.discard();
                            continue;
                        }
                        int groupMax = -1;
                        for (int n = 0; n <= 64; n++) if (m.isMaxGroupSizeReached(n)) { groupMax = n; break; }
                        sb.append("M\t").append(id).append('\t').append(m.removeWhenFarAway(1.0E9)).append('\t').append(m.removeWhenFarAway(0.0))
                          .append('\t').append(m.requiresCustomPersistence()).append('\t').append(m.getMaxSpawnClusterSize()).append('\t').append(groupMax)
                          .append('\t').append(m.isPersistenceRequired()).append('\n');
                        sb.append("D\t").append(id).append('\t').append(declarer(m, "checkSpawnRules", net.minecraft.world.level.LevelAccessor.class, EntitySpawnReason.class))
                          .append('\t').append(declarer(m, "checkSpawnObstruction", net.minecraft.world.level.LevelReader.class))
                          .append('\t').append(declarer(m, "removeWhenFarAway", double.class))
                          .append('\t').append(m instanceof net.minecraft.world.entity.monster.Monster).append('\t').append(declarer(m, "getWalkTargetValue", net.minecraft.core.BlockPos.class, net.minecraft.world.level.LevelReader.class)).append('\n');
                        m.discard();
                    }
                    return null;
                }).join();
                out.print(sb);
            }
            case "qm" -> {
                // qm x y z : Mob.checkSpawnRules(level, NATURAL) and Mob.checkSpawnObstruction(level) for a mob created at the position
                StringBuilder sb = new StringBuilder();
                double mx = Integer.parseInt(p[1]) + 0.5, my = Integer.parseInt(p[2]), mz = Integer.parseInt(p[3]) + 0.5;
                srv.submit(() -> {
                    for (String id : typeList) {
                        EntityType<?> t = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.parse(id));
                        net.minecraft.world.entity.Entity e;
                        try {
                            e = t.create(level, EntitySpawnReason.COMMAND);
                        } catch (Throwable ex) {
                            continue;
                        }
                        if (!(e instanceof net.minecraft.world.entity.Mob m)) continue;
                        m.snapTo(mx, my, mz, 0.0F, 0.0F);
                        sb.append("W\t").append(envName).append('\t').append(id).append('\t')
                          .append(m.checkSpawnRules(level, EntitySpawnReason.NATURAL)).append('\t').append(m.checkSpawnObstruction(level)).append('\n');
                        m.discard();
                    }
                    return null;
                }).join();
                out.print(sb);
            }
            case "tinfo" -> {
                srv.submit(() -> {
                    for (String id : typeList) {
                        EntityType<?> t = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.parse(id));
                        out.println("T\t" + id + "\t" + SpawnPlacements.getHeightmapType(t) + "\t"
                            + placementName(SpawnPlacements.getPlacementType(t))
                            + "\t" + t.getCategory().getName() + "\t" + t.canSpawnFarFromPlayer() + "\t" + t.isAllowedInPeaceful());
                    }
                    return null;
                }).join();
            }
            default -> throw new IllegalArgumentException(line);
        }
    }

    public static void main(String[] a) throws Exception {
        List<String> script = Files.readAllLines(Path.of(a[0]));
        final long limitMs = Long.parseLong(System.getenv().getOrDefault("PARITY_ORACLE_TIMEOUT_S", "14400")) * 1000L;
        Thread dog = new Thread(() -> {
            try { Thread.sleep(limitMs); } catch (InterruptedException e) { return; }
            System.err.println("SpawnRulesOracle watchdog: hard timeout, thread dump follows");
            Thread.getAllStackTraces().forEach((t, st) -> {
                System.err.println("\"" + t.getName() + "\"");
                for (StackTraceElement e : st) System.err.println("\tat " + e);
            });
            Runtime.getRuntime().halt(3);
        }, "oracle-watchdog");
        dog.setDaemon(true);
        dog.start();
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
        srv = server;
        level = srv.overworld();
        // the server logs to stdout too: keep results in a file
        try (PrintStream file = new PrintStream(new BufferedOutputStream(new FileOutputStream(a[1]), 1 << 20), false, "UTF-8")) {
            out = file;
            srv.submit(() -> {
                command("gamerule random_tick_speed 0");
                command("forceload add -32 -32 95 95");
                srv.tickRateManager().setFrozen(true);
                return null;
            }).join();
            Thread.sleep(3000);
            for (String line : script) {
                if (line.isBlank()) continue;
                op(line.trim());
            }
            file.flush();
        }
        srv.halt(true);
        System.exit(0);
    }
}
