import java.io.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

/** Prints "<block id> <prop>=<value>,..." of every block's default state (used to canonicalise saved palettes). */
public class BlockDefaults {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (Block b : BuiltInRegistries.BLOCK) {
            BlockState s = b.defaultBlockState();
            StringBuilder sb = new StringBuilder(BuiltInRegistries.BLOCK.getKey(b).toString());
            sb.append(' ');
            s.getValues().map(v -> v.toString()).sorted().forEach(x -> sb.append(x).append(','));
            out.println(sb);
        }
        out.flush();
    }
}
