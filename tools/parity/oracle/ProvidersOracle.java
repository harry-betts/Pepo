import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import java.io.*;
import java.lang.reflect.Field;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.RandomSource;
import net.minecraft.util.valueproviders.FloatProvider;
import net.minecraft.util.valueproviders.IntProvider;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.VerticalAnchor;
import net.minecraft.world.level.levelgen.WorldGenerationContext;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.heightproviders.HeightProvider;

/**
 * Value providers. Lines (JSON compact, no spaces):
 *   int    <xoro|legacy> <seed> <n> <json>                        -> "min max s1 .. sn"
 *   float  <xoro|legacy> <seed> <n> <json>                        -> "min max s1 .. sn" (f32 bits)
 *   anchor <minY> <height> <seaLevel> <json>                      -> resolved y
 *   height|structure_height <xoro|legacy> <seed> <n> <minY> <height> <sea> <json> -> "s1 .. sn"
 *   carver_height <xoro|legacy> <seed> <n> <minY> <height> <sea> <json> -> "s1 .. sn"
 *   structure_sequence <xoro|legacy> <seed> <n> <minY> <height> <sea> <p1> <p2> -> p1, then n p2 samples
 *   world_sequence|carver_sequence <xoro|legacy> <seed> <n> <minY> <height> <sea> <p1> <p2> -> p1, then n p2 samples
 */
public class ProvidersOracle {
    static RandomSource rng(String k, long seed) {
        return k.equals("xoro") ? new XoroshiroRandomSource(seed) : new LegacyRandomSource(seed);
    }

    static String f(float v) { return String.format("0x%08x", Float.floatToRawIntBits(v)); }

    static WorldGenerationContext ctx(int minY, int height, int sea) throws Exception {
        Field uf = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        uf.setAccessible(true);
        sun.misc.Unsafe u = (sun.misc.Unsafe) uf.get(null);
        WorldGenerationContext c = (WorldGenerationContext) u.allocateInstance(WorldGenerationContext.class);
        for (var e : new Object[][] {{"minY", minY}, {"height", height}, {"seaLevel", sea}}) {
            Field fld = WorldGenerationContext.class.getDeclaredField((String) e[0]);
            fld.setAccessible(true);
            fld.setInt(c, (Integer) e[1]);
        }
        return c;
    }

    public static void main(String[] a) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);   // vanilla logs (e.g. "Empty height range") go to stdout otherwise
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            StringBuilder sb = new StringBuilder();
            try {
                switch (t[0]) {
                    case "int" -> {
                        JsonElement j = JsonParser.parseString(t[4]);
                        IntProvider p = net.minecraft.util.valueproviders.IntProviders.CODEC.parse(JsonOps.INSTANCE, j).getOrThrow();
                        RandomSource r = rng(t[1], Long.parseLong(t[2]));
                        sb.append(p.minInclusive()).append(' ').append(p.maxInclusive());
                        for (int i = 0, n = Integer.parseInt(t[3]); i < n; i++) sb.append(' ').append(p.sample(r));
                    }
                    case "float" -> {
                        JsonElement j = JsonParser.parseString(t[4]);
                        FloatProvider p = net.minecraft.util.valueproviders.FloatProviders.CODEC.parse(JsonOps.INSTANCE, j).getOrThrow();
                        RandomSource r = rng(t[1], Long.parseLong(t[2]));
                        sb.append(f(p.min())).append(' ').append(f(p.max()));
                        for (int i = 0, n = Integer.parseInt(t[3]); i < n; i++) sb.append(' ').append(f(p.sample(r)));
                    }
                    case "anchor" -> {
                        VerticalAnchor v = VerticalAnchor.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[4])).getOrThrow();
                        sb.append(v.resolveY(ctx(Integer.parseInt(t[1]), Integer.parseInt(t[2]), Integer.parseInt(t[3]))));
                    }
                    case "height" -> {
                        HeightProvider p = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[7])).getOrThrow();
                        RandomSource r = rng(t[1], Long.parseLong(t[2]));
                        WorldGenerationContext c = ctx(Integer.parseInt(t[4]), Integer.parseInt(t[5]), Integer.parseInt(t[6]));
                        for (int i = 0, n = Integer.parseInt(t[3]); i < n; i++) sb.append(i > 0 ? " " : "").append(p.sample(r, c));
                    }
                    case "structure_height" -> {
                        HeightProvider p = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[7])).getOrThrow();
                        RandomSource r = rng(t[1], Long.parseLong(t[2]));
                        WorldGenerationContext c = ctx(Integer.parseInt(t[4]), Integer.parseInt(t[5]), Integer.parseInt(t[6]));
                        for (int i = 0, n = Integer.parseInt(t[3]); i < n; i++) sb.append(i > 0 ? " " : "").append(p.sample(r, c));
                    }
                    case "structure_sequence" -> {
                        HeightProvider p1 = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[7])).getOrThrow();
                        HeightProvider p2 = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[8])).getOrThrow();
                        RandomSource r = rng(t[1], Long.parseLong(t[2]));
                        WorldGenerationContext c = ctx(Integer.parseInt(t[4]), Integer.parseInt(t[5]), Integer.parseInt(t[6]));
                        sb.append(p1.sample(r, c));
                        for (int i = 0, n = Integer.parseInt(t[3]); i < n; i++) sb.append(' ').append(p2.sample(r, c));
                    }
                    case "world_sequence", "carver_sequence" -> {
                        HeightProvider p1 = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[7])).getOrThrow();
                        HeightProvider p2 = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[8])).getOrThrow();
                        RandomSource r = rng(t[1], Long.parseLong(t[2]));
                        WorldGenerationContext c = ctx(Integer.parseInt(t[4]), Integer.parseInt(t[5]), Integer.parseInt(t[6]));
                        sb.append(p1.sample(r, c));
                        for (int i = 0, n = Integer.parseInt(t[3]); i < n; i++) sb.append(' ').append(p2.sample(r, c));
                    }
                    case "carver_height" -> {
                        HeightProvider p = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(t[7])).getOrThrow();
                        RandomSource r = rng(t[1], Long.parseLong(t[2]));
                        WorldGenerationContext c = ctx(Integer.parseInt(t[4]), Integer.parseInt(t[5]), Integer.parseInt(t[6]));
                        for (int i = 0, n = Integer.parseInt(t[3]); i < n; i++) sb.append(i > 0 ? " " : "").append(p.sample(r, c));
                    }
                    default -> throw new IllegalArgumentException(t[0]);
                }
            } catch (RuntimeException e) {
                sb.setLength(0);
                sb.append("ERR");
            }
            out.println(sb);
        }
        out.flush();
    }
}
