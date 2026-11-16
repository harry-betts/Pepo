import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.MethodModel;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

import static java.lang.constant.ConstantDescs.CD_long;
import static java.lang.constant.ConstantDescs.CD_void;

/**
 * ENB-01: java agent that makes the unseeded randomness of the vanilla dedicated server deterministic.
 *
 * Vanilla derives every `RandomSource.create()` / `createThreadSafe()` seed (Level.random, Entity.random,
 * ThreadSafeLegacyRandomSource, ...) from `RandomSupport.generateUniqueSeed()` = uniquifier ^ System.nanoTime(), and
 * `RandomSource.createThreadLocalInstance()` from netty's ThreadLocalRandom. This agent rewrites those two methods
 * (java.lang.classfile, JDK 25) to call {@link Seed#next()}, a stream derived from -Dparity.seed.
 * Usage: java -javaagent:ParityAgent.jar -Dparity.seed=123 -cp ... net.minecraft.server.Main --nogui
 */
public class ParityAgent {
    public static void premain(String args, Instrumentation inst) {
        if (System.getProperty("parity.seed") == null) {
            return;
        }
        inst.addTransformer(new ClassFileTransformer() {
            @Override
            public byte[] transform(ClassLoader l, String name, Class<?> c, ProtectionDomain pd, byte[] b) {
                try {
                    if ("net/minecraft/world/level/levelgen/RandomSupport".equals(name)) {
                        return rewrite(b, "generateUniqueSeed", null);
                    }
                    if ("net/minecraft/server/level/DistanceManager".equals(name) && SORT_CHUNKS) {
                        return rewriteEntityTicking(b);
                    }
                    if (RTRACE && "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase".equals(name)) {
                        return prologue(b, "randomTick", 1, 2, "rt", "ServerLevel");
                    }
                    if (EXPL != null && "net/minecraft/world/level/ServerExplosion".equals(name)) {
                        return prologueThis(b, "explode", "explosion");
                    }
                    if (EXPL != null && System.getProperty("parity.expl.detail") != null && "net/minecraft/util/Util".equals(name)) {
                        return prologue(b, "shuffle", 0, 1, "shuffle");
                    }
                    if (EXPL != null && System.getProperty("parity.expl.detail") != null && "net/minecraft/world/level/block/Block".equals(name)) {
                        return prologue(b, "popResource", 0, 1, "pop", "BlockPos;Lnet/minecraft/world/item/ItemStack");
                    }
                    if (RTRACE && "net/minecraft/world/level/block/FireBlock".equals(name)) {
                        byte[] t = prologue(b, "tick", 2, 3, "fire");
                        t = prologue(t, "checkBurnOut", 1, 2, "fireburn");
                        t = prologue(t, "onPlace", 2, 3, "fireplace");
                        return prologue(t, "getIgniteOdds", 1, 2, "fireodds", "LevelReader");
                    }
                    if (EXPL != null && System.getProperty("parity.expl.detail") != null && "net/minecraft/world/level/levelgen/LegacyRandomSource".equals(name)) {
                        return prologueThis(b, "next", "draw");
                    }
                    if (RTRACE && FOCUS_POS != null && "net/minecraft/world/level/levelgen/LegacyRandomSource".equals(name)) {
                        return prologueThis(b, "next", "draw");
                    }
                    if (RTRACE && "net/minecraft/world/level/material/LavaFluid".equals(name)) {
                        return prologue(b, "randomTick", 1, 2, "fireburn_lava", "ServerLevel");
                    }
                    if (RTRACE && "net/minecraft/server/level/ServerLevel".equals(name)) {
                        return prologue(b, "tickChunk", 0, 1, "chunk");
                    }
                    if (PLAYERSTEP && "net/minecraft/server/level/ServerPlayer".equals(name)) {
                        return guardPlayerTick(b);
                    }
                    if ("net/minecraft/util/RandomSource".equals(name)) {
                        return rewrite(b, "createThreadLocalInstance", "net.minecraft.world.level.levelgen.SingleThreadedRandomSource");
                    }
                } catch (Throwable t) {
                    t.printStackTrace();
                    System.exit(70);
                }
                return null;
            }
        });
        if (System.getProperty("parity.seed.trace") != null) {
            Runtime.getRuntime().addShutdownHook(new Thread(() -> Seed.COUNTS.forEach(
                    (k, v) -> System.err.println("[parity-seed] stream '" + k + "' draws=" + v.get()))));
        }
    }

