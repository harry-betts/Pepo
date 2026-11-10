import java.io.*;
import java.nio.file.*;
import it.unimi.dsi.fastutil.doubles.DoubleArrayList;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.synth.*;

/**
 * Noise oracle. Line: "<noise> <rng> <seed> <params> <pt>..." with points "xbits:ybits:zbits" (hex raw doubles).
 * noise: perlin | smeared:<fudgeBits> | simplex | normal:<firstOctave>:<amp,amp,...> | normal_legacy:<firstOctave>:<amps>
 */
public class NoiseOracle {
    static double d(String s) { return Double.longBitsToDouble(Long.parseUnsignedLong(s, 16)); }
    static String hex(float f) { return Integer.toHexString(Float.floatToRawIntBits(f)); }

    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            long seed = Long.parseLong(t[2]);
            RandomSource r = switch (t[1]) {
                case "legacy" -> new LegacyRandomSource(seed);
                case "xoro" -> new XoroshiroRandomSource(seed);
                default -> throw new IllegalArgumentException(t[1]);
            };
            String[] k = t[0].split(":");
            Noise n;
            switch (k[0]) {
                case "perlin" -> n = new PerlinNoise(r);
                case "smeared" -> n = new SmearedPerlinNoise(r, d(k[1]));
                case "simplex" -> n = new SimplexNoise(r);
                case "normal", "normal_legacy" -> {
                    String[] am = k[2].split(",");
                    double[] amps = new double[am.length];
                    for (int i = 0; i < am.length; i++) amps[i] = d(am[i]);
                    NormalNoise nn = NormalNoise.createParity(Integer.parseInt(k[1]), amps);
                    n = k[0].equals("normal") ? nn.create(r) : nn.createForLegacyNetherBiome(r);
                }
                default -> throw new IllegalArgumentException(t[0]);
            }
            StringBuilder sb = new StringBuilder();
            for (int i = 3; i < t.length; i++) {
                String[] p = t[i].split(":");
                float v = p.length == 2 ? n.get(d(p[0]), d(p[1])) : n.get(d(p[0]), d(p[1]), d(p[2]));
                sb.append(i > 3 ? " " : "").append(hex(v));
            }
            out.println(sb);
        }
        out.flush();
    }
}
