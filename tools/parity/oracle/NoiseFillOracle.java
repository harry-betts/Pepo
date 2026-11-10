import java.io.*;
import java.lang.reflect.Method;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensitySampler;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.ScopedDensityBuffer;

/**
 * Isolated "noise fill" stage: the interpolated final_density volume of one chunk fed through the aquifer /
 * material substance rule exactly like NoiseBasedChunkGenerator.doFill (no structures: Beardifier.EMPTY, no blending).
 * Line: "<settings> <seed> <cx> <cz> <lx> <lz>"  ->  run-length encoded column "n:block n:block ..." from the top down
 * (block name only, no properties; air included).
 */
public class NoiseFillOracle {
    static HolderLookup.Provider lookup;
    static final Map<String, RandomState> states = new HashMap<>();
    static String lastKey = null;
    static String[][] chunkCols;   // [lz*16+lx][...]

    static String name(BlockState s) {
        return BuiltInRegistries.BLOCK.getKey(s.getBlock()).getPath();
    }

    static void dbgAquifer(Aquifer aq, int x, int y, int z, float d, BlockState st) throws Exception {
        Class<?> c = aq.getClass();
        java.lang.reflect.Field loc = c.getDeclaredField("aquiferLocationCache"); loc.setAccessible(true);
        long[] cache = (long[]) loc.get(aq);
        Method gi = c.getDeclaredMethod("getIndex", int.class, int.class, int.class); gi.setAccessible(true);
        Method gs = c.getDeclaredMethod("getAquiferStatus", int.class); gs.setAccessible(true);
        Method gx = c.getDeclaredMethod("gridX", int.class); gx.setAccessible(true);
        Method gy = c.getDeclaredMethod("gridY", int.class); gy.setAccessible(true);
        Method gz = c.getDeclaredMethod("gridZ", int.class); gz.setAccessible(true);
        int ix = (int) gx.invoke(null, x - 5), iy = (int) gy.invoke(null, y + 1), iz = (int) gz.invoke(null, z - 5);
        StringBuilder sb = new StringBuilder("DBGA vanilla y=" + y + " d=" + d + " -> " + (st == null ? "null" : name(st)) + " cands:");
        for (int dx = 0; dx <= 1; dx++) for (int dy = -1; dy <= 1; dy++) for (int dz = 0; dz <= 1; dz++) {
            int idx = (int) gi.invoke(aq, ix + dx, iy + dy, iz + dz);
            long p = cache[idx];
            if (p == Long.MAX_VALUE) { sb.append(" [uncached]"); continue; }
            int px = net.minecraft.core.BlockPos.getX(p) - x, py = net.minecraft.core.BlockPos.getY(p) - y, pz = net.minecraft.core.BlockPos.getZ(p) - z;
            Object st2 = gs.invoke(aq, idx);
            sb.append(" (").append(p).append(',').append(px * px + py * py + pz * pz).append(',').append(st2).append(')');
        }
        System.err.println(sb);
    }

    public static void main(String[] a) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        lookup = VanillaRegistries.createWorldLookup();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        Method fp = NoiseBasedChunkGenerator.class.getDeclaredMethod("createFluidPicker", NoiseGeneratorSettings.class);
        fp.setAccessible(true);
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            String key = t[0] + " " + t[1] + " " + t[2] + " " + t[3];
            if (!key.equals(lastKey)) {
                lastKey = key;
                NoiseGeneratorSettings s = lookup.lookupOrThrow(Registries.NOISE_SETTINGS)
                    .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(t[0]))).value();
                long seed = Long.parseLong(t[1]);
                RandomState rs = states.computeIfAbsent(t[0] + ":" + seed,
                    k -> RandomState.create(lookup.lookupOrThrow(Registries.NOISE), seed, s));
                int cx = Integer.parseInt(t[2]), cz = Integer.parseInt(t[3]);
                DensityVolume vol = new DensityVolume(16, s.noiseSettings().height(), 16, cx * 16, s.noiseSettings().minY(), cz * 16);
                Aquifer.FluidPicker picker = (Aquifer.FluidPicker) fp.invoke(null, s);
                try (NoiseChunk nc = new NoiseChunk(rs, Beardifier.EMPTY, s, picker, Blender.empty(), vol)) {
                    Aquifer aq = nc.aquifer();
                    DensitySampler.Bound f = nc.cachingSamplers().get(s.noiseRouter().finalDensity());
                    chunkCols = new String[256][];
                    try (ScopedDensityBuffer buf = f.sampleVolume(vol)) {
                        for (int z = 0; z < vol.sizeZ(); z++) {
                            int bz = vol.blockZ(z);
                            for (int x = 0; x < vol.sizeX(); x++) {
                                int bx = vol.blockX(x);
                                StringBuilder sb = new StringBuilder();
                                String prev = null; int run = 0;
                                for (int y = vol.sizeY() - 1; y >= 0; y--) {
                                    int by = vol.blockY(y);
                                    float d = buf.get(vol.indexUnchecked(x, y, z));
                                    if (System.getenv("DBG_X") != null && bx == Integer.parseInt(System.getenv("DBG_X")) && bz == Integer.parseInt(System.getenv("DBG_Z")) && Math.abs(by - Integer.parseInt(System.getenv("DBG_Y"))) <= 2)
                                        System.err.println("DBG vanilla " + bx + " " + by + " " + bz + " density " + d + " bits " + Integer.toHexString(Float.floatToRawIntBits(d)));
                                    BlockState st = aq.computeSubstance(bx, by, bz, (double) d);
                                    if (System.getenv("DBG_X") != null && bx == Integer.parseInt(System.getenv("DBG_X")) && bz == Integer.parseInt(System.getenv("DBG_Z")) && Math.abs(by - Integer.parseInt(System.getenv("DBG_Y"))) <= 2)
                                        dbgAquifer(aq, bx, by, bz, d, st);
                                    if (st == null) st = s.defaultBlock();
                                    String n = name(st);
                                    if (n.equals(prev)) run++;
                                    else { if (prev != null) sb.append(run).append(':').append(prev).append(' '); prev = n; run = 1; }
                                }
                                sb.append(run).append(':').append(prev);
                                chunkCols[z * 16 + x] = new String[] {sb.toString()};
                            }
                        }
                    }
                }
            }
            out.println(chunkCols[Integer.parseInt(t[5]) * 16 + Integer.parseInt(t[4])][0]);
        }
        out.flush();
    }
}