    /** Opt-in -Dparity.rtrace=1: log every block randomTick (state + pos) and every ServerLevel.tickChunk (chunk). */
    /** -Dparity.rtrace.at=x,y,z: print every Level.random draw (with callers) made while that random-tick position runs. */
    static final String FOCUS_POS = System.getProperty("parity.rtrace.at");

    static byte[] prologueThis(byte[] bytes, String method, String hook) {
        ClassFile cf = ClassFile.of();
        ClassModel cm = cf.parse(bytes);
        ClassDesc seed = ClassDesc.of("ParityAgent$Seed");
        ClassDesc obj = ClassDesc.of("java.lang.Object");
        return cf.transformClass(cm, ClassTransform.transformingMethodBodies(mm -> mm.methodName().equalsString(method),
                java.lang.classfile.CodeTransform.ofStateful(() -> {
                    boolean[] done = {false};
                    return (cb, ce) -> {
                        if (!done[0] && ce instanceof java.lang.classfile.Instruction) {
                            done[0] = true;
                            cb.aload(0).invokestatic(seed, hook, MethodTypeDesc.of(CD_void, obj));
                        }
                        cb.with(ce);
                    };
                })));
    }

    /** -Dparity.expl=trace|reseed (BLOCK-17): log every ServerExplosion.explode (centre bits, radius bits, Level.random state);
     *  `reseed` also sets Level.random to a hash of the centre first, so every explosion is independent of the global stream
     *  position (Pumpkin: PUMPKIN_PARITY_EXPLOSION_RESEED=1 does the same). */
    static final String EXPL = System.getProperty("parity.expl");

    static final boolean RTRACE = System.getProperty("parity.rtrace") != null;

    /** Insert `Seed.<hook>(this, local<arg>)` at the start of method `method`. */
    static byte[] prologue(byte[] bytes, String method, int argA, int arg, String hook) {
        return prologue(bytes, method, argA, arg, hook, "");
    }

    static byte[] prologue(byte[] bytes, String method, int argA, int arg, String hook, String desc) {
        ClassFile cf = ClassFile.of();
        ClassModel cm = cf.parse(bytes);
        ClassDesc seed = ClassDesc.of("ParityAgent$Seed");
        ClassDesc obj = ClassDesc.of("java.lang.Object");
        return cf.transformClass(cm, ClassTransform.transformingMethodBodies(mm -> mm.methodName().equalsString(method) && mm.methodType().stringValue().contains(desc),
                java.lang.classfile.CodeTransform.ofStateful(() -> {
                    boolean[] done = {false};
                    return (cb, ce) -> {
                        if (!done[0] && ce instanceof java.lang.classfile.Instruction) {
                            done[0] = true;
                            cb.aload(argA).aload(arg).invokestatic(seed, hook, MethodTypeDesc.of(CD_void, obj, obj));
                        }
                        cb.with(ce);
                    };
                })));
    }

    /** -Dparity.playerstep=1 (bot traces, tools/parity/live_lib.py): while the server is frozen (`tick freeze`), players
     *  only tick on `tick step` like every other entity. Vanilla ticks players (ServerPlayer.tick from the level and
     *  doTick from the connection) at wall-clock rate even when frozen, which makes a stepped bot trace timing dependent. */
    static final boolean PLAYERSTEP = System.getProperty("parity.playerstep") != null;

    static byte[] guardPlayerTick(byte[] bytes) {
        ClassFile cf = ClassFile.of();
        ClassModel cm = cf.parse(bytes);
        ClassDesc seed = ClassDesc.of("ParityAgent$Seed");
        ClassDesc obj = ClassDesc.of("java.lang.Object");
        return cf.transformClass(cm, ClassTransform.transformingMethodBodies(
                mm -> (mm.methodName().equalsString("tick") || mm.methodName().equalsString("doTick")) && mm.methodType().equalsString("()V"),
                java.lang.classfile.CodeTransform.ofStateful(() -> {
                    boolean[] done = {false};
                    return (cb, ce) -> {
                        if (!done[0] && ce instanceof java.lang.classfile.Instruction) {
                            done[0] = true;
                            cb.aload(0).invokestatic(seed, "skipPlayerTick", MethodTypeDesc.of(java.lang.constant.ConstantDescs.CD_boolean, obj))
                                    .ifThen(java.lang.classfile.Opcode.IFNE, t -> t.return_());
                        }
                        cb.with(ce);
                    };
                })));
    }

