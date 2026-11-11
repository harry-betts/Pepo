import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.*;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.commands.arguments.blocks.BlockStateParser;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.RedstoneWireBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.RedstoneSide;

/** Direct RedstoneWireBlock connection-state oracle. Each corpus row is a JSON object with
 *  `blocks: [{pos:[dx,dy,dz], state:{Name,Properties?}}, ...]`; result is north east south west.
 */
public final class RedstoneConnectionsOracle {
    static BlockState state(JsonElement value) throws Exception {
        JsonObject object = value.getAsJsonObject();
        StringBuilder spec = new StringBuilder(object.get("Name").getAsString());
        JsonObject properties = object.getAsJsonObject("Properties");
        if (properties != null && !properties.entrySet().isEmpty()) {
            spec.append('[');
            boolean first = true;
            for (var entry : properties.entrySet()) {
                if (!first) spec.append(',');
                first = false;
                spec.append(entry.getKey()).append('=').append(entry.getValue().getAsString());
            }
            spec.append(']');
        }
        return BlockStateParser.parseForBlock(BuiltInRegistries.BLOCK, spec.toString(), false).blockState();
    }

    static BlockState initialState(JsonObject row) {
        BlockState state = Blocks.REDSTONE_WIRE.defaultBlockState();
        if (row.has("initial") && row.get("initial").getAsString().equals("dot")) return state;
        return state.setValue(RedstoneWireBlock.NORTH, RedstoneSide.SIDE)
            .setValue(RedstoneWireBlock.EAST, RedstoneSide.SIDE)
            .setValue(RedstoneWireBlock.SOUTH, RedstoneSide.SIDE)
            .setValue(RedstoneWireBlock.WEST, RedstoneSide.SIDE);
    }

    static BlockGetter getter(Map<BlockPos, BlockState> states) {
        return (BlockGetter) Proxy.newProxyInstance(
            BlockGetter.class.getClassLoader(), new Class<?>[] {BlockGetter.class},
            (proxy, method, args) -> {
                String name = method.getName();
                if (name.equals("getBlockState"))
                    return states.getOrDefault(args[0], Blocks.AIR.defaultBlockState());
                if (name.equals("getFluidState"))
                    return states.getOrDefault(args[0], Blocks.AIR.defaultBlockState()).getFluidState();
                if (name.equals("getMinY")) return -64;
                if (name.equals("getHeight")) return 384;
                if (name.equals("getBlockEntity")) return null;
                if (name.equals("toString")) return "RedstoneConnectionsOracle.BlockGetter";
                if (name.equals("hashCode")) return System.identityHashCode(proxy);
                if (name.equals("equals")) return proxy == args[0];
                if (method.isDefault()) return InvocationHandler.invokeDefault(proxy, method, args);
                throw new UnsupportedOperationException("Unimplemented BlockGetter method: " + method);
            });
    }

    static BlockState connect(Map<BlockPos, BlockState> states, BlockState initial) throws Exception {
        Method method = RedstoneWireBlock.class.getDeclaredMethod(
            "getConnectionState", BlockGetter.class, BlockState.class, BlockPos.class);
        method.setAccessible(true);
        return (BlockState) method.invoke(Blocks.REDSTONE_WIRE, getter(states), initial, BlockPos.ZERO);
    }

    static String side(BlockState state, net.minecraft.world.level.block.state.properties.Property<RedstoneSide> property) {
        return state.getValue(property).getSerializedName();
    }

    public static void main(String[] args) throws Exception {
        PrintStream results = System.out;
        System.setOut(System.err);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(results, 1 << 16), false, "UTF-8");
        int caseIndex = 0;
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            if (line.isBlank()) continue;
            try {
                JsonObject row = JsonParser.parseString(line).getAsJsonObject();
                Map<BlockPos, BlockState> states = new HashMap<>();
                JsonArray blocks = row.getAsJsonArray("blocks");
                for (JsonElement item : blocks) {
                    JsonObject entry = item.getAsJsonObject();
                    JsonArray pos = entry.getAsJsonArray("pos");
                    BlockPos p = new BlockPos(pos.get(0).getAsInt(), pos.get(1).getAsInt(), pos.get(2).getAsInt());
                    states.put(p, state(entry.get("state")));
                }
                BlockState initial = initialState(row);
                states.put(BlockPos.ZERO, initial);
                BlockState result = connect(states, initial);
                out.println(side(result, RedstoneWireBlock.NORTH) + " " + side(result, RedstoneWireBlock.EAST) + " "
                    + side(result, RedstoneWireBlock.SOUTH) + " " + side(result, RedstoneWireBlock.WEST));
            } catch (Throwable e) {
                IllegalStateException failure = new IllegalStateException("wire case " + caseIndex + ": " + line, e);
                failure.printStackTrace(System.err);
                throw failure;
            }
            caseIndex++;
        }
        out.flush();
    }
}
