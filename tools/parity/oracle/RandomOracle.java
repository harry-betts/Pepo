import java.io.*;
import java.nio.file.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.*;

/** Vanilla oracle for the random sources. One case per line: "<kind> <seed> <op>...". */
public class RandomOracle {
    static String hex(double d) { return Long.toHexString(Double.doubleToRawLongBits(d)); }
    static String hex(float f) { return Integer.toHexString(Float.floatToRawIntBits(f)); }

    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            long seed = Long.parseLong(t[1]);
            RandomSource r = switch (t[0]) {
                case "legacy" -> new LegacyRandomSource(seed);
                case "xoro" -> new XoroshiroRandomSource(seed);
                case "worldgen" -> new WorldgenRandom(new XoroshiroRandomSource(seed));
                default -> throw new IllegalArgumentException(t[0]);
            };
            PositionalRandomFactory f = null;
            StringBuilder sb = new StringBuilder();
            for (int i = 2; i < t.length; i++) {
                String[] o = t[i].split(":", -1);
                String res;
                switch (o[0]) {
                    case "i" -> res = Integer.toString(r.nextInt());
                    case "b" -> res = Integer.toString(r.nextInt(Integer.parseInt(o[1])));
                    case "r" -> res = Integer.toString(r.nextIntBetweenInclusive(Integer.parseInt(o[1]), Integer.parseInt(o[2])));
                    case "l" -> res = Long.toString(r.nextLong());
                    case "z" -> res = r.nextBoolean() ? "1" : "0";
                    case "f" -> res = hex(r.nextFloat());
                    case "d" -> res = hex(r.nextDouble());
                    case "g" -> res = hex(r.nextGaussian());
                    case "tri" -> res = hex(r.triangle(Double.longBitsToDouble(Long.parseUnsignedLong(o[1], 16)), Double.longBitsToDouble(Long.parseUnsignedLong(o[2], 16))));
                    case "s" -> { r.consumeCount(Integer.parseInt(o[1])); res = "-"; }
                    case "fk" -> res = Long.toString(r.fork().nextLong());
                    case "pf" -> { f = r.forkPositional(); res = "-"; }
                    case "pat" -> { RandomSource p = f.at(Integer.parseInt(o[1]), Integer.parseInt(o[2]), Integer.parseInt(o[3])); res = p.nextLong() + "/" + hex(p.nextDouble()); }
                    case "phs" -> { RandomSource p = f.fromHashOf(o[1]); res = p.nextLong() + "/" + hex(p.nextDouble()); }
                    case "pfs" -> { RandomSource p = f.fromSeed(Long.parseLong(o[1])); res = p.nextLong() + "/" + hex(p.nextDouble()); }
                    case "set" -> { r.setSeed(Long.parseLong(o[1])); res = "-"; }
                    default -> throw new IllegalArgumentException(t[i]);
                }
                sb.append(i > 2 ? " " : "").append(res);
            }
            out.println(sb);
        }
        out.flush();
    }
}
