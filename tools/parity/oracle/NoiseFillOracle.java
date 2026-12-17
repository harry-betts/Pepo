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
import net.minecraft.world.level.levelgen.NoiseColumn;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;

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
                    k -> RandomState.createForTesting(lookup.lookupOrThrow(Registries.NOISE), seed, s));
                int cx = Integer.parseInt(t[2]), cz = Integer.parseInt(t[3]);
                DensityVolume vol = new DensityVolume(16, s.noiseSettings().height(), 16, cx * 16, s.noiseSettings().minY(), cz * 16);
                Aquifer.FluidPicker picker = (Aquifer.FluidPicker) fp.invoke(null, s);
                // 26.4: NoiseChunk resolves density + aquifer into a NoiseColumn of SOLID / AIR / fluid; solid cells get their block
                // from the material rule later, so they are printed as the dimension's base block.
                String base = t[0].equals("nether") ? "netherrack" : t[0].equals("end") ? "end_stone" : "stone";
                var fields = net.minecraft.util.context.ContextMap.builder().set(Beardifier.CONTEXT_KEY, Beardifier.EMPTY).build();
                try (NoiseChunk nc = new NoiseChunk(rs, vol, fields, s.noiseRouter().finalDensity(), s.aquifers().orElse(null), picker)) {
                    chunkCols = new String[256][];
                    for (int z = 0; z < 16; z++) {
                        for (int x = 0; x < 16; x++) {
                            NoiseColumn col = nc.prepareColumn(x, z);
                            StringBuilder sb = new StringBuilder();
                            String prev = null; int run = 0;
                            for (int y = vol.sizeY() - 1; y >= 0; y--) {
                                BlockState st = col.getBlock(vol.blockY(y));
                                String n = st == NoiseColumn.SOLID ? base : st == NoiseColumn.AIR ? "air" : name(st);
                                if (n.equals(prev)) run++;
                                else { if (prev != null) sb.append(run).append(':').append(prev).append(' '); prev = n; run = 1; }
                            }
                            sb.append(run).append(':').append(prev);
                            chunkCols[z * 16 + x] = new String[] {sb.toString()};
                        }
                    }
                }
            }
            out.println(chunkCols[Integer.parseInt(t[5]) * 16 + Integer.parseInt(t[4])][0]);
        }
        out.flush();
    }
}
