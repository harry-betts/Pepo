import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.levelgen.placement.PlacedFeature;

/** Vanilla FeatureSorter output. Corpus lines: overworld | the_nether | the_end.
 *  Prints "<dim> biomes <ids...>" then "<dim> step <n> <features...>" per step. */
public class FeatureOrderOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HolderLookup.Provider lookup = VanillaRegistries.createWorldLookup();
        HolderLookup.RegistryLookup<Biome> biomes = lookup.lookupOrThrow(Registries.BIOME);
        Map<PlacedFeature, String> names = new IdentityHashMap<>();
        lookup.lookupOrThrow(Registries.PLACED_FEATURE).listElements()
            .forEach(h -> names.put(h.value(), h.key().identifier().getPath()));
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String dim : Files.readAllLines(Path.of(a[0]))) {
            if (dim.isBlank()) continue;
            BiomeSource src = switch (dim) {
                case "overworld" -> MultiNoiseBiomeSource.createFromPreset(Holder.direct(new MultiNoiseBiomeSourceParameterList(MultiNoiseBiomeSourceParameterList.Preset.OVERWORLD, biomes)));
                case "the_nether" -> MultiNoiseBiomeSource.createFromPreset(Holder.direct(new MultiNoiseBiomeSourceParameterList(MultiNoiseBiomeSourceParameterList.Preset.NETHER, biomes)));
                case "the_end" -> TheEndBiomeSource.create(biomes);
                default -> throw new IllegalArgumentException(dim);
            };
            List<Holder<Biome>> list = new ArrayList<>(src.possibleBiomes());
            StringBuilder sb = new StringBuilder(dim + " biomes");
            for (Holder<Biome> h : list) sb.append(' ').append(h.unwrapKey().get().identifier().getPath());
            out.println(sb);
            var steps = FeatureSorter.buildFeaturesPerStep(list, b -> b.value().getGenerationSettings().features(), true);
            for (int i = 0; i < steps.size(); i++) {
                sb = new StringBuilder(dim + " step " + i);
                for (PlacedFeature f : steps.get(i).features()) sb.append(' ').append(names.get(f));
                out.println(sb);
            }
        }
        out.flush();
    }
}
