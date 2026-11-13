import java.io.*;
import java.nio.file.*;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.biome.BiomeManager;

/** BiomeManager fuzzy zoom: which quart cell a block position resolves to. Line: "<seed> <x> <y> <z>".
 *  Prints "<obfuscated seed> <qx> <qy clamped to [-16,79]> <qz>" (overworld height, like the chunk's getNoiseBiome clamp). */
public class BiomeZoomOracle {
    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        int[] q = new int[3];
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            long seed = Long.parseLong(t[0]);
            long obf = BiomeManager.obfuscateSeed(seed);
            BiomeManager m = new BiomeManager((x, y, z) -> { q[0] = x; q[1] = y; q[2] = z; return null; }, obf);
            m.getBiome(new BlockPos(Integer.parseInt(t[1]), Integer.parseInt(t[2]), Integer.parseInt(t[3])));
            out.println(obf + " " + q[0] + " " + Math.max(-16, Math.min(79, q[1])) + " " + q[2]);
        }
        out.flush();
    }
}
