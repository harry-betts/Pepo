import java.io.*;
import java.nio.file.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.*;

/** Seed-derivation helpers of WorldgenRandom. Line: "<op> <kind> args..." ; prints value + first nextLong after seeding. */
public class SeedsOracle {
    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            String op = t[0];
            WorldgenRandom w = switch (t[1]) {
                case "legacy" -> new WorldgenRandom(new LegacyRandomSource(0));
                case "xoro" -> new WorldgenRandom(new XoroshiroRandomSource(0));
                default -> throw new IllegalArgumentException(t[1]);
            };
            long v;
            switch (op) {
                case "pop" -> v = w.setDecorationSeed(Long.parseLong(t[2]), Integer.parseInt(t[3]), Integer.parseInt(t[4]));
                case "feat" -> { w.setFeatureSeed(Long.parseLong(t[2]), Integer.parseInt(t[3]), Integer.parseInt(t[4])); v = 0; }
                case "carver" -> { w.setLargeFeatureSeed(Long.parseLong(t[2]), Integer.parseInt(t[3]), Integer.parseInt(t[4])); v = 0; }
                case "lf" -> { w.setLargeFeatureSeed(Long.parseLong(t[2]), Integer.parseInt(t[3]), Integer.parseInt(t[4])); v = 0; }
                case "lfs" -> { w.setLargeFeatureWithSalt(Long.parseLong(t[2]), Integer.parseInt(t[3]), Integer.parseInt(t[4]), Integer.parseInt(t[5])); v = 0; }
                case "slime" -> { RandomSource r = WorldgenRandom.seedSlimeChunk(Integer.parseInt(t[2]), Integer.parseInt(t[3]), Long.parseLong(t[4]), Long.parseLong(t[5])); out.println(r.nextLong()); continue; }
                default -> throw new IllegalArgumentException(op);
            }
            out.println(v + " " + w.nextLong());
        }
        out.flush();
    }
}
