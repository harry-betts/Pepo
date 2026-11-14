import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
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

        public static long next() {
            long[] st = STATE.get();
            if (st == null) {
                String key = stream(Thread.currentThread().getName());
                st = new long[] {mix(BASE ^ mix(key.hashCode() * 0x9e3779b97f4a7c15L))};
                STATE.set(st);
                COUNT.set(COUNTS.computeIfAbsent(key, k -> new AtomicLong()));
            }
            COUNT.get().incrementAndGet();
            st[0] += 0x9e3779b97f4a7c15L;
            return mix(st[0]);
        }
    }
}