    /** Entity-ticking chunk order: sorted by chunk key (default) instead of fastutil hash-table order, which depends on
     *  ticket/load completion order (thread timing). -Dparity.sortchunks=false keeps vanilla's order. */
    static final boolean SORT_CHUNKS = !"false".equals(System.getProperty("parity.sortchunks"));

    /** DistanceManager.forEachEntityTickingChunk(LongConsumer) -> Seed.eachEntityTicking(simulationChunkTracker.chunks, c). */
    static byte[] rewriteEntityTicking(byte[] bytes) {
        ClassFile cf = ClassFile.of();
        ClassModel cm = cf.parse(bytes);
        ClassDesc dm = ClassDesc.of("net.minecraft.server.level.DistanceManager");
        ClassDesc sct = ClassDesc.of("net.minecraft.server.level.SimulationChunkTracker");
        ClassDesc map = ClassDesc.of("it.unimi.dsi.fastutil.longs.Long2ByteMap");
        ClassDesc cons = ClassDesc.of("it.unimi.dsi.fastutil.longs.LongConsumer");
        ClassDesc seed = ClassDesc.of("ParityAgent$Seed");
        return cf.transformClass(cm, (cb, ce) -> {
            if (ce instanceof MethodModel mm && mm.methodName().equalsString("forEachEntityTickingChunk")) {
                cb.withMethodBody(mm.methodName().stringValue(), mm.methodTypeSymbol(), mm.flags().flagsMask(), code ->
                        code.aload(0).getfield(dm, "simulationChunkTracker", sct).getfield(sct, "chunks", map).aload(1)
                                .invokestatic(seed, "eachEntityTicking", MethodTypeDesc.of(CD_void, map, cons)).return_());
            } else {
                cb.with(ce);
            }
        });
    }

    /** Replace the (no-arg) method `method` by `return Seed.next()` (or `return new Cls(Seed.next())`). */
    static byte[] rewrite(byte[] bytes, String method, String wrapCls) {
        ClassFile cf = ClassFile.of();
        ClassModel cm = cf.parse(bytes);
        ClassDesc seed = ClassDesc.of("ParityAgent$Seed");
        ClassDesc wrap = wrapCls == null ? null : ClassDesc.of(wrapCls);
        return cf.transformClass(cm, (cb, ce) -> {
            if (ce instanceof MethodModel mm && mm.methodName().equalsString(method) && mm.methodTypeSymbol().parameterCount() == 0) {
                cb.withMethodBody(mm.methodName().stringValue(), mm.methodTypeSymbol(), mm.flags().flagsMask(), code -> {
                    if (wrap == null) {
                        code.invokestatic(seed, "next", MethodTypeDesc.of(CD_long)).lreturn();
                    } else {
                        code.new_(wrap).dup().invokestatic(seed, "next", MethodTypeDesc.of(CD_long))
                                .invokespecial(wrap, "<init>", MethodTypeDesc.of(CD_void, CD_long)).areturn();
                    }
                });
            } else {
                cb.with(ce);
            }
        });
    }

    /**
     * Seed stream. The "Server thread" has its own stream (order of creation on the tick thread is deterministic);
     * every other thread (worldgen workers, IO, netty) gets a stream keyed by its name, so racy worker threads cannot
     * shift the server-thread stream.
     */
    public static final class Seed {
        static final long BASE = Long.parseLong(System.getProperty("parity.seed"));
        /** Opt-in (-Dparity.draw.log=N): print the first N Server-thread draws with their callers, so Pumpkin can map
         *  `Level.random`/`Level.randValue` to a draw index. */
        static final long DRAWLOG_MAX = Long.parseLong(System.getProperty("parity.draw.log", "0"));
        static final boolean DRAWLOG = DRAWLOG_MAX > 0;
        static final ConcurrentHashMap<String, AtomicLong> COUNTS = new ConcurrentHashMap<>();
        static final ThreadLocal<long[]> STATE = new ThreadLocal<>();
        static final ThreadLocal<AtomicLong> COUNT = new ThreadLocal<>();

