import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.BiomeResolver;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseRouter;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityFunction;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;

/**
 * Noise router oracle. Line: "<settings> <seed> <field> <x> <y> <z>" (ints decimal). Fields are the vanilla
 * NoiseRouter / Aquifer.Config density functions sampled uncached at a block position (f32 raw bits), or
 * "climate" which prints the six quantised Climate.TargetPoint longs for the quarter-pos (x,y,z).
 */
public class RouterOracle {
    static HolderLookup.Provider lookup;
    static final Map<String, RandomState> states = new HashMap<>();
    static final Map<String, NoiseGeneratorSettings> settingsMap = new HashMap<>();

    static NoiseGeneratorSettings settings(String name) {
        return settingsMap.computeIfAbsent(name, n -> lookup.lookupOrThrow(Registries.NOISE_SETTINGS)
            .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(n))).value());
    }

    static RandomState state(String name, long seed) {
        return states.computeIfAbsent(name + ":" + seed,
            k -> RandomState.create(lookup.lookupOrThrow(Registries.NOISE), seed, settings(name)));
    }

    static DensityFunction field(NoiseGeneratorSettings s, String f) {
        NoiseRouter r = s.noiseRouter();
        return switch (f) {
            case "temperature" -> r.temperature();
            case "vegetation" -> r.vegetation();
            case "continents" -> r.continents();
            case "erosion" -> r.erosion();
            case "depth" -> r.depth();
            case "ridges" -> r.ridges();
            case "chunk_surface_level" -> r.chunkSurfaceLevel();
            case "final_density" -> r.finalDensity();
            case "barrier" -> s.aquifers().orElseThrow().barrierNoise();
            case "floodedness" -> s.aquifers().orElseThrow().fluidLevelFloodednessNoise();
            case "spread" -> s.aquifers().orElseThrow().fluidLevelSpreadNoise();
            case "lava" -> s.aquifers().orElseThrow().lavaNoise();
            case "exclusion" -> s.aquifers().orElseThrow().exclusion();
            case "aq_surface" -> s.aquifers().orElseThrow().surfaceLevel();
            default -> throw new IllegalArgumentException(f);
        };
    }

    static final Map<String, Climate.ParameterList<net.minecraft.core.Holder<Biome>>> lists = new HashMap<>();

    static Climate.ParameterList<net.minecraft.core.Holder<Biome>> list(String preset) {
        return lists.computeIfAbsent(preset, p -> new MultiNoiseBiomeSourceParameterList(
            p.equals("nether") ? MultiNoiseBiomeSourceParameterList.Preset.NETHER : MultiNoiseBiomeSourceParameterList.Preset.OVERWORLD,
            lookup.lookupOrThrow(Registries.BIOME)).parameters());
    }

    static String biomeName(net.minecraft.core.Holder<Biome> h) {
        return h.unwrapKey().orElseThrow().identifier().getPath();
    }

    static final Map<String, BiomeResolver> resolvers = new HashMap<>();

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        lookup = VanillaRegistries.createWorldLookup();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            if (t[0].equals("lookup")) {
                // lookup <overworld|nether> t h c e d w -> biome at a quantised climate point
                Climate.TargetPoint tp = new Climate.TargetPoint(Long.parseLong(t[2]), Long.parseLong(t[3]), Long.parseLong(t[4]),
                    Long.parseLong(t[5]), Long.parseLong(t[6]), Long.parseLong(t[7]));
                out.println(biomeName(list(t[1]).findValue(tp)));
                continue;
            }
            if (t[0].equals("zbiome")) {
                // zbiome <settings> <seed> x y z (block coordinates): BiomeManager.getBiome with the zoom/fiddle
                String st = t[1];
                long sd = Long.parseLong(t[2]);
                RandomState rs2 = state(st, sd);
                BiomeResolver res = resolvers.computeIfAbsent(st + ":" + sd, k -> {
                    Climate.Sampler cs2 = rs2.createClimateSampler(SamplerContext.EMPTY_UNCACHED);
                    if (st.equals("end")) return TheEndBiomeSource.create(lookup.lookupOrThrow(Registries.BIOME)).createResolver(cs2);
                    return MultiNoiseBiomeSource.createFromList(list(st.equals("nether") ? "nether" : "overworld")).createResolver(cs2);
                });
                net.minecraft.world.level.biome.BiomeManager bm = new net.minecraft.world.level.biome.BiomeManager(res, net.minecraft.world.level.biome.BiomeManager.obfuscateSeed(sd));
                out.println(biomeName(bm.getBiome(Integer.parseInt(t[3]), Integer.parseInt(t[4]), Integer.parseInt(t[5]))));
                continue;
            }
            if (t[0].equals("biome")) {
                // biome <settings> <seed> bx by bz (quart coordinates)
                String st = t[1];
                long sd = Long.parseLong(t[2]);
                RandomState rs2 = state(st, sd);
                BiomeResolver res = resolvers.computeIfAbsent(st + ":" + sd, k -> {
                    Climate.Sampler cs2 = rs2.createClimateSampler(SamplerContext.EMPTY_UNCACHED);
                    if (st.equals("end")) return TheEndBiomeSource.create(lookup.lookupOrThrow(Registries.BIOME)).createResolver(cs2);
                    return MultiNoiseBiomeSource.createFromList(list(st.equals("nether") ? "nether" : "overworld")).createResolver(cs2);
                });
                out.println(biomeName(res.getNoiseBiome(Integer.parseInt(t[3]), Integer.parseInt(t[4]), Integer.parseInt(t[5]))));
                continue;
            }
            long seed = Long.parseLong(t[1]);
            RandomState rs = state(t[0], seed);
            int x = Integer.parseInt(t[3]), y = Integer.parseInt(t[4]), z = Integer.parseInt(t[5]);
            String r;
            if (t[2].equals("climate")) {
                Climate.Sampler cs = rs.createClimateSampler(SamplerContext.EMPTY_UNCACHED);
                Climate.TargetPoint p = cs.sample(x, y, z);
                r = p.temperature() + " " + p.humidity() + " " + p.continentalness() + " " + p.erosion() + " " + p.depth() + " " + p.weirdness();
            } else if (Set.of("barrier", "floodedness", "spread", "lava").contains(t[2]) && settings(t[0]).aquifers().isEmpty()) {
                r = "none";
            } else {
                float v = rs.sampleBlockValueUncached(field(settings(t[0]), t[2]), x, y, z);
                r = String.format("0x%08x", Float.floatToRawIntBits(v));
            }
            out.println(r);
        }
        out.flush();
    }
}
