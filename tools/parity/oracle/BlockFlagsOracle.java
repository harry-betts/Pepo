import java.io.*;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

/** Per block-state-id flags. Corpus lines: a state id. Prints "<id> <block> solid air repl sturdyDown,Up,N,S,W,E". */
public class BlockFlagsOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        Direction[] dirs = {Direction.DOWN, Direction.UP, Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST};
        for (String l : Files.readAllLines(Path.of(a[0]))) {
            if (l.isBlank()) continue;
            int id = Integer.parseInt(l.trim());
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            if (s == null) { out.println(id + " -"); continue; }
            StringBuilder sb = new StringBuilder();
            sb.append(id).append(' ').append(s.isSolid() ? 1 : 0).append(s.isAir() ? 1 : 0).append(s.canBeReplaced() ? 1 : 0).append(' ');
            for (Direction d : dirs) sb.append(s.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, d) ? 1 : 0);
            out.println(sb);
        }
        out.flush();
    }
}