        static long mix(long z) {
            z = (z ^ (z >>> 30)) * 0xbf58476d1ce4e5b9L;
            z = (z ^ (z >>> 27)) * 0x94d049bb133111ebL;
            return z ^ (z >>> 31);
        }

        static String stream(String thread) {
            return thread.startsWith("Server thread") ? "Server thread" : thread.replaceAll("[0-9]+", "#");
        }

        public static void eachEntityTicking(it.unimi.dsi.fastutil.longs.Long2ByteMap m, it.unimi.dsi.fastutil.longs.LongConsumer c) {
            long[] keys = new long[m.size()];
            int n = 0;
            for (it.unimi.dsi.fastutil.longs.Long2ByteMap.Entry e : it.unimi.dsi.fastutil.longs.Long2ByteMaps.fastIterable(m)) {
                if (net.minecraft.server.level.ChunkLevel.isEntityTicking(e.getByteValue())) {
                    keys[n++] = e.getLongKey();
                }
            }
            java.util.Arrays.sort(keys, 0, n);
            for (int i = 0; i < n; i++) {
                c.accept(keys[i]);
            }
        }

        static volatile boolean focus;

        static volatile boolean agg;
        static final java.util.Map<String, Integer> AGG = new java.util.LinkedHashMap<>();

        public static void draw(Object src) {
            if (agg && Thread.currentThread().getName().startsWith("Server thread")) {
                String sig = StackWalker.getInstance().walk(fr -> fr.skip(1).limit(9).map(f -> f.getClassName().replaceAll(".*\\.", "") + "." + f.getMethodName())
                        .collect(java.util.stream.Collectors.joining(" < ")));
                synchronized (AGG) {
                    AGG.merge(sig, 1, Integer::sum);
                }
            }
            if (focus) {
                StringBuilder sb = new StringBuilder("[parity-focusdraw]");
                StackWalker.getInstance().walk(fr -> fr.skip(1).limit(7).map(f -> f.getClassName().replaceAll(".*\\.", "") + "." + f.getMethodName())
                        .collect(java.util.stream.Collectors.toList())).forEach(x -> sb.append(' ').append(x));
                System.err.println(sb);
            }
        }

        public static void rt(Object level, Object pos) {
            net.minecraft.core.BlockPos bp = (net.minecraft.core.BlockPos) pos;
            focus = FOCUS_POS != null && (bp.getX() + "," + bp.getY() + "," + bp.getZ()).equals(FOCUS_POS);
            System.err.println("[parity-rt] " + pos + " " + ((net.minecraft.world.level.Level) level).getBlockState((net.minecraft.core.BlockPos) pos)
                    + " random=" + randomState(level));
        }

        /** 48-bit LCG seed of `Level.random` (a LegacyRandomSource: `RandomSource.create()`), hex. */
        static String randomState(Object level) {
            try {
                Object rs = ((net.minecraft.world.level.Level) level).getRandom();
                java.lang.reflect.Field f = rs.getClass().getDeclaredField("seed");
                f.setAccessible(true);
                return Long.toHexString(((java.util.concurrent.atomic.AtomicLong) f.get(rs)).get());
            } catch (Throwable t) {
                return "?" + t;
            }
        }

        public static void explosion(Object se) {
            net.minecraft.world.level.ServerExplosion ex = (net.minecraft.world.level.ServerExplosion) se;
            net.minecraft.world.phys.Vec3 c = ex.center();
            net.minecraft.server.level.ServerLevel level = ex.level();
            // the centre is rounded to 2^-20 before hashing so the last-bit noise of entity physics (TNT flight, MOVE rows) does not
            // change the stream of an otherwise identical explosion
            long qx = Math.round(c.x * 1048576.0);
            long qy = Math.round(c.y * 1048576.0);
            long qz = Math.round(c.z * 1048576.0);
            if ("reseed".equals(EXPL)) {
                level.getRandom().setSeed(mix(qx ^ mix(qy ^ mix(qz))));
            }
            System.err.println("[parity-expl] " + Long.toHexString(qx) + " " + Long.toHexString(qy)
                    + " " + Long.toHexString(qz) + " r=" + Integer.toHexString(Float.floatToIntBits(ex.radius()))
                    + " random=" + randomState(level));
        }

