import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.levelgen.NoiseColumn;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FixedBiomeSource;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;

/**
 * NoiseBasedChunkGenerator.getBaseColumn / getBaseHeight (used by structure placement).
 * Line: "<settings> <seed> <x> <z>" -> "<surfaceFirstFree> <oceanFloorFirstFree> <RLE column top-down block names>".
 */
public class ColumnOracle {
    public static void main(String[] a) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HolderLookup.Provider lookup = VanillaRegistries.createWorldLookup();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        Map<String, Object[]> gens = new HashMap<>();
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            long seed = Long.parseLong(t[1]);
            Object[] g = gens.computeIfAbsent(t[0] + ":" + seed, k -> {
                Holder<NoiseGeneratorSettings> h = lookup.lookupOrThrow(Registries.NOISE_SETTINGS)
                    .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(t[0])));
                Holder<net.minecraft.world.level.biome.Biome> plains = lookup.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.PLAINS);
                NoiseBasedChunkGenerator gen = new NoiseBasedChunkGenerator(new FixedBiomeSource(plains), h);
                RandomState rs = RandomState.createForTesting(lookup.lookupOrThrow(Registries.NOISE), seed, h.value());
                return new Object[] {gen, rs, h.value()};
            });
            NoiseBasedChunkGenerator gen = (NoiseBasedChunkGenerator) g[0];
            RandomState rs = (RandomState) g[1];
            NoiseGeneratorSettings s = (NoiseGeneratorSettings) g[2];
            int x = Integer.parseInt(t[2]), z = Integer.parseInt(t[3]);
            LevelHeightAccessor acc = LevelHeightAccessor.create(s.noiseSettings().minY(), s.noiseSettings().height());
            int h1 = gen.getFirstFreeHeight(x, z, Heightmap.Types.WORLD_SURFACE_WG, acc, rs);
            int h2 = gen.getFirstFreeHeight(x, z, Heightmap.Types.OCEAN_FLOOR_WG, acc, rs);
            NoiseColumn col = gen.getBaseColumn(x, z, acc, rs);
            StringBuilder sb = new StringBuilder(String.valueOf(h1));
            String prev = null; int run = 0;
            for (int y = s.noiseSettings().minY() + s.noiseSettings().height() - 1; y >= s.noiseSettings().minY(); y--) {
                var cell = col.getBlock(y);   // 26.4: solid cells are the NoiseColumn.SOLID marker (null); the material rule picks their block later
                String n = cell == NoiseColumn.SOLID ? (t[0].equals("nether") ? "netherrack" : t[0].equals("end") ? "end_stone" : "stone") : BuiltInRegistries.BLOCK.getKey(cell.getBlock()).getPath();
                if (n.equals(prev)) run++;
                else { if (prev != null) sb.append(' ').append(run).append(':').append(prev); prev = n; run = 1; }
            }
            sb.append(' ').append(run).append(':').append(prev);
            out.println(sb);
        }
        out.flush();
    }
}
