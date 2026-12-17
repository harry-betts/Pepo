import java.io.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.VoxelShape;

/** One line per block / block state (TSV style, '|' separated) used by the registry_blocks harness. */
public class BlocksOracle {
    static String shape(VoxelShape s) {
        List<String> l = new ArrayList<>();
        for (AABB b : s.toAabbs()) l.add(b.minX + "," + b.minY + "," + b.minZ + "," + b.maxX + "," + b.maxY + "," + b.maxZ);
        Collections.sort(l);
        return String.join(";", l);
    }
    static <T extends Comparable<T>> void names(Property<T> p, StringBuilder sb) {
        sb.append(p.getName()).append('=');
        for (T v : p.getPossibleValues()) sb.append(p.getName(v)).append('/');
        sb.append(',');
    }
    static net.minecraft.core.HolderLookup.Provider soundLookup;
    static String breakSound(BlockState s) {
        if (soundLookup == null) soundLookup = net.minecraft.data.registries.VanillaRegistries.createWorldLookup();
        var key = s.getSounds();
        if (key.isEmpty()) return "minecraft:intentionally_empty";
        var set = soundLookup.lookupOrThrow(net.minecraft.core.registries.Registries.BLOCK_SOUND_SET).getOrThrow(key.get()).value();
        return set.breakSound().map(h -> h.unwrapKey().get().identifier().toString()).orElse("minecraft:intentionally_empty");
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (Block b : BuiltInRegistries.BLOCK) {
            BlockState d = b.defaultBlockState();
            StringBuilder props = new StringBuilder();
            for (Property<?> p : b.getStateDefinition().getProperties()) {
                names(p, props);
            }
            out.println("B|" + BuiltInRegistries.BLOCK.getId(b) + "|" + BuiltInRegistries.BLOCK.getKey(b).getPath()
                + "|" + b.getDescriptionId() + "|" + b.getFriction() + "|" + b.getSpeedFactor() + "|" + b.getJumpFactor()
                + "|" + b.getExplosionResistance() + "|" + Block.BLOCK_STATE_REGISTRY.getId(d)
                + "|" + b.getStateDefinition().getPossibleStates().size() + "|" + props
                + "|" + b.asItem().builtInRegistryHolder().key().identifier().getPath()
                + "|" + b.getLootTable().map(k -> k.identifier().toString()).orElse("-"));
            for (BlockState s : b.getStateDefinition().getPossibleStates()) {
                out.println("S|" + Block.BLOCK_STATE_REGISTRY.getId(s) + "|" + s.getLightEmission() + "|" + s.getLightDampening()
                    + "|" + s.getPistonPushReaction() + "|" + s.getDestroySpeed(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)
                    + "|" + shape(s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO))
                    + "|" + shape(s.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO))
                    + "|" + s.instrument() + "|" + breakSound(s));
            }
        }
        out.flush();
    }
}