        public static void shuffle(Object list, Object random) {
            java.util.List<?> l = (java.util.List<?>) list;
            if (l.isEmpty() || !(l.get(0) instanceof net.minecraft.core.BlockPos)) {
                return;
            }
            long h = 0;
            for (Object o : l) {
                net.minecraft.core.BlockPos p = (net.minecraft.core.BlockPos) o;
                h = h * 31 + (p.getX() * 73856093L ^ p.getY() * 19349663L ^ p.getZ() * 83492791L);
            }
            net.minecraft.core.BlockPos f = (net.minecraft.core.BlockPos) l.get(0);
            agg = true;
            System.err.println("[parity-shuf] n=" + l.size() + " hash=" + Long.toHexString(h) + " first=" + f.getX() + "," + f.getY() + "," + f.getZ()
                    + " random=" + randomStateOf(random));
        }

        public static void pop(Object level, Object pos) {
            net.minecraft.core.BlockPos p = (net.minecraft.core.BlockPos) pos;
            if (agg) {
                agg = false;
                synchronized (AGG) {
                    AGG.forEach((k, v) -> System.err.println("[parity-agg] " + v + " x " + k));
                    AGG.clear();
                }
            }
            System.err.println("[parity-pop] " + p.getX() + "," + p.getY() + "," + p.getZ() + " random=" + randomState(level));
        }

        static String randomStateOf(Object rs) {
            try {
                java.lang.reflect.Field f = rs.getClass().getDeclaredField("seed");
                f.setAccessible(true);
                return Long.toHexString(((java.util.concurrent.atomic.AtomicLong) f.get(rs)).get());
            } catch (Throwable t) {
                return "?" + t;
            }
        }

        public static void fire(Object level, Object pos) {
            System.err.println("[parity-fire] " + pos + " random=" + randomState(level));
        }

        public static void fireburn(Object level, Object pos) {
            System.err.println("[parity-fireburn] " + pos + " random=" + randomState(level));
        }

        public static void fireburn_lava(Object level, Object pos) {
            System.err.println("[parity-firelava] " + pos + " random=" + randomState(level));
        }

        public static void fireplace(Object level, Object pos) {
            System.err.println("[parity-fireplace] " + pos + " random=" + randomState(level));
        }

        public static void fireodds(Object level, Object pos) {
            System.err.println("[parity-fireodds] " + pos + " random=" + randomState(level));
        }

        public static void chunk(Object level, Object chunk) {
            focus = false;
            System.err.println("[parity-chunk] " + ((net.minecraft.world.level.chunk.LevelChunk) chunk).getPos() + " random=" + randomState(level));
        }

        public static boolean skipPlayerTick(Object p) {
            return !((net.minecraft.server.level.ServerPlayer) p).level().getServer().tickRateManager().runsNormally();
        }

        public static long next() {
            long[] st = STATE.get();
            if (st == null) {
                String key = stream(Thread.currentThread().getName());
                st = new long[] {mix(BASE ^ mix(key.hashCode() * 0x9e3779b97f4a7c15L))};
                STATE.set(st);
                COUNT.set(COUNTS.computeIfAbsent(key, k -> new AtomicLong()));
            }
            long n = COUNT.get().incrementAndGet();
            st[0] += 0x9e3779b97f4a7c15L;
            long v = mix(st[0]);
            if (DRAWLOG && Thread.currentThread().getName().startsWith("Server thread") && n <= DRAWLOG_MAX) {
                StringBuilder sb = new StringBuilder("[parity-draw] #" + n + " value=" + v + " via");
                StackWalker.getInstance().walk(fr -> fr.skip(2).limit(6).map(f -> f.getClassName().replaceAll(".*\\.", "") + "." + f.getMethodName())
                        .collect(java.util.stream.Collectors.toList())).forEach(x -> sb.append(' ').append(x));
                System.err.println(sb);
            }
            return v;
        }
    }
}
